//! Profile-owned private upload, separate from Send and Computer startup.
use crate::{AttachmentByteStore, FilesystemUploadError, S3UploadError};
use chapchoo_crypto::SecretDigest;
use chapchoo_persistence::{ChatUploadScope, FinalizedPendingUpload};
use tokio::io::AsyncRead;

#[derive(Debug, thiserror::Error)]
pub enum AttachmentUploadError {
    #[error(transparent)]
    Filesystem(#[from] FilesystemUploadError),
    #[error(transparent)]
    Hosted(#[from] S3UploadError),
}

impl AttachmentByteStore {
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
            Self::Filesystem(store) => {
                store
                    .upload(actor, scope, name, declared_bytes, source)
                    .await?
            }
            Self::S3(store) => {
                store
                    .upload(actor, scope, name, declared_bytes, source)
                    .await?
            }
        })
    }
}
