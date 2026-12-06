//! A derivative from the verified original, not from a second source.
use super::*;
use chapchoo_attachment_raster::{INPUT_BYTES, RasterError, classify, derive_png};
use std::time::Instant;

const DECODE_DEADLINE: Duration = Duration::from_secs(5);
const SIGNATURE_BYTES: usize = 12;

impl S3ChatUploads {
    pub(super) async fn prepare_user_preview(
        &self,
        key: &str,
        version: Option<&str>,
        expected: &VerifiedPendingBytes,
        permit: Arc<OwnedSemaphorePermit>,
    ) -> Result<(Option<Vec<u8>>, Arc<OwnedSemaphorePermit>), S3UploadError> {
        let data = self
            .open_representation(key, version, expected.size_bytes, false)
            .await?;
        let Some(work) = self.read_raster(data, expected).await? else {
            return Ok((None, permit));
        };
        let cutoff = Instant::now() + DECODE_DEADLINE;
        timeout(
            DECODE_DEADLINE,
            tokio::task::spawn_blocking(move || {
                let (format, bytes, _worker) = work;
                // Both owned charges follow the blocking decode after waiter loss.
                let png = derive_png(&bytes, format, cutoff)?;
                Ok((Some(png), permit))
            }),
        )
        .await
        .map_err(|_| S3UploadError::RasterPreview(RasterError::Deadline))?
        .map_err(|_| S3UploadError::Unconfirmed)?
    }

    async fn read_raster(
        &self,
        data: impl AsyncRead + Unpin,
        expected: &VerifiedPendingBytes,
    ) -> Result<
        Option<(
            chapchoo_attachment_raster::AttachmentRasterFormat,
            Vec<u8>,
            OwnedSemaphorePermit,
        )>,
        S3UploadError,
    > {
        let mut data = data.take(expected.size_bytes.saturating_add(1));
        let mut prefix = Vec::with_capacity(SIGNATURE_BYTES);
        (&mut data)
            .take(SIGNATURE_BYTES as u64)
            .read_to_end(&mut prefix)
            .await?;
        let mut digest = Sha256::new();
        digest.update(&prefix);
        let mut size = prefix.len() as u64;
        // Even invalid or over-budget raster classification remains separate
        // from a digest/length mismatch on the original representation.
        let format = classify(&prefix);
        let mut raster = if let Some(format) = format
            && expected.size_bytes <= INPUT_BYTES as u64
        {
            let slot = self
                .effects
                .raster_permits
                .clone()
                .try_acquire_owned()
                .map_err(|_| S3UploadError::Busy)?;
            let capacity = usize::try_from(expected.size_bytes).map_err(|_| RasterError::Budget)?;
            let mut bytes = Vec::with_capacity(capacity);
            bytes.extend_from_slice(&prefix);
            Some((format, bytes, slot))
        } else {
            None
        };
        let mut buffer = vec![0; VERIFY_BUFFER_BYTES];
        loop {
            let n = data.read(&mut buffer).await?;
            if n == 0 {
                break;
            }
            size += n as u64;
            if size > expected.size_bytes {
                return Err(S3UploadError::Verification);
            }
            digest.update(&buffer[..n]);
            if let Some((_, bytes, _)) = &mut raster {
                bytes.extend_from_slice(&buffer[..n]);
            }
        }
        let measured: [u8; 32] = digest.finalize().into();
        if size != expected.size_bytes || measured != expected.sha256 {
            return Err(S3UploadError::Verification);
        }
        if format.is_some() && raster.is_none() {
            return Err(S3UploadError::RasterPreview(RasterError::Budget));
        }
        Ok(raster)
    }

    pub(super) async fn publish_user_upload(
        &self,
        actor: &SecretDigest,
        scope: &ChatUploadScope<'_>,
        reservation: &ReservedPendingUpload,
        expected: &VerifiedPendingBytes,
        png: Vec<u8>,
        permit: Arc<OwnedSemaphorePermit>,
    ) -> Result<FinalizedPendingUpload, S3UploadError> {
        let derivative = VerifiedPendingBytes {
            size_bytes: png.len() as u64,
            sha256: Sha256::digest(&png).into(),
        };
        let reserved = self
            .metadata
            .reserve_user_s3_preview(actor, scope, reservation, self.deadline)
            .await?;
        let issued = self
            .metadata
            .issue_user_s3_preview(actor, scope, reservation, reserved)
            .await?;
        let key = self.storage_key(ChatObjectNamespace::Preview, &issued.object_key());
        let adapter = self.clone();
        let ((settled, key, version), _permit) = own_issued_write(permit, async move {
            let version = timeout(
                adapter.deadline,
                put_once(&adapter.s3, &adapter.bucket, &key, png),
            )
            .await
            .map_err(|_| S3UploadError::Deadline)??;
            let settled = adapter
                .metadata
                .settle_user_s3_preview(issued, version.clone())
                .await?;
            Ok((settled, key, version))
        })
        .await?;
        self.verify(&key, version.as_deref(), &derivative).await?;
        Ok(self
            .metadata
            .finalize_s3_upload_with_preview(
                actor,
                scope,
                reservation,
                expected,
                settled,
                &derivative,
            )
            .await?)
    }
}
