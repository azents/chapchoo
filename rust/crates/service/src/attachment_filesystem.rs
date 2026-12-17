//! Byte storage for Standalone Mac. Hosted must use its object-store adapter.

use chapchoo_persistence::{
    ChatObjectNamespace, ChatUploadScope, ConnectorSource, FinalizedPendingUpload, OwnerAdmission,
    PendingAttachment, PreparedAgentAttachmentSend, RetiredChatObject, Store, StoreError,
    VerifiedPendingBytes,
};
use sha2::{Digest, Sha256};
use std::{
    fmt, fs,
    io::{self, ErrorKind, Read, Write},
    num::NonZeroU64,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    sync::{Semaphore, oneshot},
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
    #[error("Attachment upload was cancelled before confirmation")]
    Cancelled,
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
    preview_locks: PathBuf,
    writers: Arc<Semaphore>,
    preview_readers: Arc<Semaphore>,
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

    pub async fn read_local_preview(
        &self,
        owner: &chapchoo_persistence::LocalOwner,
        scope: &chapchoo_persistence::ChatPreviewScope<'_>,
    ) -> Result<Vec<u8>, FilesystemUploadError> {
        let reference = self.store.local_chat_preview(owner, scope).await?;
        let path = self.previews.join(reference.object_key);
        let cutoff = std::time::Instant::now() + self.deadline;
        let permit = timeout(self.deadline, self.preview_readers.clone().acquire_owned())
            .await
            .map_err(|_| FilesystemUploadError::Deadline)?
            .map_err(|_| FilesystemUploadError::Busy)?;
        let bytes = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let bytes = checked_body(
                &path,
                reference.size_bytes,
                &reference.sha256,
                chapchoo_attachment_raster::OUTPUT_BYTES,
            )?;
            chapchoo_attachment_raster::validate_preview_png(&bytes, cutoff)
                .map_err(io::Error::other)?;
            Ok::<_, io::Error>(bytes)
        })
        .await??;
        Ok(bytes)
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
        let preview_locks = root.join("preview-locks");
        private_dir(&root)?;
        private_dir(&pending)?;
        let previews = root.join("previews");
        private_dir(&previews)?;
        private_dir(&locks)?;
        private_dir(&preview_locks)?;
        fs::File::open(&root)?.sync_all()?;
        fs::File::open(app_data)?.sync_all()?;
        Ok(Self {
            store,
            pending,
            previews,
            locks,
            preview_locks,
            writers: Arc::new(Semaphore::new(concurrency.get())),
            preview_readers: Arc::new(Semaphore::new(concurrency.get())),
            ceiling: ceiling.get(),
            deadline,
        })
    }

    /// Remove only keys whose database owners have retired. The same fence
    /// covers active writers and physical cleanup.
    pub async fn retire_batch(&self, limit: i64) -> Result<usize, FilesystemUploadError> {
        let candidates = self.store.take_chat_retirement_batch(limit).await?;
        retire_candidates(candidates, |object| self.retire_object(object)).await
    }

    async fn retire_object(
        &self,
        object: RetiredChatObject,
    ) -> Result<bool, FilesystemUploadError> {
        if object.s3_write().is_some() {
            return Ok(false);
        }
        let (parent, locks) = match object.namespace() {
            ChatObjectNamespace::Pending => (self.pending.clone(), self.locks.clone()),
            ChatObjectNamespace::Preview => (self.previews.clone(), self.preview_locks.clone()),
        };
        let key = object.object_key();
        tokio::task::spawn_blocking(move || {
            ObjectWrite::acquire(parent, &locks, &key)?.remove()?;
            Ok::<_, FilesystemUploadError>(())
        })
        .await??;
        self.store
            .acknowledge_chat_object_retirement(&object)
            .await?;
        Ok(true)
    }

    /// Finish a bounded private upload. File bytes never pass through the
    /// metadata transaction, and the result grants no Send or wake authority.
    pub async fn upload<'a, R: AsyncRead + Unpin>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &ChatUploadScope<'_>,
        display_name: &str,
        declared_bytes: Option<u64>,
        source: R,
    ) -> Result<FinalizedPendingUpload, FilesystemUploadError> {
        self.upload_intake(
            actor.into(),
            scope,
            display_name,
            declared_bytes,
            source,
            None,
        )
        .await
    }

    /// An interrupted native transfer can reach EOF after writing its final
    /// piece. Only an explicit finish can turn those bytes into a pending upload.
    pub async fn upload_local_confirmed<R: AsyncRead + Unpin>(
        &self,
        owner: &chapchoo_persistence::LocalOwner,
        scope: &ChatUploadScope<'_>,
        display_name: &str,
        declared_bytes: u64,
        source: R,
        confirmed: oneshot::Receiver<()>,
    ) -> Result<FinalizedPendingUpload, FilesystemUploadError> {
        self.upload_intake(
            owner.into(),
            scope,
            display_name,
            Some(declared_bytes),
            source,
            Some(confirmed),
        )
        .await
    }

    async fn upload_intake<R: AsyncRead + Unpin>(
        &self,
        actor: OwnerAdmission<'_>,
        scope: &ChatUploadScope<'_>,
        display_name: &str,
        declared_bytes: Option<u64>,
        source: R,
        confirmed: Option<oneshot::Receiver<()>>,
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
                let transferred = lease
                    .write(source, declared_bytes, self.ceiling, permit)
                    .await?;
                if let Some(confirmed) = confirmed {
                    confirmed
                        .await
                        .map_err(|_| FilesystemUploadError::Cancelled)?;
                }
                Ok(transferred)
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
            let result = match actor {
                OwnerAdmission::Local(owner) => {
                    self.finish_local_upload(owner, scope, &reservation, &lease, &verified)
                        .await
                }
                OwnerAdmission::Session(_) => self
                    .store
                    .finalize_pending_chat_upload(actor, scope, &reservation, &verified)
                    .await
                    .map_err(FilesystemUploadError::from),
            };
            drop(lease);
            match result {
                Ok(result) => Ok(result),
                Err(upload) => match self
                    .store
                    .abandon_unfinished_filesystem_upload(&reservation)
                    .await
                {
                    Ok(()) => Err(upload),
                    Err(retirement) => Err(FilesystemUploadError::Retirement {
                        upload: Box::new(upload),
                        retirement,
                    }),
                },
            }
        })
        .await
        .map_err(|_| FilesystemUploadError::Deadline)?
    }

    async fn finish_local_upload(
        &self,
        owner: &chapchoo_persistence::LocalOwner,
        scope: &ChatUploadScope<'_>,
        pending: &chapchoo_persistence::ReservedPendingUpload,
        lease: &ObjectWrite,
        verified: &VerifiedPendingBytes,
    ) -> Result<FinalizedPendingUpload, FilesystemUploadError> {
        use chapchoo_attachment_raster::{INPUT_BYTES, OUTPUT_BYTES, classify, derive_png};
        let path = lease.body.clone();
        let (size, hash) = (verified.size_bytes, verified.sha256);
        let permit = self
            .writers
            .clone()
            .try_acquire_owned()
            .map_err(|_| FilesystemUploadError::Busy)?;
        let cutoff = std::time::Instant::now() + self.deadline;
        let preview = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let mut prefix = [0_u8; 12];
            let sample =
                usize::try_from(size.min(prefix.len() as u64)).map_err(io::Error::other)?;
            open_private_file(&path)?.read_exact(&mut prefix[..sample])?;
            let Some(format) = classify(&prefix[..sample]) else {
                return Ok(None);
            };
            let bytes = checked_body(&path, size, &hash, INPUT_BYTES)?;
            derive_png(&bytes, format, cutoff)
                .map(Some)
                .map_err(io::Error::other)
        })
        .await??;
        let Some(preview) = preview else {
            return Ok(self
                .store
                .finalize_pending_chat_upload(owner, scope, pending, verified)
                .await?);
        };
        let reserved = self
            .store
            .reserve_user_filesystem_preview(owner, scope, pending)
            .await?;
        let permit = self
            .writers
            .clone()
            .try_acquire_owned()
            .map_err(|_| FilesystemUploadError::Busy)?;
        let parent = self.previews.clone();
        let locks = self.preview_locks.clone();
        let key = reserved.object_key();
        let (preview_lease, permit) = tokio::task::spawn_blocking(move || {
            ObjectWrite::acquire(parent, &locks, &key).map(|lease| (lease, permit))
        })
        .await??;
        self.store
            .check_user_filesystem_preview_write(owner, scope, pending, &reserved)
            .await?;
        let length = u64::try_from(preview.len()).map_err(|_| FilesystemUploadError::TooLarge)?;
        let (preview_lease, measure) = preview_lease
            .write(
                preview.as_slice(),
                Some(length),
                OUTPUT_BYTES as u64,
                permit,
            )
            .await?;
        let result = self
            .store
            .finalize_local_upload_with_preview(owner, scope, pending, verified, reserved, &measure)
            .await;
        drop(preview_lease);
        Ok(result?)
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
            let locks = self.preview_locks.clone();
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

fn open_private_file(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::MetadataExt;
    let expected = fs::symlink_metadata(path)?;
    if !expected.is_file() {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Attachment is not a regular file",
        ));
    }
    let file = fs::File::open(path)?;
    let opened = file.metadata()?;
    if opened.dev() != expected.dev() || opened.ino() != expected.ino() {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Attachment was replaced",
        ));
    }
    Ok(file)
}

fn checked_body(path: &Path, size: u64, hash: &[u8; 32], ceiling: usize) -> io::Result<Vec<u8>> {
    let expected = usize::try_from(size).map_err(io::Error::other)?;
    if expected > ceiling {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Attachment exceeds its byte ceiling",
        ));
    }
    let mut bytes = Vec::with_capacity(expected);
    open_private_file(path)?
        .take(size.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() != expected || Sha256::digest(&bytes).as_slice() != hash {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Attachment bytes changed",
        ));
    }
    Ok(bytes)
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

async fn retire_candidates<T, Visit>(
    candidates: impl IntoIterator<Item = T>,
    mut visit: impl FnMut(T) -> Visit,
) -> Result<usize, FilesystemUploadError>
where
    Visit: std::future::Future<Output = Result<bool, FilesystemUploadError>>,
{
    let mut removed = 0;
    let mut failure = None;
    for object in candidates {
        match visit(object).await {
            Ok(true) => removed += 1,
            Ok(false) | Err(FilesystemUploadError::Busy) => {}
            Err(error) => {
                failure.get_or_insert(error);
            }
        }
    }
    failure.map_or(Ok(removed), Err)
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
    async fn independent_retirement_runs_after_the_first_unlink_fails()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let (bytes, locks) = locations(root.path())?;
        const INDEPENDENT: &str = "CB0123456789ABCDEFGHIJKM";
        fs::create_dir(bytes.join(KEY))?;
        fs::write(bytes.join(INDEPENDENT), b"independent retired attachment")?;
        let result = retire_candidates([KEY, INDEPENDENT], |key| {
            let bytes = bytes.clone();
            let locks = &locks;
            async move {
                ObjectWrite::acquire(bytes, locks, key)?.remove()?;
                Ok(true)
            }
        })
        .await;
        assert!(matches!(result, Err(FilesystemUploadError::Io(_))));
        assert!(bytes.join(KEY).is_dir());
        assert!(!bytes.join(INDEPENDENT).exists());
        Ok(())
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
