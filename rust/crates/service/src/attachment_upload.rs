//! Profile-owned private upload, separate from Send and Computer startup.
use crate::{AttachmentByteStore, FilesystemUploadError, S3ConnectionSource, S3UploadError};
use chapchoo_crypto::SecretDigest;
use chapchoo_persistence::{ChatPreviewScope, ChatUploadScope, FinalizedPendingUpload};
use tokio::io::AsyncRead;

#[derive(Debug, thiserror::Error)]
pub enum AttachmentUploadError {
    #[error(transparent)]
    Filesystem(#[from] FilesystemUploadError),
    #[error(transparent)]
    Hosted(#[from] S3UploadError),
}

/// Composition selects exactly one source. A dynamic Hosted failure cannot
/// fall back to a fixed adapter.
#[derive(Debug, Clone)]
pub enum AttachmentConnection {
    Fixed(AttachmentByteStore),
    Hosted(S3ConnectionSource),
}

impl From<AttachmentByteStore> for AttachmentConnection {
    fn from(bytes: AttachmentByteStore) -> Self {
        Self::Fixed(bytes)
    }
}

impl From<S3ConnectionSource> for AttachmentConnection {
    fn from(source: S3ConnectionSource) -> Self {
        Self::Hosted(source)
    }
}

impl AttachmentConnection {
    pub(super) async fn select(&self) -> Result<AttachmentByteStore, S3UploadError> {
        match self {
            Self::Fixed(bytes) => Ok(bytes.clone()),
            Self::Hosted(source) => source.resolve().await.map(AttachmentByteStore::S3),
        }
    }

    /// Advisory backend eligibility, not a reservation or remote health check.
    pub async fn admission_available(&self) -> bool {
        match self {
            Self::Fixed(_) => true,
            Self::Hosted(source) => source.admission_available().await,
        }
    }

    pub async fn read_preview(
        &self,
        actor: &SecretDigest,
        scope: &ChatPreviewScope<'_>,
    ) -> Result<Vec<u8>, S3UploadError> {
        match self {
            Self::Fixed(AttachmentByteStore::Filesystem(_)) => Err(S3UploadError::Configuration),
            Self::Fixed(AttachmentByteStore::S3(store)) => store.read_preview(actor, scope).await,
            Self::Hosted(source) => source.read_preview(actor, scope).await,
        }
    }

    /// The supplied profile owns the complete write and its acknowledgement.
    /// There is no retry against a different backend.
    pub async fn upload<R: AsyncRead + Unpin>(
        &self,
        actor: &SecretDigest,
        scope: &ChatUploadScope<'_>,
        name: &str,
        declared_bytes: Option<u64>,
        source: R,
    ) -> Result<FinalizedPendingUpload, AttachmentUploadError> {
        Ok(match self {
            Self::Fixed(AttachmentByteStore::Filesystem(store)) => {
                store
                    .upload(actor, scope, name, declared_bytes, source)
                    .await?
            }
            Self::Fixed(AttachmentByteStore::S3(store)) => {
                store
                    .upload(actor, scope, name, declared_bytes, source)
                    .await?
            }
            Self::Hosted(source_owner) => {
                source_owner
                    .upload(actor, scope, name, declared_bytes, source)
                    .await?
            }
        })
    }
}
