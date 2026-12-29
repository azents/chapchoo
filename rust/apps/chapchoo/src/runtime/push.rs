use super::push_gateway::Gateway;
use crate::AppError;
use chapchoo_crypto::{BearerSecret, ExternalSecret};
use chapchoo_service::{
    ApplePushConfig, ApplePushEnvironment, ApplePushProvider, PushForwarder, PushProvider,
};
use std::{env, fs, net::SocketAddr, sync::Arc};

pub(super) struct PushRuntime {
    pub providers: Vec<Arc<dyn PushProvider>>,
    pub gateway: Option<Gateway>,
}

pub(super) fn enabled_override() -> Option<bool> {
    let value = env::var_os(chapchoo_persistence::PUSH_ENABLED_ENV)?;
    match value.to_str() {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => {
            tracing::warn!("Push disabled because CHAPCHOO_PUSH_ENABLED is invalid");
            Some(false)
        }
    }
}

pub(super) fn configured() -> PushRuntime {
    let mut providers: Vec<Arc<dyn PushProvider>> = Vec::new();
    let apple = publisher().unwrap_or_else(|_| {
        tracing::warn!("APNs disabled because its publishing configuration is invalid");
        None
    });
    if let Some(provider) = &apple {
        providers.push(provider.clone());
    }
    match forwarder() {
        Ok(Some(provider)) => providers.push(Arc::new(provider)),
        Ok(None) => {}
        Err(_) => tracing::warn!("Push forwarding disabled because its configuration is invalid"),
    }
    let gateway = gateway(apple).unwrap_or_else(|_| {
        tracing::warn!("Push gateway disabled because its configuration is invalid");
        None
    });
    PushRuntime { providers, gateway }
}

fn forwarder() -> Result<Option<PushForwarder>, AppError> {
    let Some(origin) = env::var_os("CHAPCHOO_PUSH_FORWARDER_ORIGIN") else {
        return Ok(None);
    };
    let origin = origin.to_str().ok_or("Invalid push origin")?.parse()?;
    let sender = read_secret("CHAPCHOO_PUSH_SENDER_SEED_FILE")?;
    let provider = PushForwarder::new(
        origin,
        required("CHAPCHOO_PUSH_FORWARDER_TOPIC")?,
        required("CHAPCHOO_PUSH_FORWARDER_ENVIRONMENT")?,
        &sender,
        read_bearer("CHAPCHOO_PUSH_FORWARDER_CREDENTIAL_FILE")?,
    )
    .map_err(|_| "Invalid push forwarder configuration")?;
    Ok(Some(provider))
}

fn gateway(publisher: Option<Arc<ApplePushProvider>>) -> Result<Option<Gateway>, AppError> {
    let Some(listen) = env::var_os("CHAPCHOO_PUSH_GATEWAY_LISTEN") else {
        return Ok(None);
    };
    let listen: SocketAddr = listen
        .to_str()
        .ok_or("Invalid push gateway listener")?
        .parse()?;
    // The operator's HTTPS proxy is the only public listener for this service.
    if !listen.ip().is_loopback() {
        return Err("The push gateway must listen on loopback behind an HTTPS proxy".into());
    }
    let sender = required("CHAPCHOO_PUSH_GATEWAY_SENDER")?;
    if !sender.starts_with("forwarder-")
        || sender.len() != 53
        || !sender
            .bytes()
            .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'-' | b'_'))
    {
        return Err("Invalid push gateway sender identity".into());
    }
    Ok(Some(Gateway {
        listen,
        sender,
        publisher: publisher.ok_or("The push gateway requires an APNs publisher")?,
        credential: read_bearer("CHAPCHOO_PUSH_GATEWAY_CREDENTIAL_FILE")?.digest(),
    }))
}

fn publisher() -> Result<Option<Arc<ApplePushProvider>>, AppError> {
    if env::var_os("CHAPCHOO_APNS_KEY_FILE").is_none() {
        return Ok(None);
    }
    let environment = match required("CHAPCHOO_APNS_ENVIRONMENT")?.as_str() {
        "development" => ApplePushEnvironment::Development,
        "production" => ApplePushEnvironment::Production,
        _ => return Err("Invalid APNs environment".into()),
    };
    let key = read_secret("CHAPCHOO_APNS_KEY_FILE")?;
    let sender = read_secret("CHAPCHOO_PUSH_SENDER_SEED_FILE")?;
    let provider = ApplePushProvider::new(ApplePushConfig {
        topic: &required("CHAPCHOO_APNS_TOPIC")?,
        team_id: &required("CHAPCHOO_APNS_TEAM_ID")?,
        key_id: &required("CHAPCHOO_APNS_KEY_ID")?,
        provider_key: &key,
        sender_seed: &sender,
        environment,
    })
    .map_err(|_| "Invalid APNs publisher configuration")?;
    Ok(Some(Arc::new(provider)))
}

fn read_secret(name: &'static str) -> Result<ExternalSecret, AppError> {
    let file = env::var_os(name).ok_or_else(|| format!("Missing push configuration {name}"))?;
    Ok(ExternalSecret::new(
        fs::read(file).map_err(|_| format!("Could not read {name}"))?,
    )?)
}

fn read_bearer(name: &'static str) -> Result<BearerSecret, AppError> {
    let secret = read_secret(name)?;
    let value = std::str::from_utf8(secret.expose())?;
    BearerSecret::parse(value.trim().to_owned())
        .map_err(|_| format!("Invalid push credential {name}").into())
}

fn required(name: &'static str) -> Result<String, AppError> {
    env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("Missing push configuration {name}").into())
}
