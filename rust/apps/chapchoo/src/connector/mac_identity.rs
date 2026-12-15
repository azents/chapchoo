//! Descriptor-only APFS evidence for the process-owned Mac workspace.
use chapchoo_harness::{AttachmentDirectory, NativeStorage, OpenAttachmentFile};
use chapchoo_rpc::{StagedOriginalIdentifier, StagedOriginalIdentity};
use chapchoo_service::OwnedChatOriginal;
use std::{
    fs::File,
    io::{self, Read},
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use super::{hosted_identity::SavedVolume, original_reads::OriginalSource};

pub(super) const KIND: &str = "macos-token-v2";
const DEADLINE: Duration = Duration::from_millis(500);

pub trait MacReferences: Send + Sync {
    fn binding(&self) -> [u8; 16];
    fn suspend(&self, exited: bool) -> io::Result<()>;
    fn record(&self, relative: &Path, physical: &[u8]) -> io::Result<Vec<u8>>;
    fn lookup(&self, token: &[u8]) -> io::Result<PathBuf>;
}

#[derive(Clone)]
pub struct LocalAttachmentIdentity {
    references: Option<Arc<dyn MacReferences>>,
    suspended: Arc<std::sync::atomic::AtomicBool>,
    helper: PathBuf,
    volume: [u8; 16],
}

impl std::fmt::Debug for LocalAttachmentIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalAttachmentIdentity([REDACTED])")
    }
}

impl LocalAttachmentIdentity {
    pub fn was_suspended(&self) -> bool {
        self.suspended.load(std::sync::atomic::Ordering::Acquire)
    }
    pub(super) async fn suspend(&self, exited: bool) {
        self.suspended
            .store(true, std::sync::atomic::Ordering::Release);
        let references = self.references.clone();
        if !matches!(
            tokio::task::spawn_blocking(move || references
                .ok_or_else(unavailable)?
                .suspend(exited))
            .await,
            Ok(Ok(()))
        ) {
            tracing::warn!("Could not record workspace suspension");
        }
    }

    /// Qualify the installation's data volume with the packaged helper.
    pub fn open(helper: PathBuf, app_data: &Path) -> io::Result<Self> {
        if !helper.is_absolute() || !app_data.is_absolute() {
            return Err(unavailable());
        }
        let directory = File::open(app_data)?;
        let volume = workspace_uuid(&helper, directory.as_fd())?;
        Ok(Self {
            references: None,
            suspended: Arc::default(),
            helper,
            volume,
        })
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

    pub fn volume_uuid(&self) -> [u8; 16] {
        self.volume
    }

    pub fn bind(mut self, references: Arc<dyn MacReferences>) -> Self {
        self.references = Some(references);
        self
    }

    fn identifier(
        &self,
        directory: &AttachmentDirectory,
        workspace: PathBuf,
    ) -> io::Result<Arc<StagedOriginalIdentifier>> {
        let root = directory.descriptor().try_clone_to_owned()?;
        if workspace_uuid(&self.helper, root.as_fd())? != self.volume {
            return Err(unavailable());
        }
        let identity = self.clone();
        let references = self.references.clone().ok_or_else(unavailable)?;
        Ok(Arc::new(move |file, path| {
            let relative = if path.is_absolute() {
                path.strip_prefix(&workspace).map_err(|_| unavailable())?
            } else {
                path
            };
            let evidence = identity.identify(root.as_fd(), file)?;
            Ok(StagedOriginalIdentity {
                kind: KIND.into(),
                volume: references.binding().to_vec(),
                file: references.record(relative, &evidence.file)?,
            })
        }))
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
            references: self.references.clone().ok_or_else(unavailable)?,
            identify: self.identifier(&directory, storage.workspace())?,
            workspace: storage.workspace(),
            directory,
            volume: SavedVolume::Mac(self.references.as_ref().ok_or_else(unavailable)?.binding()),
        })
    }

    /// Call only after the owner has admitted the exact message attachment.
    /// The returned descriptor remains bound to this file for the whole read.
    pub fn open_original(
        &self,
        storage: &NativeStorage,
        original: &OwnedChatOriginal,
    ) -> io::Result<OpenAttachmentFile> {
        let references = self.references.as_ref().ok_or_else(unavailable)?;
        if original.identity_kind != KIND
            || original.volume_identity != references.binding()
            || !original.original_path.is_empty()
        {
            return Err(unavailable());
        }
        let directory = storage.attachment_workspace().map_err(|_| unavailable())?;
        let relative = references.lookup(&original.file_identity)?;
        let file = directory.open_regular(relative.to_str().ok_or_else(unavailable)?)?;
        let identify = self.identifier(&directory, storage.workspace())?;
        if identify(file.descriptor(), &relative)?.file != original.file_identity {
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
