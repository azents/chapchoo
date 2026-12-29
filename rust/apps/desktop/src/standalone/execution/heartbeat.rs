use super::{DomainReason, now};
use std::{io::Write, path::Path, time::Duration};

/// The registration always expires on database time. This only chooses when
/// to ask SQLite again. After expiry it can only grant a fresh registration.
pub(super) fn retry_delay(reason: DomainReason, remaining_ms: i64) -> Option<Duration> {
    if reason != DomainReason::Internal {
        return None;
    }
    Some(Duration::from_millis(
        if !(1..=2_000).contains(&remaining_ms) {
            1_000
        } else {
            250
        },
    ))
}

#[derive(Default)]
pub(super) struct Observation {
    pub(super) late: Duration,
    pub(super) transaction: Duration,
    pub(super) retries: u32,
}

impl Observation {
    // Finder launches have no reliable stderr. Keep only the latest failure
    // timing in the private cache, without request, account or session data.
    pub(super) fn record(&self, cache: &Path, reason: &'static str, expires_at: i64) {
        let write = || -> std::io::Result<()> {
            let mut report = tempfile::NamedTempFile::new_in(cache)?;
            writeln!(
                report,
                "observed_at_ms={} reason={reason} expires_at_ms={expires_at} max_timer_delay_ms={} max_renewal_ms={} transient_errors={}",
                now().unwrap_or_default(),
                self.late.as_millis(),
                self.transaction.as_millis(),
                self.retries
            )?;
            report.persist(cache.join("last-control-loss.txt"))?;
            Ok(())
        };
        if write().is_err() {
            tracing::warn!("Could not save Desktop Control renewal diagnostics");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_transient_failures_retry_across_expiry() {
        assert_eq!(
            retry_delay(DomainReason::Internal, 36_000),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            retry_delay(DomainReason::Internal, 0),
            Some(Duration::from_secs(1))
        );
        assert_eq!(retry_delay(DomainReason::InvalidTransition, 36_000), None);
    }
}
