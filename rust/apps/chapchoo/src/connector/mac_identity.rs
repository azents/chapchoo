//! Descriptor-only APFS evidence for the process-owned Mac workspace.
use chapchoo_harness::{AttachmentDirectory, NativeStorage, OpenAttachmentFile};
use chapchoo_rpc::{StagedOriginalIdentifier, StagedOriginalIdentity};
use chapchoo_service::OwnedChatOriginal;
use std::{
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::fs::MetadataExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use super::{hosted_identity::SavedVolume, original_reads::OriginalSource};

pub(super) const KIND: &str = "macos-apfs-v1";
const DEADLINE: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub struct LocalAttachmentIdentity {
    helper: PathBuf,
    volume: [u8; 16],
}

impl std::fmt::Debug for LocalAttachmentIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalAttachmentIdentity([REDACTED])")
    }
}

impl LocalAttachmentIdentity {
    /// Qualify the installation's data volume with the packaged helper.
    pub fn open(helper: PathBuf, app_data: &Path) -> io::Result<Self> {
        if !helper.is_absolute() || !app_data.is_absolute() {
            return Err(unavailable());
        }
        let directory = File::open(app_data)?;
        let volume = workspace_uuid(&helper, directory.as_fd())?;
        Ok(Self { helper, volume })
    }

    /// Use the APFS identity helper installed alongside the desktop executable.
    pub fn packaged(app_data: &Path) -> io::Result<Self> {
        let executable = std::env::current_exe()?;
        let directory = executable.parent().ok_or_else(unavailable)?;
        let directory = if directory.ends_with("deps") {
            directory.parent().ok_or_else(unavailable)?
        } else {
            directory
        };
        Self::open(directory.join("chapchoo-attachment-identity"), app_data)
    }

    /// Witness the existing Agent workspace by descriptor without creating it.
    pub fn workspace_witness(&self, storage: &NativeStorage) -> io::Result<[u8; 32]> {
        let directory = storage.attachment_workspace().map_err(|_| unavailable())?;
        let descriptor = directory.descriptor();
        if workspace_uuid(&self.helper, descriptor)? != self.volume {
            return Err(unavailable());
        }
        let metadata = File::from(descriptor.try_clone_to_owned()?).metadata()?;
        let birth = metadata
            .created()?
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?;
        Ok(chapchoo_crypto::payload_fingerprint(
            "mac-agent-workspace",
            &[
                &self.volume,
                &metadata.ino().to_be_bytes(),
                &birth.as_secs().to_be_bytes(),
                &birth.subsec_nanos().to_be_bytes(),
            ],
        ))
    }

    fn identifier(
        &self,
        directory: &AttachmentDirectory,
    ) -> io::Result<Arc<StagedOriginalIdentifier>> {
        let root = directory.descriptor().try_clone_to_owned()?;
        if workspace_uuid(&self.helper, root.as_fd())? != self.volume {
            return Err(unavailable());
        }
        let identity = self.clone();
        Ok(Arc::new(move |file| identity.identify(root.as_fd(), file)))
    }

    fn identify(
        &self,
        root: BorrowedFd<'_>,
        file: BorrowedFd<'_>,
    ) -> io::Result<StagedOriginalIdentity> {
        let mut command = helper_command(&self.helper);
        command.stdin(Stdio::from(file.try_clone_to_owned()?));
        command.stderr(Stdio::from(root.try_clone_to_owned()?));
        let evidence = helper_evidence::<36>(command)?;
        if evidence[..16] != self.volume {
            return Err(unavailable());
        }
        Ok(StagedOriginalIdentity {
            kind: KIND.to_owned(),
            volume: self.volume.to_vec(),
            file: evidence[16..].to_vec(),
        })
    }

    pub(super) fn connector_source(&self, storage: &NativeStorage) -> io::Result<OriginalSource> {
        let directory = storage.attachment_workspace().map_err(|_| unavailable())?;
        Ok(OriginalSource {
            identify: self.identifier(&directory)?,
            workspace: storage.workspace(),
            directory,
            volume: SavedVolume::Mac(self.volume),
        })
    }

    /// Call only after the owner has admitted the exact message attachment.
    /// The returned descriptor remains bound to this file for the whole read.
    pub fn open_original(
        &self,
        app_data: &Path,
        agent_id: &str,
        original: &OwnedChatOriginal,
    ) -> io::Result<OpenAttachmentFile> {
        if original.identity_kind != KIND
            || original.volume_identity != self.volume
            || original.file_identity.len() != 20
        {
            return Err(unavailable());
        }
        let (workspace, directory) =
            NativeStorage::existing_local_attachment_workspace(app_data, agent_id)
                .map_err(|_| unavailable())?;
        directory.check_location(&workspace)?;
        let identify = self.identifier(&directory)?;
        let relative = Path::new(&original.original_path)
            .strip_prefix(&workspace)
            .ok()
            .and_then(Path::to_str)
            .ok_or_else(unavailable)?;
        let file = directory.open_regular(relative)?;
        if identify(file.descriptor())?.file != original.file_identity {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Original attachment was replaced",
            ));
        }
        Ok(file)
    }
}

fn unavailable() -> io::Error {
    io::Error::other("APFS attachment identity is unavailable")
}

fn helper_command(path: &Path) -> Command {
    let mut command = Command::new(path);
    command.env_clear().stdout(Stdio::piped());
    command
}

fn workspace_uuid(path: &Path, directory: BorrowedFd<'_>) -> io::Result<[u8; 16]> {
    let mut command = helper_command(path);
    command
        .arg("--workspace")
        .stdin(Stdio::from(directory.try_clone_to_owned()?))
        .stderr(Stdio::null());
    helper_evidence(command)
}

fn helper_evidence<const SIZE: usize>(mut command: Command) -> io::Result<[u8; SIZE]> {
    let mut child = command.spawn()?;
    let deadline = Instant::now() + DEADLINE;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(unavailable());
            }
        }
    };
    if !status.success() {
        return Err(unavailable());
    }
    let mut output = child.stdout.take().ok_or_else(unavailable)?;
    let mut evidence = [0_u8; SIZE];
    output.read_exact(&mut evidence)?;
    if output.read(&mut [0_u8; 1])? != 0 {
        return Err(unavailable());
    }
    Ok(evidence)
}
