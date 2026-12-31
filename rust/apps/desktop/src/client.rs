//! Credential-free discovery of the installation's published Client endpoint.

pub(crate) mod changes;
pub(crate) mod connections;
pub(crate) mod files;
pub(crate) mod github;
pub(crate) mod mac_host;
pub(crate) mod message_cache;
pub(crate) mod notifications;
pub(crate) mod operations;
mod registry;
pub(crate) mod tasks;

use std::{sync::Arc, time::Duration};

use chapchoo_protocol::accounts::{
    DomainReason, authentication_client::AuthenticationClient,
    team_management_client::TeamManagementClient,
};
use chapchoo_protocol::conversations::{
    CurrentCaptureRequest, OwnerMessagesRequest, connector_capture_client::ConnectorCaptureClient,
    conversations_client::ConversationsClient,
};
use chapchoo_protocol::{
    control::{
        ConnectorFrame, ConnectorKeyRequest,
        connector_authentication_client::ConnectorAuthenticationClient,
        connector_connection_client::ConnectorConnectionClient,
    },
    server_tools::{CatalogRequest, server_tools_client::ServerToolsClient},
};
use chapchoo_rpc::DOMAIN_REASON_METADATA;
use rustls_platform_verifier::BuilderVerifierExt;
use serde::{Deserialize, Serialize};
use tonic::{
    Code, Status,
    transport::{Channel, ClientTlsConfig, Endpoint},
};
use url::{Host, Url};

const DISCOVERY_PATH: &str = "api/client/connection";
const MAX_ADDRESS_BYTES: usize = 2048;
const MAX_DESCRIPTOR_BYTES: usize = 4096;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ValidationError {
    #[error("Enter a valid Chapchoo installation address.")]
    InvalidAddress,
    #[error("The installation requires HTTPS.")]
    SecureTransportRequired,
    #[error("The installation could not be reached.")]
    InstallationUnavailable,
    #[error("This installation does not advertise a supported Desktop Client.")]
    UnsupportedInstallation,
    #[error("The advertised Client API could not be reached or verified.")]
    ClientUnavailable,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Descriptor {
    product: String,
    version: u32,
    client_api_url: String,
    control_api_url: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VerifiedDestination {
    installation_address: String,
    client_api_url: String,
}

impl std::fmt::Debug for VerifiedDestination {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("VerifiedDestination")
            .finish_non_exhaustive()
    }
}

fn allows_loopback() -> bool {
    std::env::var_os("CHAPCHOO_DESKTOP_ALLOW_LOOPBACK_HTTP").is_some_and(|value| value == "1")
}

async fn verify_installation(
    address: &str,
    allow_loopback: bool,
) -> Result<VerifiedDestination, ValidationError> {
    let installation = canonical_installation(address.trim(), allow_loopback)?;
    let (api, _) = discover(&installation, allow_loopback).await?;
    let channel = client_channel(&api).await?;
    tokio::time::timeout(REQUEST_TIMEOUT, verify_client(channel))
        .await
        .map_err(|_| ValidationError::ClientUnavailable)??;
    Ok(VerifiedDestination {
        installation_address: installation.as_str().trim_end_matches('/').to_owned(),
        client_api_url: api.origin().ascii_serialization(),
    })
}

fn parse_address(address: &str) -> Result<Url, ValidationError> {
    if address.len() > MAX_ADDRESS_BYTES
        || address.contains(['\\', '?', '#'])
        || address.chars().any(char::is_control)
        || !address.contains("://")
    {
        return Err(ValidationError::InvalidAddress);
    }
    let url = Url::parse(address).map_err(|_| ValidationError::InvalidAddress)?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(ValidationError::InvalidAddress);
    }
    Ok(url)
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain("localhost")) => true,
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    }
}

fn canonical_installation(address: &str, allow_loopback: bool) -> Result<Url, ValidationError> {
    let mut url = parse_address(address)?;
    if url.scheme() == "http" && !(allow_loopback && is_loopback(&url)) {
        return Err(ValidationError::SecureTransportRequired);
    }
    let mount = url.path();
    if mount.contains("//") || mount.contains([';', '%']) {
        return Err(ValidationError::InvalidAddress);
    }
    if !mount.ends_with('/') {
        url.set_path(&format!("{mount}/"));
    }
    Ok(url)
}

fn descriptor_origin(
    advertised: &str,
    installation: &Url,
    allow_loopback: bool,
) -> Result<Url, ValidationError> {
    let api = parse_address(advertised).map_err(|_| ValidationError::UnsupportedInstallation)?;
    let secure = installation.scheme() == "https" && api.scheme() == "https";
    let local = allow_loopback
        && installation.scheme() == "http"
        && api.scheme() == "http"
        && is_loopback(installation)
        && is_loopback(&api);
    if api.path() != "/" || !(secure || local) {
        return Err(ValidationError::UnsupportedInstallation);
    }
    Ok(api)
}

fn discovery_client(installation: &Url) -> Result<reqwest::Client, ValidationError> {
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| ValidationError::InstallationUnavailable)?
    .with_platform_verifier()
    .map_err(|_| ValidationError::InstallationUnavailable)?
    .with_no_client_auth();
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT);
    let client = if installation.scheme() == "http" {
        client.no_proxy()
    } else {
        client.https_only(true)
    };
    client
        .build()
        .map_err(|_| ValidationError::InstallationUnavailable)
}

async fn discover(
    installation: &Url,
    allow_loopback: bool,
) -> Result<(Url, Option<Url>), ValidationError> {
    let endpoint = installation
        .join(DISCOVERY_PATH)
        .map_err(|_| ValidationError::InvalidAddress)?;
    let mut response = discovery_client(installation)?
        .get(endpoint)
        .send()
        .await
        .map_err(|_| ValidationError::InstallationUnavailable)?;
    let json = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
    if !response.status().is_success() || !json {
        return Err(ValidationError::UnsupportedInstallation);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| ValidationError::InstallationUnavailable)?
    {
        if chunk.len() > MAX_DESCRIPTOR_BYTES - body.len() {
            return Err(ValidationError::UnsupportedInstallation);
        }
        body.extend_from_slice(&chunk);
    }
    let descriptor: Descriptor =
        serde_json::from_slice(&body).map_err(|_| ValidationError::UnsupportedInstallation)?;
    if descriptor.product != "chapchoo" || descriptor.version != 1 {
        return Err(ValidationError::UnsupportedInstallation);
    }
    let client = descriptor_origin(&descriptor.client_api_url, installation, allow_loopback)?;
    let control = descriptor
        .control_api_url
        .and_then(|advertised| descriptor_origin(&advertised, installation, allow_loopback).ok());
    Ok((client, control))
}

async fn control_channel(
    installation_address: &str,
    expected_client_origin: &str,
) -> Result<Option<Channel>, ValidationError> {
    let local = allows_loopback();
    let installation = canonical_installation(installation_address, local)?;
    let (client, control) = discover(&installation, local).await?;
    if client.origin().ascii_serialization() != expected_client_origin {
        return Err(ValidationError::ClientUnavailable);
    }
    let Some(control) = control else {
        return Ok(None);
    };
    let channel = client_channel(&control).await?;
    let verified = tokio::time::timeout(REQUEST_TIMEOUT, verify_control(channel.clone()))
        .await
        .unwrap_or(false);
    Ok(verified.then_some(channel))
}

async fn verify_control(channel: Channel) -> bool {
    let mut authentication = ConnectorAuthenticationClient::new(channel.clone());
    let mut connection = ConnectorConnectionClient::new(channel.clone());
    let mut capture = ConnectorCaptureClient::new(channel.clone());
    let mut tools = ServerToolsClient::new(channel);
    let (exchange, open, state, catalog) = tokio::join!(
        authentication.exchange(ConnectorKeyRequest::default()),
        connection.open(tokio_stream::empty::<ConnectorFrame>()),
        capture.current(CurrentCaptureRequest::default()),
        tools.catalog(CatalogRequest::default()),
    );
    [exchange.err(), open.err(), state.err(), catalog.err()]
        .iter()
        .all(|result| result.as_ref().is_some_and(is_client_rejection))
}

async fn client_channel(api: &Url) -> Result<Channel, ValidationError> {
    let mut endpoint = Endpoint::from_shared(api.origin().ascii_serialization())
        .map_err(|_| ValidationError::ClientUnavailable)?
        .connect_timeout(CONNECT_TIMEOUT);
    if api.scheme() == "https" {
        endpoint = endpoint
            .tls_config(ClientTlsConfig::new().with_native_roots())
            .map_err(|_| ValidationError::ClientUnavailable)?;
    }
    endpoint
        .connect()
        .await
        .map_err(|_| ValidationError::ClientUnavailable)
}

fn is_client_rejection(status: &Status) -> bool {
    status.code() == Code::Unauthenticated
        && status
            .metadata()
            .get(DOMAIN_REASON_METADATA)
            .is_some_and(|value| value == DomainReason::InvalidSession.as_str_name())
}

async fn verify_client(channel: Channel) -> Result<(), ValidationError> {
    let mut authentication = AuthenticationClient::new(channel.clone());
    let mut teams = TeamManagementClient::new(channel.clone());
    let mut conversations = ConversationsClient::new(channel);
    let (methods, workspace, messages) = tokio::join!(
        authentication.methods(()),
        teams.list_teams(()),
        conversations.read_message_page(OwnerMessagesRequest::default()),
    );
    let methods = methods.map_err(|_| ValidationError::ClientUnavailable)?;
    if !methods.into_inner().password
        || !workspace.as_ref().is_err_and(is_client_rejection)
        || !messages.as_ref().is_err_and(is_client_rejection)
    {
        return Err(ValidationError::ClientUnavailable);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_distinct_mounts_and_requires_intentional_loopback() -> Result<(), ValidationError> {
        assert_eq!(
            canonical_installation("https://SERVER.example.invalid:443/chapchoo", false)?.as_str(),
            "https://server.example.invalid/chapchoo/"
        );
        assert_eq!(
            canonical_installation("http://127.0.0.1:3003", false),
            Err(ValidationError::SecureTransportRequired)
        );
        assert_eq!(
            canonical_installation("http://[::1]:3003", true)?.as_str(),
            "http://[::1]:3003/"
        );
        assert_eq!(
            canonical_installation("http://server.example.invalid", true),
            Err(ValidationError::SecureTransportRequired)
        );
        for invalid in [
            "https://person@example.invalid",
            "https://server.example.invalid/a//b",
            "https://server.example.invalid/#",
            "https://server.example.invalid/?",
        ] {
            assert_eq!(
                canonical_installation(invalid, true),
                Err(ValidationError::InvalidAddress)
            );
        }
        Ok(())
    }

    #[test]
    fn rejects_downgrades_and_non_origin_destinations() -> Result<(), ValidationError> {
        let installation = canonical_installation("https://server.example.invalid", true)?;
        assert_eq!(
            descriptor_origin("https://api.example.invalid", &installation, false)?.as_str(),
            "https://api.example.invalid/"
        );
        for invalid in [
            "https://api.example.invalid/path",
            "http://127.0.0.1:50051",
            "https://user@api.example.invalid",
        ] {
            assert_eq!(
                descriptor_origin(invalid, &installation, true),
                Err(ValidationError::UnsupportedInstallation)
            );
        }
        Ok(())
    }

    #[test]
    fn requires_the_chapchoo_client_workspace_rejection() {
        assert!(!is_client_rejection(&Status::unimplemented(
            "Missing route"
        )));
        assert!(!is_client_rejection(&Status::unauthenticated("Upstream")));
        let mut expected = Status::unauthenticated("Sign in");
        expected.metadata_mut().insert(
            DOMAIN_REASON_METADATA,
            tonic::metadata::MetadataValue::from_static(DomainReason::InvalidSession.as_str_name()),
        );
        assert!(is_client_rejection(&expected));
    }
}
