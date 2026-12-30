use super::{DesktopError, DesktopResult, DesktopState, Host, Installation};
use std::{collections::BTreeSet, sync::Arc, time::Duration};
use tauri::{AppHandle, Emitter};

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
            let cold = runtime.current.is_none();
            if let Some(expired) = runtime.current.take() {
                runtime.reopen.extend(expired.open_agents().await);
                expired.shutdown().await;
            }
            if closing.is_cancelled() {
                return Err(DesktopError::Unavailable);
            }
            let open = Arc::new(Host::open_installation(installation).await?);
            if cold {
                match open
                    .store
                    .interrupted_local_work(&open.owner, super::now()?)
                    .await
                {
                    Ok(agents) => runtime.reopen.extend(agents),
                    Err(_) => tracing::warn!("Could not inspect interrupted desktop conversations"),
                }
            }
            runtime.current = Some(open.clone());
            changed.notify_one();
            Ok(open)
        })
        .await
        .map_err(|_| DesktopError::Unavailable)?
    }

    pub(super) async fn supervise(&self, observe: impl Fn(&Host)) {
        // Do not open an installation or prompt for Keychain access on our own.
        tokio::select! {
            () = self.closing.cancelled() => return,
            () = self.changed.notified() => {}
        }
        let mut delay = 1;
        let mut observed = std::sync::Weak::<Host>::new();
        while !self.closing.is_cancelled() {
            if let Ok(host) = self.host().await {
                if observed.as_ptr() != Arc::as_ptr(&host) {
                    observed = Arc::downgrade(&host);
                    observe(&host);
                }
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
                        Err(_) => {
                            tracing::warn!("Could not reopen desktop Connector during recovery")
                        }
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

    pub(super) fn observe_local_changes(&self, app: AppHandle, host: &Host) {
        use chapchoo_changes::Change;
        let store = host.store.clone();
        let unavailable = host.unavailable.clone();
        let closing = self.closing.clone();
        std::mem::drop(tokio::spawn(async move {
            while !closing.is_cancelled() && !unavailable.is_cancelled() {
                let Ok(mut events) = store.changes().subscribe() else {
                    return;
                };
                let _ = app.emit("local-agent-change", ());
                let _ = app.emit("local-notification-change", ());
                loop {
                    let change = tokio::select! {
                        () = closing.cancelled() => return,
                        () = unavailable.cancelled() => return,
                        change = events.next() => change,
                    };
                    let Ok(change) = change else { break };
                    if matches!(change, Change::Agent(_) | Change::Reconcile) {
                        let _ = app.emit("local-agent-change", ());
                    }
                    if matches!(
                        change,
                        Change::Agent(_) | Change::Conversation(_) | Change::Reconcile
                    ) {
                        let _ = app.emit("local-notification-change", ());
                    }
                }
            }
        }));
    }
}
