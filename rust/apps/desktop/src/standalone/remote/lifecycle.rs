use super::{DesktopError, DesktopResult, Host, client::Client, storage};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use chapchoo_protocol::relay::Grant;
use chapchoo_relay::{
    grant::{Authority, Id, seconds},
    host,
    inner::Identity,
    pairing::Registry,
};
use prost::Message;
use std::{collections::HashMap, sync::Arc, time::Duration};
use tauri::Emitter;
use tokio::{
    sync::watch,
    task::{AbortHandle, JoinSet},
    time::sleep,
};
use tokio_util::sync::CancellationToken;
use tonic::transport::{Channel, ClientTlsConfig, Endpoint};

pub(super) const OFFICIAL: &str = "https://relay.chapchoo.com";

pub(super) fn channel(address: &str) -> DesktopResult<Channel> {
    let url = url::Url::parse(address).map_err(|_| DesktopError::InvalidInput)?;
    if url.scheme() != "https"
        || url.host().is_none()
        || url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err(DesktopError::InvalidInput);
    }
    let endpoint = Endpoint::from_shared(address.to_owned())
        .map_err(|_| DesktopError::InvalidInput)?
        .connect_timeout(Duration::from_secs(10))
        .http2_keep_alive_interval(Duration::from_secs(25))
        .keep_alive_timeout(Duration::from_secs(10))
        .keep_alive_while_idle(true)
        .tls_config(ClientTlsConfig::new().with_native_roots())
        .map_err(|_| DesktopError::Unavailable)?;
    Ok(endpoint.connect_lazy())
}

fn decode(value: Option<&str>) -> Option<Id> {
    B64.decode(value?).ok()?.try_into().ok()
}
pub(super) fn official() -> Option<Authority> {
    Some(Authority {
        issuer: decode(option_env!("CHAPCHOO_RELAY_VERIFY_KEY"))?,
        audience: decode(option_env!("CHAPCHOO_RELAY_AUDIENCE"))?,
    })
}
pub(super) struct Service {
    pub identity: Arc<Identity>,
    pub registry: Registry,
    pub host: Arc<Host>,
    pub address: String,
    pub grants: Option<watch::Receiver<Option<Grant>>>,
}
impl Service {
    pub fn new(
        identity: Arc<Identity>,
        registry: Registry,
        host: Arc<Host>,
        address: String,
    ) -> Self {
        Self {
            identity,
            registry,
            host,
            address,
            grants: None,
        }
    }
    pub fn expires(&self) -> Option<u64> {
        self.grants
            .as_ref()?
            .borrow()
            .as_ref()
            .map(|g| g.expires_at)
    }
    pub fn start(
        &mut self,
        app: tauri::AppHandle,
        stop: CancellationToken,
    ) -> DesktopResult<tokio::task::JoinHandle<()>> {
        let channel = channel(&self.address)?;
        let mut changes = self
            .registry
            .changes()
            .map_err(|_| DesktopError::Unavailable)?;
        let registry = self.registry.clone();
        let identity = self.identity.clone();
        let notifications = super::push::configured(&self.host.root, self.host.store.clone());
        let client = Client(self.host.clone(), notifications.clone());
        let mut workers = JoinSet::new();
        let notification_registry = registry.clone();
        workers.spawn(async move {
            let mut dispatch = tokio::time::interval(Duration::from_millis(500));
            let mut prune = tokio::time::interval(Duration::from_secs(60));
            loop {
                tokio::select! {
                    _ = dispatch.tick() => {
                        if notifications.dispatch_remote(|connection| {
                            let Some(id) = connection.strip_prefix("pairing/") else { return false };
                            notification_registry.devices().is_ok_and(|devices| {
                                devices.enabled && devices.phones.iter().any(|device| {
                                    !device.removed && device.registration.iter()
                                        .map(|byte| format!("{byte:02x}")).collect::<String>() == id
                                })
                            })
                        }).await.is_err() {
                            tracing::warn!("Could not dispatch paired phone notifications");
                        }
                    }
                    _ = prune.tick() => {
                        let _ = notifications.prune().await;
                    }
                }
            }
        });
        if self.address == OFFICIAL {
            let authority = official().ok_or(DesktopError::Unavailable)?;
            let issuer = self::channel("https://entitlements.chapchoo.com")?;
            let path = self.host.root.join("remote-grant.json");
            let cached = storage::grant(&path).filter(|g| {
                seconds().is_ok_and(|now| authority.verify(&identity.public, g, now).is_ok())
            });
            let (tx, mut rx) = watch::channel(cached);
            self.grants = Some(rx.clone());
            let key = identity.clone();
            workers.spawn(async move {
                let _ = host::refresh(issuer, &authority, key.signer(), tx).await;
            });
            let notify = app.clone();
            workers.spawn(async move {
                while rx.changed().await.is_ok() {
                    if let Some(grant) = rx.borrow_and_update().as_ref() {
                        let _ = storage::write(&path, &grant.encode_to_vec());
                    }
                    let _ = notify.emit("remote-state", ());
                }
            });
        }
        let grants = self.grants.clone();
        let unavailable = self.host.unavailable.clone();
        Ok(tokio::spawn(async move {
            let mut running = HashMap::<Id, AbortHandle>::new();
            loop {
                let Ok(devices) = registry.devices() else {
                    break;
                };
                let invitation = registry.invitation().ok().flatten();
                let mut wanted = Vec::<Id>::new();
                if devices.enabled {
                    wanted.extend(devices.phones.iter().map(|d| d.lane));
                }
                if let Some(invite) = &invitation
                    && let Ok(id) = invite.lane.as_slice().try_into()
                {
                    wanted.push(id);
                }
                running.retain(|id, handle| {
                    if wanted.contains(id) {
                        return true;
                    }
                    // Give the single-use approval response a chance to flush.
                    // The invitation lane never grants account access.
                    let handle = handle.clone();
                    workers.spawn(async move {
                        sleep(Duration::from_secs(3)).await;
                        handle.abort()
                    });
                    false
                });
                for lane in wanted {
                    running.entry(lane).or_insert_with(|| {
                        let (identity, registry, client, channel, grants) = (
                            identity.clone(),
                            registry.clone(),
                            client.clone(),
                            channel.clone(),
                            grants.clone(),
                        );
                        workers.spawn(async move {
                            let mut delay = 1;
                            loop {
                                let Ok(routes) = client.routes() else { break };
                                let start = tokio::time::Instant::now();
                                let _ = identity
                                    .serve(channel.clone(), &registry, lane, grants.clone(), routes)
                                    .await;
                                if start.elapsed() > Duration::from_secs(15) {
                                    delay = 1
                                }
                                sleep(Duration::from_secs(delay)).await;
                                delay = (delay * 2).min(15);
                            }
                        })
                    });
                }
                while workers.try_join_next().is_some() {}
                let _ = app.emit("remote-state", ());
                let expiry = async {
                    if let Some(invite) = invitation {
                        sleep(Duration::from_secs(
                            invite
                                .expires_at
                                .saturating_sub(seconds().unwrap_or_default()),
                        ))
                        .await;
                        let _ = registry.cancel(&invite.lane);
                    } else {
                        std::future::pending::<()>().await;
                    }
                };
                tokio::select! {
                    ()=stop.cancelled()=>break,
                    ()=unavailable.cancelled()=>break,
                    result=changes.changed()=>if result.is_err(){break},
                    ()=expiry=>{},
                }
            }
            workers.shutdown().await;
        }))
    }
}
