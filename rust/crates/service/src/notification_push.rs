use crate::{
    AcceptanceTime, DomainReason, NotificationEvent, NotificationHandoff, NotificationResult,
    PushChoice, PushEnrollment, PushProvider, PushTransport, ServiceError, VerifiedPushEnrollment,
};
use a2::{
    Client, ClientConfig, CollapseId, Endpoint, Error, ErrorReason, NotificationOptions, PushType,
    request::payload::PayloadLike,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chapchoo_crypto::ExternalSecret;
use futures_util::future::BoxFuture;
use hpke_rs::{
    Hpke, HpkeKeyPair, HpkePublicKey, Mode,
    hpke_types::{AeadAlgorithm, KdfAlgorithm, KemAlgorithm},
    rustcrypto::HpkeRustCrypto,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const ENVELOPE_CONTEXT: &[u8] = b"chapchoo/push-envelope/v1";
const APNS_MAX_PAYLOAD: usize = 4096;
#[derive(Debug)]
pub enum ApplePushOutcome {
    Accepted,
    Rejected,
    InvalidDestination,
    Retryable,
}

const NINETY_DAYS_MS: i64 = 7_776_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplePushEnvironment {
    Development,
    Production,
}

impl ApplePushEnvironment {
    pub fn name(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Production => "production",
        }
    }

    fn endpoint(self) -> Endpoint {
        match self {
            Self::Development => Endpoint::Sandbox,
            Self::Production => Endpoint::Production,
        }
    }
}

pub struct ApplePushConfig<'a> {
    pub topic: &'a str,
    pub team_id: &'a str,
    pub key_id: &'a str,
    pub provider_key: &'a ExternalSecret,
    pub sender_seed: &'a ExternalSecret,
    pub environment: ApplePushEnvironment,
}

impl std::fmt::Debug for ApplePushConfig<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ApplePushConfig")
            .finish_non_exhaustive()
    }
}

pub struct ApplePushProvider {
    client: Client,
    choice: PushChoice,
    sender: PushSender,
}

impl std::fmt::Debug for ApplePushProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ApplePushProvider")
            .finish_non_exhaustive()
    }
}

impl ApplePushProvider {
    pub fn new(config: ApplePushConfig<'_>) -> Result<Self, ServiceError> {
        if config.topic.is_empty()
            || config.topic.len() > 128
            || !config
                .topic
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
            || ![config.team_id, config.key_id].into_iter().all(|id| {
                id.len() == 10
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
            })
            || (config.topic == "com.chapchoo.ios.beta"
                && config.environment != ApplePushEnvironment::Production)
        {
            return Err(ServiceError::domain(DomainReason::InvalidInput));
        }
        let sender = PushSender::new(config.sender_seed)?;
        let environment = config.environment.name();
        let client = Client::token(
            config.provider_key.expose(),
            config.key_id,
            config.team_id,
            ClientConfig::new(config.environment.endpoint()),
        )
        .map_err(ServiceError::infrastructure)?;
        let identity = format!(
            "{}:{}:{}:{}",
            config.team_id, config.key_id, config.topic, environment
        );
        let choice = PushChoice {
            id: format!("apns-{}", digest(identity.as_bytes(), &sender.public_key())),
            name: "Apple Push Notification service".to_owned(),
            transport: PushTransport::Apns,
            application_id: config.topic.to_owned(),
            environment: environment.to_owned(),
            enrollment_origin: None,
            sender_key: sender.public_key(),
        };
        Ok(Self {
            client,
            choice,
            sender,
        })
    }

    async fn send(&self, handoff: NotificationHandoff) -> NotificationResult {
        let Some(key) = handoff.target.envelope_key.as_deref() else {
            return NotificationResult::InvalidRegistration;
        };
        let Some(token) = handoff.target.provider_registration.as_ref() else {
            return NotificationResult::InvalidRegistration;
        };
        let Some(token) = valid_token(token.expose()) else {
            return NotificationResult::InvalidRegistration;
        };
        let Ok(push) = self.sender.envelope(&handoff, key) else {
            return NotificationResult::InvalidRegistration;
        };
        match self.send_protected(token, &push).await {
            ApplePushOutcome::Accepted | ApplePushOutcome::Rejected => NotificationResult::Retire,
            ApplePushOutcome::InvalidDestination => NotificationResult::InvalidRegistration,
            ApplePushOutcome::Retryable => NotificationResult::RetryAfter(3_000),
        }
    }

    pub(crate) async fn send_protected(
        &self,
        token: &str,
        push: &SealedNotification,
    ) -> ApplePushOutcome {
        let Ok(now) = AcceptanceTime::System.now() else {
            return ApplePushOutcome::Rejected;
        };
        if !push.valid_at(now) || valid_token(token.as_bytes()).is_none() {
            return ApplePushOutcome::Rejected;
        }
        let Ok(expiration) = u64::try_from(push.expires_at / 1000) else {
            return ApplePushOutcome::Rejected;
        };
        let payload = ApplePayload {
            aps: push.aps(),
            envelope: &push.envelope,
            token,
            options: NotificationOptions {
                apns_topic: Some(&self.choice.application_id),
                apns_expiration: Some(expiration),
                apns_push_type: Some(PushType::Alert),
                apns_collapse_id: CollapseId::new(&push.event_id).ok(),
                ..NotificationOptions::default()
            },
        };
        if !payload
            .to_json_string()
            .is_ok_and(|json| json.len() <= APNS_MAX_PAYLOAD)
        {
            return ApplePushOutcome::Rejected;
        }
        let outcome = self.client.send(payload).await;
        match outcome {
            Err(Error::ResponseError(response)) => match response.error.map(|value| value.reason) {
                Some(
                    ErrorReason::BadDeviceToken
                    | ErrorReason::DeviceTokenNotForTopic
                    | ErrorReason::Unregistered,
                ) => ApplePushOutcome::InvalidDestination,
                _ if matches!(response.code, 429 | 500 | 503) => ApplePushOutcome::Retryable,
                _ => ApplePushOutcome::Rejected,
            },
            Ok(_) => ApplePushOutcome::Accepted,
            Err(_) => ApplePushOutcome::Rejected,
        }
    }
}

impl PushProvider for ApplePushProvider {
    fn choice(&self) -> &PushChoice {
        &self.choice
    }

    fn enroll<'a>(
        &'a self,
        request: &'a PushEnrollment<'a>,
    ) -> BoxFuture<'a, Result<VerifiedPushEnrollment, ServiceError>> {
        Box::pin(async move {
            let token = valid_token(request.proof.expose())
                .ok_or_else(|| ServiceError::domain(DomainReason::InvalidProof))?;
            self.sender.validate_recipient(request.recipient_key)?;
            let registration = ExternalSecret::new(token.to_ascii_lowercase().into_bytes())
                .map_err(ServiceError::infrastructure)?;
            let expires_at = AcceptanceTime::System.now()?.saturating_add(NINETY_DAYS_MS);
            Ok(VerifiedPushEnrollment {
                registration,
                expires_at,
            })
        })
    }

    fn deliver(&self, handoff: NotificationHandoff) -> BoxFuture<'_, NotificationResult> {
        Box::pin(self.send(handoff))
    }
}

pub(crate) fn valid_token(value: &[u8]) -> Option<&str> {
    if !(32..=512).contains(&value.len())
        || !value.len().is_multiple_of(2)
        || !value.iter().all(u8::is_ascii_hexdigit)
    {
        return None;
    }
    std::str::from_utf8(value).ok()
}

pub(crate) struct PushSender(HpkeKeyPair);

impl PushSender {
    pub(crate) fn new(seed: &ExternalSecret) -> Result<Self, ServiceError> {
        if seed.expose().len() != 32 {
            return Err(ServiceError::domain(DomainReason::InvalidInput));
        }
        hpke()
            .derive_key_pair(seed.expose())
            .map(Self)
            .map_err(|_| ServiceError::domain(DomainReason::Internal))
    }

    pub(crate) fn public_key(&self) -> Vec<u8> {
        self.0.public_key().as_slice().to_vec()
    }

    pub(crate) fn validate_recipient(&self, candidate: &[u8]) -> Result<(), ServiceError> {
        self.seal(candidate, b"")
            .map(|_| ())
            .map_err(|_| ServiceError::domain(DomainReason::InvalidProof))
    }

    fn seal(&self, recipient: &[u8], content: &[u8]) -> Result<ProtectedPush, ServiceError> {
        if recipient.len() != 65 || recipient.first() != Some(&4) {
            return Err(ServiceError::domain(DomainReason::InvalidProof));
        }
        let public = HpkePublicKey::new(recipient.to_vec());
        let (encapsulation, sealed) = hpke()
            .seal(
                &public,
                ENVELOPE_CONTEXT,
                b"",
                content,
                None,
                None,
                Some(self.0.private_key()),
            )
            .map_err(|_| ServiceError::domain(DomainReason::InvalidProof))?;
        Ok(ProtectedPush {
            version: 1,
            key_id: digest(b"recipient", recipient),
            encapsulation: URL_SAFE_NO_PAD.encode(encapsulation),
            ciphertext: URL_SAFE_NO_PAD.encode(sealed),
        })
    }

    pub(crate) fn envelope(
        &self,
        target: &NotificationHandoff,
        recipient: &[u8],
    ) -> Result<SealedNotification, ServiceError> {
        let (kind, source_id) = match &target.event {
            NotificationEvent::Message { receipt_id } => (PushKind::Message, receipt_id.as_str()),
            NotificationEvent::Permission { occurrence_id } => {
                (PushKind::Permission, occurrence_id.as_str())
            }
        };
        let group_id = digest(recipient, target.conversation_id.as_bytes());
        let event_id = digest(group_id.as_bytes(), source_id.as_bytes());
        let mut content = PushContent {
            agent_id: &target.agent_id,
            conversation_id: &target.conversation_id,
            team_id: &target.team_id,
            receipt_order: target.receipt_order,
            registration_id: &target.target.registration.id,
            generation: target.target.registration.generation,
            kind,
            source_id,
            expires_at: target.expires_at,
            title: bounded_text(&target.agent_name, 120),
            preview: if kind == PushKind::Message {
                target
                    .preview
                    .as_deref()
                    .map(|message| bounded_text(message, 320))
            } else {
                None
            },
        };
        let seal = |content: &PushContent| {
            let json = serde_json::to_vec(content).map_err(ServiceError::infrastructure)?;
            self.seal(recipient, &json)
        };
        let mut envelope = seal(&content)?;
        if envelope.ciphertext.len() > 2_500 {
            content.preview = None;
            envelope = seal(&content)?;
        }
        Ok(SealedNotification {
            group_id,
            event_id,
            envelope,
            expires_at: target.expires_at,
            kind,
        })
    }
}

fn hpke() -> Hpke<HpkeRustCrypto> {
    Hpke::new(
        Mode::Auth,
        KemAlgorithm::DhKemP256,
        KdfAlgorithm::HkdfSha256,
        AeadAlgorithm::Aes256Gcm,
    )
}

pub(crate) fn digest(prefix: &[u8], material: &[u8]) -> String {
    let mut digest = Sha256::new();
    digest.update(prefix);
    digest.update(material);
    URL_SAFE_NO_PAD.encode(digest.finalize())
}

fn bounded_text(value: &str, bound: usize) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|character| !character.is_control())
        .take(bound)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PushKind {
    Message,
    Permission,
}

#[derive(Serialize)]
struct PushContent<'a> {
    agent_id: &'a str,
    conversation_id: &'a str,
    team_id: &'a str,
    receipt_order: Option<i64>,
    registration_id: &'a str,
    generation: i64,
    kind: PushKind,
    source_id: &'a str,
    expires_at: i64,
    title: String,
    preview: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct ProtectedPush {
    version: u8,
    key_id: String,
    encapsulation: String,
    ciphertext: String,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct SealedNotification {
    pub(crate) group_id: String,
    pub(crate) event_id: String,
    pub(crate) envelope: ProtectedPush,
    pub(crate) expires_at: i64,
    pub(crate) kind: PushKind,
}

impl SealedNotification {
    pub(crate) fn valid_at(&self, now: i64) -> bool {
        let valid_id = |value: &str| {
            value.len() == 43
                && URL_SAFE_NO_PAD
                    .decode(value)
                    .is_ok_and(|bytes| bytes.len() == 32)
        };
        let envelope = &self.envelope;
        self.expires_at > now
            && self.expires_at <= now.saturating_add(180_000)
            && valid_id(&self.group_id)
            && valid_id(&self.event_id)
            && envelope.version == 1
            && valid_id(&envelope.key_id)
            && envelope.encapsulation.len() == 87
            && URL_SAFE_NO_PAD
                .decode(&envelope.encapsulation)
                .is_ok_and(|key| key.len() == 65 && key.first() == Some(&4))
            && envelope.ciphertext.len() <= 3600
            && URL_SAFE_NO_PAD
                .decode(&envelope.ciphertext)
                .is_ok_and(|content| content.len() >= 16)
    }

    pub(crate) fn recipient_key_id(&self) -> &str {
        &self.envelope.key_id
    }

    fn aps(&self) -> AppleAps<'_> {
        AppleAps {
            alert: GenericAlert {
                title_loc_key: "NOTIFICATION_APP_NAME",
                loc_key: match self.kind {
                    PushKind::Message => "NOTIFICATION_MESSAGE",
                    PushKind::Permission => "NOTIFICATION_PERMISSION",
                },
            },
            thread_id: &self.group_id,
            mutable_content: 1,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
struct GenericAlert {
    title_loc_key: &'static str,
    loc_key: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
struct AppleAps<'a> {
    alert: GenericAlert,
    thread_id: &'a str,
    mutable_content: u8,
}

#[derive(Serialize)]
struct ApplePayload<'a> {
    aps: AppleAps<'a>,
    envelope: &'a ProtectedPush,
    #[serde(skip)]
    token: &'a str,
    #[serde(skip)]
    options: NotificationOptions<'a>,
}

impl std::fmt::Debug for ApplePayload<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ApplePayload")
            .finish_non_exhaustive()
    }
}

impl PayloadLike for ApplePayload<'_> {
    fn get_device_token(&self) -> &str {
        self.token
    }

    fn get_options(&self) -> &NotificationOptions<'_> {
        &self.options
    }
}
