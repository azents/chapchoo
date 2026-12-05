//! Fence the synchronous native publication against withdrawal of its route.
use super::*;
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct ContinuationRoute(Arc<Mutex<bool>>, Option<PublicationWindow>);
#[derive(Debug, Clone)]
struct PublicationWindow {
    expires: tokio::time::Instant,
    withdrawn: CancellationToken,
}
#[derive(Debug)]
pub struct ContinuationRouteLease(ContinuationRoute);

impl ContinuationRouteLease {
    pub fn open() -> Self {
        Self(ContinuationRoute(Arc::new(Mutex::new(true)), None))
    }
    pub fn route(&self) -> ContinuationRoute {
        self.0.clone()
    }
}
impl Drop for ContinuationRouteLease {
    fn drop(&mut self) {
        if let Ok(mut open) = self.0.0.lock() {
            *open = false;
        }
    }
}
impl ContinuationRoute {
    /// Narrow an admitted route for a single bounded attachment attempt.
    pub fn for_attachment(
        &self,
        expires: tokio::time::Instant,
        withdrawn: CancellationToken,
    ) -> Self {
        Self(
            self.0.clone(),
            Some(PublicationWindow { expires, withdrawn }),
        )
    }

    /// Two observations belong to the same admitted connection lifetime.
    pub fn same_generation(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn is_open(&self) -> bool {
        self.0
            .lock()
            .is_ok_and(|open| *open && self.within_window())
    }

    fn within_window(&self) -> bool {
        self.1.as_ref().is_none_or(|window| {
            !window.withdrawn.is_cancelled() && tokio::time::Instant::now() < window.expires
        })
    }
    pub(super) fn publish<T>(
        &self,
        publish: impl FnOnce() -> Result<T, Error>,
    ) -> Result<T, Error> {
        let open = self.0.lock().map_err(|_| Error::Protocol)?;
        if !*open || !self.within_window() {
            return Err(Error::NotAdmitted);
        }
        publish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_window_fences_publication_without_closing_the_parent() -> Result<(), Error> {
        use tokio::time::Instant;
        let lease = ContinuationRouteLease::open();
        let parent = lease.route();
        let cancelled = CancellationToken::new();
        let child =
            parent.for_attachment(Instant::now() + Duration::from_secs(60), cancelled.clone());
        child.publish(|| Ok(()))?;
        cancelled.cancel();
        assert!(matches!(child.publish(|| Ok(())), Err(Error::NotAdmitted)));
        let expired = parent.for_attachment(Instant::now(), CancellationToken::new());
        assert!(matches!(
            expired.publish(|| Ok(())),
            Err(Error::NotAdmitted)
        ));
        parent.publish(|| Ok(()))?;
        let current = parent.for_attachment(
            Instant::now() + Duration::from_secs(60),
            CancellationToken::new(),
        );
        drop(lease);
        assert!(matches!(
            current.publish(|| Ok(())),
            Err(Error::NotAdmitted)
        ));
        Ok(())
    }

    #[test]
    fn replacing_route_does_not_reopen_an_old_publication() -> Result<(), Error> {
        let first = ContinuationRouteLease::open();
        let old = first.route();
        drop(first);
        let second = ContinuationRouteLease::open();
        let calls = std::cell::Cell::new(0);
        let publish = || {
            calls.set(calls.get() + 1);
            Ok(())
        };
        assert!(matches!(old.publish(publish), Err(Error::NotAdmitted)));
        second.route().publish(publish)?;
        assert_eq!(calls.get(), 1);
        Ok(())
    }
}
