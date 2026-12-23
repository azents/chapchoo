//! An active shared grant has one rotation owner until its original expiry.
use std::time::Duration;
use tokio::time::Instant;

use chapchoo_persistence::{
    GitHubAppUserCredential, GitHubGrantTarget, GitHubRotation, GitHubRotationUpdate,
    GitHubUserCredentialAdmission, VerifiedGitHubUser,
};

use super::*;
use crate::github::{GitHubActor, GitHubUserGrant};

#[derive(Debug)]
pub struct GitHubResolvedUser {
    pub revision: String,
    pub registration_revision: String,
    pub user: GitHubUserGrant,
}

impl ComputersService {
    pub async fn resolve_github_app_user(
        &self,
        actor: &SecretDigest,
        target: GitHubGrantTarget<'_>,
        clock: AcceptanceTime,
        deadline: Instant,
    ) -> Result<GitHubResolvedUser, GitHubConnectionError> {
        let observed_at = Instant::now();
        let time_limit = deadline.min(observed_at + Duration::from_secs(15));
        let original_expiry = clock.now()?.saturating_add(
            i64::try_from(
                time_limit
                    .saturating_duration_since(observed_at)
                    .as_millis(),
            )
            .unwrap_or(15_000),
        );
        let service = self.clone();
        let actor = actor.clone();
        let scope = target.scope.clone();
        let registration_id = target.registration_id.to_owned();
        let grant_id = target.grant_id.to_owned();
        let work = tokio::spawn(async move {
            service
                .run_github_user_resolution(
                    &actor,
                    GitHubGrantTarget {
                        scope: &scope,
                        registration_id: &registration_id,
                        grant_id: &grant_id,
                    },
                    clock,
                    (time_limit, original_expiry),
                )
                .await
        });
        tokio::time::timeout_at(time_limit, work)
            .await
            .map_err(|_| GitHubProviderError::TimedOut)?
            .map_err(ServiceError::infrastructure)?
    }

    async fn run_github_user_resolution(
        &self,
        actor: &SecretDigest,
        target: GitHubGrantTarget<'_>,
        clock: AcceptanceTime,
        (time_limit, original_expiry): (Instant, i64),
    ) -> Result<GitHubResolvedUser, GitHubConnectionError> {
        loop {
            let observed_at = Instant::now();
            if observed_at >= time_limit {
                return Err(GitHubProviderError::TimedOut.into());
            }
            let now = clock.now()?;
            let slot = self
                .github
                .capacity
                .clone()
                .try_acquire_owned()
                .map_err(|_| GitHubConnectionError::Busy)?;
            let admission = self
                .store
                .admit_github_user_credential(actor.into(), target, now, original_expiry)
                .await
                .map_err(ServiceError::from)?;
            match admission {
                GitHubUserCredentialAdmission::Current(grant) => {
                    let registration = self
                        .store
                        .github_app_credential(
                            actor,
                            target.scope,
                            target.registration_id,
                            clock.now()?,
                        )
                        .await
                        .map_err(ServiceError::from)?;
                    return Ok(GitHubResolvedUser {
                        revision: grant.revision.clone(),
                        registration_revision: registration.registration.revision,
                        user: material(&grant)?,
                    });
                }
                GitHubUserCredentialAdmission::SignInRequired => {
                    return Err(GitHubProviderError::Rejected.into());
                }
                GitHubUserCredentialAdmission::AwaitRotation { until } => {
                    drop(slot);
                    let remaining =
                        time_limit.saturating_duration_since(tokio::time::Instant::now());
                    let persisted = Duration::from_millis(
                        u64::try_from(until.saturating_sub(now)).unwrap_or(0),
                    );
                    if remaining.is_zero() {
                        return Err(GitHubProviderError::TimedOut.into());
                    }
                    tokio::time::sleep(remaining.min(persisted).min(Duration::from_millis(250)))
                        .await;
                }
                GitHubUserCredentialAdmission::Rotate { grant, step } => {
                    let deadline = time_limit.min(
                        observed_at
                            + Duration::from_millis(
                                u64::try_from(step.until.saturating_sub(now)).unwrap_or(0),
                            ),
                    );
                    let mut dispatched = false;
                    let rotated = self
                        .rotate_github_user(
                            actor,
                            target,
                            &grant,
                            &step,
                            (clock, deadline),
                            &mut dispatched,
                        )
                        .await;
                    let (update, failure) = match rotated {
                        Ok(verified) => (GitHubRotationUpdate::Authorized(verified), None),
                        Err(failure) if !dispatched => {
                            (GitHubRotationUpdate::NotDispatched, Some(failure))
                        }
                        Err(failure) => (GitHubRotationUpdate::Failed, Some(failure)),
                    };
                    let settled = self
                        .store
                        .finish_github_user_rotation(
                            actor.into(),
                            target,
                            &step,
                            update,
                            clock.now()?,
                        )
                        .await
                        .map_err(ServiceError::from)?;
                    if let Some(failure) = failure {
                        return Err(failure);
                    }
                    if !settled {
                        return Err(GitHubProviderError::Rejected.into());
                    }
                }
            }
        }
    }

    async fn rotate_github_user(
        &self,
        actor: &SecretDigest,
        target: GitHubGrantTarget<'_>,
        grant: &GitHubAppUserCredential,
        step: &GitHubRotation,
        (clock, deadline): (AcceptanceTime, Instant),
        dispatched: &mut bool,
    ) -> Result<VerifiedGitHubUser, GitHubConnectionError> {
        let registration = self
            .store
            .github_app_credential(actor, target.scope, target.registration_id, clock.now()?)
            .await
            .map_err(ServiceError::from)?;
        let provider = self.github.provider.as_ref().map_err(|error| *error)?;
        let material = material(grant)?;
        if Instant::now() >= deadline {
            return Err(GitHubProviderError::TimedOut.into());
        }
        if registration.registration.revision != step.registration_revision
            || !self
                .store
                .start_github_user_rotation(actor.into(), target, step, clock.now()?)
                .await
                .map_err(ServiceError::from)?
        {
            return Err(GitHubProviderError::Rejected.into());
        }
        if Instant::now() >= deadline {
            return Err(GitHubProviderError::TimedOut.into());
        }
        *dispatched = true;
        let user = tokio::time::timeout_at(
            deadline,
            provider.refresh_user(
                &registration.registration.client_id,
                &registration.client_secret,
                &material,
                clock.now()?,
                deadline,
            ),
        )
        .await
        .map_err(|_| GitHubProviderError::TimedOut)??;
        Ok(VerifiedGitHubUser {
            token_bundle: user.token_bundle()?,
            actor_id: user.actor.id,
            login: user.actor.login,
            expires_at: user.access.expires_at_ms,
        })
    }
}

fn material(grant: &GitHubAppUserCredential) -> Result<GitHubUserGrant, GitHubProviderError> {
    GitHubUserGrant::from_bundle(
        GitHubActor {
            id: grant.actor_id,
            login: grant.login.clone(),
        },
        &grant.bundle,
    )
}
