//! Bounded independent byte observations for a private Retry plan.
use crate::{AttachmentByteStore, AttachmentConnection, S3UploadError};
use chapchoo_persistence::{AttachmentRetryPlan, PendingAttachment, StagedAttachment};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read},
    num::NonZeroUsize,
    sync::Arc,
    time::{Duration, Instant as BlockingInstant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    sync::Semaphore,
    time::{Instant, timeout_at},
};

const VERIFY_BUFFER_BYTES: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum AttachmentRetryVerificationError {
    #[error("Attachment verification is busy")]
    Busy,
    #[error("Attachment verification deadline reached")]
    Deadline,
    #[error("The exact attachment representation is absent")]
    Missing,
    #[error("Attachment bytes do not match the retained representation")]
    Mismatch,
    #[error("Attachment storage could not confirm the representation")]
    Unavailable,
}
use AttachmentRetryVerificationError as Failure;

#[derive(Debug, Clone)]
pub struct AttachmentRetryVerifier {
    storage: AttachmentConnection,
    capacity: Arc<Semaphore>,
    lifetime: Duration,
}

impl AttachmentRetryVerifier {
    pub fn new(
        storage: impl Into<AttachmentConnection>,
        concurrency: NonZeroUsize,
        lifetime: Duration,
    ) -> Option<Self> {
        if lifetime.is_zero() || concurrency.get() > Semaphore::MAX_PERMITS {
            return None;
        }
        Some(Self {
            storage: storage.into(),
            capacity: Arc::new(Semaphore::new(concurrency.get())),
            lifetime,
        })
    }

    /// Return measurements only on exact success for the entire ordered set.
    /// No storage result here retires bytes or gives permission to Retry.
    pub async fn verify(
        &self,
        plan: &AttachmentRetryPlan,
    ) -> Result<Vec<StagedAttachment>, Failure> {
        let permit = self
            .capacity
            .clone()
            .try_acquire_owned()
            .map_err(|_| Failure::Busy)?;
        let deadline = Instant::now()
            .checked_add(self.lifetime)
            .ok_or(Failure::Deadline)?;
        let selected = timeout_at(deadline, self.storage.select())
            .await
            .map_err(|_| Failure::Deadline)?
            .map_err(|_| Failure::Unavailable)?;
        match selected {
            AttachmentByteStore::Filesystem(storage) => {
                let members = plan.members().to_vec();
                let work = tokio::task::spawn_blocking(move || {
                    // Issued file I/O can outlive the waiter; keep capacity
                    // with the blocking job until it physically ends.
                    let _permit = permit;
                    let deadline = deadline.into_std();
                    let mut buffer = vec![0; VERIFY_BUFFER_BYTES];
                    members
                        .iter()
                        .map(|member| {
                            let path = storage
                                .pending_location(member)
                                .map_err(|_| Failure::Unavailable)?;
                            check_deadline(deadline)?;
                            let file = File::open(path).map_err(|error| match error.kind() {
                                io::ErrorKind::NotFound => Failure::Missing,
                                _ => Failure::Unavailable,
                            })?;
                            let metadata = file.metadata().map_err(|_| Failure::Unavailable)?;
                            if !metadata.is_file() || metadata.len() != member.size_bytes {
                                return Err(Failure::Mismatch);
                            }
                            let measurement =
                                measure_file(file, member.size_bytes, deadline, &mut buffer)?;
                            verified(member, measurement)
                        })
                        .collect()
                });
                timeout_at(deadline, work)
                    .await
                    .map_err(|_| Failure::Deadline)?
                    .map_err(|_| Failure::Unavailable)?
            }
            AttachmentByteStore::S3(storage) => {
                let _permit = permit;
                timeout_at(deadline, async {
                    let mut measured = Vec::with_capacity(plan.members().len());
                    let mut buffer = vec![0; VERIFY_BUFFER_BYTES];
                    for member in plan.members() {
                        let reader =
                            storage
                                .open_pending(member)
                                .await
                                .map_err(|error| match error {
                                    S3UploadError::Missing => Failure::Missing,
                                    S3UploadError::Verification => Failure::Mismatch,
                                    _ => Failure::Unavailable,
                                })?;
                        let measurement =
                            measure_reader(reader, member.size_bytes, &mut buffer).await?;
                        measured.push(verified(member, measurement)?);
                    }
                    Ok(measured)
                })
                .await
                .map_err(|_| Failure::Deadline)?
            }
        }
    }
}

fn check_deadline(deadline: BlockingInstant) -> Result<(), Failure> {
    if BlockingInstant::now() >= deadline {
        Err(Failure::Deadline)
    } else {
        Ok(())
    }
}

fn measure_file(
    file: impl Read,
    expected_size: u64,
    deadline: BlockingInstant,
    buffer: &mut [u8],
) -> Result<Measurement, Failure> {
    let mut file = file.take(expected_size.saturating_add(1));
    let mut measurement = Measurement::default();
    loop {
        check_deadline(deadline)?;
        let n = file.read(buffer).map_err(|_| Failure::Unavailable)?;
        if n == 0 {
            check_deadline(deadline)?;
            return Ok(measurement);
        }
        measurement.add(&buffer[..n]);
    }
}

async fn measure_reader(
    reader: impl AsyncRead + Unpin,
    expected_size: u64,
    buffer: &mut [u8],
) -> Result<Measurement, Failure> {
    let mut reader = reader.take(expected_size.saturating_add(1));
    let mut measurement = Measurement::default();
    loop {
        let n = reader
            .read(buffer)
            .await
            .map_err(|_| Failure::Unavailable)?;
        if n == 0 {
            return Ok(measurement);
        }
        measurement.add(&buffer[..n]);
    }
}

#[derive(Default)]
struct Measurement {
    size_bytes: u64,
    digest: Sha256,
}

impl Measurement {
    fn add(&mut self, bytes: &[u8]) {
        self.size_bytes += bytes.len() as u64;
        self.digest.update(bytes);
    }

    fn exact(self, expected_size: u64, expected_digest: [u8; 32]) -> Result<[u8; 32], Failure> {
        let sha256: [u8; 32] = self.digest.finalize().into();
        if self.size_bytes != expected_size || sha256 != expected_digest {
            return Err(Failure::Mismatch);
        }
        Ok(sha256)
    }
}

fn verified(
    member: &PendingAttachment,
    measurement: Measurement,
) -> Result<StagedAttachment, Failure> {
    Ok(StagedAttachment {
        attachment_id: member.attachment_id.clone(),
        size_bytes: measurement.size_bytes,
        sha256: measurement.exact(member.size_bytes, member.sha256)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn requires_exact_digest_and_eof_from_both_reader_paths()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("pending");
        let sha256 = Sha256::digest(b"\x00\x01\xff").into();
        let mut buffer = [0; 2];
        for (bytes, expected) in [
            (b"\x00\x01\xff".as_slice(), true),
            (b"\x00\x01\xfe".as_slice(), false),
            (b"\x00\x01".as_slice(), false),
            (b"\x00\x01\xff\x00".as_slice(), false),
        ] {
            std::fs::write(&path, bytes)?;
            let deadline = BlockingInstant::now() + Duration::from_secs(10);
            let file = measure_file(File::open(&path)?, 3, deadline, &mut buffer)?;
            let stream = measure_reader(bytes, 3, &mut buffer).await?;
            assert_eq!(file.exact(3, sha256).is_ok(), expected);
            assert_eq!(stream.exact(3, sha256).is_ok(), expected);
        }
        assert!(matches!(
            measure_file(File::open(path)?, 3, BlockingInstant::now(), &mut buffer),
            Err(Failure::Deadline)
        ));
        Ok(())
    }
}
