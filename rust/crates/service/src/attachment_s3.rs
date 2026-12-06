//! Distributed Hosted attachment bytes. No filesystem fallback.

mod settled_upload;
mod user_preview;

use aws_sdk_s3::{
    Client,
    config::{Builder as S3Config, retry::RetryConfig},
    error::ProvideErrorMetadata,
    primitives::ByteStream,
    types::{CompletedMultipartUpload, CompletedPart},
};
use chapchoo_crypto::SecretDigest;
use chapchoo_persistence::{
    BlobAdmission, BlobOverrides, ChatBlobConnection, ChatObjectNamespace, ChatPreviewScope,
    ChatUploadScope, ConnectorSource, FinalizedPendingUpload, PendingAttachment, PendingS3Write,
    PendingS3WriteOwner, PreparedAgentAttachmentSend, ReservedPendingUpload, Store, StoreError,
    StoredChatPreview, VerifiedPendingBytes,
};
use settled_upload::SettledPendingWrite;
use sha2::{Digest, Sha256};
use std::{
    fmt,
    future::Future,
    io, num,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

const PART_BYTES: usize = 8 * 1024 * 1024;
const VERIFY_BUFFER_BYTES: usize = 64 * 1024;
const MAX_PARTS: usize = 10_000;

// The durable possible-write state permits one attempt, not SDK replay.
fn single_attempt() -> S3Config {
    S3Config::new().retry_config(RetryConfig::disabled())
}

async fn own_issued_write<T: Send + 'static, P: Send + 'static>(
    permit: P,
    attempt: impl Future<Output = Result<T, S3UploadError>> + Send + 'static,
) -> Result<(T, P), S3UploadError> {
    let (result, permit) = own_attempt(permit, attempt).await?;
    Ok((result?, permit))
}

async fn own_attempt<T: Send + 'static, P: Send + 'static>(
    permit: P,
    attempt: impl Future<Output = T> + Send + 'static,
) -> Result<(T, P), S3UploadError> {
    // Awaiting the handle can be cancelled; the issued work keeps its permit.
    tokio::spawn(async move { (attempt.await, permit) })
        .await
        .map_err(|_| S3UploadError::Unconfirmed)
}

async fn put_once(
    s3: &Client,
    bucket: &str,
    key: &str,
    bytes: Vec<u8>,
) -> Result<Option<String>, S3UploadError> {
    let response = s3
        .put_object()
        .bucket(bucket)
        .key(key)
        .if_none_match("*")
        .body(ByteStream::from(bytes))
        .customize()
        .config_override(single_attempt())
        .send()
        .await
        .map_err(|_| S3UploadError::Unconfirmed)?;
    Ok(response.version_id().map(str::to_owned))
}

/// Confirm absence only for the exact representation whose write is settled.
async fn delete_settled_representation(
    s3: &Client,
    bucket: &str,
    key: &str,
    version_id: Option<String>,
) -> Result<(), S3UploadError> {
    // A settled write without a provider version is S3's null object. Name
    // it explicitly so enabling versioning later cannot hide it with a
    // delete marker. Providers that reject null targeting remain unresolved.
    let version_id = match version_id {
        Some(version) if !version.is_empty() => version,
        Some(_) => return Err(S3UploadError::Unconfirmed),
        None => "null".to_owned(),
    };
    s3.delete_object()
        .bucket(bucket)
        .key(key)
        .version_id(version_id.clone())
        .customize()
        .config_override(single_attempt())
        .send()
        .await
        .map_err(|_| S3UploadError::Unconfirmed)?;
    match s3
        .head_object()
        .bucket(bucket)
        .key(key)
        .version_id(version_id)
        .send()
        .await
    {
        Err(error)
            if error
                .as_service_error()
                .is_some_and(|error| error.is_not_found()) =>
        {
            Ok(())
        }
        _ => Err(S3UploadError::Unconfirmed),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum S3UploadError {
    #[error("Invalid Hosted attachment store configuration")]
    Configuration,
    #[error("Attachment file byte ceiling exceeded")]
    TooLarge,
    #[error("Attachment upload length did not match the declared length")]
    LengthMismatch,
    #[error("Attachment storage is busy")]
    Busy,
    #[error("Attachment upload deadline reached")]
    Deadline,
    #[error("Attachment storage did not confirm the operation")]
    Unconfirmed,
    #[error("The exact attachment representation is absent")]
    Missing,
    #[error("Attachment storage returned different bytes")]
    Verification,
    #[error("Recognized raster preview preparation failed")]
    RasterPreview(#[from] chapchoo_attachment_raster::RasterError),
    #[error("Attachment input or verification stream failed")]
    Stream(#[from] io::Error),
    #[error("Attachment metadata operation failed")]
    Metadata(#[from] StoreError),
    #[error("Failed upload retirement was not recorded")]
    Retirement {
        upload: Box<S3UploadError>,
        #[source]
        retirement: StoreError,
    },
}

#[derive(Clone)]
pub struct S3ChatUploads {
    metadata: Store,
    s3: Client,
    bucket: String,
    prefix: String,
    effects: Arc<S3AttachmentEffects>,
    admission: Option<Arc<BlobOperationConnection>>,
    ceiling: u64,
    deadline: Duration,
}

struct BlobOperationConnection {
    overrides: Arc<BlobOverrides>,
    selection: ChatBlobConnection,
}

/// Owns one process's limits and upload shutdown independently of its S3 clients.
#[derive(Clone)]
pub struct S3UploadRuntime {
    metadata: Store,
    effects: Arc<S3AttachmentEffects>,
    ceiling: u64,
    deadline: Duration,
}

type ResolveS3 = Pin<Box<dyn Future<Output = Result<S3ChatUploads, S3UploadError>> + Send>>;

/// An injected source of owned S3 connections for one attachment runtime.
#[derive(Clone)]
pub struct S3ConnectionSource {
    runtime: S3UploadRuntime,
    overrides: Arc<BlobOverrides>,
    resolve: Arc<dyn Fn() -> ResolveS3 + Send + Sync>,
}

impl fmt::Debug for S3ConnectionSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("S3ConnectionSource")
    }
}

impl S3ConnectionSource {
    pub fn new<F, Fut>(runtime: S3UploadRuntime, overrides: Arc<BlobOverrides>, resolve: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<S3ChatUploads, S3UploadError>> + Send + 'static,
    {
        Self {
            runtime,
            overrides,
            resolve: Arc::new(move || Box::pin(resolve())),
        }
    }

    pub(super) async fn resolve(&self) -> Result<S3ChatUploads, S3UploadError> {
        let storage = (self.resolve)().await?;
        self.runtime.require_owned(&storage)?;
        Ok(storage)
    }

    pub(super) fn metadata(&self) -> &Store {
        &self.runtime.metadata
    }

    pub(super) async fn admission_available(&self) -> bool {
        self.metadata()
            .bound_chat_blob_admission_available(&self.overrides)
            .await
            .unwrap_or(false)
    }

    pub async fn read_preview(
        &self,
        actor: &SecretDigest,
        scope: &ChatPreviewScope<'_>,
    ) -> Result<Vec<u8>, S3UploadError> {
        self.runtime
            .read_preview_using(actor, scope, || (self.resolve)())
            .await
    }

    pub async fn upload<R: AsyncRead + Unpin>(
        &self,
        actor: &SecretDigest,
        scope: &ChatUploadScope<'_>,
        name: &str,
        declared_bytes: Option<u64>,
        body: R,
    ) -> Result<FinalizedPendingUpload, S3UploadError> {
        let storage = self.resolve().await?;
        if storage.admission.is_none() {
            return Err(S3UploadError::Configuration);
        }
        storage
            .upload(actor, scope, name, declared_bytes, body)
            .await
    }
}

struct S3AttachmentEffects {
    permits: Arc<Semaphore>,
    upload_closed: parking_lot::Mutex<bool>,
    upload_cleanup_failed: Arc<AtomicBool>,
    upload_capacity: u32,
    raster_permits: Arc<Semaphore>,
}

impl fmt::Debug for S3ChatUploads {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("S3ChatUploads")
    }
}

impl fmt::Debug for S3UploadRuntime {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("S3UploadRuntime")
    }
}

impl S3UploadRuntime {
    fn require_owned(&self, storage: &S3ChatUploads) -> Result<(), S3UploadError> {
        if !Arc::ptr_eq(&self.effects, &storage.effects) {
            return Err(S3UploadError::Configuration);
        }
        Ok(())
    }

    pub fn new(
        metadata: Store,
        concurrency: num::NonZeroUsize,
        ceiling: num::NonZeroU64,
        deadline: Duration,
    ) -> Result<Self, S3UploadError> {
        if deadline.is_zero()
            || concurrency.get() > Semaphore::MAX_PERMITS
            || ceiling.get() > (PART_BYTES as u64) * (MAX_PARTS as u64)
        {
            return Err(S3UploadError::Configuration);
        }
        let upload_capacity =
            u32::try_from(concurrency.get()).map_err(|_| S3UploadError::Configuration)?;
        Ok(Self {
            metadata,
            effects: Arc::new(S3AttachmentEffects {
                permits: Arc::new(Semaphore::new(concurrency.get())),
                upload_closed: parking_lot::Mutex::new(false),
                upload_cleanup_failed: Arc::new(AtomicBool::new(false)),
                upload_capacity,
                raster_permits: Arc::new(Semaphore::new(concurrency.get().min(2))),
            }),
            ceiling: ceiling.get(),
            deadline,
        })
    }

    /// The caller must authorize the location and client before handing them
    /// to the byte adapter. Validation here only checks the namespace format.
    pub fn connect(
        &self,
        s3: Client,
        bucket: String,
        prefix: String,
    ) -> Result<S3ChatUploads, S3UploadError> {
        if bucket.trim().is_empty()
            || prefix.len() > 512
            || (!prefix.is_empty()
                && prefix.split('/').any(|segment| {
                    segment.is_empty()
                        || segment == "."
                        || segment == ".."
                        || !segment.bytes().all(|byte| {
                            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
                        })
                }))
        {
            return Err(S3UploadError::Configuration);
        }
        Ok(S3ChatUploads {
            metadata: self.metadata.clone(),
            s3,
            bucket,
            prefix,
            effects: self.effects.clone(),
            admission: None,
            ceiling: self.ceiling,
            deadline: self.deadline,
        })
    }

    /// Associate this exact trusted selection with the durable admission recheck.
    pub fn connect_blob(
        &self,
        s3: Client,
        overrides: Arc<BlobOverrides>,
        selection: ChatBlobConnection,
    ) -> Result<S3ChatUploads, S3UploadError> {
        let mut storage = self.connect(s3, selection.bucket.clone(), selection.prefix.clone())?;
        storage.admission = Some(Arc::new(BlobOperationConnection {
            overrides,
            selection,
        }));
        Ok(storage)
    }

    /// Wait for admitted writes across all clients from this runtime.
    pub async fn drain_uploads(&self) -> Result<(), S3UploadError> {
        self.effects.drain_uploads().await
    }

    /// Authorize the exact preview before resolving a connection. The byte
    /// reader checks the same metadata again before returning an observation.
    pub async fn read_preview_using<F, Fut>(
        &self,
        actor: &SecretDigest,
        scope: &ChatPreviewScope<'_>,
        resolve: F,
    ) -> Result<Vec<u8>, S3UploadError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<S3ChatUploads, S3UploadError>>,
    {
        let stored = self.metadata.chat_preview(actor, scope).await?;
        let storage = resolve().await?;
        self.require_owned(&storage)?;
        storage.read_authorized_preview(actor, scope, stored).await
    }
}

impl S3AttachmentEffects {
    async fn drain_uploads(&self) -> Result<(), S3UploadError> {
        *self.upload_closed.lock() = true;
        let _drained = self
            .permits
            .acquire_many(self.upload_capacity)
            .await
            .map_err(|_| S3UploadError::Unconfirmed)?;
        if self.upload_cleanup_failed.load(Ordering::Acquire) {
            return Err(S3UploadError::Unconfirmed);
        }
        Ok(())
    }
}

impl S3ChatUploads {
    fn admit_upload(&self) -> Result<OwnedSemaphorePermit, S3UploadError> {
        let closed = self.effects.upload_closed.lock();
        if *closed {
            return Err(S3UploadError::Busy);
        }
        self.effects
            .permits
            .clone()
            .try_acquire_owned()
            .map_err(|_| S3UploadError::Busy)
    }

    /// Close upload admission and wait for all admitted work holding
    /// capacity, including independently owned write attempts. Losing this
    /// waiter cannot reopen admission or establish provider settlement.
    pub async fn drain_uploads(&self) -> Result<(), S3UploadError> {
        self.effects.drain_uploads().await
    }

    pub(super) fn metadata(&self) -> &Store {
        &self.metadata
    }

    pub(super) fn blob_admission(&self) -> Option<BlobAdmission<'_>> {
        self.admission.as_ref().map(|connection| BlobAdmission {
            overrides: &connection.overrides,
            selection: &connection.selection,
        })
    }

    /// The maximum PNG payload produced by the bounded preview encoder.
    pub const PREVIEW_BYTE_LIMIT: usize = 640 * 1024;

    pub async fn read_preview(
        &self,
        actor: &SecretDigest,
        scope: &ChatPreviewScope<'_>,
    ) -> Result<Vec<u8>, S3UploadError> {
        let stored = self.metadata.chat_preview(actor, scope).await?;
        self.read_authorized_preview(actor, scope, stored).await
    }

    async fn read_authorized_preview(
        &self,
        actor: &SecretDigest,
        scope: &ChatPreviewScope<'_>,
        stored: StoredChatPreview,
    ) -> Result<Vec<u8>, S3UploadError> {
        if stored.size_bytes > Self::PREVIEW_BYTE_LIMIT as u64 {
            return Err(S3UploadError::Verification);
        }
        let key = self.storage_key(ChatObjectNamespace::Preview, &stored.object_key);
        let source = self
            .open_representation(&key, stored.version_id.as_deref(), stored.size_bytes, true)
            .await;
        if matches!(&source, Err(S3UploadError::Missing))
            && self.metadata.chat_preview(actor, scope).await? != stored
        {
            return Err(S3UploadError::Verification);
        }
        let mut source = source?.take(stored.size_bytes + 1);
        let mut png = Vec::new();
        source.read_to_end(&mut png).await?;
        let observed: [u8; 32] = Sha256::digest(&png).into();
        if png.len() as u64 != stored.size_bytes
            || observed != stored.sha256
            || !png.starts_with(b"\x89PNG\r\n\x1a\n")
            || self.metadata.chat_preview(actor, scope).await? != stored
        {
            return Err(S3UploadError::Verification);
        }
        Ok(png)
    }

    pub(super) async fn open_pending(
        &self,
        member: &PendingAttachment,
    ) -> Result<impl AsyncRead + Send + use<>, S3UploadError> {
        let version = member.s3_version().ok_or(S3UploadError::Configuration)?;
        let key = self.storage_key(ChatObjectNamespace::Pending, member.object_key());
        self.open_representation(&key, version, member.size_bytes, true)
            .await
    }

    async fn open_representation(
        &self,
        key: &str,
        version: Option<&str>,
        size_bytes: u64,
        exact: bool,
    ) -> Result<impl AsyncRead + Send + use<>, S3UploadError> {
        if version == Some("") {
            return Err(S3UploadError::Unconfirmed);
        }
        let requested = version.or(exact.then_some("null"));
        let object = self
            .s3
            .get_object()
            .bucket(&self.bucket)
            .key(key)
            .set_version_id(requested.map(str::to_owned))
            .send()
            .await
            .map_err(|error| {
                if requested.is_some()
                    && error
                        .raw_response()
                        .is_some_and(|raw| raw.status().as_u16() == 404)
                    && matches!(
                        error
                            .as_service_error()
                            .and_then(ProvideErrorMetadata::code),
                        Some("NoSuchKey" | "NoSuchVersion")
                    )
                {
                    S3UploadError::Missing
                } else {
                    S3UploadError::Unconfirmed
                }
            })?;
        let exact_version = object.version_id() == version
            || (requested == Some("null") && matches!(object.version_id(), None | Some("null")));
        if !exact_version
            || object
                .content_length()
                .and_then(|size| u64::try_from(size).ok())
                != Some(size_bytes)
        {
            return Err(S3UploadError::Verification);
        }
        Ok(object.body.into_async_read())
    }

    /// The app composition owns the SDK client, credentials, and namespace.
    pub fn new(
        metadata: Store,
        s3: Client,
        bucket: String,
        prefix: String,
        concurrency: num::NonZeroUsize,
        ceiling: num::NonZeroU64,
        deadline: Duration,
    ) -> Result<Self, S3UploadError> {
        S3UploadRuntime::new(metadata, concurrency, ceiling, deadline)?.connect(s3, bucket, prefix)
    }

    fn storage_key(&self, namespace: ChatObjectNamespace, key: &str) -> String {
        let namespace = match namespace {
            ChatObjectNamespace::Pending => "pending",
            ChatObjectNamespace::Preview => "previews",
        };
        if self.prefix.is_empty() {
            format!("{namespace}/{key}")
        } else {
            format!("{}/{namespace}/{key}", self.prefix)
        }
    }

    /// Delete only remotely settled writes. Unknown puts or completes remain
    /// in the durable queue; an absent key is not a late-write fence.
    pub async fn retire_settled_batch(&self, limit: i64) -> Result<usize, S3UploadError> {
        let mut removed = 0;
        let mut failure = None;
        for object in self.metadata.take_chat_retirement_batch(limit).await? {
            if matches!(object.s3_write(), Some(PendingS3Write::Reserved)) {
                // The DB has removed the owner before any remote grant.
                // Nothing was physically deleted; do not count it as such.
                if let Err(error) = self
                    .metadata
                    .acknowledge_chat_object_retirement(&object)
                    .await
                {
                    failure.get_or_insert_with(|| error.into());
                }
                continue;
            }
            let Some(PendingS3Write::Published { version_id }) = object.s3_write() else {
                continue;
            };
            let key = self.storage_key(object.namespace(), &object.object_key());
            let result = timeout(self.deadline, async {
                delete_settled_representation(&self.s3, &self.bucket, &key, version_id.clone())
                    .await?;
                self.metadata
                    .acknowledge_chat_object_retirement(&object)
                    .await?;
                Ok::<_, S3UploadError>(())
            })
            .await;
            match result {
                Ok(Ok(())) => removed += 1,
                Ok(Err(error)) => {
                    failure.get_or_insert(error);
                }
                Err(_) => {
                    failure.get_or_insert(S3UploadError::Deadline);
                }
            }
        }
        failure.map_or(Ok(removed), Err)
    }

    /// Absence of a write acknowledgment is never successful finalization.
    pub async fn upload<R: AsyncRead + Unpin>(
        &self,
        actor: &SecretDigest,
        scope: &ChatUploadScope<'_>,
        display_name: &str,
        declared_bytes: Option<u64>,
        source: R,
    ) -> Result<FinalizedPendingUpload, S3UploadError> {
        if declared_bytes.is_some_and(|bytes| bytes > self.ceiling) {
            return Err(S3UploadError::TooLarge);
        }
        let permit = self.admit_upload()?;
        timeout(self.deadline, async {
            let reservation = Arc::new(match &self.admission {
                Some(connection) => {
                    let admission = BlobAdmission {
                        overrides: &connection.overrides,
                        selection: &connection.selection,
                    };
                    self.metadata
                        .reserve_checked_pending_s3_upload(
                            actor,
                            scope,
                            display_name,
                            self.deadline,
                            &admission,
                        )
                        .await?
                }
                None => {
                    self.metadata
                        .reserve_pending_s3_upload(actor, scope, display_name, self.deadline)
                        .await?
                }
            });
            let key = self.storage_key(ChatObjectNamespace::Pending, &reservation.object_key());
            let (expected, settled) = match self
                .write(&reservation, &key, declared_bytes, source, permit)
                .await
            {
                Ok(written) => written,
                Err(upload) => {
                    if let Err(retirement) =
                        self.metadata.abandon_unissued_s3_upload(&reservation).await
                    {
                        return Err(S3UploadError::Retirement {
                            upload: Box::new(upload),
                            retirement,
                        });
                    }
                    return Err(upload);
                }
            };
            let outcome = async {
                let (preview, permit) = self
                    .prepare_user_preview(&key, settled.version(), &expected, settled.capacity())
                    .await?;
                if let Some(png) = preview {
                    self.publish_user_upload(actor, scope, &reservation, &expected, png, permit)
                        .await
                } else {
                    let _permit = permit;
                    Ok(self
                        .metadata
                        .finalize_pending_chat_upload(actor, scope, &reservation, &expected)
                        .await?)
                }
            }
            .await;
            match outcome {
                Ok(receipt) => {
                    settled.finalized();
                    Ok(receipt)
                }
                Err(error) => Err(settled.abandon(error).await),
            }
        })
        .await
        .map_err(|_| S3UploadError::Deadline)?
    }

    /// Store one bounded, already validated derivative in the Hosted preview
    /// namespace. The caller owns abandonment of the preparation on failure.
    pub async fn write_agent_preview<R: AsyncRead + Unpin>(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
        ordinal: usize,
        declared_bytes: num::NonZeroU64,
        preview_ceiling: num::NonZeroU64,
        mut derivative: R,
    ) -> Result<(), S3UploadError> {
        let ceiling = self
            .ceiling
            .min(preview_ceiling.get())
            .min((PART_BYTES - 1) as u64);
        let size_bytes = declared_bytes.get();
        if size_bytes > ceiling {
            return Err(S3UploadError::TooLarge);
        }
        let deadline = tokio::time::Instant::now() + self.deadline;
        tokio::time::timeout_at(deadline, async {
            let permit = self.admit_upload()?;
            let bytes = read_part(&mut derivative, 0, ceiling, Some(size_bytes)).await?;
            require_length(bytes.len() as u64, Some(size_bytes))?;
            // The worker holds the admitted slot even if the RPC times out.
            let (bytes, permit) = tokio::task::spawn_blocking(move || {
                chapchoo_attachment_raster::validate_preview_png(&bytes, deadline.into_std())?;
                Ok::<_, S3UploadError>((bytes, permit))
            })
            .await
            .map_err(|_| S3UploadError::Unconfirmed)??;
            let expected = VerifiedPendingBytes {
                size_bytes,
                sha256: Sha256::digest(&bytes).into(),
            };
            let reserved = self
                .metadata
                .reserve_agent_s3_preview(source, send, ordinal, self.deadline)
                .await?;
            let issued = self
                .metadata
                .issue_agent_s3_preview_put(source, send, reserved)
                .await?;
            let key = self.storage_key(ChatObjectNamespace::Preview, &issued.object_key());
            let adapter = self.clone();
            let (settled, key, version, _permit) = tokio::spawn(async move {
                // The task, not the waiting invocation, owns the single issued
                // request and any positive settlement observed after cancellation.
                let version = timeout(
                    adapter.deadline,
                    put_once(&adapter.s3, &adapter.bucket, &key, bytes),
                )
                .await
                .map_err(|_| S3UploadError::Deadline)??;
                let settled = adapter
                    .metadata
                    .settle_agent_s3_preview_put(issued, version.clone())
                    .await?;
                Ok::<_, S3UploadError>((settled, key, version, permit))
            })
            .await
            .map_err(|_| S3UploadError::Unconfirmed)??;
            self.verify(&key, version.as_deref(), &expected).await?;
            self.metadata
                .finalize_agent_s3_preview(source, send, settled, &expected)
                .await?;
            Ok(())
        })
        .await
        .map_err(|_| S3UploadError::Deadline)?
    }

    async fn write<R: AsyncRead + Unpin>(
        &self,
        reservation: &Arc<ReservedPendingUpload>,
        key: &str,
        declared: Option<u64>,
        mut source: R,
        permit: OwnedSemaphorePermit,
    ) -> Result<(VerifiedPendingBytes, SettledPendingWrite), S3UploadError> {
        let first = read_part(&mut source, 0, self.ceiling, declared).await?;
        let mut digest = Sha256::new();
        digest.update(&first);
        let mut size_bytes = first.len() as u64;
        let settled = if first.len() < PART_BYTES {
            require_length(size_bytes, declared)?;
            let stage = PendingS3Write::PutMayRun;
            self.metadata
                .advance_pending_s3_write(reservation, Some(&PendingS3Write::Reserved), &stage)
                .await?;
            let (client, bucket, key) = (self.s3.clone(), self.bucket.clone(), key.to_owned());
            self.settle_pending_write(reservation.clone(), stage, permit, async move {
                put_once(&client, &bucket, &key, first).await
            })
            .await?
        } else {
            let create = PendingS3Write::CreateMayRun;
            self.metadata
                .advance_pending_s3_write(reservation, Some(&PendingS3Write::Reserved), &create)
                .await?;
            let (id, permit) = self
                .create_multipart(reservation.clone(), key, permit)
                .await?;
            let part_stage = PendingS3Write::Parts {
                upload_id: id.clone(),
            };
            let mut parts = Vec::new();
            let mut chunk = first;
            let mut permit = Some(permit);
            let multipart = async {
                loop {
                    if parts.len() == MAX_PARTS {
                        return Err(S3UploadError::TooLarge);
                    }
                    let part =
                        i32::try_from(parts.len() + 1).map_err(|_| S3UploadError::TooLarge)?;
                    let request = self
                        .s3
                        .upload_part()
                        .bucket(&self.bucket)
                        .key(key)
                        .upload_id(&id)
                        .part_number(part)
                        .body(ByteStream::from(chunk))
                        .customize()
                        .config_override(single_attempt())
                        .send();
                    let slot = permit.take().ok_or(S3UploadError::Unconfirmed)?;
                    let (response, returned) =
                        own_attempt(slot, timeout(self.deadline, request)).await?;
                    permit = Some(returned);
                    let response = response
                        .map_err(|_| S3UploadError::Deadline)?
                        .map_err(|_| S3UploadError::Unconfirmed)?;
                    let etag = response
                        .e_tag()
                        .filter(|etag| !etag.is_empty())
                        .ok_or(S3UploadError::Unconfirmed)?;
                    parts.push(
                        CompletedPart::builder()
                            .part_number(part)
                            .e_tag(etag)
                            .build(),
                    );
                    chunk = read_part(&mut source, size_bytes, self.ceiling, declared).await?;
                    if chunk.is_empty() {
                        break;
                    }
                    size_bytes += chunk.len() as u64;
                    digest.update(&chunk);
                }
                require_length(size_bytes, declared)?;
                Ok::<_, S3UploadError>(())
            }
            .await;
            let permit = permit.ok_or(S3UploadError::Unconfirmed)?;
            if let Err(error) = multipart {
                // Only the live sequential caller can initiate Abort before
                // Complete. Its result never proves that remote bytes are gone.
                let request = self
                    .s3
                    .abort_multipart_upload()
                    .bucket(&self.bucket)
                    .key(key)
                    .upload_id(&id)
                    .customize()
                    .config_override(single_attempt())
                    .send();
                let (outcome, _permit) =
                    own_attempt(permit, timeout(self.deadline, request)).await?;
                if !matches!(outcome, Ok(Ok(_))) {
                    return Err(S3UploadError::Unconfirmed);
                }
                return Err(error);
            }
            let complete = PendingS3Write::CompleteMayRun {
                upload_id: id.clone(),
            };
            self.metadata
                .advance_pending_s3_write(reservation, Some(&part_stage), &complete)
                .await?;
            let request = self
                .s3
                .complete_multipart_upload()
                .bucket(&self.bucket)
                .key(key)
                .upload_id(id)
                .if_none_match("*")
                .multipart_upload(
                    CompletedMultipartUpload::builder()
                        .set_parts(Some(parts))
                        .build(),
                )
                .customize()
                .config_override(single_attempt())
                .send();
            self.settle_pending_write(reservation.clone(), complete, permit, async move {
                let response = request.await.map_err(|_| S3UploadError::Unconfirmed)?;
                Ok(response.version_id().map(str::to_owned))
            })
            .await?
        };
        Ok((
            VerifiedPendingBytes {
                size_bytes,
                sha256: digest.finalize().into(),
            },
            settled,
        ))
    }

    async fn create_multipart(
        &self,
        reservation: Arc<ReservedPendingUpload>,
        key: &str,
        permit: OwnedSemaphorePermit,
    ) -> Result<(String, OwnedSemaphorePermit), S3UploadError> {
        let request = self
            .s3
            .create_multipart_upload()
            .bucket(&self.bucket)
            .key(key)
            .customize()
            .config_override(single_attempt())
            .send();
        let metadata = self.metadata.clone();
        let limit = self.deadline;
        // This task owns only one Create and its evidence. It never owns the
        // input stream and cannot send parts, Complete or Abort on its own.
        own_issued_write(permit, async move {
            let response = timeout(limit, request)
                .await
                .map_err(|_| S3UploadError::Deadline)?
                .map_err(|_| S3UploadError::Unconfirmed)?;
            let id = response
                .upload_id()
                .filter(|value| !value.is_empty())
                .ok_or(S3UploadError::Unconfirmed)?
                .to_owned();
            match metadata
                .record_pending_s3_creation(&reservation, id.clone())
                .await?
            {
                PendingS3WriteOwner::Live => Ok(id),
                PendingS3WriteOwner::Retired => Err(StoreError::NotFound.into()),
            }
        })
        .await
    }

    async fn settle_pending_write(
        &self,
        reservation: Arc<ReservedPendingUpload>,
        prior: PendingS3Write,
        permit: OwnedSemaphorePermit,
        request: impl Future<Output = Result<Option<String>, S3UploadError>> + Send + 'static,
    ) -> Result<SettledPendingWrite, S3UploadError> {
        let metadata = self.metadata.clone();
        let limit = self.deadline;
        let cleanup_failed = self.effects.upload_cleanup_failed.clone();
        // Dropping the upload waiter does not withdraw an issued mutation.
        // If nobody receives its positive result, the guard abandons only
        // the same unfinished DB owner. It cannot issue another S3 action.
        tokio::spawn(async move {
            let version_id = timeout(limit, request)
                .await
                .map_err(|_| S3UploadError::Deadline)??;
            metadata
                .advance_pending_s3_write(
                    &reservation,
                    Some(&prior),
                    &PendingS3Write::Published {
                        version_id: version_id.clone(),
                    },
                )
                .await?;
            Ok(SettledPendingWrite::new(
                metadata,
                reservation,
                version_id,
                permit,
                cleanup_failed,
            ))
        })
        .await
        .map_err(|_| S3UploadError::Unconfirmed)?
    }

    async fn verify(
        &self,
        key: &str,
        version: Option<&str>,
        expected: &VerifiedPendingBytes,
    ) -> Result<(), S3UploadError> {
        let mut data = self
            .open_representation(key, version, expected.size_bytes, false)
            .await?
            .take(expected.size_bytes.saturating_add(1));
        let mut digest = Sha256::new();
        let mut size = 0_u64;
        let mut buffer = vec![0; VERIFY_BUFFER_BYTES];
        loop {
            let n = data.read(&mut buffer).await?;
            if n == 0 {
                break;
            }
            digest.update(&buffer[..n]);
            size += n as u64;
        }
        let sha256: [u8; 32] = digest.finalize().into();
        if size != expected.size_bytes || sha256 != expected.sha256 {
            return Err(S3UploadError::Verification);
        }
        Ok(())
    }
}

fn require_length(size: u64, declared: Option<u64>) -> Result<(), S3UploadError> {
    if declared.is_some_and(|bytes| size != bytes) {
        return Err(S3UploadError::LengthMismatch);
    }
    Ok(())
}

async fn read_part(
    source: &mut (impl AsyncRead + Unpin),
    consumed: u64,
    ceiling: u64,
    declared: Option<u64>,
) -> Result<Vec<u8>, S3UploadError> {
    // Read at most one extra byte to distinguish exact-boundary EOF from excess.
    let left = ceiling.saturating_sub(consumed);
    let declared_left = declared.map_or(left, |length| length.saturating_sub(consumed));
    let cap = left
        .min(declared_left)
        .saturating_add(1)
        .min(PART_BYTES as u64);
    let mut part = Vec::new();
    source.take(cap).read_to_end(&mut part).await?;
    if part.len() as u64 > left {
        return Err(S3UploadError::TooLarge);
    }
    if part.len() as u64 > declared_left {
        return Err(S3UploadError::LengthMismatch);
    }
    Ok(part)
}

#[cfg(test)]
mod tests {
    mod late_settlement;

    use super::*;
    use aws_sdk_s3::config::{BehaviorVersion, Credentials, Region};
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };

    #[tokio::test]
    async fn issued_write_keeps_capacity_and_settles_after_waiter_cancellation()
    -> Result<(), Box<dyn std::error::Error>> {
        let capacity = Arc::new(Semaphore::new(1));
        let permit = capacity.clone().try_acquire_owned()?;
        let (started, ready) = tokio::sync::oneshot::channel();
        let (respond, response) = tokio::sync::oneshot::channel::<String>();
        let (settled, evidence) = tokio::sync::oneshot::channel();
        let waiter = tokio::spawn(own_issued_write(permit, async move {
            let _ = started.send(());
            let version = response.await.map_err(|_| S3UploadError::Unconfirmed)?;
            let _ = settled.send(version);
            Ok(())
        }));
        timeout(Duration::from_secs(2), ready).await??;
        waiter.abort();
        assert!(matches!(waiter.await, Err(error) if error.is_cancelled()));
        assert!(capacity.clone().try_acquire_owned().is_err());
        respond
            .send("fixture-version".into())
            .map_err(|_| "Attempt was withdrawn")?;
        assert_eq!(
            timeout(Duration::from_secs(2), evidence).await??,
            "fixture-version"
        );
        let _permit = timeout(Duration::from_secs(2), capacity.acquire()).await??;
        Ok(())
    }

    fn loopback_client(endpoint: String) -> Client {
        Client::from_conf(
            S3Config::new()
                .behavior_version(BehaviorVersion::latest())
                .region(Region::new("us-east-1"))
                .credentials_provider(Credentials::new(
                    "fixture", "fixture", None, None, "loopback",
                ))
                .endpoint_url(endpoint)
                .force_path_style(true)
                .retry_config(RetryConfig::standard().with_max_attempts(2))
                .build(),
        )
    }

    #[tokio::test]
    async fn conditional_put_does_not_replay_a_retryable_response()
    -> Result<(), Box<dyn std::error::Error>> {
        use tokio::sync::oneshot;

        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let endpoint = format!("http://{}", listener.local_addr()?);
        let (finish, mut finished) = oneshot::channel();
        let server = tokio::spawn(async move {
            let mut requests = Vec::new();
            loop {
                let (socket, _) = tokio::select! {
                    accepted = listener.accept() => accepted?,
                    _ = &mut finished => return Ok::<_, io::Error>(requests),
                };
                let mut socket = BufReader::new(socket);
                let mut request_line = String::new();
                socket.read_line(&mut request_line).await?;
                requests.push(request_line);
                socket.get_mut().write_all(
                    b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                ).await?;
            }
        });
        let client = loopback_client(endpoint);
        let (guarded, control) = timeout(Duration::from_secs(10), async {
            let guarded = put_once(&client, "fixture-bucket", "guarded", vec![1]).await;
            let control = client
                .put_object()
                .bucket("fixture-bucket")
                .key("control")
                .body(ByteStream::from(vec![1]))
                .send()
                .await;
            (guarded, control)
        })
        .await?;
        let _ = finish.send(());
        let requests = timeout(Duration::from_secs(2), server).await???;
        assert!(matches!(guarded, Err(S3UploadError::Unconfirmed)));
        assert!(control.is_err());
        let paths = requests
            .iter()
            .map(|line| {
                let mut fields = line.split_ascii_whitespace();
                assert_eq!(fields.next(), Some("PUT"));
                fields.next().and_then(|target| target.split('?').next())
            })
            .collect::<Vec<_>>();
        assert_eq!(
            paths,
            [
                Some("/fixture-bucket/guarded"),
                Some("/fixture-bucket/control"),
                Some("/fixture-bucket/control"),
            ]
        );
        Ok(())
    }

    #[tokio::test]
    async fn exact_version_deletion_requires_confirmed_absence()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let client = loopback_client(format!("http://{}", listener.local_addr()?));
        let (finish, mut finished) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let mut requests = Vec::new();
            let mut replies = [
                Some("204 No Content"),
                Some("404 Not Found"),
                Some("204 No Content"),
                Some("403 Forbidden"),
                Some("204 No Content"),
                Some("200 OK"),
                Some("204 No Content"),
                Some("404 Not Found"),
                None, // Provider closes the connection before acknowledging DELETE.
            ]
            .into_iter();
            loop {
                let (socket, _) = tokio::select! {
                    accepted = listener.accept() => accepted?,
                    _ = &mut finished => return Ok::<_, io::Error>(requests),
                };
                let mut socket = BufReader::new(socket);
                let mut request = String::new();
                socket.read_line(&mut request).await?;
                requests.push(request);
                match replies.next() {
                    Some(Some(status)) => socket.get_mut().write_all(
                        format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()
                    ).await?,
                    Some(None) => {}
                    None => return Err(io::Error::other("Unexpected extra S3 request")),
                }
            }
        });
        let version = "version+/=";
        let outcome = timeout(Duration::from_secs(10), async {
            assert!(matches!(
                delete_settled_representation(
                    &client,
                    "fixture-bucket",
                    "prefix/previews/object",
                    Some(String::new()),
                )
                .await,
                Err(S3UploadError::Unconfirmed)
            ));
            let mut confirmed = Vec::new();
            for target in [
                Some(version),
                Some(version),
                Some(version),
                None,
                Some(version),
            ] {
                confirmed.push(
                    delete_settled_representation(
                        &client,
                        "fixture-bucket",
                        "prefix/previews/object",
                        target.map(str::to_owned),
                    )
                    .await,
                );
            }
            confirmed
        })
        .await;
        let _ = finish.send(());
        let requests = timeout(Duration::from_secs(2), server).await???;
        let confirmed = outcome?;
        assert!(matches!(
            confirmed.as_slice(),
            [
                Ok(()),
                Err(S3UploadError::Unconfirmed),
                Err(S3UploadError::Unconfirmed),
                Ok(()),
                Err(S3UploadError::Unconfirmed)
            ]
        ));
        assert_eq!(requests.len(), 9);
        for (request, (method, expected_version)) in requests.iter().zip([
            ("DELETE", version),
            ("HEAD", version),
            ("DELETE", version),
            ("HEAD", version),
            ("DELETE", version),
            ("HEAD", version),
            ("DELETE", "null"),
            ("HEAD", "null"),
            ("DELETE", version),
        ]) {
            let mut fields = request.split_ascii_whitespace();
            assert_eq!(fields.next(), Some(method));
            let (path, query) = fields
                .next()
                .and_then(|target| target.split_once('?'))
                .ok_or("Missing exact-version query")?;
            assert_eq!(path, "/fixture-bucket/prefix/previews/object");
            let versions = url::form_urlencoded::parse(query.as_bytes())
                .filter(|(name, _)| name == "versionId")
                .map(|(_, version)| version)
                .collect::<Vec<_>>();
            assert_eq!(versions, [expected_version]);
        }
        Ok(())
    }

    #[tokio::test]
    async fn distinguishes_excess_bytes_from_exact_boundary_eof() -> Result<(), S3UploadError> {
        assert_eq!(
            read_part(&mut b"exact".as_slice(), 0, 5, Some(5)).await?,
            b"exact"
        );
        assert!(matches!(
            read_part(&mut b"excess".as_slice(), 0, 5, Some(5)).await,
            Err(S3UploadError::TooLarge)
        ));
        assert!(matches!(
            read_part(&mut b"excess".as_slice(), 0, 10, Some(5)).await,
            Err(S3UploadError::LengthMismatch)
        ));
        assert!(matches!(
            require_length(4, Some(5)),
            Err(S3UploadError::LengthMismatch)
        ));
        Ok(())
    }
}
