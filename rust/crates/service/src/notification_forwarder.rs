//! Only configured publisher origins receive sealed notifications.
use crate::{
    AcceptanceTime, DomainReason, NotificationHandoff, NotificationResult, PushChoice,
    PushEnrollment, PushProvider, PushTransport, ServiceError, VerifiedPushEnrollment,
    notification_push::{PushSender, SealedNotification, digest},
};
use chapchoo_crypto::{BearerSecret, ExternalSecret};
use futures_util::future::BoxFuture;
use reqwest::{Client, StatusCode};
use rustls_platform_verifier::BuilderVerifierExt as _;
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};
use url::Url;

pub struct PushForwarder {
    http: Client,
    choice: PushChoice,
    origin: Url,
    credential: BearerSecret,
    sender: PushSender,
}

#[derive(Serialize, Deserialize)]
pub struct ForwarderEnrollment {
    pub choice: String,
    pub installation: String,
    pub topic: String,
    pub environment: String,
    pub token: String,
    pub recipient: String,
}

#[derive(Deserialize, Serialize)]
pub struct ForwarderReceipt {
    pub grant: String,
}

#[derive(Serialize, Deserialize)]
pub struct ForwarderBinding {
    pub choice: String,
    pub installation: String,
    pub recipient: String,
    pub grant: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ForwarderExpiry {
    pub expires_at: i64,
}

#[derive(Serialize, Deserialize)]
pub struct ForwarderDelivery {
    pub choice: String,
    pub grant: String,
    notification: SealedNotification,
}

impl ForwarderDelivery {
    pub fn recipient(&self) -> &str {
        self.notification.recipient_key_id()
    }

    pub fn valid_at(&self, now: i64) -> bool {
        self.notification.valid_at(now)
    }

    pub async fn publish(
        &self,
        publisher: &crate::ApplePushProvider,
        token: &str,
    ) -> crate::ApplePushOutcome {
        publisher.send_protected(token, &self.notification).await
    }
}

impl PushForwarder {
    pub fn new(
        origin: Url,
        application_id: String,
        environment: String,
        sender_seed: &ExternalSecret,
        credential: BearerSecret,
    ) -> Result<Self, ServiceError> {
        if origin.scheme() != "https"
            || origin.host_str().is_none()
            || origin.path() != "/"
            || !origin.username().is_empty()
            || origin.password().is_some()
            || origin.query().is_some()
            || origin.fragment().is_some()
            || application_id.is_empty()
            || !matches!(environment.as_str(), "development" | "production")
        {
            return Err(ServiceError::domain(DomainReason::InvalidInput));
        }
        let sender = PushSender::new(sender_seed)?;
        let sender_key = sender.public_key();
        let identity = format!("{origin}{application_id}/{environment}");
        let choice = PushChoice {
            id: format!("forwarder-{}", digest(identity.as_bytes(), &sender_key)),
            name: origin.host_str().unwrap_or_default().to_owned(),
            transport: PushTransport::Forwarder,
            application_id,
            environment,
            enrollment_origin: Some(origin.clone()),
            sender_key,
        };
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .and_then(|builder| builder.with_platform_verifier())
        .map_err(ServiceError::infrastructure)?
        .with_no_client_auth();
        let http = Client::builder()
            .tls_backend_preconfigured(tls)
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(2))
            .build()
            .map_err(ServiceError::infrastructure)?;
        Ok(Self {
            http,
            choice,
            origin,
            credential,
            sender,
        })
    }

    fn request(&self, path: &str) -> reqwest::RequestBuilder {
        let mut url = self.origin.clone();
        url.set_path(path);
        self.http.post(url).bearer_auth(self.credential.expose())
    }
}

impl PushProvider for PushForwarder {
    fn choice(&self) -> &PushChoice {
        &self.choice
    }

    fn enroll<'a>(
        &'a self,
        request: &'a PushEnrollment<'a>,
    ) -> BoxFuture<'a, Result<VerifiedPushEnrollment, ServiceError>> {
        Box::pin(async move {
            self.sender.validate_recipient(request.recipient_key)?;
            let grant = parse_grant(request.proof.expose())?;
            let binding = ForwarderBinding {
                choice: self.choice.id.clone(),
                installation: request.installation_id.to_owned(),
                recipient: digest(b"recipient", request.recipient_key),
                grant: grant.expose().to_owned(),
            };
            let mut response = self
                .request("/v1/push/bind")
                .json(&binding)
                .send()
                .await
                .map_err(ServiceError::infrastructure)?;
            if response.status() != StatusCode::OK {
                return Err(ServiceError::domain(DomainReason::InvalidProof));
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(ServiceError::infrastructure)?
            {
                if bytes.len() + chunk.len() > 256 {
                    return Err(ServiceError::domain(DomainReason::InvalidProof));
                }
                bytes.extend_from_slice(&chunk);
            }
            let receipt: ForwarderExpiry = serde_json::from_slice(&bytes)
                .map_err(|_| ServiceError::domain(DomainReason::InvalidProof))?;
            if receipt.expires_at <= AcceptanceTime::System.now()? {
                return Err(ServiceError::domain(DomainReason::InvalidProof));
            }
            Ok(VerifiedPushEnrollment {
                registration: ExternalSecret::new(request.proof.expose().to_vec())
                    .map_err(ServiceError::infrastructure)?,
                expires_at: receipt.expires_at,
            })
        })
    }

    fn deliver(&self, handoff: NotificationHandoff) -> BoxFuture<'_, NotificationResult> {
        Box::pin(async move {
            let Some(key) = handoff.target.envelope_key.as_deref() else {
                return NotificationResult::InvalidRegistration;
            };
            let Some(proof) = handoff.target.provider_registration.as_ref() else {
                return NotificationResult::InvalidRegistration;
            };
            let Ok(grant) = parse_grant(proof.expose()) else {
                return NotificationResult::InvalidRegistration;
            };
            let Ok(notification) = self.sender.envelope(&handoff, key) else {
                return NotificationResult::InvalidRegistration;
            };
            let body = ForwarderDelivery {
                choice: self.choice.id.clone(),
                grant: grant.expose().to_owned(),
                notification,
            };
            let result = self.request("/v1/push/deliver").json(&body).send().await;
            match result.map(|response| response.status()) {
                Ok(StatusCode::GONE) => NotificationResult::InvalidRegistration,
                Ok(StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE) => {
                    NotificationResult::RetryAfter(3_000)
                }
                _ => NotificationResult::Retire,
            }
        })
    }

    fn revoke<'a>(&'a self, proof: &'a ExternalSecret) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if let Ok(grant) = parse_grant(proof.expose()) {
                let _ = self
                    .request("/v1/push/revoke")
                    .json(&ForwarderReceipt {
                        grant: grant.expose().to_owned(),
                    })
                    .send()
                    .await;
            }
        })
    }
}

fn parse_grant(value: &[u8]) -> Result<BearerSecret, ServiceError> {
    let value =
        std::str::from_utf8(value).map_err(|_| ServiceError::domain(DomainReason::InvalidProof))?;
    BearerSecret::parse(value.to_owned())
        .map_err(|_| ServiceError::domain(DomainReason::InvalidProof))
}

impl std::fmt::Debug for PushForwarder {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PushForwarder")
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ForwarderEnrollment {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ForwarderEnrollment")
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ForwarderReceipt {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ForwarderReceipt")
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ForwarderBinding {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ForwarderBinding")
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ForwarderDelivery {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ForwarderDelivery")
            .finish_non_exhaustive()
    }
}
