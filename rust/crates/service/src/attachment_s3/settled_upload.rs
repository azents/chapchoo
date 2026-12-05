//! Process-local custody of a proven S3 write before upload finalization.
use super::*;
use tokio::task::JoinHandle;

pub(super) struct SettledPendingWrite {
    work: Option<Unfinished>,
    version: Option<String>,
    capacity: Arc<OwnedSemaphorePermit>,
}

struct Unfinished {
    metadata: Store,
    reservation: Arc<ReservedPendingUpload>,
    failed: Arc<AtomicBool>,
}

impl SettledPendingWrite {
    pub(super) fn new(
        metadata: Store,
        reservation: Arc<ReservedPendingUpload>,
        version: Option<String>,
        permit: OwnedSemaphorePermit,
        failed: Arc<AtomicBool>,
    ) -> Self {
        Self {
            work: Some(Unfinished {
                metadata,
                reservation,
                failed,
            }),
            version,
            capacity: Arc::new(permit),
        }
    }

    pub(super) fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    pub(super) fn capacity(&self) -> Arc<OwnedSemaphorePermit> {
        self.capacity.clone()
    }

    pub(super) fn finalized(mut self) {
        self.work = None;
    }

    pub(super) async fn abandon(mut self, upload: S3UploadError) -> S3UploadError {
        let Some(cleanup) = self.start_cleanup() else {
            return upload;
        };
        match cleanup.await {
            Ok(Ok(())) => upload,
            Ok(Err(retirement)) => S3UploadError::Retirement {
                upload: Box::new(upload),
                retirement,
            },
            Err(_) => S3UploadError::Unconfirmed,
        }
    }

    fn start_cleanup(&mut self) -> Option<JoinHandle<Result<(), StoreError>>> {
        let work = self.work.take()?;
        let version = self.version.take();
        let capacity = self.capacity.clone();
        // The guard is normally dropped by Tokio, including when the issued
        // write finishes after its waiter is gone. On runtime teardown no
        // process-local cleanup is guaranteed.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            work.failed.store(true, Ordering::Release);
            return None;
        };
        Some(runtime.spawn(async move {
            let _capacity = capacity;
            let result = work
                .metadata
                .abandon_settled_s3_upload(&work.reservation, version)
                .await;
            if result.is_err() {
                work.failed.store(true, Ordering::Release);
            }
            result
        }))
    }
}

impl Drop for SettledPendingWrite {
    fn drop(&mut self) {
        // DB cleanup is owned beyond the cancelled waiter and is charged
        // against the same drain slot. A committed receipt always wins.
        drop(self.start_cleanup());
    }
}
