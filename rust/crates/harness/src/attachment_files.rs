//! Local, descriptor-scoped file selection. Not durable identity or launch authority.

use nix::fcntl::OFlag;
use std::{
    fmt,
    fs::{File, Metadata},
    io,
    os::fd::{AsFd, BorrowedFd},
    os::unix::fs::{FileExt, MetadataExt},
    path::Path,
    sync::Arc,
};

/// A trusted owner supplies an already authorized directory descriptor.
/// This type never grants a root based on a path supplied by a tool.
#[derive(Clone)]
pub struct AttachmentDirectory(Arc<File>);

/// Keeps the opened source and its exact location together for one preparation.
/// The transient comparison is not evidence for reading across launches.
pub struct OpenAttachmentFile {
    directory: AttachmentDirectory,
    relative: String,
    file: File,
    initial: Metadata,
}

/// Signature classification for decoder selection only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentRasterFormat {
    Jpeg,
    Png,
    WebP,
    Gif,
}

impl fmt::Debug for AttachmentDirectory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AttachmentDirectory([REDACTED])")
    }
}

impl fmt::Debug for OpenAttachmentFile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("OpenAttachmentFile([REDACTED])")
    }
}

impl AttachmentDirectory {
    pub fn from_authorized_directory(directory: File) -> io::Result<Self> {
        if !directory.metadata()?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                "Expected an authorized directory",
            ));
        }
        Ok(Self(Arc::new(directory)))
    }

    /// Blocking. Verify that the stored absolute location still names the
    /// authorized workspace before recording paths under it.
    pub fn check_location(&self, location: &Path) -> io::Result<()> {
        if !location.is_absolute() || std::fs::canonicalize(location)? != location {
            return Err(changed());
        }
        let directory = nix::fcntl::open(
            location,
            OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            nix::sys::stat::Mode::empty(),
        )
        .map(File::from)?;
        if !same_object(&self.0.metadata()?, &directory.metadata()?) {
            return Err(changed());
        }
        Ok(())
    }

    /// Blocking. Resolve only exact relative selectors; neither symlinks nor
    /// special files are sources. Do not silently try a broader filesystem view.
    pub fn open_regular(&self, relative: &str) -> io::Result<OpenAttachmentFile> {
        if relative.len() > 4096
            || relative.contains('\0')
            || relative
                .split('/')
                .any(|segment| matches!(segment, "" | "." | ".."))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid attachment file selector",
            ));
        }
        let path = Path::new(relative);
        let before = open_beneath(&self.0, path, View::Metadata)?;
        let observed = before.metadata()?;
        regular(&observed)?;
        let file = open_beneath(&self.0, path, View::Read)?;
        let initial = file.metadata()?;
        regular(&initial)?;
        if !same_object(&observed, &initial) {
            return Err(changed());
        }
        let opened = OpenAttachmentFile {
            directory: self.clone(),
            relative: relative.into(),
            file,
            initial,
        };
        opened.check_unchanged()?;
        Ok(opened)
    }
}

impl OpenAttachmentFile {
    /// Compare identity on this descriptor, not on a second path lookup.
    pub fn descriptor(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }

    pub fn size_bytes(&self) -> u64 {
        self.initial.len()
    }

    /// Blocking. The fixed-size probe does not read general file bodies.
    /// A signature match does not imply a complete or safe image.
    pub fn raster_format(&self) -> io::Result<Option<AttachmentRasterFormat>> {
        use AttachmentRasterFormat as Format;
        self.check_unchanged()?;
        let mut prefix = [0_u8; 12];
        let n = usize::try_from(self.initial.len().min(12)).map_err(|_| over_budget())?;
        self.file.read_exact_at(&mut prefix[..n], 0)?;
        self.check_unchanged()?;
        let prefix = &prefix[..n];
        Ok(if prefix.starts_with(b"\xff\xd8\xff") {
            Some(Format::Jpeg)
        } else if prefix.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Format::Png)
        } else if prefix.starts_with(b"GIF87a") || prefix.starts_with(b"GIF89a") {
            Some(Format::Gif)
        } else if prefix.starts_with(b"RIFF") && prefix.get(8..12) == Some(b"WEBP") {
            Some(Format::WebP)
        } else {
            None
        })
    }

    /// Blocking. Read only the already-open source, with a caller-owned byte
    /// budget. Check location and content metadata before and after the read.
    /// The caller must still qualify identity and live authority before publishing.
    pub fn read_bounded(&self, ceiling: usize) -> io::Result<Vec<u8>> {
        let size = usize::try_from(self.initial.len()).map_err(|_| over_budget())?;
        if size > ceiling {
            return Err(over_budget());
        }
        self.check_unchanged()?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).map_err(|_| over_budget())?;
        bytes.resize(size, 0);
        self.file.read_exact_at(&mut bytes, 0).map_err(|error| {
            if error.kind() == io::ErrorKind::UnexpectedEof {
                changed()
            } else {
                error
            }
        })?;
        let mut excess = [0];
        if self.file.read_at(&mut excess, self.initial.len())? != 0 {
            return Err(changed());
        }
        self.check_unchanged()?;
        Ok(bytes)
    }

    /// This checks one live operation, never serialized inode identity. A
    /// second descriptor is used only as location evidence, never as a source.
    pub fn check_unchanged(&self) -> io::Result<()> {
        let observed = self.file.metadata()?;
        let location = open_beneath(&self.directory.0, Path::new(&self.relative), View::Metadata)?
            .metadata()?;
        regular(&location)?;
        if !same_object(&observed, &location)
            || !same_observation(&self.initial, &observed)
            || !same_observation(&self.initial, &location)
        {
            return Err(changed());
        }
        Ok(())
    }
}

fn regular(metadata: &Metadata) -> io::Result<()> {
    if metadata.is_file() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Attachment source is not a regular file",
        ))
    }
}

fn same_object(left: &Metadata, right: &Metadata) -> bool {
    left.dev() == right.dev() && left.ino() == right.ino()
}

fn same_observation(left: &Metadata, right: &Metadata) -> bool {
    same_object(left, right)
        && left.len() == right.len()
        && left.mtime() == right.mtime()
        && left.mtime_nsec() == right.mtime_nsec()
        && left.ctime() == right.ctime()
        && left.ctime_nsec() == right.ctime_nsec()
}

fn changed() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Attachment source changed during preparation",
    )
}

fn over_budget() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Attachment source exceeds the read budget",
    )
}

enum View {
    Metadata,
    Read,
}

#[cfg(target_os = "linux")]
fn open_beneath(root: &File, relative: &Path, view: View) -> io::Result<File> {
    use nix::fcntl::{OpenHow, ResolveFlag, openat2};
    let flags = OFlag::O_CLOEXEC
        | match view {
            View::Metadata => OFlag::O_PATH,
            View::Read => OFlag::O_RDONLY | OFlag::O_NONBLOCK,
        };
    let how = OpenHow::new().flags(flags).resolve(
        ResolveFlag::RESOLVE_BENEATH
            | ResolveFlag::RESOLVE_NO_SYMLINKS
            | ResolveFlag::RESOLVE_NO_XDEV,
    );
    openat2(root, relative, how)
        .map(File::from)
        .map_err(Into::into)
}

#[cfg(target_os = "macos")]
fn open_beneath(root: &File, relative: &Path, view: View) -> io::Result<File> {
    use nix::{fcntl::openat, libc, sys::stat::Mode};
    let flags = OFlag::O_CLOEXEC
        | OFlag::O_NONBLOCK
        | OFlag::from_bits_retain(libc::O_NOFOLLOW_ANY)
        | match view {
            View::Metadata => OFlag::from_bits_retain(libc::O_EVTONLY),
            View::Read => OFlag::O_RDONLY,
        };
    openat(root, relative, flags, Mode::empty())
        .map(File::from)
        .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn only_regular_files_under_the_owned_directory_can_open() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path().join("scope");
        fs::create_dir_all(root.join("nested"))?;
        fs::write(root.join("nested/original"), b"exact")?;
        fs::write(fixture.path().join("outside"), b"outside")?;
        symlink("../outside", root.join("outside-link"))?;
        symlink("nested", root.join("nested-link"))?;
        symlink("nested/original", root.join("file-link"))?;
        nix::unistd::mkfifo(&root.join("pipe"), nix::sys::stat::Mode::S_IRUSR)?;
        let scope = AttachmentDirectory::from_authorized_directory(File::open(&root)?)?;
        for selector in [
            "",
            "/outside",
            "../outside",
            "./nested/original",
            "nested//original",
            "nested/original/",
            "nested/../nested/original",
            "outside-link",
            "nested-link/original",
            "file-link",
            "nested",
            "pipe",
        ] {
            assert!(
                scope.open_regular(selector).is_err(),
                "Unexpected valid selector"
            );
        }
        let source = scope.open_regular("nested/original")?;
        assert_eq!(source.size_bytes(), 5);
        assert!(source.read_bounded(4).is_err());
        assert_eq!(source.read_bounded(5)?, b"exact");
        Ok(())
    }

    #[test]
    fn equal_bytes_at_a_replaced_location_do_not_rebind_the_source() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let path = fixture.path().join("original");
        fs::write(&path, b"equal")?;
        let scope = AttachmentDirectory::from_authorized_directory(File::open(fixture.path())?)?;
        let source = scope.open_regular("original")?;
        fs::rename(&path, fixture.path().join("moved"))?;
        assert!(source.check_unchanged().is_err());
        fs::write(&path, b"equal")?;
        assert!(
            matches!(source.read_bounded(5), Err(error) if error.kind() == io::ErrorKind::InvalidData)
        );
        Ok(())
    }

    #[test]
    fn a_content_change_invalidates_this_preparation() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let path = fixture.path().join("original");
        fs::write(&path, b"old")?;
        let scope = AttachmentDirectory::from_authorized_directory(File::open(fixture.path())?)?;
        let source = scope.open_regular("original")?;
        fs::write(&path, b"new bytes")?;
        assert!(
            matches!(source.read_bounded(20), Err(error) if error.kind() == io::ErrorKind::InvalidData)
        );
        assert_eq!(
            scope.open_regular("original")?.read_bounded(20)?,
            b"new bytes"
        );
        Ok(())
    }

    #[test]
    fn signature_probe_uses_the_retained_source_not_the_name_or_a_replacement() -> io::Result<()> {
        use AttachmentRasterFormat as Format;
        let fixture = tempfile::tempdir()?;
        let scope = AttachmentDirectory::from_authorized_directory(File::open(fixture.path())?)?;
        for (name, bytes, expected) in [
            (
                "png.txt",
                b"\x89PNG\r\n\x1a\n".as_slice(),
                Some(Format::Png),
            ),
            ("gif", b"GIF89a".as_slice(), Some(Format::Gif)),
            ("jpeg.gif", b"\xff\xd8\xff".as_slice(), Some(Format::Jpeg)),
            (
                "webp",
                b"RIFF\x00\x00\x00\x00WEBP".as_slice(),
                Some(Format::WebP),
            ),
            ("not.png", b"<svg>".as_slice(), None),
            ("empty.jpg", b"".as_slice(), None),
            ("other.riff", b"RIFF\x00\x00\x00\x00WAVE".as_slice(), None),
        ] {
            fs::write(fixture.path().join(name), bytes)?;
            let source = scope.open_regular(name)?;
            assert_eq!(source.raster_format()?, expected);
        }
        let original = fixture.path().join("png.txt");
        let source = scope.open_regular("png.txt")?;
        fs::rename(&original, fixture.path().join("moved"))?;
        fs::write(original, b"GIF87a")?;
        assert!(source.raster_format().is_err());
        Ok(())
    }
}
