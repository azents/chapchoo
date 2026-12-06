//! Backend data-plane access to a current Connector's pending manifest.

use crate::{AttachmentConnection, FilesystemChatUploads, S3ChatUploads, S3UploadError};
use chapchoo_persistence::{AttachmentPickup, ConnectorSource, Store, StoreError};
use std::{fmt, io, num::NonZeroUsize, pin::Pin, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    sync::{OwnedSemaphorePermit, Semaphore},
    time::{Instant, timeout_at},
};

const MAX_FRAME: usize = 32 * 1024;

#[derive(Debug, Clone)]
pub enum AttachmentByteStore {
    Filesystem(FilesystemChatUploads),
    S3(S3ChatUploads),
}

#[derive(Debug, thiserror::Error)]
pub enum AttachmentPullError {
    #[error("Attachment pickup authorization failed")]
    Metadata(#[from] StoreError),
    #[error("Attachment member not found in the live manifest")]
    NotInManifest,
    #[error("Attachment pull capacity exhausted")]
    Busy,
    #[error("Attachment pull deadline exceeded")]
    Deadline,
    #[error("Attachment object read failed")]
    Io(#[from] io::Error),
    #[error("Hosted attachment read failed")]
    Hosted(#[from] S3UploadError),
    #[error("The exact pending representation is absent; input could not be sent")]
    ConfirmedMissing,
    #[error("Attachment storage length did not match the manifest")]
    LengthMismatch,
}

pub struct AttachmentManifestMember {
    pub attachment_id: String,
    pub display_name: String,
    pub size_bytes: u64,
    pub sha256: [u8; 32],
}

impl fmt::Debug for AttachmentManifestMember {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttachmentManifestMember([REDACTED])")
    }
}

#[derive(Clone)]
pub struct ConnectorAttachmentData {
    store: Store,
    storage: AttachmentConnection,
    capacity: Arc<Semaphore>,
    lifetime: Duration,
}

impl fmt::Debug for ConnectorAttachmentData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConnectorAttachmentData")
    }
}

impl ConnectorAttachmentData {
    fn requires_live_mount(&self) -> bool {
        matches!(&self.storage, AttachmentConnection::Hosted(_))
    }

    pub async fn verify_staging(
        &self,
        source: &ConnectorSource<'_>,
        pickup: &AttachmentPickup<'_>,
        reported: &[chapchoo_persistence::StagedAttachment],
    ) -> Result<(), AttachmentPullError> {
        timeout_at(
            Instant::now()
                .checked_add(self.lifetime)
                .ok_or(AttachmentPullError::Deadline)?,
            async {
                self.store
                    .verify_connector_attachment_pickup_for_storage(
                        source,
                        pickup,
                        reported,
                        self.requires_live_mount(),
                    )
                    .await?;
                Ok(())
            },
        )
        .await
        .map_err(|_| AttachmentPullError::Deadline)?
    }
    pub async fn manifest(
        &self,
        source: &ConnectorSource<'_>,
        pickup: &AttachmentPickup<'_>,
    ) -> Result<Vec<AttachmentManifestMember>, AttachmentPullError> {
        Ok(self
            .store
            .connector_attachment_manifest_for_storage(source, pickup, self.requires_live_mount())
            .await?
            .into_iter()
            .map(|member| AttachmentManifestMember {
                attachment_id: member.attachment_id,
                display_name: member.display_name,
                size_bytes: member.size_bytes,
                sha256: member.sha256,
            })
            .collect())
    }

    pub async fn require_member(
        &self,
        source: &ConnectorSource<'_>,
        pickup: &AttachmentPickup<'_>,
        attachment_id: &str,
    ) -> Result<(), AttachmentPullError> {
        let live = self
            .store
            .connector_attachment_manifest_for_storage(source, pickup, self.requires_live_mount())
            .await?;
        if live
            .iter()
            .any(|member| member.attachment_id == attachment_id)
        {
            Ok(())
        } else {
            Err(AttachmentPullError::NotInManifest)
        }
    }

    pub fn new(
        store: Store,
        storage: impl Into<AttachmentConnection>,
        concurrent: NonZeroUsize,
        lifetime: Duration,
    ) -> Option<Self> {
        if lifetime.is_zero() || concurrent.get() > Semaphore::MAX_PERMITS {
            return None;
        }
        Some(Self {
            store,
            storage: storage.into(),
            capacity: Arc::new(Semaphore::new(concurrent.get())),
            lifetime,
        })
    }

    /// No unscoped object-key read is exposed to Connector or transport callers.
    pub async fn open(
        &self,
        source: &ConnectorSource<'_>,
        pickup: &AttachmentPickup<'_>,
        attachment_id: &str,
    ) -> Result<AttachmentPull, AttachmentPullError> {
        let permit = self
            .capacity
            .clone()
            .try_acquire_owned()
            .map_err(|_| AttachmentPullError::Busy)?;
        let deadline = Instant::now()
            .checked_add(self.lifetime)
            .ok_or(AttachmentPullError::Deadline)?;
        timeout_at(deadline, async {
            let manifest = self
                .store
                .connector_attachment_manifest_for_storage(
                    source,
                    pickup,
                    self.requires_live_mount(),
                )
                .await?;
            let member = manifest
                .iter()
                .find(|member| member.attachment_id == attachment_id)
                .ok_or(AttachmentPullError::NotInManifest)?;
            let selected = self.storage.select().await?;
            let reader: Pin<Box<dyn AsyncRead + Send>> = match &selected {
                AttachmentByteStore::Filesystem(storage) => {
                    Box::pin(storage.open_pending(member).await?)
                }
                AttachmentByteStore::S3(storage) => match storage.open_pending(member).await {
                    Ok(reader) => Box::pin(reader),
                    Err(S3UploadError::Missing) => {
                        self.store
                            .confirm_missing_pending_attachment_for_storage(
                                source,
                                pickup,
                                &manifest,
                                member,
                                self.requires_live_mount(),
                            )
                            .await?;
                        return Err(AttachmentPullError::ConfirmedMissing);
                    }
                    Err(error) => return Err(error.into()),
                },
            };
            // A storage open may have waited across a route/claim change.
            let current = self
                .store
                .connector_attachment_manifest_for_storage(
                    source,
                    pickup,
                    self.requires_live_mount(),
                )
                .await?
                .into_iter()
                .any(|value| {
                    value.attachment_id == member.attachment_id
                        && value.object_key() == member.object_key()
                        && value.s3_version() == member.s3_version()
                        && value.sha256 == member.sha256
                        && value.size_bytes == member.size_bytes
                });
            if !current {
                return Err(AttachmentPullError::NotInManifest);
            }
            Ok(AttachmentPull {
                reader: Some(reader),
                remaining: member.size_bytes,
                deadline,
                permit: Some(permit),
            })
        })
        .await
        .map_err(|_| AttachmentPullError::Deadline)?
    }
}

pub struct AttachmentPull {
    reader: Option<Pin<Box<dyn AsyncRead + Send>>>,
    remaining: u64,
    deadline: Instant,
    permit: Option<OwnedSemaphorePermit>,
}

impl fmt::Debug for AttachmentPull {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttachmentPull")
    }
}

impl AttachmentPull {
    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    /// Return at most one frame. Oversize bytes are never forwarded.
    pub async fn next_frame(&mut self) -> Result<Option<Vec<u8>>, AttachmentPullError> {
        let Some(reader) = self.reader.as_mut() else {
            return Ok(None);
        };
        let result = timeout_at(self.deadline, async {
            if self.remaining == 0 {
                return if reader.read(&mut [0]).await? == 0 {
                    Ok(None)
                } else {
                    Err(AttachmentPullError::LengthMismatch)
                };
            }
            let limit = usize::try_from(self.remaining)
                .unwrap_or(MAX_FRAME)
                .min(MAX_FRAME);
            let mut data = vec![0; limit];
            let length = reader.read(&mut data).await?;
            if length == 0 {
                return Err(AttachmentPullError::LengthMismatch);
            }
            self.remaining -= length as u64;
            data.truncate(length);
            Ok(Some(data))
        })
        .await
        .unwrap_or(Err(AttachmentPullError::Deadline));
        if !matches!(result, Ok(Some(_))) {
            self.reader.take();
            self.permit.take();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pull(bytes: &'static [u8], expected: u64) -> AttachmentPull {
        AttachmentPull {
            reader: Some(Box::pin(bytes)),
            remaining: expected,
            deadline: Instant::now() + Duration::from_secs(5),
            permit: None,
        }
    }

    #[tokio::test]
    async fn frames_never_include_excess_and_early_eof_fails() -> Result<(), AttachmentPullError> {
        let mut excess = pull(b"abcd", 3);
        assert_eq!(
            excess.next_frame().await?.as_deref(),
            Some(b"abc".as_slice())
        );
        assert!(matches!(
            excess.next_frame().await,
            Err(AttachmentPullError::LengthMismatch)
        ));
        assert!(excess.reader.is_none());
        let mut early = pull(b"a", 2);
        assert_eq!(early.next_frame().await?.as_deref(), Some(b"a".as_slice()));
        assert!(matches!(
            early.next_frame().await,
            Err(AttachmentPullError::LengthMismatch)
        ));
        let mut exact = pull(b"abc", 3);
        assert_eq!(
            exact.next_frame().await?.as_deref(),
            Some(b"abc".as_slice())
        );
        assert!(exact.next_frame().await?.is_none());
        Ok(())
    }
}
