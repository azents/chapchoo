//! Process-local fan-out. Remote producers never supply authorization.
//! One Hub belongs to one installation, shared by all of its service clones.
use crate::Gap;
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    time::{Duration, Instant},
};
use tokio::sync::{broadcast, watch};

pub(super) const WRITE_LEASE: Duration = Duration::from_secs(3);
pub(super) const CAPACITY: usize = 256;

/// Internal routing identifiers only. A subscriber must reauthorize each hint
/// and translate it to a Client scope before it leaves the installation.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Change {
    Agent(String),
    Conversation(String),
    Computer(String),
    Connector(String),
    Account(String),
    Team(String),
    Catalog,
    Access,
    Reconcile,
}

impl fmt::Debug for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Change").finish_non_exhaustive()
    }
}

type Fanout = broadcast::Sender<Change>;
pub(super) type Live = Option<(Fanout, Instant)>;
pub(super) type Owner = watch::Sender<Live>;

#[derive(Debug, Clone)]
pub struct Hub {
    pub(super) publish: Fanout,
    pub(super) live: Option<watch::Receiver<Live>>,
}

impl Hub {
    pub fn memory() -> Self {
        Self {
            publish: broadcast::channel(CAPACITY).0,
            live: None,
        }
    }

    pub(super) fn distributed() -> (Self, Owner, broadcast::Receiver<Change>) {
        let (owner, live) = watch::channel(None);
        let (publish, queue) = broadcast::channel(CAPACITY);
        (
            Self {
                publish,
                live: Some(live),
            },
            owner,
            queue,
        )
    }

    /// Call only after the change is visible. Delivery failure cannot affect
    /// a committed outcome. Lag fences receivers instead of blocking writers.
    pub fn publish(&self, change: Change) {
        let _ = self.publish.send(change);
    }

    pub async fn ready(&self) -> Result<(), Gap> {
        if let Some(mut live) = self.live.clone() {
            live.wait_for(Option::is_some)
                .await
                .map_err(|_| Gap::Lost)?;
        }
        Ok(())
    }

    /// Stop accepting changes before peers can forget this writer. Readiness
    /// alone is insufficient when the connection stalls without closing.
    pub fn admit_write(&self) -> Result<(), Gap> {
        if let Some(owner) = &self.live {
            owner.has_changed().map_err(|_| Gap::Lost)?;
            let live = owner.borrow();
            let (_, ack) = live.as_ref().ok_or(Gap::Lost)?;
            if ack.elapsed() >= WRITE_LEASE {
                return Err(Gap::Expired);
            }
        }
        Ok(())
    }

    pub fn subscribe(&self) -> Result<Subscription, Gap> {
        let mut live = self.live.clone();
        let queue = match &mut live {
            None => self.publish.subscribe(),
            Some(owner) => {
                if owner.has_changed().is_err() {
                    return Err(Gap::Lost);
                }
                owner
                    .borrow_and_update()
                    .as_ref()
                    .ok_or(Gap::Lost)?
                    .0
                    .subscribe()
            }
        };
        Ok(Subscription {
            queue,
            live,
            failure: None,
        })
    }
}

#[derive(Debug)]
pub struct Subscription {
    queue: broadcast::Receiver<Change>,
    live: Option<watch::Receiver<Live>>,
    failure: Option<Gap>,
}

impl Subscription {
    /// An error is terminal. Re-subscribe and reconcile all active resources.
    pub async fn next(&mut self) -> Result<Change, Gap> {
        if let Some(cause) = self.failure {
            return Err(cause);
        }
        let result = tokio::select! {
            biased;
            () = retired(&mut self.live) => Err(Gap::Lost),
            result = self.queue.recv() => result.map_err(|err| match err {
                broadcast::error::RecvError::Closed => Gap::Lost,
                broadcast::error::RecvError::Lagged(_) => Gap::Overflow,
            }),
        };
        let result = match result {
            Ok(Change::Reconcile) => Err(Gap::Lost),
            other => other,
        };
        self.failure = result.as_ref().err().copied();
        result
    }
}

async fn retired(live: &mut Option<watch::Receiver<Live>>) {
    match live {
        None => std::future::pending().await,
        Some(owner) => {
            let _ = owner.changed().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn isolated_slow_readers_must_reconcile() -> Result<(), Gap> {
        let hub = Hub::memory();
        let other = Hub::memory();
        let mut slow = hub.subscribe()?;
        let mut fast = hub.subscribe()?;
        other.publish(Change::Catalog);
        for _ in 0..=CAPACITY {
            hub.publish(Change::Access);
            assert_eq!(fast.next().await?, Change::Access);
        }
        assert_eq!(slow.next().await, Err(Gap::Overflow));
        assert_eq!(slow.next().await, Err(Gap::Overflow));
        drop(hub);
        assert_eq!(fast.next().await, Err(Gap::Lost));
        Ok(())
    }

    #[tokio::test]
    async fn distributed_owner_replacement_discards_queued_hints() -> Result<(), Gap> {
        let (hub, owner, _queue) = Hub::distributed();
        assert!(hub.subscribe().is_err());
        assert_eq!(hub.admit_write(), Err(Gap::Lost));
        let (first, _) = broadcast::channel(2);
        owner.send_replace(Some((
            first.clone(),
            Instant::now() - Duration::from_secs(4),
        )));
        assert_eq!(hub.admit_write(), Err(Gap::Expired));
        owner.send_replace(Some((first.clone(), Instant::now())));
        let mut stale = hub.subscribe()?;
        let _ = first.send(Change::Catalog);
        owner.send_replace(None);
        assert!(hub.subscribe().is_err());
        owner.send_replace(Some((broadcast::channel(2).0, Instant::now())));
        assert_eq!(stale.next().await, Err(Gap::Lost));
        let mut current = hub.subscribe()?;
        drop(owner);
        assert_eq!(current.next().await, Err(Gap::Lost));
        assert!(hub.subscribe().is_err());
        Ok(())
    }
}
