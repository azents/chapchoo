//! Verify effective GitHub App access before committing an Agent selection.
use super::*;
use crate::github::GitHubScopeRequest;
use chapchoo_persistence::{
    AgentGitHubAppSelection, GitHubAppSelection, GitHubAppSource, GitHubAppUserRevisions,
    GitHubGrantTarget, VerifiedGitHubAppSelection,
};
use std::time::Duration;
use tokio::time::Instant;

impl ComputersService {
    pub async fn agent_github_app<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        agent_id: &str,
        clock: AcceptanceTime,
    ) -> Result<AgentGitHubAppSelection, ServiceError> {
        let actor = actor.into();
        Ok(self
            .store
            .agent_github_app(actor, agent_id, clock.now()?)
            .await?)
    }

    pub async fn select_github_app<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        draft: &GitHubAppSelection<'_>,
        scope: Option<&chapchoo_persistence::AuthenticationScope>,
        clock: AcceptanceTime,
    ) -> Result<AgentIntegrationReceipt, GitHubConnectionError> {
        let actor = actor.into();
        let deadline = Instant::now() + Duration::from_secs(20);
        let accepted_at = clock.now()?;
        if let Some(receipt) = self
            .store
            .prepare_agent_github_app_selection(actor, draft, accepted_at)
            .await
            .map_err(ServiceError::from)?
        {
            return Ok(receipt);
        }
        if Instant::now() >= deadline {
            return Err(GitHubProviderError::TimedOut.into());
        }
        let verified = tokio::time::timeout_at(deadline, async {
            let provider = self.github.provider.as_ref().map_err(|error| *error)?;
            let resolved = match (draft.source, scope) {
                (
                    GitHubAppSource::User {
                        grant_id,
                        registration_id,
                    },
                    Some(scope),
                ) => {
                    let resolved = self
                        .resolve_github_app_user(
                            actor,
                            GitHubGrantTarget {
                                scope,
                                registration_id,
                                grant_id,
                            },
                            clock,
                            deadline,
                        )
                        .await?;
                    let _slot = self
                        .github
                        .capacity
                        .try_acquire()
                        .map_err(|_| GitHubConnectionError::Busy)?;
                    let registration = self
                        .store
                        .github_app_credential(actor, scope, registration_id, clock.now()?)
                        .await
                        .map_err(ServiceError::from)?;
                    if registration.registration.revision != resolved.registration_revision {
                        return Err(ServiceError::domain(crate::DomainReason::Conflict).into());
                    }
                    provider
                        .scoped_user_access(
                            &registration.registration.client_id,
                            &registration.client_secret,
                            &resolved.user,
                            GitHubScopeRequest {
                                installation: draft.installation_id,
                                scope: draft.scope,
                                now_ms: clock.now()?,
                                deadline,
                            },
                        )
                        .await?;
                    (
                        resolved.user.actor,
                        Some((resolved.registration_revision, resolved.revision)),
                    )
                }
                (
                    GitHubAppSource::Bot {
                        app_id,
                        private_key,
                    },
                    None,
                ) => {
                    let _slot = self
                        .github
                        .capacity
                        .try_acquire()
                        .map_err(|_| GitHubConnectionError::Busy)?;
                    let granted = provider
                        .scoped_bot_access(
                            app_id,
                            private_key,
                            GitHubScopeRequest {
                                installation: draft.installation_id,
                                scope: draft.scope,
                                now_ms: clock.now()?,
                                deadline,
                            },
                        )
                        .await?;
                    (granted.actor, None)
                }
                _ => return Err(ServiceError::domain(crate::DomainReason::InvalidInput).into()),
            };
            Ok::<_, GitHubConnectionError>(resolved)
        })
        .await
        .map_err(|_| GitHubProviderError::TimedOut)??;
        if Instant::now() >= deadline {
            return Err(GitHubProviderError::TimedOut.into());
        }
        let (identity, versions) = verified;
        let receipt = self
            .store
            .save_agent_github_app_selection(
                actor,
                draft,
                &VerifiedGitHubAppSelection {
                    actor_id: identity.id,
                    login: &identity.login,
                    user_revisions: versions.as_ref().map(|(registration, grant)| {
                        GitHubAppUserRevisions {
                            registration_revision: registration,
                            grant_revision: grant,
                        }
                    }),
                },
                clock.now()?,
                accepted_at.saturating_add(20_000),
            )
            .await
            .map_err(ServiceError::from)?;
        Ok(receipt)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum GitHubScopeSource<'a> {
    User(chapchoo_persistence::GitHubGrantTarget<'a>),
    Bot {
        app: std::num::NonZeroU64,
        private_key: &'a ExternalSecret,
    },
}

impl ComputersService {
    pub async fn github_scope_choices<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        agent: &str,
        source: GitHubScopeSource<'_>,
        installation: Option<std::num::NonZeroU64>,
        page: u32,
        clock: AcceptanceTime,
    ) -> Result<crate::github::GitHubScopeChoices, GitHubConnectionError> {
        use crate::github::GitHubScopeOrigin;

        let actor = actor.into();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        self.store
            .agent_github_app(actor, agent, clock.now()?)
            .await
            .map_err(ServiceError::from)?;
        let resolved = match source {
            GitHubScopeSource::User(target) => {
                self.store
                    .check_agent_github_user(actor, agent, target, None, clock.now()?)
                    .await
                    .map_err(ServiceError::from)?;
                Some(
                    self.resolve_github_app_user(actor, target, clock, deadline)
                        .await?,
                )
            }
            GitHubScopeSource::Bot { .. } => None,
        };
        let origin = match (source, resolved.as_ref()) {
            (GitHubScopeSource::User(_), Some(resolved)) => GitHubScopeOrigin::User(&resolved.user),
            (GitHubScopeSource::Bot { app, private_key }, _) => {
                GitHubScopeOrigin::Bot { app, private_key }
            }
            _ => return Err(GitHubProviderError::Rejected.into()),
        };
        let _slot = self
            .github
            .capacity
            .try_acquire()
            .map_err(|_| GitHubConnectionError::Busy)?;
        let provider = self.github.provider.as_ref().map_err(|error| *error)?;
        let result =
            tokio::time::timeout_at(deadline, provider.scope_choices(origin, installation, page))
                .await
                .map_err(|_| GitHubProviderError::TimedOut)??;
        if let (GitHubScopeSource::User(target), Some(resolved)) = (source, resolved.as_ref()) {
            let versions = GitHubAppUserRevisions {
                registration_revision: &resolved.registration_revision,
                grant_revision: &resolved.revision,
            };
            self.store
                .check_agent_github_user(
                    actor,
                    agent,
                    target,
                    Some((&versions, resolved.user.actor.id)),
                    clock.now()?,
                )
                .await
                .map_err(ServiceError::from)?;
        } else {
            self.store
                .agent_github_app(actor, agent, clock.now()?)
                .await
                .map_err(ServiceError::from)?;
        }
        Ok(result)
    }
}
