use crate::{AcceptanceTime, DomainReason, ServiceError};
use chapchoo_crypto::ExternalSecret;
use chapchoo_persistence::{
    BindNotificationRegistration, NotificationConnection, NotificationHandoff,
    NotificationRegistration, NotificationResult, NotificationStateFilter, NotificationTransport,
    OwnerAdmission, Store,
};
use futures_util::future::BoxFuture;
use std::{sync::Arc, time::Duration};

pub enum NotificationAudience<'a> {
    Hosted(&'a chapchoo_crypto::SecretDigest),
    PairedMac {
        owner: &'a crate::LocalOwner,
        pairing: &'a str,
    },
    Standalone {
        owner: &'a crate::LocalOwner,
        presentation: &'a str,
    },
}

impl std::fmt::Debug for NotificationAudience<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NotificationAudience")
            .finish_non_exhaustive()
    }
}

impl NotificationAudience<'_> {
    fn connection(&self) -> NotificationConnection<'_> {
        match self {
            Self::Hosted(digest) => NotificationConnection::Hosted(digest),
            Self::PairedMac { owner, pairing } => {
                NotificationConnection::PairedMac { owner, pairing }
            }
            Self::Standalone {
                owner,
                presentation,
            } => NotificationConnection::Standalone {
                owner,
                presentation,
            },
        }
    }
}

#[derive(Clone)]
pub struct Notifications {
    store: Store,
    providers: Arc<[Arc<dyn PushProvider>]>,
    policy: PushPolicy,
}

#[derive(Clone, Copy)]
enum PushPolicy {
    Configured,
    Installation(Option<bool>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushTransport {
    Apns,
    Forwarder,
}

impl PushTransport {
    fn storage(self) -> NotificationTransport {
        match self {
            Self::Apns => NotificationTransport::Apns,
            Self::Forwarder => NotificationTransport::Forwarder,
        }
    }
}

#[derive(Debug)]
pub struct PushChoice {
    pub id: String,
    pub name: String,
    pub transport: PushTransport,
    pub application_id: String,
    pub environment: String,
    pub enrollment_origin: Option<url::Url>,
    pub sender_key: Vec<u8>,
}

pub struct PushEnrollment<'a> {
    pub choice_id: &'a str,
    pub application_id: &'a str,
    pub environment: &'a str,
    pub installation_id: &'a str,
    pub previous: Option<&'a NotificationRegistration>,
    pub recipient_key: &'a [u8],
    pub proof: ExternalSecret,
}

impl std::fmt::Debug for PushEnrollment<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PushEnrollment")
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub struct VerifiedPushEnrollment {
    pub registration: ExternalSecret,
    pub expires_at: i64,
}

/// Composed from an operator-authorized route and publisher identity only.
/// A choice ID identifies that effective route, including its authority revision.
pub trait PushProvider: Send + Sync {
    fn choice(&self) -> &PushChoice;
    fn enroll<'a>(
        &'a self,
        request: &'a PushEnrollment<'a>,
    ) -> BoxFuture<'a, Result<VerifiedPushEnrollment, ServiceError>>;
    fn deliver(&self, handoff: NotificationHandoff) -> BoxFuture<'_, NotificationResult>;
    fn revoke<'a>(&'a self, _proof: &'a ExternalSecret) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

impl std::fmt::Debug for Notifications {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Notifications")
            .finish_non_exhaustive()
    }
}

impl Notifications {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            providers: Arc::from([]),
            policy: PushPolicy::Configured,
        }
    }

    pub fn with_installation_push_policy(mut self, environment: Option<bool>) -> Self {
        self.policy = PushPolicy::Installation(environment);
        self
    }

    pub async fn push_enabled(&self) -> Result<bool, ServiceError> {
        if self.providers.is_empty() {
            return Ok(false);
        }
        match self.policy {
            PushPolicy::Configured => Ok(true),
            PushPolicy::Installation(environment) => {
                Ok(self.store.push_enabled(environment).await?)
            }
        }
    }

    pub fn with_push_providers(
        mut self,
        providers: Vec<Arc<dyn PushProvider>>,
    ) -> Result<Self, ServiceError> {
        let mut ids = std::collections::HashSet::new();
        for provider in &providers {
            let choice = provider.choice();
            let known_origin = match (choice.transport, &choice.enrollment_origin) {
                (PushTransport::Apns, None) => true,
                (PushTransport::Forwarder, Some(origin)) => {
                    origin.scheme() == "https"
                        && origin.host_str().is_some()
                        && origin.username().is_empty()
                        && origin.password().is_none()
                        && origin.query().is_none()
                        && origin.fragment().is_none()
                        && origin.path() == "/"
                }
                _ => false,
            };
            if !known_origin || choice.id == "local" || !ids.insert(&choice.id) {
                return Err(ServiceError::domain(DomainReason::InvalidInput));
            }
        }
        self.providers = providers.into();
        Ok(self)
    }

    pub fn choices(&self, application_id: &str, environment: &str) -> Vec<&PushChoice> {
        self.providers
            .iter()
            .map(|provider| provider.choice())
            .filter(|choice| {
                choice.application_id == application_id && choice.environment == environment
            })
            .collect()
    }

    pub async fn bind_push(
        &self,
        audience: &NotificationAudience<'_>,
        enrollment: PushEnrollment<'_>,
    ) -> Result<NotificationRegistration, ServiceError> {
        self.authorize(audience).await?;
        if !self.push_enabled().await? {
            return Err(ServiceError::domain(DomainReason::InvalidTransition));
        }
        let provider = self
            .providers
            .iter()
            .find(|provider| {
                let choice = provider.choice();
                choice.id == enrollment.choice_id
                    && choice.application_id == enrollment.application_id
                    && choice.environment == enrollment.environment
            })
            .ok_or_else(|| ServiceError::domain(DomainReason::NotFound))?;
        let receipt = provider.enroll(&enrollment).await?;
        Ok(self
            .store
            .bind_notification_registration(
                audience.connection(),
                &BindNotificationRegistration {
                    installation_id: enrollment.installation_id,
                    previous: enrollment.previous,
                    transport: provider.choice().transport.storage(),
                    choice_id: enrollment.choice_id,
                    envelope_key: Some(enrollment.recipient_key),
                    provider_registration: Some(&receipt.registration),
                    expires_at: receipt.expires_at,
                },
            )
            .await?)
    }

    pub async fn dispatch_remote(
        &self,
        admit_connection: impl Fn(&str) -> bool,
    ) -> Result<(), ServiceError> {
        if !self.push_enabled().await? {
            return Ok(());
        }
        for kind in [PushTransport::Apns, PushTransport::Forwarder] {
            if !self
                .providers
                .iter()
                .any(|provider| provider.choice().transport == kind)
            {
                continue;
            }
            for _ in 0..8 {
                let Some(claim) = self.store.claim_remote_notification(kind.storage()).await?
                else {
                    break;
                };
                let outcome = match self.store.begin_notification_handoff(&claim).await? {
                    Some(handoff) if admit_connection(&handoff.target.connection_id) => {
                        let provider = self.providers.iter().find(|provider| {
                            let choice = provider.choice();
                            choice.transport == kind && choice.id == handoff.target.choice_id
                        });
                        if !self.push_enabled().await? {
                            NotificationResult::Retire
                        } else if let Some(provider) = provider {
                            tokio::time::timeout(Duration::from_secs(2), provider.deliver(handoff))
                                .await
                                .unwrap_or(NotificationResult::Retire)
                        } else {
                            NotificationResult::InvalidRegistration
                        }
                    }
                    Some(_) => NotificationResult::InvalidRegistration,
                    None => NotificationResult::Retire,
                };
                self.store.finish_notification(&claim, outcome).await?;
            }
        }
        Ok(())
    }

    pub async fn authorize(&self, audience: &NotificationAudience<'_>) -> Result<(), ServiceError> {
        let caller = match audience {
            NotificationAudience::Hosted(digest) => OwnerAdmission::Session(digest),
            NotificationAudience::PairedMac { owner, .. }
            | NotificationAudience::Standalone { owner, .. } => OwnerAdmission::Local(owner),
        };
        self.store
            .notification_state(
                caller,
                NotificationStateFilter {
                    team_id: None,
                    agent_id: None,
                    after_agent_id: None,
                    limit: 1,
                },
                AcceptanceTime::System.now()?,
            )
            .await?;
        Ok(())
    }

    pub async fn bind_local(
        &self,
        audience: &NotificationAudience<'_>,
        installation_id: &str,
        previous: Option<&NotificationRegistration>,
    ) -> Result<NotificationRegistration, ServiceError> {
        Ok(self
            .store
            .bind_notification_registration(
                audience.connection(),
                &BindNotificationRegistration {
                    installation_id,
                    previous,
                    transport: NotificationTransport::Local,
                    choice_id: "local",
                    envelope_key: None,
                    provider_registration: None,
                    expires_at: AcceptanceTime::System.now()?.saturating_add(45_000),
                },
            )
            .await?)
    }

    pub async fn remove(
        &self,
        audience: &NotificationAudience<'_>,
        registration: &NotificationRegistration,
    ) -> Result<(), ServiceError> {
        let retired = self
            .store
            .remove_notification_registration(audience.connection(), registration)
            .await?;
        if let Some((choice, proof)) = retired
            && let Some(provider) = self
                .providers
                .iter()
                .find(|provider| provider.choice().id == choice)
        {
            provider.revoke(&proof).await;
        }
        Ok(())
    }

    pub async fn wait_local(
        &self,
        audience: &NotificationAudience<'_>,
        registration: &NotificationRegistration,
    ) -> Result<Option<NotificationHandoff>, ServiceError> {
        self.store
            .keep_local_notification_registration(audience.connection(), registration)
            .await?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(claim) = self
                .store
                .claim_local_notification(audience.connection(), registration)
                .await?
            {
                let delivery = self.store.begin_notification_handoff(&claim).await?;
                self.store
                    .finish_notification(&claim, NotificationResult::Retire)
                    .await?;
                if delivery.is_some() {
                    return Ok(delivery);
                }
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Ok(None);
            }
            tokio::time::sleep(remaining.min(Duration::from_millis(500))).await;
        }
    }

    pub async fn prune(&self) -> Result<(), ServiceError> {
        Ok(self.store.prune_notification_deliveries().await?)
    }
}

pub use chapchoo_persistence::{
    NotificationEvent, NotificationRegistration as DeliveryRegistration,
};
