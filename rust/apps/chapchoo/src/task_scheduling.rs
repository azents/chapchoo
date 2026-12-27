//! Bounded Control polling. Durable effects and arbitration belong to the Store.

use chapchoo_persistence::Store;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio_util::sync::CancellationToken;

const POLL: Duration = Duration::from_secs(1);
const DISCONTINUITY_MS: i64 = 30_000;
const BATCH: i64 = 32;

/// Run the task clock while this Control composition root accepts work.
pub async fn run(store: Store, admission: Arc<AtomicBool>, stop: CancellationToken) {
    let mut interval = tokio::time::interval(POLL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut observation_window = None;
    loop {
        tokio::select! {
            biased;
            () = stop.cancelled() => return,
            _ = interval.tick() => {}
        }
        if !admission.load(Ordering::Acquire) {
            continue;
        }
        let result = async {
            let now = store.agent_task_clock().await?;
            let since = observation_window
                .filter(|&(_, previous)| {
                    now >= previous && now.saturating_sub(previous) <= DISCONTINUITY_MS
                })
                .map_or(now, |(since, _)| since);
            store.resume_due_agent_tasks(BATCH).await?;
            for schedule in store.due_agent_task_schedules(BATCH).await? {
                if stop.is_cancelled() {
                    return Ok(None);
                }
                if store
                    .admit_agent_task_occurrence(&schedule, since)
                    .await
                    .is_err()
                {
                    // Continue serving unrelated schedules after a scoped conflict or
                    // a calendar occurrence which needs an explicit resolution.
                    tracing::warn!("Could not admit a due Agent task schedule");
                }
            }
            for reminder in store.ready_agent_task_reminders(BATCH).await? {
                if stop.is_cancelled() {
                    return Ok(None);
                }
                if store.publish_agent_task_reminder(&reminder).await.is_err() {
                    tracing::warn!("Could not publish an admitted Agent task reminder");
                }
            }
            store.maintain_agent_task_connections().await?;
            store.publish_due_agent_task_reports().await?;
            Ok::<_, chapchoo_persistence::StoreError>(Some((since, now)))
        }
        .await;
        match result {
            Ok(window) => observation_window = window,
            Err(_) => {
                tracing::warn!(
                    "Agent task schedule scan could not establish current database time or work"
                );
                observation_window = None;
            }
        }
    }
}
