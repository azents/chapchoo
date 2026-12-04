//! Byte storage for Standalone Mac. Hosted must use its object-store adapter.

use chapchoo_crypto::SecretDigest;
use chapchoo_persistence::{
    ChatObjectNamespace, ChatUploadScope, ConnectorSource, FinalizedPendingUpload,
    PendingAttachment, PreparedAgentAttachmentSend, Store, StoreError, VerifiedPendingBytes,
};
use sha2::{Digest, Sha256};
use std::{
    fmt, fs,
    io::{self, ErrorKind, Write},
    num::NonZeroU64,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    sync::Semaphore,
    time::timeout,
};

const BUFFER_BYTES: usize = 64 * 1024;
const LOCK_STRIPES: u8 = 64;

#[derive(Debug, thiserror::Error)]
pub enum FilesystemUploadError {
    #[error("Attachment file byte ceiling exceeded")]
    TooLarge,
    #[error("Attachment upload length did not match the declared length")]
    LengthMismatch,
    #[error("Attachment storage is busy")]
    Busy,
    #[error("Attachment upload deadline reached")]
    Deadline,
    #[error("Attachment storage operation failed")]
    Io(#[from] io::Error),
    #[error("Attachment storage task failed")]
    Task(#[from] tokio::task::JoinError),
    #[error("Attachment metadata operation failed")]
    Metadata(#[from] StoreError),
    #[error("Failed upload retirement was not recorded")]
    Retirement {
        upload: Box<FilesystemUploadError>,
        #[source]
        retirement: StoreError,
    },
}

#[derive(Clone)]
pub struct FilesystemChatUploads {
    store: Store,
    pending: PathBuf,
    previews: PathBuf,
    locks: PathBuf,
    writers: Arc<Semaphore>,
    ceiling: u64,
    deadline: Duration,
}

impl fmt::Debug for FilesystemChatUploads {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FilesystemChatUploads")
    }
}

impl FilesystemChatUploads {
    pub(super) fn metadata(&self) -> &Store {
        &self.store
    }

    pub(super) fn pending_location(&self, member: &PendingAttachment) -> io::Result<PathBuf> {
        if member.s3_version().is_some() {
            return Err(io::Error::other("Attachment storage mode mismatch"));
        }
        Ok(self.pending.join(member.object_key()))
    }

    pub(super) async fn open_pending(
        &self,
        member: &PendingAttachment,
    ) -> io::Result<tokio::fs::File> {
        let file = tokio::fs::File::open(self.pending_location(member)?).await?;
        let metadata = file.metadata().await?;
        if !metadata.is_file() || metadata.len() != member.size_bytes {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Attachment length changed",
            ));
        }
        Ok(file)
    }

    /// The app composition supplies its trusted data directory, not a path
    /// from the request or the Companion Computer's workspace.
    pub fn open(
        store: Store,
        app_data: &Path,
        concurrency: std::num::NonZeroUsize,
        ceiling: std::num::NonZeroU64,
        deadline: Duration,
    ) -> io::Result<Self> {
        if !app_data.is_absolute()
            || deadline.is_zero()
            || concurrency.get() > Semaphore::MAX_PERMITS
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid attachment storage configuration",
            ));
        }
        let root = app_data.join("chat-attachments");
        let pending = root.join("pending");
        let locks = root.join("locks");
        private_dir(&root)?;
        private_dir(&pending)?;
        let previews = root.join("previews");
        private_dir(&previews)?;
        private_dir(&locks)?;
        fs::File::open(&root)?.sync_all()?;
        fs::File::open(app_data)?.sync_all()?;
        Ok(Self {
            store,
            pending,
            previews,
            locks,
            writers: Arc::new(Semaphore::new(concurrency.get())),
            ceiling: ceiling.get(),
            deadline,
        })
    }

    /// Remove only keys whose database owners have retired. The same fence
    /// covers active writers and physical cleanup.
    pub async fn retire_batch(&self, limit: i64) -> Result<usize, FilesystemUploadError> {
        let mut removed = 0;
        for object in self.store.take_chat_retirement_batch(limit).await? {
            if object.s3_write().is_some() {
                continue;
            }
            let parent = match object.namespace() {
                ChatObjectNamespace::Pending => self.pending.clone(),
                ChatObjectNamespace::Preview => self.previews.clone(),
            };
            let locks = self.locks.clone();
            let key = object.object_key();
            let outcome = tokio::task::spawn_blocking(move || {
                ObjectWrite::acquire(parent, &locks, &key)?.remove()?;
                Ok::<_, FilesystemUploadError>(())
            })
            .await?;
            match outcome {
                Ok(()) => {
                    self.store
                        .acknowledge_chat_object_retirement(&object)
                        .await?;
                    removed += 1;
                }
                Err(FilesystemUploadError::Busy) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(removed)
    }

    /// Finish a bounded private upload. File bytes never pass through the
    /// metadata transaction, and the result grants no Send or wake authority.
    pub async fn upload<R: AsyncRead + Unpin>(
        &self,
        actor: &SecretDigest,
        scope: &ChatUploadScope<'_>,
        display_name: &str,
        declared_bytes: Option<u64>,
        source: R,
    ) -> Result<FinalizedPendingUpload, FilesystemUploadError> {
        if declared_bytes.is_some_and(|bytes| bytes > self.ceiling) {
            return Err(FilesystemUploadError::TooLarge);
        }
        timeout(self.deadline, async {
            let permit = self
                .writers
                .clone()
                .try_acquire_owned()
                .map_err(|_| FilesystemUploadError::Busy)?;
            let reservation = self
                .store
                .reserve_pending_chat_upload(actor, scope, display_name)
                .await?;
            let written = async {
                let key = reservation.object_key();
                let parent = self.pending.clone();
                let locks = self.locks.clone();
                let (lease, permit) = tokio::task::spawn_blocking(move || {
                    let lease = ObjectWrite::acquire(parent, &locks, &key)?;
                    Ok::<_, FilesystemUploadError>((lease, permit))
                })
                .await??;
                // A retired key could have been removed before we acquired the
                // filesystem fence. Recheck its owner before any byte write.
                self.store
                    .check_pending_chat_write(actor, scope, &reservation)
                    .await?;
                lease
                    .write(source, declared_bytes, self.ceiling, permit)
                    .await
            }
            .await;
            let (lease, verified) = match written {
                Ok(verified) => verified,
                Err(upload) => {
                    if let Err(retirement) = self
                        .store
                        .abandon_unfinished_filesystem_upload(&reservation)
                        .await
                    {
                        return Err(FilesystemUploadError::Retirement {
                            upload: Box::new(upload),
                            retirement,
                        });
                    }
                    return Err(upload);
                }
            };
            let result = self
                .store
                .finalize_pending_chat_upload(actor, scope, &reservation, &verified)
                .await?;
            drop(lease);
            Ok(result)
        })
        .await
        .map_err(|_| FilesystemUploadError::Deadline)?
    }

    /// Store a bounded derivative for one unpublished member. The caller owns
    /// derivative validation and the entire preparation, including abandonment
    /// after an error or cancellation. This call never publishes Work or Chat.
    pub async fn write_agent_preview<R: AsyncRead + Unpin>(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
        ordinal: usize,
        declared_bytes: NonZeroU64,
        preview_ceiling: NonZeroU64,
        derivative: R,
    ) -> Result<(), FilesystemUploadError> {
        let ceiling = self.ceiling.min(preview_ceiling.get());
        if declared_bytes.get() > ceiling {
            return Err(FilesystemUploadError::TooLarge);
        }
        timeout(self.deadline, async {
            let permit = self
                .writers
                .clone()
                .try_acquire_owned()
                .map_err(|_| FilesystemUploadError::Busy)?;
            let preview = self
                .store
                .reserve_agent_filesystem_preview(source, send, ordinal)
                .await?;
            let key = preview.object_key();
            let parent = self.previews.clone();
            let locks = self.locks.clone();
            let (lease, permit) = tokio::task::spawn_blocking(move || {
                let lease = ObjectWrite::acquire(parent, &locks, &key)?;
                Ok::<_, FilesystemUploadError>((lease, permit))
            })
            .await??;
            self.store
                .check_agent_filesystem_preview_write(source, send, &preview)
                .await?;
            let (lease, verified) = lease
                .write(derivative, Some(declared_bytes.get()), ceiling, permit)
                .await?;
            let result = self
                .store
                .finalize_agent_filesystem_preview(source, send, &preview, &verified)
                .await;
            drop(lease);
            Ok(result?)
        })
        .await
        .map_err(|_| FilesystemUploadError::Deadline)?
    }
}

struct ObjectWrite {
    _lock: fs::File,
    parent: PathBuf,
    part: PathBuf,
    body: PathBuf,
}

fn private_dir(path: &Path) -> io::Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "Attachment directory is not private",
        ));
    }
    Ok(())
}

impl ObjectWrite {
    fn remove(&self) -> io::Result<()> {
        for path in [&self.part, &self.body] {
            match fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        fs::File::open(&self.parent)?.sync_all()
    }

    fn acquire(parent: PathBuf, locks: &Path, key: &str) -> Result<Self, FilesystemUploadError> {
        if key.len() != 24
            || !key.starts_with("CB")
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(
                io::Error::new(ErrorKind::InvalidInput, "Invalid attachment object key").into(),
            );
        }
        let stripe = Sha256::digest(key.as_bytes())[0] % LOCK_STRIPES;
        let lock = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(locks.join(format!("{stripe:02x}")))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Err(FilesystemUploadError::Busy),
            Err(std::fs::TryLockError::Error(error)) => return Err(error.into()),
        }
        Ok(Self {
            _lock: lock,
            part: parent.join(format!("{key}.part")),
            body: parent.join(key),
            parent,
        })
    }

    async fn write<R: AsyncRead + Unpin>(
        self,
        mut source: R,
        declared_bytes: Option<u64>,
        ceiling: u64,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) -> Result<(Self, VerifiedPendingBytes), FilesystemUploadError> {
        let mut writer = tokio::task::spawn_blocking(move || {
            // The creation itself is fenced, including when its waiter is cancelled.
            let f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&self.part)?;
            Ok::<_, io::Error>((self, permit, f, vec![0; BUFFER_BYTES]))
        })
        .await??;
        let mut size_bytes = 0_u64;
        let mut digest = Sha256::new();
        loop {
            let read = source.read(&mut writer.3).await?;
            if read == 0 {
                break;
            }
            size_bytes = size_bytes
                .checked_add(u64::try_from(read).map_err(|_| FilesystemUploadError::TooLarge)?)
                .filter(|&size| size <= ceiling)
                .ok_or(FilesystemUploadError::TooLarge)?;
            if declared_bytes.is_some_and(|declared| size_bytes > declared) {
                return Err(FilesystemUploadError::LengthMismatch);
            }
            digest.update(&writer.3[..read]);
            // Keep the filesystem fence and capacity with the write even if
            // the upload waiter is dropped or times out during blocking I/O.
            writer = tokio::task::spawn_blocking(move || {
                writer.2.write_all(&writer.3[..read])?;
                Ok::<_, io::Error>(writer)
            })
            .await??;
        }
        if declared_bytes.is_some_and(|declared| size_bytes != declared) {
            return Err(FilesystemUploadError::LengthMismatch);
        }
        let verified = VerifiedPendingBytes {
            size_bytes,
            sha256: digest.finalize().into(),
        };
        tokio::task::spawn_blocking(move || {
            let (lease, permit, output, _) = writer;
            output.sync_all()?;
            drop(output);
            let result = lease.publish(&verified);
            drop(permit);
            result?;
            Ok((lease, verified))
        })
        .await?
    }

    fn publish(&self, expected: &VerifiedPendingBytes) -> io::Result<()> {
        use std::io::Read;
        let mut contents = fs::File::open(&self.part)?;
        let mut digest = Sha256::new();
        let size = io::copy(
            &mut (&mut contents).take(expected.size_bytes.saturating_add(1)),
            &mut digest,
        )?;
        let sha256: [u8; 32] = digest.finalize().into();
        if size != expected.size_bytes || sha256 != expected.sha256 {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Attachment write verification failed",
            ));
        }
        // Hard-link publication is atomic and does not overwrite a previous body.
        fs::hard_link(&self.part, &self.body)?;
        fs::remove_file(&self.part)?;
        fs::File::open(&self.parent)?.sync_all()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "CB0123456789ABCDEFGHIJKL";

    fn locations(root: &Path) -> io::Result<(PathBuf, PathBuf)> {
        let bytes = root.join("pending");
        let locks = root.join("locks");
        private_dir(&bytes)?;
        private_dir(&locks)?;
        Ok((bytes, locks))
    }

    #[tokio::test]
    async fn publishes_verified_bytes_and_excludes_cleanup_until_fence_releases()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let (bytes, locks) = locations(root.path())?;
        let lease = ObjectWrite::acquire(bytes.clone(), &locks, KEY)?;
        let permit = Arc::new(Semaphore::new(1)).try_acquire_owned()?;
        let payload = b"private attachment";
        let (lease, verified) = lease
            .write(payload.as_slice(), Some(18), 18, permit)
            .await?;
        assert_eq!(verified.size_bytes, 18);
        let expected: [u8; 32] = Sha256::digest(payload).into();
        assert_eq!(verified.sha256, expected);
        assert_eq!(fs::read(bytes.join(KEY))?, payload);
        assert!(!bytes.join(format!("{KEY}.part")).exists());
        assert!(matches!(
            ObjectWrite::acquire(bytes.clone(), &locks, KEY),
            Err(FilesystemUploadError::Busy)
        ));
        drop(lease);
        ObjectWrite::acquire(bytes.clone(), &locks, KEY)?.remove()?;
        ObjectWrite::acquire(bytes.clone(), &locks, KEY)?.remove()?;
        assert!(!bytes.join(KEY).exists());
        Ok(())
    }

    #[tokio::test]
    async fn rejects_short_and_oversize_inputs_without_publishing()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let (bytes, locks) = locations(root.path())?;
        for (payload, declared, too_large) in [
            (b"x".as_slice(), Some(2), false),
            (b"xyz".as_slice(), None, true),
        ] {
            let lease = ObjectWrite::acquire(bytes.clone(), &locks, KEY)?;
            let permit = Arc::new(Semaphore::new(1)).try_acquire_owned()?;
            let result = lease.write(payload, declared, 2, permit).await;
            if too_large {
                assert!(matches!(result, Err(FilesystemUploadError::TooLarge)));
            } else {
                assert!(matches!(result, Err(FilesystemUploadError::LengthMismatch)));
            }
            assert!(!bytes.join(KEY).exists());
            ObjectWrite::acquire(bytes.clone(), &locks, KEY)?.remove()?;
        }
        Ok(())
    }
}
