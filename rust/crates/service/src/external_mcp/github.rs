//! Issue effective GitHub credentials inside Control for a verified binding.
use parking_lot::Mutex;
use std::{collections::VecDeque, sync::Arc, time::Duration};

use chapchoo_crypto::{ExternalSecret, SecretDigest};
use chapchoo_persistence::{
    AuthenticationScope, BoundExternalMcpTarget, ConnectorSource, GitHubAppUserCredential,
    GitHubConnectionIdentity, GitHubGrantPrincipal, GitHubGrantTarget, GitHubRotationUpdate,
    GitHubUserCredentialAdmission, McpBearer, McpEndpoint, McpExecutionScope, McpTestTarget,
    RuntimeGitHubPrincipal, Store, VerifiedGitHubUser,
};
use tokio::{sync::Semaphore, time::Instant};

use super::McpDiscoveryFailure;
use crate::{
    AcceptanceTime,
    github::{
        GitHubActor, GitHubProvider, GitHubProviderError, GitHubScopeRequest, GitHubUserGrant,
    },
};

const ENDPOINT: &str = "https://api.githubcopilot.com/mcp/";

#[derive(Clone, Copy)]
pub(super) struct GitHubUse<'a> {
    pub store: &'a Store,
    pub connector: &'a ConnectorSource<'a>,
    pub execution: &'a McpExecutionScope<'a>,
    pub integration_id: &'a str,
    pub settings: &'a SecretDigest,
}

pub(super) struct ResolvedBearer {
    pub token: ExternalSecret,
    pub grant_revision: Option<String>,
}

struct RefreshInputs {
    principal: RuntimeGitHubPrincipal,
    registration_scope: AuthenticationScope,
    registration_id: String,
    registration_revision: String,
    grant_id: String,
    client_id: String,
    client_secret: ExternalSecret,
}

#[derive(Clone, Debug)]
pub(super) struct GitHubToolCredentials {
    provider: Result<GitHubProvider, GitHubProviderError>,
    slots: Arc<Semaphore>,
    cache: Arc<Mutex<VecDeque<CachedCredential>>>,
}

const CREDENTIAL_CACHE_LIMIT: usize = 32;

#[derive(Debug)]
struct CachedCredential {
    settings: SecretDigest,
    grant_revision: Option<String>,
    token: ExternalSecret,
    expires_at: i64,
}

impl GitHubToolCredentials {
    pub(super) fn new() -> Self {
        Self {
            provider: GitHubProvider::new(),
            slots: Arc::new(Semaphore::new(16)),
            cache: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub(super) async fn comment_target(
        &self,
        token: &ExternalSecret,
        owner: &str,
        repository: &str,
        number: u64,
    ) -> Option<crate::github::GitHubCommentTarget> {
        self.provider
            .as_ref()
            .ok()?
            .comment_target(token, owner, repository, number)
            .await
            .ok()
    }

    pub(super) async fn target(
        &self,
        target: BoundExternalMcpTarget,
        usage: GitHubUse<'_>,
        deadline: Instant,
    ) -> Result<(McpTestTarget, Option<String>), McpDiscoveryFailure> {
        let target = match target {
            BoundExternalMcpTarget::Mcp(target) => return Ok((target, None)),
            BoundExternalMcpTarget::GitHub(target) => *target,
        };
        let bearer = self.resolve(target, usage, deadline).await?;
        Ok((
            McpTestTarget {
                endpoint: McpEndpoint::parse(ENDPOINT)
                    .map_err(|_| McpDiscoveryFailure::DestinationDenied)?,
                bearer: Some(
                    McpBearer::from_secret(bearer.token)
                        .map_err(|_| McpDiscoveryFailure::Authentication)?,
                ),
            },
            bearer.grant_revision,
        ))
    }

    pub(super) async fn resolve(
        &self,
        target: chapchoo_persistence::SavedGitHubConnection,
        usage: GitHubUse<'_>,
        deadline: Instant,
    ) -> Result<ResolvedBearer, McpDiscoveryFailure> {
        let bearer = self.issue(target, usage, deadline).await?;
        tokio::time::timeout_at(
            deadline,
            usage.store.verify_github_bearer(
                usage.connector,
                usage.execution,
                usage.integration_id,
                usage.settings,
                bearer.grant_revision.as_deref(),
                None,
            ),
        )
        .await
        .map_err(|_| McpDiscoveryFailure::TimedOut)?
        .map_err(|error| classify(runtime_failure(error)))?;
        Ok(bearer)
    }

    async fn issue(
        &self,
        target: chapchoo_persistence::SavedGitHubConnection,
        usage: GitHubUse<'_>,
        deadline: Instant,
    ) -> Result<ResolvedBearer, McpDiscoveryFailure> {
        if Instant::now() >= deadline {
            return Err(McpDiscoveryFailure::TimedOut);
        }
        let settings = usage.settings;
        if let GitHubConnectionIdentity::Pat { token, .. } = target.identity {
            return Ok(ResolvedBearer {
                token,
                grant_revision: None,
            });
        }
        let _permit = self
            .slots
            .try_acquire()
            .map_err(|_| McpDiscoveryFailure::Busy)?;
        let provider = self.provider.as_ref().map_err(|error| classify(*error))?;
        let now = AcceptanceTime::System
            .now()
            .map_err(|_| McpDiscoveryFailure::Unavailable)?;
        let grant_revision = match &target.identity {
            GitHubConnectionIdentity::User { grant_revision, .. } => Some(grant_revision.clone()),
            _ => None,
        };
        {
            let mut cache = self.cache.lock();
            cache.retain(|cached| cached.expires_at > now);
            if let Some(cached) = cache.iter().find(|cached| {
                cached.settings.matches_digest(settings) && cached.grant_revision == grant_revision
            }) {
                let token = ExternalSecret::new(cached.token.expose().to_vec())
                    .map_err(|_| McpDiscoveryFailure::InvalidResponse)?;
                return Ok(ResolvedBearer {
                    token,
                    grant_revision,
                });
            }
        }
        let issue = async {
            match target.identity {
                GitHubConnectionIdentity::Pat { .. } => Err(GitHubProviderError::InvalidResponse),
                GitHubConnectionIdentity::User {
                    client_id,
                    client_secret,
                    bundle,
                    expires_at,
                    actor_id,
                    grant_revision,
                    grant_id,
                    registration_id,
                    registration_revision,
                    registration_scope,
                    login,
                    installation,
                    scope,
                    ..
                } => {
                    let (client_id, client_secret, user, grant_revision) =
                        if expires_at.is_some_and(|expiry| expiry <= now.saturating_add(8_000)) {
                            let principal = RuntimeGitHubPrincipal::new(
                                usage.connector,
                                usage.execution,
                                usage.integration_id,
                                &target.credential_revision,
                            );
                            self.refresh_runtime_user(
                                usage.store,
                                RefreshInputs {
                                    principal,
                                    registration_scope,
                                    registration_id,
                                    registration_revision,
                                    grant_id,
                                    client_id,
                                    client_secret,
                                },
                                deadline,
                            )
                            .await?
                        } else {
                            let user = GitHubUserGrant::from_bundle(
                                GitHubActor {
                                    id: actor_id,
                                    login,
                                },
                                &bundle,
                            )?;
                            (client_id, client_secret, user, grant_revision)
                        };
                    let token = provider
                        .scoped_user_access(
                            &client_id,
                            &client_secret,
                            &user,
                            GitHubScopeRequest {
                                installation,
                                scope: &scope,
                                now_ms: now,
                                deadline,
                            },
                        )
                        .await?;
                    Ok((token, Some(grant_revision)))
                }
                GitHubConnectionIdentity::Bot {
                    app_id,
                    key,
                    actor_id,
                    installation,
                    scope,
                    ..
                } => {
                    let issued = provider
                        .scoped_bot_access(
                            app_id,
                            &key,
                            GitHubScopeRequest {
                                installation,
                                scope: &scope,
                                now_ms: now,
                                deadline,
                            },
                        )
                        .await?;
                    if issued.actor.id != actor_id {
                        return Err(GitHubProviderError::Rejected);
                    }
                    Ok((issued.access, None))
                }
            }
        };
        let (issued, grant_revision) = tokio::time::timeout_at(deadline, issue)
            .await
            .map_err(|_| McpDiscoveryFailure::TimedOut)?
            .map_err(classify)?;
        if let Some(expires_at) = issued.expires_at_ms.filter(|expiry| *expiry > now) {
            let cached = ExternalSecret::new(issued.token.expose().to_vec())
                .map_err(|_| McpDiscoveryFailure::InvalidResponse)?;
            let mut cache = self.cache.lock();
            cache.retain(|cached| !cached.settings.matches_digest(settings));
            if cache.len() >= CREDENTIAL_CACHE_LIMIT {
                cache.pop_front();
            }
            cache.push_back(CachedCredential {
                settings: settings.clone(),
                grant_revision: grant_revision.clone(),
                token: cached,
                expires_at,
            });
        }
        Ok(ResolvedBearer {
            token: issued.token,
            grant_revision,
        })
    }

    async fn refresh_runtime_user(
        &self,
        store: &Store,
        inputs: RefreshInputs,
        deadline: Instant,
    ) -> Result<(String, ExternalSecret, GitHubUserGrant, String), GitHubProviderError> {
        let provider = self.provider.as_ref().map_err(|error| *error)?.clone();
        let store = store.clone();
        let task = tokio::spawn(refresh_owned(store, provider, inputs, deadline));
        tokio::time::timeout_at(deadline, task)
            .await
            .map_err(|_| GitHubProviderError::TimedOut)?
            .map_err(|_| GitHubProviderError::Unavailable)?
    }
}

async fn refresh_owned(
    store: Store,
    provider: GitHubProvider,
    inputs: RefreshInputs,
    deadline: Instant,
) -> Result<(String, ExternalSecret, GitHubUserGrant, String), GitHubProviderError> {
    let clock = AcceptanceTime::System;
    let until = clock
        .now()
        .map_err(|_| GitHubProviderError::Unavailable)?
        .saturating_add(
            i64::try_from(
                deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis(),
            )
            .unwrap_or(0),
        );
    let principal = GitHubGrantPrincipal::Execution(&inputs.principal);
    let target = GitHubGrantTarget {
        scope: &inputs.registration_scope,
        registration_id: &inputs.registration_id,
        grant_id: &inputs.grant_id,
    };
    loop {
        let now = clock.now().map_err(|_| GitHubProviderError::Unavailable)?;
        if now >= until || Instant::now() >= deadline {
            return Err(GitHubProviderError::TimedOut);
        }
        let step = store
            .admit_github_user_credential(principal, target, now, until)
            .await
            .map_err(runtime_failure)?;
        match step {
            GitHubUserCredentialAdmission::Current(grant) => {
                let user = runtime_material(&grant)?;
                return Ok((inputs.client_id, inputs.client_secret, user, grant.revision));
            }
            GitHubUserCredentialAdmission::SignInRequired => {
                return Err(GitHubProviderError::Rejected);
            }
            GitHubUserCredentialAdmission::AwaitRotation { .. } => {
                tokio::time::sleep_until(deadline.min(Instant::now() + Duration::from_millis(150)))
                    .await;
            }
            GitHubUserCredentialAdmission::Rotate { grant, step } => {
                let material = runtime_material(&grant);
                let mut update = GitHubRotationUpdate::NotDispatched;
                let mut outcome = Err(GitHubProviderError::Rejected);
                if let Ok(user) = material
                    && inputs.registration_revision == step.registration_revision
                    && Instant::now() < deadline
                    && store
                        .start_github_user_rotation(
                            principal,
                            target,
                            &step,
                            clock.now().map_err(|_| GitHubProviderError::Unavailable)?,
                        )
                        .await
                        .map_err(runtime_failure)?
                    && Instant::now() < deadline
                {
                    match tokio::time::timeout_at(
                        deadline,
                        provider.refresh_user(
                            &inputs.client_id,
                            &inputs.client_secret,
                            &user,
                            now,
                            deadline,
                        ),
                    )
                    .await
                    {
                        Ok(Ok(user)) => match user.token_bundle() {
                            Ok(bundle) => {
                                outcome = Ok(());
                                update = GitHubRotationUpdate::Authorized(VerifiedGitHubUser {
                                    actor_id: user.actor.id,
                                    login: user.actor.login,
                                    token_bundle: bundle,
                                    expires_at: user.access.expires_at_ms,
                                });
                            }
                            Err(error) => {
                                outcome = Err(error);
                                update = GitHubRotationUpdate::Failed;
                            }
                        },
                        Ok(Err(error)) => {
                            outcome = Err(error);
                            update = GitHubRotationUpdate::Failed;
                        }
                        Err(_) => {
                            outcome = Err(GitHubProviderError::TimedOut);
                            update = GitHubRotationUpdate::Failed;
                        }
                    }
                }
                let committed = store
                    .finish_github_user_rotation(
                        &step,
                        update,
                        clock.now().map_err(|_| GitHubProviderError::Unavailable)?,
                    )
                    .await
                    .map_err(runtime_failure)?;
                outcome?;
                if !committed {
                    return Err(GitHubProviderError::Rejected);
                }
            }
        }
    }
}

fn runtime_material(
    grant: &GitHubAppUserCredential,
) -> Result<GitHubUserGrant, GitHubProviderError> {
    GitHubUserGrant::from_bundle(
        GitHubActor {
            id: grant.actor_id,
            login: grant.login.clone(),
        },
        &grant.bundle,
    )
}

fn runtime_failure(error: chapchoo_persistence::StoreError) -> GitHubProviderError {
    use chapchoo_persistence::StoreError;
    match error {
        StoreError::InvalidTransition
        | StoreError::NotFound
        | StoreError::Conflict
        | StoreError::Unauthenticated
        | StoreError::Forbidden => GitHubProviderError::Rejected,
        _ => GitHubProviderError::Unavailable,
    }
}

fn classify(error: GitHubProviderError) -> McpDiscoveryFailure {
    match error {
        GitHubProviderError::Rejected
        | GitHubProviderError::Scope
        | GitHubProviderError::DeviceExpired
        | GitHubProviderError::DeviceDisabled => McpDiscoveryFailure::Authentication,
        GitHubProviderError::TimedOut => McpDiscoveryFailure::TimedOut,
        GitHubProviderError::Unavailable => McpDiscoveryFailure::Unavailable,
        GitHubProviderError::InvalidResponse => McpDiscoveryFailure::InvalidResponse,
    }
}
