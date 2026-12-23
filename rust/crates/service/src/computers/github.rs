//! Compose owner authorization and provider validation without holding a database transaction.

use std::sync::Arc;

use chapchoo_crypto::{ExternalSecret, SecretDigest};
use chapchoo_persistence::{
    GitHubPatRegistration, GitHubPatSelection, GitHubPatSelectionPreparation, LocalOwner,
    OwnerAdmission, VerifiedGitHubPat,
};
use tokio::sync::Semaphore;

use super::ComputersService;

mod app;
mod refresh;
mod selection;
use crate::{
    AcceptanceTime, AgentGitHubPatSelection, AgentIntegrationReceipt, GitHubPatChange,
    GitHubPatGrant, GitHubPatPage, ServiceError,
    github::{GitHubProvider, GitHubProviderError},
};
pub use app::{GitHubAppDeviceState, GitHubAppDeviceView, GitHubDeviceStart};
pub use refresh::GitHubResolvedUser;

#[derive(Debug, thiserror::Error)]
pub enum GitHubConnectionError {
    #[error(transparent)]
    Service(#[from] ServiceError),
    #[error(transparent)]
    Provider(#[from] GitHubProviderError),
    #[error("GitHub connection verification is busy")]
    Busy,
}

enum GitHubOwner {
    Session(SecretDigest),
    Local(LocalOwner),
}

impl From<OwnerAdmission<'_>> for GitHubOwner {
    fn from(actor: OwnerAdmission<'_>) -> Self {
        match actor {
            OwnerAdmission::Session(actor) => Self::Session(actor.clone()),
            OwnerAdmission::Local(owner) => Self::Local(owner.clone()),
        }
    }
}

impl GitHubOwner {
    fn admission(&self) -> OwnerAdmission<'_> {
        match self {
            Self::Session(actor) => actor.into(),
            Self::Local(owner) => owner.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct GitHubConnections {
    provider: Result<GitHubProvider, GitHubProviderError>,
    capacity: Arc<Semaphore>,
}

impl GitHubConnections {
    pub(super) fn new() -> Self {
        Self {
            provider: GitHubProvider::new(),
            capacity: Arc::new(Semaphore::new(16)),
        }
    }
}

impl ComputersService {
    pub async fn register_github_pat<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        request_id: &str,
        pat: &ExternalSecret,
        clock: AcceptanceTime,
    ) -> Result<GitHubPatGrant, GitHubConnectionError> {
        let actor = actor.into();
        let registration = self
            .store
            .prepare_github_pat_registration(actor, request_id, pat, clock.now()?)
            .await
            .map_err(ServiceError::from)?;
        match registration {
            GitHubPatRegistration::Saved(view) => Ok(view),
            GitHubPatRegistration::Verify { owner_id } => {
                let _slot = self
                    .github
                    .capacity
                    .try_acquire()
                    .map_err(|_| GitHubConnectionError::Busy)?;
                let provider = self.github.provider.as_ref().map_err(|error| *error)?;
                let verified = provider.pat_actor(pat).await?;
                let view = self
                    .store
                    .save_verified_github_pat(
                        actor,
                        VerifiedGitHubPat {
                            owner_id: &owner_id,
                            request_id,
                            secret: pat,
                            actor_id: verified.id,
                            login: &verified.login,
                        },
                        clock.now()?,
                    )
                    .await
                    .map_err(ServiceError::from)?;
                Ok(view)
            }
        }
    }

    pub async fn github_pat_grants<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        after: Option<&str>,
        clock: AcceptanceTime,
    ) -> Result<GitHubPatPage, ServiceError> {
        let actor = actor.into();
        Ok(self
            .store
            .github_pat_grants(actor, after, clock.now()?)
            .await?)
    }

    pub async fn github_computer_authentication_applied(
        &self,
        actor: OwnerAdmission<'_>,
        agent: &str,
        revision: &str,
        clock: AcceptanceTime,
    ) -> Result<bool, ServiceError> {
        let Some(conversation) = self
            .store
            .current_conversation(actor, agent, clock.now()?)
            .await?
        else {
            return Ok(false);
        };
        Ok(self
            .store
            .conversation_native_observation(actor, agent, &conversation.id, clock.now()?)
            .await?
            .and_then(|observation| observation.preparation)
            .and_then(|preparation| preparation.github_computer_revision)
            .is_some_and(|observed| observed == revision))
    }

    pub async fn agent_github_pat<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        agent_id: &str,
        clock: AcceptanceTime,
    ) -> Result<AgentGitHubPatSelection, ServiceError> {
        let actor = actor.into();
        Ok(self
            .store
            .agent_github_pat(actor, agent_id, clock.now()?)
            .await?)
    }

    pub async fn change_agent_github_pat<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        agent_id: &str,
        request_id: &str,
        prior_revision: Option<&str>,
        change: GitHubPatChange<'_>,
        clock: AcceptanceTime,
    ) -> Result<AgentIntegrationReceipt, GitHubConnectionError> {
        let actor = actor.into();
        if let GitHubPatChange::Select {
            grant_id,
            computer_authentication,
        } = change
        {
            let prepared = self
                .store
                .prepare_agent_github_pat_selection(
                    actor,
                    agent_id,
                    request_id,
                    prior_revision,
                    GitHubPatSelection {
                        grant_id,
                        computer_authentication,
                    },
                    clock.now()?,
                )
                .await
                .map_err(ServiceError::from)?;
            match prepared {
                GitHubPatSelectionPreparation::Accepted(receipt) => return Ok(receipt),
                GitHubPatSelectionPreparation::Verify {
                    expected_actor,
                    secret,
                } => {
                    let _slot = self
                        .github
                        .capacity
                        .try_acquire()
                        .map_err(|_| GitHubConnectionError::Busy)?;
                    let provider = self.github.provider.as_ref().map_err(|error| *error)?;
                    if provider.pat_actor(&secret).await?.id != expected_actor {
                        return Err(GitHubProviderError::Rejected.into());
                    }
                }
            }
        }
        Ok(self
            .store
            .change_agent_github_pat(
                actor,
                agent_id,
                request_id,
                prior_revision,
                change,
                clock.now()?,
            )
            .await
            .map_err(ServiceError::from)?)
    }
}

pub use selection::GitHubScopeSource;
