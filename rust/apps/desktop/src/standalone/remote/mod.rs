pub(super) mod client;
mod lifecycle;
mod push;
mod storage;
use super::{DesktopError, DesktopResult, DesktopState, execution::Host};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use lifecycle::{OFFICIAL, Service};
use prost::Message;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{Manager, State};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub(super) struct Remote {
    slot: Mutex<Option<Running>>,
    changed: tokio::sync::Notify,
}
struct Running {
    service: Service,
    stop: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}
impl Running {
    async fn close(self) {
        self.stop.cancel();
        let _ = self.task.await;
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct View {
    address: String,
    enabled: bool,
    configured: bool,
    expires: Option<u64>,
    devices: Vec<(String, String)>,
    invitation: Option<Code>,
    comparison: Option<(String, String)>,
}
#[derive(Serialize)]
struct Code {
    id: String,
    url: String,
    width: usize,
    bits: Vec<bool>,
    expires: u64,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Action {
    Read,
    Pair { address: String },
    Allow { id: String },
    Cancel { id: String },
    Enable { enabled: bool },
    Remove { id: String },
    Reconnect,
}

pub(super) fn pairing_url(invitation: &chapchoo_protocol::relay::Invitation) -> String {
    format!(
        "chapchoo://pair/v1/{}",
        B64.encode(invitation.encode_to_vec())
    )
}

fn snapshot(address: String, service: Option<&Service>) -> DesktopResult<View> {
    let mut view = View {
        configured: address != OFFICIAL || lifecycle::official().is_some(),
        address,
        enabled: false,
        expires: None,
        devices: vec![],
        invitation: None,
        comparison: None,
    };
    if let Some(service) = service {
        let state = &service.registry;
        let devices = state.devices().map_err(|_| DesktopError::Unavailable)?;
        view.enabled = devices.enabled;
        view.devices = devices
            .phones
            .into_iter()
            .filter(|d| !d.removed)
            .map(|d| (B64.encode(d.registration), d.name))
            .collect();
        view.expires = service.expires();
        view.comparison = state.comparison().map_err(|_| DesktopError::Unavailable)?;
        if let Some(invitation) = state.invitation().map_err(|_| DesktopError::Unavailable)? {
            let value = pairing_url(&invitation);
            let code = QrCode::new(value.as_bytes()).map_err(|_| DesktopError::InvalidInput)?;
            view.invitation = Some(Code {
                id: B64.encode(&invitation.lane),
                url: value,
                width: code.width(),
                bits: code
                    .to_colors()
                    .into_iter()
                    .map(|c| c == qrcode::Color::Dark)
                    .collect(),
                expires: invitation.expires_at,
            });
        }
    }
    Ok(view)
}
fn decode(id: String) -> DesktopResult<[u8; 32]> {
    B64.decode(id)
        .map_err(|_| DesktopError::InvalidInput)?
        .try_into()
        .map_err(|_| DesktopError::InvalidInput)
}
fn address_path(state: &DesktopState) -> PathBuf {
    state.path.join("remote-address.json")
}
pub(super) fn restore(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<DesktopState>();
        let remote = app.state::<Remote>();
        let mut delay = 1;
        loop {
            let changed = remote.changed.notified();
            let active = if state.path.join("remote-devices.json").exists() {
                match apply(&app, &state, Action::Read).await {
                    Ok(_) => {
                        delay = 1;
                        remote
                            .slot
                            .lock()
                            .await
                            .as_ref()
                            .map(|r| r.service.host.unavailable.clone())
                    }
                    Err(_) => {
                        tokio::select! {
                            ()=state.closing.cancelled()=>break,
                            ()=changed=>{},
                            ()=tokio::time::sleep(std::time::Duration::from_secs(delay))=>{}
                        }
                        delay = (delay * 2).min(60);
                        continue;
                    }
                }
            } else {
                None
            };
            tokio::select! {
                ()=state.closing.cancelled()=>break,
                ()=changed=>{},
                ()=async {
                    if let Some(health) = active {
                        health.cancelled().await;
                    } else { std::future::pending::<()>().await; }
                }=>{}
            }
        }
    });
}
pub(super) async fn shutdown(app: &tauri::AppHandle) {
    if let Some(running) = app.state::<Remote>().slot.lock().await.take() {
        running.close().await;
    }
}

#[tauri::command]
pub(super) async fn desktop_remote(
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
    request: Action,
) -> DesktopResult<View> {
    apply(&app, &state, request).await
}
async fn apply(
    app: &tauri::AppHandle,
    state: &DesktopState,
    request: Action,
) -> DesktopResult<View> {
    let remote = app.state::<Remote>();
    let mut slot = remote.slot.lock().await;
    if state.closing.is_cancelled() {
        return Err(DesktopError::Unavailable);
    }
    let saved =
        storage::read::<String>(&address_path(state))?.unwrap_or_else(|| OFFICIAL.to_owned());
    let address = match &request {
        Action::Pair { address } => {
            let url = url::Url::parse(address.trim()).map_err(|_| DesktopError::InvalidInput)?;
            let normalized = url.as_str().trim_end_matches('/').to_owned();
            lifecycle::channel(&normalized)?;
            if normalized == OFFICIAL && lifecycle::official().is_none() {
                return Err(DesktopError::Unavailable);
            }
            if normalized != saved
                && slot
                    .as_ref()
                    .is_some_and(|r| r.service.registry.devices().is_ok_and(|d| d.enabled))
            {
                return Err(DesktopError::Conflict);
            }
            normalized
        }
        _ => saved.clone(),
    };
    if matches!(request, Action::Read)
        && slot.is_none()
        && !state.path.join("remote-devices.json").exists()
    {
        return snapshot(address, None);
    }
    if slot.is_none()
        || matches!(request, Action::Reconnect)
        || slot.as_ref().is_some_and(|r| {
            r.service.address != address || r.service.host.check().is_err() || r.task.is_finished()
        })
    {
        let host = state.host().await?;
        let owner = host.clone();
        let (identity, registry) = tokio::task::spawn_blocking(move || storage::open(&owner))
            .await
            .map_err(|_| DesktopError::Storage)??;
        let mut service = Service::new(identity, registry, host, address.clone());
        if let Some(previous) = slot.take() {
            previous.close().await
        }
        if saved != address {
            storage::write(&address_path(state), &address)?;
        }
        let stop = state.closing.child_token();
        let task = service.start(app.clone(), stop.clone())?;
        *slot = Some(Running {
            service,
            stop,
            task,
        });
    }
    let service = &slot.as_ref().ok_or(DesktopError::Unavailable)?.service;
    let registry = &service.registry;
    let notify = !matches!(request, Action::Read);
    match request {
        Action::Read | Action::Reconnect => Ok(()),
        Action::Pair { .. } => registry.invite(address.clone()).map(|_| ()),
        Action::Allow { id } => registry.approve(&decode(id)?),
        Action::Cancel { id } => registry.cancel(&decode(id)?),
        Action::Enable { enabled } => registry.enable(enabled),
        Action::Remove { id } => registry.remove(decode(id)?),
    }
    .map_err(|_| DesktopError::Unavailable)?;
    if notify {
        remote.changed.notify_one();
    }
    snapshot(address, Some(service))
}
