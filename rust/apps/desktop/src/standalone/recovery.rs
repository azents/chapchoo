use super::{DesktopError, DesktopResult, DesktopState, Host, Installation};
use std::{collections::BTreeSet, sync::Arc, time::Duration};

#[derive(Default)]
pub(super) struct Runtime {
    pub(super) current: Option<Arc<Host>>,
    reopen: BTreeSet<String>,
}

impl DesktopState {
    pub(crate) async fn host(&self) -> DesktopResult<Arc<Host>> {
        let mut runtime = self.runtime.clone().lock_owned().await;
        if self.closing.is_cancelled() {
            return Err(DesktopError::Unavailable);
        }
        if let Some(open) = &runtime.current
            && open.check().is_ok()
        {
            return Ok(open.clone());
        }
        let installation = self
            .installation
            .get_or_try_init(|| Installation::open(self.path.clone()))
            .await?
            .clone();
        let closing = self.closing.clone();
        let changed = self.changed.clone();
        // A disconnected caller must not interrupt the drain or lose the list of
        // open conversations. Quit waits for this same owned guard.
        tokio::spawn(async move {
            if let Some(expired) = runtime.current.take() {
                runtime.reopen.extend(expired.open_agents().await);
                expired.shutdown().await;
            }
            if closing.is_cancelled() {
                return Err(DesktopError::Unavailable);
            }
            let open = Arc::new(Host::open_installation(installation).await?);
            runtime.current = Some(open.clone());
            changed.notify_one();
            Ok(open)
        })
        .await
        .map_err(|_| DesktopError::Unavailable)?
    }

    pub(super) async fn supervise(&self) {
        // Do not open an installation or prompt for Keychain access on our own.
        tokio::select! {
            () = self.closing.cancelled() => return,
            () = self.changed.notified() => {}
        }
        let mut delay = 1;
        while !self.closing.is_cancelled() {
            if let Ok(host) = self.host().await {
                let agents = self.runtime.lock().await.reopen.clone();
                for agent in agents {
                    if self.closing.is_cancelled() || host.check().is_err() {
                        break;
                    }
                    let result = host.prepare_open_conversation(&agent).await;
                    let mut runtime = self.runtime.lock().await;
                    if !runtime
                        .current
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &host))
                    {
                        break;
                    }
                    match result {
                        Ok(()) | Err(DesktopError::NotFound) => {
                            runtime.reopen.remove(&agent);
                        }
                        Err(_) => tracing::warn!(
                            "Could not reopen desktop Connector after Control replacement"
                        ),
                    }
                }
                if self.runtime.lock().await.reopen.is_empty() {
                    delay = 1;
                    tokio::select! {
                        () = self.closing.cancelled() => break,
                        () = host.unavailable.cancelled() => {},
                        () = self.changed.notified() => {},
                    }
                    continue;
                }
            }
            tokio::select! {
                () = self.closing.cancelled() => break,
                () = self.changed.notified() => {},
                () = tokio::time::sleep(Duration::from_secs(delay)) => {}
            }
            delay = (delay * 2).min(30);
        }
    }
}
