//! Process-owned, bounded retirement work for one selected storage profile.
use crate::{AttachmentByteStore, S3ChatUploads, S3UploadError, ServiceError};
use std::{fmt, future::Future, time::Duration};
use tokio::{sync::watch, task::JoinHandle, time::MissedTickBehavior};

const BATCH: i64 = 16;
const CADENCE: Duration = Duration::from_secs(10);
const CONNECTION_DEADLINE: Duration = Duration::from_secs(10);

/// Aggregate, safe to report without names, keys, paths, or provider errors.
/// `None` for a stage means that the operation did not confirm a count.
#[derive(Debug, Clone, Copy, Default)]
pub struct AttachmentRetirementReport {
    pub expired_pregrant_uploads: Option<usize>,
    pub expired_pregrant_previews: Option<usize>,
    pub expired_settled_uploads: Option<usize>,
    pub withdrawn_agent_sends: Option<usize>,
    pub expired_uploads: Option<usize>,
    pub expired_failed_objects: Option<usize>,
    pub physically_deleted: Option<usize>,
}

#[must_use = "the composition owner must keep and finish the worker"]
pub struct AttachmentRetirementWorker {
    stop: watch::Sender<bool>,
    reports: watch::Receiver<Option<AttachmentRetirementReport>>,
    task: Option<JoinHandle<()>>,
}

impl fmt::Debug for AttachmentRetirementWorker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttachmentRetirementWorker([REDACTED])")
    }
}

impl AttachmentRetirementWorker {
    /// This does not install any routes. The chosen adapter supplies the
    /// metadata repository, so the worker cannot mix two installations.
    pub fn start(bytes: AttachmentByteStore) -> Result<Self, ServiceError> {
        Self::start_with(move || std::future::ready(Some(bytes.clone())))
    }

    pub fn start_hosted<F, Resolve>(resolve: F) -> Result<Self, ServiceError>
    where
        F: Fn() -> Resolve + Send + Sync + 'static,
        Resolve: Future<Output = Result<S3ChatUploads, S3UploadError>> + Send,
    {
        Self::start_with(move || {
            let selection = resolve();
            async move {
                tokio::time::timeout(CONNECTION_DEADLINE, selection)
                    .await
                    .ok()?
                    .ok()
                    .map(AttachmentByteStore::S3)
            }
        })
    }

    fn start_with<F, Work>(select: F) -> Result<Self, ServiceError>
    where
        F: Fn() -> Work + Send + Sync + 'static,
        Work: Future<Output = Option<AttachmentByteStore>> + Send,
    {
        let handle = tokio::runtime::Handle::try_current().map_err(ServiceError::infrastructure)?;
        let (stop, stopped) = watch::channel(false);
        let (updates, reports) = watch::channel(None);
        let task = handle.spawn(async move {
            run(stopped, CADENCE, || async {
                let Some(bytes) = select().await else {
                    updates.send_replace(Some(AttachmentRetirementReport::default()));
                    return;
                };
                let metadata = match &bytes {
                    AttachmentByteStore::Filesystem(store) => store.metadata(),
                    AttachmentByteStore::S3(store) => store.metadata(),
                };
                let expired_pregrant_uploads = if matches!(&bytes, AttachmentByteStore::S3(_)) {
                    metadata.expire_unissued_s3_uploads(BATCH).await.ok()
                } else {
                    Some(0)
                };
                let expired_pregrant_previews = if matches!(&bytes, AttachmentByteStore::S3(_)) {
                    metadata.expire_unissued_s3_previews(BATCH).await.ok()
                } else {
                    Some(0)
                };
                let expired_settled_uploads = match &bytes {
                    AttachmentByteStore::S3(_) => metadata
                        .expire_settled_unfinished_s3_uploads(BATCH)
                        .await
                        .ok(),
                    AttachmentByteStore::Filesystem(_) => metadata
                        .expire_unfinished_filesystem_uploads(BATCH)
                        .await
                        .ok(),
                };
                let expired_uploads = metadata.expire_completed_chat_uploads(BATCH).await.ok();
                let expired_failed = metadata.expire_failed_attachment_bytes(BATCH).await.ok();
                let retired_delivered = metadata.retire_delivered_chat_uploads(BATCH).await.ok();
                let expired_failed_objects = expired_failed
                    .zip(retired_delivered)
                    .map(|(failed, delivered)| failed.saturating_add(delivered));
                let withdrawn_agent_sends = if matches!(&bytes, AttachmentByteStore::S3(_)) {
                    metadata
                        .retire_withdrawn_agent_attachment_sends(BATCH)
                        .await
                        .ok()
                } else {
                    Some(0)
                };
                let physically_deleted = match &bytes {
                    AttachmentByteStore::Filesystem(store) => store.retire_batch(BATCH).await.ok(),
                    AttachmentByteStore::S3(store) => store.retire_settled_batch(BATCH).await.ok(),
                };
                updates.send_replace(Some(AttachmentRetirementReport {
                    expired_pregrant_uploads,
                    expired_pregrant_previews,
                    expired_settled_uploads,
                    withdrawn_agent_sends,
                    expired_uploads,
                    expired_failed_objects,
                    physically_deleted,
                }));
            })
            .await;
        });
        Ok(Self {
            stop,
            reports,
            task: Some(task),
        })
    }

    pub fn reports(&self) -> watch::Receiver<Option<AttachmentRetirementReport>> {
        self.reports.clone()
    }

    pub fn close(&self) {
        self.stop.send_replace(true);
    }

    /// Stop admission and await the physical work already started. Keeping
    /// the handle in `self` also permits a later wait if this waiter drops.
    pub async fn finish(&mut self) -> Result<(), ServiceError> {
        self.close();
        if let Some(task) = self.task.as_mut() {
            let result = task.await;
            self.task = None;
            result.map_err(ServiceError::infrastructure)?;
        }
        Ok(())
    }
}

impl Drop for AttachmentRetirementWorker {
    fn drop(&mut self) {
        self.close();
    }
}

async fn run<F, Work>(mut stopped: watch::Receiver<bool>, cadence: Duration, mut sweep: F)
where
    F: FnMut() -> Work,
    Work: Future<Output = ()>,
{
    let mut ticks = tokio::time::interval(cadence);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            _ = stopped.changed() => break,
            _ = ticks.tick() => {}
        }
        if *stopped.borrow() {
            break;
        }
        // Do not select on stop while this batch owns deletion attempts.
        sweep().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use tokio::sync::Semaphore;

    #[tokio::test(start_paused = true)]
    async fn stopping_a_running_batch_drains_it_without_admitting_the_next()
    -> Result<(), Box<dyn std::error::Error>> {
        let (stop, stopped) = watch::channel(false);
        let ready = Arc::new(Semaphore::new(0));
        let release = Arc::new(Semaphore::new(0));
        let finished = Arc::new(AtomicUsize::new(0));
        let task = tokio::spawn(run(stopped, CADENCE, {
            let ready = ready.clone();
            let release = release.clone();
            let finished = finished.clone();
            move || {
                let release = release.clone();
                let finished = finished.clone();
                ready.add_permits(1);
                async move {
                    if let Ok(permit) = release.acquire().await {
                        permit.forget();
                        finished.fetch_add(1, Ordering::SeqCst);
                    }
                }
            }
        }));
        ready.acquire().await?.forget();
        stop.send_replace(true);
        tokio::time::advance(CADENCE * 3).await;
        assert!(!task.is_finished());
        release.add_permits(1);
        task.await?;
        assert_eq!(finished.load(Ordering::SeqCst), 1);
        assert_eq!(ready.available_permits(), 0);
        Ok(())
    }
}
