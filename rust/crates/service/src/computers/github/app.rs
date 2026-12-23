//! Device authorization coordinates one owner, one app revision and one deadline.

use std::{fmt, time::Duration};
use tokio::time::Instant;

use chapchoo_persistence::{
    AuthenticationScope, GitHubAppChange, GitHubAppPage, GitHubAppRegistration,
    GitHubDeviceAdmission, GitHubDeviceFailure, GitHubDeviceSession, GitHubDeviceStartAdmission,
    GitHubDeviceState, GitHubDeviceTarget, GitHubDeviceUpdate, GitHubIssuedDevice,
    NewGitHubDeviceSession, VerifiedGitHubUser,
};

use super::*;
use crate::github::{DeviceChallenge, DevicePoll};

pub struct GitHubAppDeviceView {
    pub id: String,
    pub expires_at: i64,
    pub state: GitHubAppDeviceState,
}

pub enum GitHubAppDeviceState {
    Starting,
    Pending {
        verification_uri: &'static str,
        user_code: String,
        next_poll_at: i64,
    },
    Polling,
    Succeeded {
        grant_id: String,
    },
    Failed(GitHubDeviceFailure),
    Cancelled,
}

impl fmt::Debug for GitHubAppDeviceView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitHubAppDeviceView")
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for GitHubAppDeviceState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Starting => "Starting",
            Self::Pending { .. } => "Pending",
            Self::Polling => "Polling",
            Self::Succeeded { .. } => "Succeeded",
            Self::Failed(_) => "Failed",
            Self::Cancelled => "Cancelled",
        };
        f.write_str(label)
    }
}

impl TryFrom<GitHubDeviceSession> for GitHubAppDeviceView {
    type Error = GitHubProviderError;

    fn try_from(value: GitHubDeviceSession) -> Result<Self, Self::Error> {
        let state = match value.state {
            GitHubDeviceState::Starting => GitHubAppDeviceState::Starting,
            GitHubDeviceState::Pending {
                challenge,
                next_poll_at,
            } => {
                let challenge = DeviceChallenge::from_secret(&challenge)?;
                GitHubAppDeviceState::Pending {
                    verification_uri: challenge.verification_uri(),
                    user_code: challenge.user_code().to_owned(),
                    next_poll_at,
                }
            }
            GitHubDeviceState::Polling => GitHubAppDeviceState::Polling,
            GitHubDeviceState::Succeeded { grant_id } => {
                GitHubAppDeviceState::Succeeded { grant_id }
            }
            GitHubDeviceState::Failed(cause) => GitHubAppDeviceState::Failed(cause),
            GitHubDeviceState::Cancelled => GitHubAppDeviceState::Cancelled,
        };
        Ok(Self {
            id: value.id,
            expires_at: value.expires_at,
            state,
        })
    }
}

pub struct GitHubDeviceStart<'a> {
    pub scope: &'a AuthenticationScope,
    pub registration_id: &'a str,
    pub request_id: &'a str,
    pub reauthorize_grant_id: Option<&'a str>,
}

impl fmt::Debug for GitHubDeviceStart<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GitHubDeviceStart").finish_non_exhaustive()
    }
}

impl ComputersService {
    pub async fn save_github_app<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        change: GitHubAppChange<'_>,
        clock: AcceptanceTime,
    ) -> Result<GitHubAppRegistration, ServiceError> {
        let actor = actor.into();
        Ok(self
            .store
            .save_github_app(actor, change, clock.now()?)
            .await?)
    }

    pub async fn withdraw_github_app<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        draft: crate::GitHubAppWithdrawal<'_>,
        clock: AcceptanceTime,
    ) -> Result<(), ServiceError> {
        let actor = actor.into();
        Ok(self
            .store
            .withdraw_github_app(actor, draft, clock.now()?)
            .await?)
    }

    pub async fn github_apps<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        scope: &AuthenticationScope,
        after: Option<&str>,
        clock: AcceptanceTime,
    ) -> Result<GitHubAppPage, ServiceError> {
        let actor = actor.into();
        Ok(self
            .store
            .github_apps(actor, scope, after, clock.now()?)
            .await?)
    }

    pub async fn github_app_grants<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        scope: &AuthenticationScope,
        registration_id: &str,
        after: Option<&str>,
        clock: AcceptanceTime,
    ) -> Result<crate::GitHubAppGrantPage, ServiceError> {
        let actor = actor.into();
        Ok(self
            .store
            .github_app_grants(actor, scope, registration_id, after, clock.now()?)
            .await?)
    }

    pub async fn start_github_device<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        start: GitHubDeviceStart<'_>,
        clock: AcceptanceTime,
    ) -> Result<GitHubAppDeviceView, GitHubConnectionError> {
        let actor = actor.into();
        let observed_at = Instant::now();
        let admission = clock.now()?;
        let slot = self
            .github
            .capacity
            .clone()
            .try_acquire_owned()
            .map_err(|_| GitHubConnectionError::Busy)?;
        let service = self.clone();
        let actor = GitHubOwner::from(actor);
        let scope = start.scope.clone();
        let registration_id = start.registration_id.to_owned();
        let request_id = start.request_id.to_owned();
        let reauthorize_grant_id = start.reauthorize_grant_id.map(str::to_owned);
        tokio::spawn(async move {
            let _slot = slot;
            let claim = service
                .store
                .admit_github_device_start(
                    actor.admission(),
                    NewGitHubDeviceSession {
                        scope: &scope,
                        registration_id: &registration_id,
                        request_id: &request_id,
                        reauthorize_grant_id: reauthorize_grant_id.as_deref(),
                    },
                    admission,
                )
                .await
                .map_err(ServiceError::from)?;
            match claim {
                GitHubDeviceStartAdmission::Observe(session) => Ok(session.try_into()?),
                GitHubDeviceStartAdmission::Issue {
                    session_id,
                    client_id,
                    until,
                } => {
                    let deadline = device_deadline(observed_at, admission, until);
                    let target = GitHubDeviceTarget {
                        scope: &scope,
                        registration_id: &registration_id,
                        session_id: &session_id,
                        poll_id: None,
                    };
                    let result = if service
                        .store
                        .github_device_transport_current(actor.admission(), target, clock.now()?)
                        .await
                        .map_err(ServiceError::from)?
                        && Instant::now() < deadline
                    {
                        match tokio::time::timeout_at(
                            deadline,
                            service.issue_github_device(&client_id, admission),
                        )
                        .await
                        {
                            Ok(Ok(device)) => Ok(device),
                            Ok(Err(error)) => Err(device_failure(error)),
                            Err(_) => Err(GitHubDeviceFailure::MissingResult),
                        }
                    } else {
                        Err(GitHubDeviceFailure::MissingResult)
                    };
                    let session = service
                        .store
                        .finish_github_device_start(actor.admission(), target, result, clock.now()?)
                        .await
                        .map_err(ServiceError::from)?;
                    Ok(session.try_into()?)
                }
            }
        })
        .await
        .map_err(ServiceError::infrastructure)?
    }

    async fn issue_github_device(
        &self,
        client_id: &str,
        accepted_at: i64,
    ) -> Result<GitHubIssuedDevice, GitHubProviderError> {
        let provider = self.github.provider.as_ref().map_err(|error| *error)?;
        let device = provider.start_device(client_id).await?;
        let lifetime = i64::try_from(device.expires_in().as_millis())
            .map_err(|_| GitHubProviderError::InvalidResponse)?;
        let interval_ms = i64::try_from(device.interval().as_millis())
            .map_err(|_| GitHubProviderError::InvalidResponse)?;
        Ok(GitHubIssuedDevice {
            challenge: device.to_secret()?,
            expires_at: accepted_at
                .checked_add(lifetime)
                .ok_or(GitHubProviderError::InvalidResponse)?,
            interval_ms,
        })
    }

    pub async fn github_device_status<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        target: GitHubDeviceTarget<'_>,
        clock: AcceptanceTime,
    ) -> Result<GitHubAppDeviceView, GitHubConnectionError> {
        let actor = actor.into();
        let session = self
            .store
            .github_device_status(
                actor,
                target.scope,
                target.registration_id,
                target.session_id,
                clock.now()?,
            )
            .await
            .map_err(ServiceError::from)?;
        Ok(session.try_into()?)
    }

    pub async fn poll_github_device<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        target: GitHubDeviceTarget<'_>,
        clock: AcceptanceTime,
    ) -> Result<GitHubAppDeviceView, GitHubConnectionError> {
        let actor = actor.into();
        let observed_at = Instant::now();
        let now = clock.now()?;
        let slot = self
            .github
            .capacity
            .clone()
            .try_acquire_owned()
            .map_err(|_| GitHubConnectionError::Busy)?;
        let service = self.clone();
        let caller = GitHubOwner::from(actor);
        let scope = target.scope.clone();
        let registration = target.registration_id.to_owned();
        let session = target.session_id.to_owned();
        tokio::spawn(async move {
            let _slot = slot;
            service
                .advance_github_device(
                    caller.admission(),
                    GitHubDeviceTarget {
                        scope: &scope,
                        registration_id: &registration,
                        session_id: &session,
                        poll_id: None,
                    },
                    clock,
                    (observed_at, now),
                )
                .await
        })
        .await
        .map_err(ServiceError::infrastructure)?
    }

    async fn advance_github_device(
        &self,
        actor: OwnerAdmission<'_>,
        target: GitHubDeviceTarget<'_>,
        clock: AcceptanceTime,
        (observed_at, now): (Instant, i64),
    ) -> Result<GitHubAppDeviceView, GitHubConnectionError> {
        match self
            .store
            .admit_github_device_poll(
                actor,
                target.scope,
                target.registration_id,
                target.session_id,
                now,
            )
            .await
            .map_err(ServiceError::from)?
        {
            GitHubDeviceAdmission::Observe(session) => Ok(session.try_into()?),
            GitHubDeviceAdmission::Poll {
                poll_id,
                until,
                client_id,
                registration_revision,
                challenge,
                ..
            } => {
                let deadline = device_deadline(observed_at, now, until);
                let target = GitHubDeviceTarget {
                    poll_id: Some(&poll_id),
                    ..target
                };
                let result = if self
                    .store
                    .github_device_transport_current(actor, target, clock.now()?)
                    .await
                    .map_err(ServiceError::from)?
                    && Instant::now() < deadline
                {
                    let update = tokio::time::timeout_at(deadline, async {
                        let provider = self.github.provider.as_ref().map_err(|error| *error)?;
                        let codes = DeviceChallenge::from_secret(&challenge)?;
                        let poll_now = clock.now()?;
                        if Instant::now() >= deadline {
                            return Ok(GitHubDeviceUpdate::Failed(
                                GitHubDeviceFailure::MissingResult,
                            ));
                        }
                        match provider
                            .poll_device(&client_id, &codes, poll_now, deadline, async {
                                let now =
                                    clock.now().map_err(|_| GitHubProviderError::Unavailable)?;
                                self.store
                                    .github_device_transport_current(actor, target, now)
                                    .await
                                    .map_err(|_| GitHubProviderError::Unavailable)
                            })
                            .await?
                        {
                            DevicePoll::Pending => Ok(GitHubDeviceUpdate::Pending),
                            DevicePoll::SlowDown => Ok(GitHubDeviceUpdate::SlowDown),
                            DevicePoll::Authorized(user) => {
                                let credential = self
                                    .store
                                    .github_app_credential(
                                        actor,
                                        target.scope,
                                        target.registration_id,
                                        clock.now()?,
                                    )
                                    .await
                                    .map_err(ServiceError::from)?;
                                if credential.registration.revision != registration_revision
                                    || !self
                                        .store
                                        .github_device_transport_current(
                                            actor,
                                            target,
                                            clock.now()?,
                                        )
                                        .await
                                        .map_err(ServiceError::from)?
                                {
                                    return Ok(GitHubDeviceUpdate::Failed(
                                        GitHubDeviceFailure::Superseded,
                                    ));
                                }
                                if Instant::now() >= deadline {
                                    return Ok(GitHubDeviceUpdate::Failed(
                                        GitHubDeviceFailure::MissingResult,
                                    ));
                                }
                                provider
                                    .verify_app_user(&client_id, &credential.client_secret, &user)
                                    .await?;
                                Ok::<_, GitHubConnectionError>(GitHubDeviceUpdate::Authorized(
                                    VerifiedGitHubUser {
                                        token_bundle: user.token_bundle()?,
                                        actor_id: user.actor.id,
                                        login: user.actor.login,
                                        expires_at: user.access.expires_at_ms,
                                    },
                                ))
                            }
                        }
                    })
                    .await;
                    match update {
                        Ok(Ok(update)) => update,
                        Ok(Err(GitHubConnectionError::Provider(error))) => {
                            GitHubDeviceUpdate::Failed(device_failure(error))
                        }
                        Ok(Err(_)) => GitHubDeviceUpdate::Failed(GitHubDeviceFailure::Provider),
                        Err(_) => GitHubDeviceUpdate::Failed(GitHubDeviceFailure::MissingResult),
                    }
                } else {
                    GitHubDeviceUpdate::Failed(GitHubDeviceFailure::MissingResult)
                };
                let view = self
                    .store
                    .finish_github_device(actor, target, result, clock.now()?)
                    .await
                    .map_err(ServiceError::from)?;
                Ok(view.try_into()?)
            }
        }
    }

    pub async fn cancel_github_device<'actor>(
        &self,
        actor: impl Into<OwnerAdmission<'actor>> + Send,
        target: GitHubDeviceTarget<'_>,
        clock: AcceptanceTime,
    ) -> Result<GitHubAppDeviceView, GitHubConnectionError> {
        let actor = actor.into();
        let view = self
            .store
            .finish_github_device(actor, target, GitHubDeviceUpdate::Cancel, clock.now()?)
            .await
            .map_err(ServiceError::from)?;
        Ok(view.try_into()?)
    }
}

fn device_deadline(observed_at: Instant, accepted_at: i64, expires_at: i64) -> Instant {
    observed_at
        + Duration::from_millis(u64::try_from(expires_at.saturating_sub(accepted_at)).unwrap_or(0))
}

fn device_failure(error: GitHubProviderError) -> GitHubDeviceFailure {
    match error {
        GitHubProviderError::DeviceExpired => GitHubDeviceFailure::Expired,
        GitHubProviderError::DeviceDisabled => GitHubDeviceFailure::Configuration,
        GitHubProviderError::Rejected => GitHubDeviceFailure::Access,
        GitHubProviderError::TimedOut => GitHubDeviceFailure::MissingResult,
        _ => GitHubDeviceFailure::Provider,
    }
}
