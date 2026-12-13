//! Installation-scoped health of a live change subscription.
//!
//! Subscribe first, then enumerate live writer epochs before reading application
//! data. A writer announces sequence zero before its first mutation. All hints
//! and heartbeats share one ordered counter per epoch. A failed publish retires
//! the epoch (no further beats). A gap invalidates the whole subscription.
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// A fresh random identifier for each producer start or connection replacement.
pub type Epoch = [u8; 16];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gap {
    Lost,
    Expired,
    Sequence,
    Overflow,
}

#[derive(Debug)]
struct Writer {
    seen: Instant,
    sequence: Option<u64>,
}

/// A single registration. Recovery always creates a new instance and refreshes
/// active scopes. It cannot mark a failed registration healthy again.
#[derive(Debug)]
pub struct Continuity {
    writers: BTreeMap<Epoch, Writer>,
    interval: Duration,
    limit: usize,
    failure: Option<Gap>,
}

impl Continuity {
    /// Called after the subscription acknowledgement with the live presence
    /// snapshot. Drain queued events through `observe` until `ready` before
    /// taking the first authoritative snapshot.
    pub fn subscribed(
        now: Instant,
        interval: Duration,
        limit: usize,
        live: impl IntoIterator<Item = Epoch>,
    ) -> Result<Self, Gap> {
        let mut health = Self {
            writers: BTreeMap::new(),
            interval,
            limit,
            failure: None,
        };
        for id in live {
            health.insert(id, now)?;
        }
        Ok(health)
    }

    fn insert(&mut self, id: Epoch, now: Instant) -> Result<(), Gap> {
        if self.writers.len() >= self.limit {
            return Err(self.invalidate(Gap::Overflow));
        }
        self.writers.insert(
            id,
            Writer {
                seen: now,
                sequence: None,
            },
        );
        Ok(())
    }

    /// A discovered producer may already be mid-sequence. Its first event
    /// anchors the counter. The initial read must cover everything before it.
    pub fn ready(&mut self, now: Instant) -> Result<bool, Gap> {
        self.check(now)?;
        Ok(self.writers.values().all(|w| w.sequence.is_some()))
    }

    /// Called even when idle. Do not let a late heartbeat mask an expired writer.
    pub fn check(&mut self, now: Instant) -> Result<(), Gap> {
        if let Some(gap) = self.failure {
            return Err(gap);
        }
        if self
            .writers
            .values()
            .any(|w| now.duration_since(w.seen) >= self.interval)
        {
            return Err(self.invalidate(Gap::Expired));
        }
        Ok(())
    }

    pub fn observe(&mut self, now: Instant, id: Epoch, sequence: u64) -> Result<(), Gap> {
        self.check(now)?;
        if !self.writers.contains_key(&id) {
            if sequence != 0 {
                return Err(self.invalidate(Gap::Sequence));
            }
            self.insert(id, now)?;
        }
        let Some(writer) = self.writers.get_mut(&id) else {
            return Err(self.invalidate(Gap::Lost));
        };
        if writer
            .sequence
            .is_some_and(|prev| prev.checked_add(1) != Some(sequence))
        {
            return Err(self.invalidate(Gap::Sequence));
        }
        writer.sequence = Some(sequence);
        writer.seen = now;
        Ok(())
    }

    /// Socket loss, failed publication or queue overflow also fence idle readers.
    pub fn invalidate(&mut self, gap: Gap) -> Gap {
        *self.failure.get_or_insert(gap)
    }
}

/// Single-flight reconciliation for one active scope. Drop this owner and its
/// reads together on a gap. Changes during a read coalesce into one more pass.
#[derive(Debug, Default)]
pub struct Refresh {
    reading: bool,
    pending: bool,
}

impl Refresh {
    /// Request the initial snapshot after readiness or a later affected read.
    /// Returns true when the caller should start a read now.
    pub fn request(&mut self) -> bool {
        self.pending = self.reading;
        self.reading = true;
        !self.pending
    }

    /// Returns true when another pass must start immediately.
    pub fn finished(&mut self) -> bool {
        self.reading = std::mem::take(&mut self.pending);
        self.reading
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TTL: Duration = Duration::from_secs(3);
    const FIRST: Epoch = [1; 16];
    const SECOND: Epoch = [2; 16];

    #[test]
    fn replacement_does_not_mask_loss_before_first_change() -> Result<(), Gap> {
        let t = Instant::now();
        let mut health = Continuity::subscribed(t, TTL, 2, [])?;
        health.observe(t, FIRST, 0)?;
        health.observe(t + TTL / 2, SECOND, 0)?;
        assert_eq!(health.observe(t + TTL, SECOND, 1), Err(Gap::Expired));
        assert_eq!(health.observe(t + TTL, FIRST, 1), Err(Gap::Expired));
        Ok(())
    }

    #[test]
    fn setup_race_uses_queued_hints_and_coalesces_during_read() -> Result<(), Gap> {
        let t = Instant::now();
        let mut health = Continuity::subscribed(t, TTL, 2, [FIRST])?;
        assert!(!health.ready(t)?);
        // Even if the first hint was missed, the next heartbeat must precede
        // the initial read. From this point every gap is detectable.
        health.observe(t, FIRST, 97)?;
        assert!(health.ready(t)?);
        let mut scope = Refresh::default();
        assert!(scope.request());
        for seq in 98..101 {
            health.observe(t, FIRST, seq)?;
            assert!(!scope.request());
        }
        assert!(scope.finished());
        assert!(!scope.finished());
        assert_eq!(health.observe(t, FIRST, 102), Err(Gap::Sequence));
        assert_eq!(health.check(t), Err(Gap::Sequence));
        Ok(())
    }

    #[test]
    fn overflow_disconnect_and_missing_start_require_new_readiness() -> Result<(), Gap> {
        let t = Instant::now();
        for cause in [Gap::Overflow, Gap::Lost] {
            let mut health = Continuity::subscribed(t, TTL, 1, [FIRST])?;
            health.invalidate(cause);
            assert_eq!(health.check(t), Err(cause));
        }
        let mut health = Continuity::subscribed(t, TTL, 1, [FIRST])?;
        assert_eq!(health.observe(t, SECOND, 0), Err(Gap::Overflow));
        let mut health = Continuity::subscribed(t, TTL, 1, [])?;
        assert_eq!(health.observe(t, SECOND, 1), Err(Gap::Sequence));
        Ok(())
    }
}

mod hub;
mod redis;
pub use hub::{Change, Hub, Subscription};
