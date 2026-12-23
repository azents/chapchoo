use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    num::NonZeroU64,
    str,
    sync::Arc,
    time::Duration,
};

use chapchoo_crypto::ExternalSecret;
use chapchoo_domain::{
    GitHubAccess, GitHubPermission, GitHubRepositoryId, GitHubScope, is_github_app_client_id,
};
use http_body_util::{BodyExt as _, Full, Limited};
use octocrab::{
    AuthState, OctoBody, Octocrab, OctocrabBuilder,
    auth::{AppAuth, Continue, DeviceCodes, EncodingKey, TokenResponse},
    models::{
        AppId, Author, InstallationId, RepositoryId, UserId,
        apps::{CreateInstallationAccessToken, CreateScopedAccessToken},
    },
    secrecy::{ExposeSecret, SecretString},
    service::middleware::{
        base_uri::BaseUriLayer, extra_headers::ExtraHeadersLayer,
        reqwest_connector::ReqwestConnector,
    },
};
use reqwest::header::{ACCEPT, HeaderName, HeaderValue, USER_AGENT};
use rustls_platform_verifier::BuilderVerifierExt as _;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tower::{ServiceExt as _, service_fn};
use zeroize::Zeroizing;

const API: &str = "https://api.github.com";
const LOGIN: &str = "https://github.com";
const VERIFY_DEVICE: &str = "https://github.com/login/device";
const MAX_REFRESH_RESPONSE: usize = 64 * 1024;
// Installation issuance can return a complete description for each of up to
// 500 repositories. Bound that response separately from OAuth token exchange.
const MAX_INSTALLATION_RESPONSE: usize = 8 * 1024 * 1024;
const TOKEN_URL: &str = "https://github.com/login/oauth/access_token";

pub(crate) enum GitHubScopeOrigin<'a> {
    User(&'a GitHubUserGrant),
    Bot {
        app: NonZeroU64,
        private_key: &'a ExternalSecret,
    },
}

#[derive(Debug)]
pub struct GitHubInstallationChoice {
    pub id: NonZeroU64,
    pub account_id: NonZeroU64,
    pub account: String,
    pub permissions: BTreeMap<GitHubPermission, GitHubAccess>,
}

#[derive(Debug)]
pub struct GitHubRepositoryChoice {
    pub id: NonZeroU64,
    pub full_name: String,
}

#[derive(Debug)]
pub struct GitHubScopeChoices {
    pub actor_login: String,
    pub installations: Vec<GitHubInstallationChoice>,
    pub repositories: Vec<GitHubRepositoryChoice>,
    pub next_page: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize)]
struct GitHubRefreshLifetime {
    refresh_token_expires_in: Option<usize>,
}

impl oauth2::ExtraTokenFields for GitHubRefreshLifetime {}

type GitHubOAuth = oauth2::Client<
    oauth2::basic::BasicErrorResponse,
    oauth2::StandardTokenResponse<GitHubRefreshLifetime, oauth2::basic::BasicTokenType>,
    oauth2::basic::BasicTokenIntrospectionResponse,
    oauth2::StandardRevocableToken,
    oauth2::basic::BasicRevocationErrorResponse,
>;

#[derive(Debug, Clone, Copy, Error, PartialEq, Eq)]
pub enum GitHubProviderError {
    #[error("GitHub rejected the supplied credential")]
    Rejected,
    #[error("GitHub could not provide the selected repository access")]
    Scope,
    #[error("GitHub returned an invalid response")]
    InvalidResponse,
    #[error("GitHub is unavailable")]
    Unavailable,
    #[error("GitHub authorization timed out")]
    TimedOut,
    #[error("The GitHub device code expired")]
    DeviceExpired,
    #[error("Device authorization is disabled for this GitHub App")]
    DeviceDisabled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitHubActor {
    pub id: NonZeroU64,
    pub login: String,
}

impl TryFrom<Author> for GitHubActor {
    type Error = GitHubProviderError;

    fn try_from(value: Author) -> Result<Self, Self::Error> {
        let id = NonZeroU64::new(value.id.0).ok_or(GitHubProviderError::InvalidResponse)?;
        if value.login.is_empty()
            || value.login.len() > 128
            || !value
                .login
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_[]".contains(&byte))
        {
            return Err(GitHubProviderError::InvalidResponse);
        }
        Ok(Self {
            id,
            login: value.login,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GitHubScopeRequest<'a> {
    pub installation: NonZeroU64,
    pub scope: &'a GitHubScope,
    pub now_ms: i64,
    pub deadline: tokio::time::Instant,
}

fn ensure_provider_deadline(deadline: tokio::time::Instant) -> Result<(), GitHubProviderError> {
    if tokio::time::Instant::now() >= deadline {
        return Err(GitHubProviderError::TimedOut);
    }
    Ok(())
}

#[derive(Debug)]
pub struct GitHubCredential {
    pub token: ExternalSecret,
    pub expires_at_ms: Option<i64>,
}

#[derive(Debug)]
pub struct GitHubBotGrant {
    pub actor: GitHubActor,
    pub access: GitHubCredential,
}

#[derive(Debug)]
pub struct GitHubUserGrant {
    pub actor: GitHubActor,
    pub access: GitHubCredential,
    pub refresh: Option<GitHubCredential>,
}

pub struct DeviceChallenge {
    codes: DeviceCodes,
}

impl fmt::Debug for DeviceChallenge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DeviceChallenge([REDACTED])")
    }
}

impl DeviceChallenge {
    pub fn verification_uri(&self) -> &'static str {
        VERIFY_DEVICE
    }

    pub fn user_code(&self) -> &str {
        &self.codes.user_code
    }

    pub fn expires_in(&self) -> Duration {
        Duration::from_secs(self.codes.expires_in)
    }

    pub fn interval(&self) -> Duration {
        Duration::from_secs(self.codes.interval)
    }

    pub fn device_code(&self) -> &str {
        &self.codes.device_code
    }
}

impl DeviceChallenge {
    pub(crate) fn to_secret(&self) -> Result<ExternalSecret, GitHubProviderError> {
        #[derive(Serialize)]
        struct PrivateDevice<'a> {
            device_code: &'a str,
            user_code: &'a str,
            verification_uri: &'static str,
            expires_in: u64,
            interval: u64,
        }
        let wire = PrivateDevice {
            device_code: &self.codes.device_code,
            user_code: &self.codes.user_code,
            verification_uri: VERIFY_DEVICE,
            expires_in: self.codes.expires_in,
            interval: self.codes.interval,
        };
        let bytes = serde_json::to_vec(&wire).map_err(|_| GitHubProviderError::InvalidResponse)?;
        ExternalSecret::new(bytes).map_err(|_| GitHubProviderError::InvalidResponse)
    }

    pub(crate) fn from_secret(secret: &ExternalSecret) -> Result<Self, GitHubProviderError> {
        let codes: DeviceCodes = serde_json::from_slice(secret.expose())
            .map_err(|_| GitHubProviderError::InvalidResponse)?;
        validate_device(&codes)?;
        Ok(Self { codes })
    }
}

impl Drop for DeviceChallenge {
    fn drop(&mut self) {
        use zeroize::Zeroize as _;
        self.codes.device_code.zeroize();
        self.codes.user_code.zeroize();
    }
}

impl GitHubUserGrant {
    pub(crate) fn from_bundle(
        actor: GitHubActor,
        bundle: &ExternalSecret,
    ) -> Result<Self, GitHubProviderError> {
        #[derive(Deserialize, zeroize::ZeroizeOnDrop)]
        struct PrivateTokens {
            access: String,
            access_expires_at_ms: Option<i64>,
            refresh: Option<String>,
            refresh_expires_at_ms: Option<i64>,
        }
        let saved: PrivateTokens = serde_json::from_slice(bundle.expose())
            .map_err(|_| GitHubProviderError::InvalidResponse)?;
        let access = credential(&saved.access, saved.access_expires_at_ms)?;
        let refresh = saved
            .refresh
            .as_deref()
            .map(|token| credential(token, saved.refresh_expires_at_ms))
            .transpose()?;
        Ok(Self {
            actor,
            access,
            refresh,
        })
    }

    pub(crate) fn token_bundle(&self) -> Result<ExternalSecret, GitHubProviderError> {
        #[derive(Serialize)]
        struct PrivateTokens<'a> {
            access: &'a str,
            access_expires_at_ms: Option<i64>,
            refresh: Option<&'a str>,
            refresh_expires_at_ms: Option<i64>,
        }
        let wire = PrivateTokens {
            access: token_text(&self.access.token)?,
            access_expires_at_ms: self.access.expires_at_ms,
            refresh: self
                .refresh
                .as_ref()
                .map(|value| token_text(&value.token))
                .transpose()?,
            refresh_expires_at_ms: self.refresh.as_ref().and_then(|value| value.expires_at_ms),
        };
        let bytes = serde_json::to_vec(&wire).map_err(|_| GitHubProviderError::InvalidResponse)?;
        ExternalSecret::new(bytes).map_err(|_| GitHubProviderError::InvalidResponse)
    }
}

#[derive(Debug)]
pub enum DevicePoll {
    Pending,
    SlowDown,
    Authorized(GitHubUserGrant),
}

pub(crate) struct GitHubCommentTarget {
    pub issue_id: u64,
    pub repository_id: u64,
    pub owner_id: u64,
    pub repository: String,
    pub pull_request: bool,
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct GitHubProvider {
    http: reqwest::Client,
}

impl GitHubProvider {
    pub fn new() -> Result<Self, GitHubProviderError> {
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .and_then(|builder| builder.with_platform_verifier())
        .map_err(|_| GitHubProviderError::Unavailable)?
        .with_no_client_auth();
        let http = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| GitHubProviderError::Unavailable)?;
        Ok(Self { http })
    }

    pub async fn pat_actor(
        &self,
        token: &ExternalSecret,
    ) -> Result<GitHubActor, GitHubProviderError> {
        let token = token_text(token)?;
        if !token.starts_with("ghp_") && !token.starts_with("github_pat_") {
            return Err(GitHubProviderError::Rejected);
        }
        self.actor(token).await
    }

    pub async fn start_device(
        &self,
        client_id: &str,
    ) -> Result<DeviceChallenge, GitHubProviderError> {
        validate_client_id(client_id)?;
        let codes = self
            .device_client()?
            .authenticate_as_device(&SecretString::from(client_id), [] as [&str; 0])
            .await
            .map_err(classify_sdk)?;
        validate_device(&codes)?;
        Ok(DeviceChallenge { codes })
    }

    pub async fn poll_device(
        &self,
        client_id: &str,
        challenge: &DeviceChallenge,
        now_ms: i64,
        deadline: tokio::time::Instant,
        live_claim: impl std::future::Future<Output = Result<bool, GitHubProviderError>> + Send,
    ) -> Result<DevicePoll, GitHubProviderError> {
        validate_client_id(client_id)?;
        match challenge
            .codes
            .poll_once(&self.device_client()?, &SecretString::from(client_id))
            .await
            .map_err(classify_sdk)?
        {
            TokenResponse::Continue {
                error: Continue::AuthorizationPending,
            } => Ok(DevicePoll::Pending),
            TokenResponse::Continue {
                error: Continue::SlowDown,
            } => Ok(DevicePoll::SlowDown),
            TokenResponse::Ok(token) => {
                if !token.token_type.eq_ignore_ascii_case("bearer") {
                    return Err(GitHubProviderError::InvalidResponse);
                }
                let access = token.access_token.expose_secret();
                if !live_claim.await? {
                    return Err(GitHubProviderError::Rejected);
                }
                if tokio::time::Instant::now() >= deadline {
                    return Err(GitHubProviderError::TimedOut);
                }
                let actor = self.actor(access).await?;
                let access = credential(access, expiry(now_ms, token.expires_in)?)?;
                let refresh = token
                    .refresh_token
                    .map(|value| {
                        credential(
                            value.expose_secret(),
                            expiry(now_ms, token.refresh_token_expires_in)?,
                        )
                    })
                    .transpose()?;
                Ok(DevicePoll::Authorized(GitHubUserGrant {
                    actor,
                    access,
                    refresh,
                }))
            }
        }
    }

    /// Rotate once. The owner must serialize rotation and fence publication by revision.
    #[expect(
        clippy::manual_async_fn,
        reason = "State the Send contract for the detached service task"
    )]
    pub fn refresh_user<'a>(
        &'a self,
        client_id: &'a str,
        client_secret: &'a ExternalSecret,
        grant: &'a GitHubUserGrant,
        now_ms: i64,
        deadline: tokio::time::Instant,
    ) -> impl std::future::Future<Output = Result<GitHubUserGrant, GitHubProviderError>> + Send + 'a
    {
        async move {
            use oauth2::{
                AuthType, ClientId, ClientSecret, RefreshToken, TokenResponse as _, TokenUrl,
            };

            validate_client_id(client_id)?;
            let refresh = grant
                .refresh
                .as_ref()
                .ok_or(GitHubProviderError::Rejected)?;
            if refresh
                .expires_at_ms
                .is_some_and(|expires| expires <= now_ms)
            {
                return Err(GitHubProviderError::Rejected);
            }
            let sdk = GitHubOAuth::new(ClientId::new(client_id.to_owned()))
                .set_auth_type(AuthType::RequestBody)
                .set_client_secret(ClientSecret::new(token_text(client_secret)?.to_owned()))
                .set_token_uri(
                    TokenUrl::new(TOKEN_URL.to_owned())
                        .map_err(|_| GitHubProviderError::Unavailable)?,
                );
            let refresh = RefreshToken::new(token_text(&refresh.token)?.to_owned());
            let http = self.http.clone();
            let transport = move |request| Self::refresh_http(http.clone(), request);
            let token = sdk
                .exchange_refresh_token(&refresh)
                .request_async(&transport)
                .await
                .map_err(|error| match error {
                    oauth2::RequestTokenError::Request(failure) => failure,
                    oauth2::RequestTokenError::ServerResponse(response)
                        if invalid_refresh(response.error()) =>
                    {
                        GitHubProviderError::Rejected
                    }
                    _ => GitHubProviderError::InvalidResponse,
                })?;
            if token.token_type() != &oauth2::basic::BasicTokenType::Bearer {
                return Err(GitHubProviderError::InvalidResponse);
            }
            let access = token.access_token().secret();
            if tokio::time::Instant::now() >= deadline {
                return Err(GitHubProviderError::TimedOut);
            }
            let actor = self.actor(access).await?;
            if actor.id != grant.actor.id {
                return Err(GitHubProviderError::Rejected);
            }
            let access_lifetime = token
                .expires_in()
                .map(|duration| usize::try_from(duration.as_secs()))
                .transpose()
                .map_err(|_| GitHubProviderError::InvalidResponse)?;
            let next_refresh = token
                .refresh_token()
                .ok_or(GitHubProviderError::InvalidResponse)?;
            Ok(GitHubUserGrant {
                actor,
                access: credential(access, expiry(now_ms, access_lifetime)?)?,
                refresh: Some(credential(
                    next_refresh.secret(),
                    expiry(now_ms, token.extra_fields().refresh_token_expires_in)?,
                )?),
            })
        }
    }

    async fn refresh_http(
        http: reqwest::Client,
        request: oauth2::HttpRequest,
    ) -> Result<oauth2::HttpResponse, GitHubProviderError> {
        if request.method() != oauth2::http::Method::POST || request.uri() != TOKEN_URL {
            return Err(GitHubProviderError::InvalidResponse);
        }
        let (parts, body) = request.into_parts();
        let mut response = http
            .post(TOKEN_URL)
            .headers(parts.headers)
            .body(body)
            .send()
            .await
            .map_err(|error| {
                if error.is_timeout() {
                    GitHubProviderError::TimedOut
                } else {
                    GitHubProviderError::Unavailable
                }
            })?;
        let status = response.status();
        if !status.is_success() && status.as_u16() != 400 {
            return Err(GitHubProviderError::Unavailable);
        }
        let mut body = Zeroizing::new(Vec::new());
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| GitHubProviderError::Unavailable)?
        {
            if body.len().saturating_add(chunk.len()) > MAX_REFRESH_RESPONSE {
                return Err(GitHubProviderError::InvalidResponse);
            }
            body.extend_from_slice(&chunk);
        }
        oauth2::http::Response::builder()
            .status(status)
            .body(body.to_vec())
            .map_err(|_| GitHubProviderError::InvalidResponse)
    }

    pub(crate) async fn verify_app_user(
        &self,
        client_id: &str,
        client_secret: &ExternalSecret,
        user: &GitHubUserGrant,
    ) -> Result<(), GitHubProviderError> {
        validate_client_id(client_id)?;
        let client = Octocrab::builder()
            .basic_auth(client_id.to_owned(), token_text(client_secret)?.to_owned())
            .build_with_reqwest(self.http.clone())
            .map_err(classify_sdk)?;
        let access = token_text(&user.access.token)?;
        let record = client
            .apps()
            .application(client_id)
            .check_token(access)
            .await
            .map_err(classify_sdk)?;
        let echoed = Zeroizing::new(record.token);
        if echoed.as_str() != access
            || record.app.client_id != client_id
            || record.user.as_ref().map(|author| author.id) != Some(UserId(user.actor.id.get()))
        {
            return Err(GitHubProviderError::Rejected);
        }
        Ok(())
    }

    pub(crate) async fn comment_target(
        &self,
        token: &ExternalSecret,
        owner: &str,
        repository: &str,
        number: u64,
    ) -> Result<GitHubCommentTarget, GitHubProviderError> {
        let client = self.bearer_client(token_text(token)?)?;
        let issues = client.issues(owner, repository);
        let repos = client.repos(owner, repository);
        let (issue, repo) =
            tokio::try_join!(issues.get(number), repos.get()).map_err(classify_sdk)?;
        let full_name = repo.full_name.ok_or(GitHubProviderError::InvalidResponse)?;
        let repo_owner = repo.owner.ok_or(GitHubProviderError::InvalidResponse)?;
        let expected = format!("{owner}/{repository}");
        let kind = if issue.pull_request.is_some() {
            "pull"
        } else {
            "issues"
        };
        let url = format!("https://github.com/{full_name}/{kind}/{number}");
        if issue.number != number
            || !full_name.eq_ignore_ascii_case(&expected)
            || issue.repository_url != repo.url
            || repo.url.as_str() != format!("https://api.github.com/repos/{full_name}")
            || issue.html_url.as_str() != url
            || issue.id.0 == 0
            || repo.id.0 == 0
            || repo_owner.id.0 == 0
        {
            return Err(GitHubProviderError::InvalidResponse);
        }
        Ok(GitHubCommentTarget {
            issue_id: issue.id.0,
            repository_id: repo.id.0,
            owner_id: repo_owner.id.0,
            repository: full_name,
            pull_request: issue.pull_request.is_some(),
            url,
        })
    }

    pub(crate) async fn scope_choices(
        &self,
        origin: GitHubScopeOrigin<'_>,
        installation: Option<NonZeroU64>,
        page: u32,
    ) -> Result<GitHubScopeChoices, GitHubProviderError> {
        const PAGE_SIZE: u8 = 25;
        if page == 0 || page > 100 {
            return Err(GitHubProviderError::Scope);
        }
        let (client, bot, actor_login) = match origin {
            GitHubScopeOrigin::User(user) => (
                self.bearer_client(token_text(&user.access.token)?)?,
                false,
                user.actor.login.clone(),
            ),
            GitHubScopeOrigin::Bot { app, private_key } => {
                let key = EncodingKey::from_rsa_pem(private_key.expose())
                    .map_err(|_| GitHubProviderError::Rejected)?;
                let client = Octocrab::builder()
                    .app(AppId(app.get()), key)
                    .build_with_reqwest(self.http.clone())
                    .map_err(classify_sdk)?;
                let app = client.apps().get().await.map_err(classify_sdk)?;
                let slug = app
                    .slug
                    .filter(|slug| validate_app_slug(slug))
                    .ok_or(GitHubProviderError::InvalidResponse)?;
                (client, true, format!("{slug}[bot]"))
            }
        };
        if let Some(installation) = installation {
            let installation = InstallationId(installation.get());
            let (repositories, total_count) = if bot {
                let mut request = CreateInstallationAccessToken::default();
                request.permissions = Some(HashMap::from([("metadata".into(), "read".into())]));
                let token = client
                    .apps()
                    .create_installation_access_token(installation, &request)
                    .await
                    .map_err(classify_sdk)?;
                let token = Zeroizing::new(token.token);
                let page = self
                    .bearer_client(&token)?
                    .apps()
                    .installation_repositories()
                    .per_page(PAGE_SIZE)
                    .page(page)
                    .send()
                    .await
                    .map_err(classify_sdk)?;
                (page.repositories, page.total_count)
            } else {
                let page = client
                    .current()
                    .installation_repositories(installation)
                    .per_page(PAGE_SIZE)
                    .page(page)
                    .send()
                    .await
                    .map_err(classify_sdk)?;
                (page.repositories, page.total_count)
            };
            let repositories = repositories
                .into_iter()
                .map(|repo| {
                    Ok(GitHubRepositoryChoice {
                        id: NonZeroU64::new(repo.id.0)
                            .ok_or(GitHubProviderError::InvalidResponse)?,
                        full_name: repo
                            .full_name
                            .filter(|name| name.len() <= 320)
                            .ok_or(GitHubProviderError::InvalidResponse)?,
                    })
                })
                .collect::<Result<Vec<_>, GitHubProviderError>>()?;
            return Ok(GitHubScopeChoices {
                actor_login,
                installations: Vec::new(),
                repositories,
                next_page: (usize::try_from(page).unwrap_or(0) * usize::from(PAGE_SIZE)
                    < total_count)
                    .then_some(page + 1),
            });
        }
        #[derive(Deserialize)]
        struct InstallationPage {
            installations: Vec<InstallationChoices>,
        }
        #[derive(Deserialize)]
        struct InstallationChoices {
            id: NonZeroU64,
            account: Author,
            permissions: BTreeMap<String, String>,
            suspended_at: Option<String>,
        }
        // Octocrab's installation model does not retain all repository permissions.
        // Decode the small public installation response using the same authenticated SDK.
        let values = if bot {
            client
                .get::<Vec<InstallationChoices>, _, _>(
                    "/app/installations",
                    Some(&[("page", page), ("per_page", u32::from(PAGE_SIZE))]),
                )
                .await
                .map_err(classify_sdk)?
        } else {
            client
                .get::<InstallationPage, _, _>(
                    "/user/installations",
                    Some(&[("page", page), ("per_page", u32::from(PAGE_SIZE))]),
                )
                .await
                .map_err(classify_sdk)?
                .installations
        };
        let next_page = (values.len() == usize::from(PAGE_SIZE)).then_some(page + 1);
        let installations = values
            .into_iter()
            .filter(|value| value.suspended_at.is_none())
            .map(|value| {
                let permissions = [
                    GitHubPermission::Contents,
                    GitHubPermission::Issues,
                    GitHubPermission::PullRequests,
                    GitHubPermission::Actions,
                    GitHubPermission::Discussions,
                ]
                .into_iter()
                .filter_map(|permission| {
                    let access = match value.permissions.get(permission.provider_name())?.as_str() {
                        "read" => GitHubAccess::Read,
                        "write" => GitHubAccess::Write,
                        _ => return None,
                    };
                    Some((permission, access))
                })
                .collect();
                Ok(GitHubInstallationChoice {
                    id: value.id,
                    account_id: NonZeroU64::new(value.account.id.0)
                        .ok_or(GitHubProviderError::InvalidResponse)?,
                    account: value.account.login,
                    permissions,
                })
            })
            .collect::<Result<Vec<_>, GitHubProviderError>>()?;
        Ok(GitHubScopeChoices {
            actor_login,
            installations,
            repositories: Vec::new(),
            next_page,
        })
    }

    pub async fn scoped_user_access(
        &self,
        client_id: &str,
        client_secret: &ExternalSecret,
        user: &GitHubUserGrant,
        request: GitHubScopeRequest<'_>,
    ) -> Result<GitHubCredential, GitHubProviderError> {
        let GitHubScopeRequest {
            installation,
            scope,
            now_ms,
            deadline,
        } = request;
        ensure_provider_deadline(deadline)?;
        validate_client_id(client_id)?;
        let client = Octocrab::builder()
            .basic_auth(client_id.to_owned(), token_text(client_secret)?.to_owned())
            .build_with_reqwest(self.http.clone())
            .map_err(classify_sdk)?;
        let issued = client
            .apps()
            .application(client_id)
            .scoped_token(&CreateScopedAccessToken {
                access_token: token_text(&user.access.token)?.to_owned(),
                target: None,
                target_id: Some(scope.account_id().get()),
                repository_ids: Some(scope.repositories().iter().map(|repo| repo.get()).collect()),
                repositories: None,
                permissions: Some(permissions(scope)),
            })
            .await
            .map_err(classify_sdk)?;
        // The SDK response contains private values and must stay in this boundary.
        let token = Zeroizing::new(issued.token);
        let installation_evidence = issued.installation.ok_or(GitHubProviderError::Scope)?;
        if issued.app.client_id != client_id
            || issued.user.as_ref().map(|author| author.id) != Some(UserId(user.actor.id.get()))
            || installation_evidence.account.id.0 != scope.account_id().get()
            || !scope.matches_permissions(&installation_evidence.permissions.into_iter().collect())
        {
            return Err(GitHubProviderError::Scope);
        }
        self.verify_user_repositories(&token, InstallationId(installation.get()), scope, deadline)
            .await?;
        let expires_at_ms = issued.expires_at.map(|time| time.as_millisecond());
        if expires_at_ms.is_some_and(|time| time <= now_ms) {
            return Err(GitHubProviderError::Rejected);
        }
        credential(&token, expires_at_ms)
    }

    pub async fn scoped_bot_access(
        &self,
        app: NonZeroU64,
        private_key: &ExternalSecret,
        request: GitHubScopeRequest<'_>,
    ) -> Result<GitHubBotGrant, GitHubProviderError> {
        let GitHubScopeRequest {
            installation,
            scope,
            now_ms,
            deadline,
        } = request;
        ensure_provider_deadline(deadline)?;
        let key = EncodingKey::from_rsa_pem(private_key.expose())
            .map_err(|_| GitHubProviderError::Rejected)?;
        let app_id = AppId(app.get());
        let installation_id = InstallationId(installation.get());
        let client = Octocrab::builder()
            .app(app_id, key.clone())
            .build_with_reqwest(self.http.clone())
            .map_err(classify_sdk)?;
        let info = client
            .apps()
            .installation(installation_id)
            .await
            .map_err(classify_sdk)?;
        if info.id != installation_id
            || info.app_id != Some(app_id)
            || info.account.id.0 != scope.account_id().get()
            || !matches!(info.target_type.as_deref(), Some("User" | "Organization"))
        {
            return Err(GitHubProviderError::Scope);
        }
        ensure_provider_deadline(deadline)?;
        let app = client.apps().get().await.map_err(classify_sdk)?;
        let slug = app
            .slug
            .filter(|slug| validate_app_slug(slug))
            .ok_or(GitHubProviderError::InvalidResponse)?;
        if app.id != app_id {
            return Err(GitHubProviderError::InvalidResponse);
        }
        let login = format!("{slug}[bot]");
        let client = self.bot_issuance_client(AppAuth { app_id, key }, scope.clone())?;
        let mut request = CreateInstallationAccessToken::default();
        request.repository_ids = Some(
            scope
                .repositories()
                .iter()
                .map(|id| RepositoryId(id.get()))
                .collect(),
        );
        request.permissions = Some(permissions(scope));
        ensure_provider_deadline(deadline)?;
        let issued = client
            .apps()
            .create_installation_access_token(installation_id, &request)
            .await
            .map_err(classify_sdk)?;
        let token = Zeroizing::new(issued.token);
        let expires_at_ms = issued
            .expires_at
            .and_then(|text| text.parse::<jiff::Timestamp>().ok())
            .map(|time| time.as_millisecond())
            .filter(|time| *time > now_ms)
            .ok_or(GitHubProviderError::InvalidResponse)?;
        ensure_provider_deadline(deadline)?;
        let account = self
            .bearer_client(&token)?
            .users(&login)
            .profile()
            .await
            .map_err(classify_sdk)?;
        if account.login != login {
            return Err(GitHubProviderError::InvalidResponse);
        }
        let actor = GitHubActor {
            id: NonZeroU64::new(account.id.0).ok_or(GitHubProviderError::InvalidResponse)?,
            login,
        };
        Ok(GitHubBotGrant {
            actor,
            access: credential(&token, Some(expires_at_ms))?,
        })
    }

    // The installation response model drops valid permission keys. Check the raw
    // evidence through the SDK's public transport boundary before decoding the token.
    fn bot_issuance_client(
        &self,
        auth: AppAuth,
        scope: GitHubScope,
    ) -> Result<Octocrab, GitHubProviderError> {
        let connector = ReqwestConnector::new(self.http.clone());
        let service = service_fn(move |request: oauth2::http::Request<OctoBody>| {
            let connector = connector.clone();
            let scope = scope.clone();
            async move {
                let (parts, body) = connector
                    .oneshot(request)
                    .await
                    .map_err(classify_sdk)?
                    .into_parts();
                let bytes = Limited::new(body, MAX_INSTALLATION_RESPONSE)
                    .collect()
                    .await
                    .map_err(|_| GitHubProviderError::InvalidResponse)?
                    .to_bytes();
                if parts.status.is_success() {
                    verify_installation_scope(&bytes, &scope)?;
                }
                Ok::<_, GitHubProviderError>(oauth2::http::Response::from_parts(
                    parts,
                    Full::new(bytes),
                ))
            }
        });
        let headers = Arc::new(vec![
            (USER_AGENT, HeaderValue::from_static("chapchoo")),
            (
                ACCEPT,
                HeaderValue::from_static("application/vnd.github+json"),
            ),
            (
                HeaderName::from_static("x-github-api-version"),
                HeaderValue::from_static("2026-03-10"),
            ),
        ]);
        OctocrabBuilder::new_empty()
            .with_service(service)
            .with_layer(&BaseUriLayer::new(oauth2::http::Uri::from_static(API)))
            .with_layer(&ExtraHeadersLayer::new(headers))
            .with_auth(AuthState::App(auth))
            .build()
            .map_err(|never| match never {})
    }

    async fn verify_user_repositories(
        &self,
        token: &str,
        installation: InstallationId,
        scope: &GitHubScope,
        deadline: tokio::time::Instant,
    ) -> Result<(), GitHubProviderError> {
        let client = self.bearer_client(token)?;
        let mut repositories = Vec::new();
        for page in 1..=5u32 {
            ensure_provider_deadline(deadline)?;
            let result = client
                .current()
                .installation_repositories(installation)
                .per_page(100u8)
                .page(page)
                .send()
                .await
                .map_err(classify_sdk)?;
            if result.total_count != scope.repositories().len() || result.repositories.is_empty() {
                return Err(GitHubProviderError::Scope);
            }
            for repo in result.repositories {
                if repo.owner.as_ref().map(|owner| owner.id.0) != Some(scope.account_id().get()) {
                    return Err(GitHubProviderError::Scope);
                }
                repositories.push(repo.id);
            }
            if repositories.len() >= result.total_count {
                break;
            }
        }
        if !matches_repositories(scope, repositories) {
            return Err(GitHubProviderError::Scope);
        }
        Ok(())
    }

    async fn actor(&self, token: &str) -> Result<GitHubActor, GitHubProviderError> {
        self.bearer_client(token)?
            .current()
            .user()
            .await
            .map_err(classify_sdk)?
            .try_into()
    }

    fn device_client(&self) -> Result<Octocrab, GitHubProviderError> {
        let connector = ReqwestConnector::new(self.http.clone());
        let transport = service_fn(move |request: oauth2::http::Request<OctoBody>| {
            let connector = connector.clone();
            async move {
                let (parts, body) = connector
                    .oneshot(request)
                    .await
                    .map_err(classify_sdk)?
                    .into_parts();
                let bytes = Limited::new(body, MAX_REFRESH_RESPONSE)
                    .collect()
                    .await
                    .map_err(|_| GitHubProviderError::InvalidResponse)?
                    .to_bytes();
                if parts.status.is_success() {
                    classify_device_response(&bytes)?;
                }
                Ok::<_, GitHubProviderError>(oauth2::http::Response::from_parts(
                    parts,
                    Full::new(bytes),
                ))
            }
        });
        let headers = Arc::new(vec![
            (USER_AGENT, HeaderValue::from_static("chapchoo")),
            (ACCEPT, HeaderValue::from_static("application/json")),
        ]);
        OctocrabBuilder::new_empty()
            .with_service(transport)
            .with_layer(&BaseUriLayer::new(oauth2::http::Uri::from_static(LOGIN)))
            .with_layer(&ExtraHeadersLayer::new(headers))
            .with_auth(AuthState::None)
            .build()
            .map_err(|never| match never {})
    }

    fn bearer_client(&self, token: &str) -> Result<Octocrab, GitHubProviderError> {
        if !ascii_token(token, 8192) {
            return Err(GitHubProviderError::Rejected);
        }
        Octocrab::builder()
            .base_uri(API)
            .map_err(classify_sdk)?
            .personal_token(token.to_owned())
            .build_with_reqwest(self.http.clone())
            .map_err(classify_sdk)
    }
}

fn classify_device_response(bytes: &[u8]) -> Result<(), GitHubProviderError> {
    #[derive(Deserialize)]
    struct ErrorCode<'a> {
        error: Option<&'a str>,
    }
    let code = serde_json::from_slice::<ErrorCode<'_>>(bytes)
        .map_err(|_| GitHubProviderError::InvalidResponse)?;
    match code.error {
        Some("access_denied" | "bad_verification_code" | "incorrect_device_code") => {
            Err(GitHubProviderError::Rejected)
        }
        Some("expired_token") => Err(GitHubProviderError::DeviceExpired),
        Some("device_flow_disabled" | "incorrect_client_credentials") => {
            Err(GitHubProviderError::DeviceDisabled)
        }
        Some("authorization_pending" | "slow_down") | None => Ok(()),
        Some(_) => Err(GitHubProviderError::InvalidResponse),
    }
}

fn validate_app_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 100
        && slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn verify_installation_scope(json: &[u8], scope: &GitHubScope) -> Result<(), GitHubProviderError> {
    #[derive(Deserialize)]
    struct Repository {
        id: u64,
        owner: Owner,
    }

    #[derive(Deserialize)]
    struct Owner {
        id: u64,
    }

    #[derive(Deserialize)]
    struct ScopeEvidence {
        permissions: BTreeMap<String, String>,
        repositories: Vec<Repository>,
    }

    let data: ScopeEvidence =
        serde_json::from_slice(json).map_err(|_| GitHubProviderError::InvalidResponse)?;
    if !scope.matches_permissions(&data.permissions)
        || data
            .repositories
            .iter()
            .any(|repo| repo.owner.id != scope.account_id().get())
        || !matches_repositories(
            scope,
            data.repositories
                .into_iter()
                .map(|repo| RepositoryId(repo.id))
                .collect(),
        )
    {
        return Err(GitHubProviderError::Scope);
    }
    Ok(())
}

fn matches_repositories(scope: &GitHubScope, ids: Vec<RepositoryId>) -> bool {
    let Some(mut ids) = ids
        .into_iter()
        .map(|id| GitHubRepositoryId::new(id.0))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    ids.sort_unstable();
    scope.repositories() == ids
}

fn permissions(scope: &GitHubScope) -> HashMap<String, String> {
    scope
        .permissions()
        .iter()
        .map(|(key, value)| {
            (
                key.provider_name().to_owned(),
                value.provider_name().to_owned(),
            )
        })
        .collect()
}

fn validate_device(codes: &DeviceCodes) -> Result<(), GitHubProviderError> {
    if codes.verification_uri != VERIFY_DEVICE
        || !ascii_token(&codes.device_code, 4096)
        || !ascii_token(&codes.user_code, 64)
        || codes.interval == 0
        || codes.interval >= codes.expires_in
        || codes.expires_in > 1800
    {
        return Err(GitHubProviderError::InvalidResponse);
    }
    Ok(())
}

fn validate_client_id(id: &str) -> Result<(), GitHubProviderError> {
    if !is_github_app_client_id(id) {
        return Err(GitHubProviderError::Rejected);
    }
    Ok(())
}

fn ascii_token(value: &str, limit: usize) -> bool {
    !value.is_empty() && value.len() <= limit && value.bytes().all(|byte| byte.is_ascii_graphic())
}

fn token_text(secret: &ExternalSecret) -> Result<&str, GitHubProviderError> {
    let value = str::from_utf8(secret.expose()).map_err(|_| GitHubProviderError::Rejected)?;
    if !ascii_token(value, 8192) {
        return Err(GitHubProviderError::Rejected);
    }
    Ok(value)
}

fn credential(
    value: &str,
    expires_at_ms: Option<i64>,
) -> Result<GitHubCredential, GitHubProviderError> {
    if !ascii_token(value, 8192) {
        return Err(GitHubProviderError::InvalidResponse);
    }
    let token = ExternalSecret::new(value.as_bytes().to_vec())
        .map_err(|_| GitHubProviderError::InvalidResponse)?;
    Ok(GitHubCredential {
        token,
        expires_at_ms,
    })
}

fn expiry(now_ms: i64, seconds: Option<usize>) -> Result<Option<i64>, GitHubProviderError> {
    seconds
        .map(|seconds| {
            if seconds == 0 {
                return Err(GitHubProviderError::InvalidResponse);
            }
            i64::try_from(seconds)
                .ok()
                .and_then(|seconds| seconds.checked_mul(1000))
                .and_then(|duration| now_ms.checked_add(duration))
                .ok_or(GitHubProviderError::InvalidResponse)
        })
        .transpose()
}

fn classify_sdk(error: octocrab::Error) -> GitHubProviderError {
    match error {
        octocrab::Error::GitHub { source, .. } => {
            let throttled = source.headers.as_ref().is_some_and(|headers| {
                headers.contains_key(reqwest::header::RETRY_AFTER)
                    || headers
                        .get("x-ratelimit-remaining")
                        .is_some_and(|value| value == "0")
            });
            match source.status_code.as_u16() {
                401 | 400 | 404 | 422 => GitHubProviderError::Rejected,
                403 if !throttled => GitHubProviderError::Rejected,
                _ => GitHubProviderError::Unavailable,
            }
        }
        octocrab::Error::Serde { .. } => GitHubProviderError::InvalidResponse,
        octocrab::Error::Service { source, .. } => source
            .downcast_ref::<GitHubProviderError>()
            .copied()
            .unwrap_or(GitHubProviderError::Unavailable),
        octocrab::Error::Reqwest { source, .. } if source.is_timeout() => {
            GitHubProviderError::TimedOut
        }
        _ => GitHubProviderError::Unavailable,
    }
}

fn invalid_refresh(error: &oauth2::basic::BasicErrorResponseType) -> bool {
    use oauth2::basic::BasicErrorResponseType::{Extension, InvalidGrant};
    matches!(error, InvalidGrant) || matches!(error, Extension(code) if code == "bad_refresh_token")
}

#[cfg(test)]
mod tests {
    use chapchoo_domain::{GitHubAccess, GitHubPermission};
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn device_exchange_preserves_provider_failure_causes() {
        assert_eq!(
            classify_device_response(br#"{"error":"access_denied"}"#),
            Err(GitHubProviderError::Rejected)
        );
        assert_eq!(
            classify_device_response(br#"{"error":"expired_token"}"#),
            Err(GitHubProviderError::DeviceExpired)
        );
        assert_eq!(
            classify_device_response(br#"{"error":"device_flow_disabled"}"#),
            Err(GitHubProviderError::DeviceDisabled)
        );
        assert_eq!(
            classify_device_response(br#"{"error":"authorization_pending"}"#),
            Ok(())
        );
        assert_eq!(
            classify_device_response(br#"{"error":"slow_down"}"#),
            Ok(())
        );
        assert_eq!(
            classify_device_response(br#"{"access_token":"fixture"}"#),
            Ok(())
        );
    }

    #[test]
    fn installation_requires_complete_evidence_before_sdk_discards_fields()
    -> Result<(), Box<dyn std::error::Error>> {
        let scope = GitHubScope::new(
            NonZeroU64::new(8).ok_or(GitHubProviderError::InvalidResponse)?,
            vec![GitHubRepositoryId::new(12).ok_or(GitHubProviderError::InvalidResponse)?],
            BTreeMap::from([
                (GitHubPermission::PullRequests, GitHubAccess::Write),
                (GitHubPermission::Discussions, GitHubAccess::Read),
            ]),
        )?;
        let response = json!({
            "permissions": {"metadata": "read", "pull_requests": "write", "discussions": "read"},
            "repositories": [{"id": 12, "owner": {"id": 8}}]
        });
        let verify = |value: Value| verify_installation_scope(value.to_string().as_bytes(), &scope);
        assert_eq!(verify(response.clone()), Ok(()));
        let mut changed = response.clone();
        changed["permissions"]["administration"] = json!("write");
        assert_eq!(verify(changed), Err(GitHubProviderError::Scope));
        let mut changed = response.clone();
        changed["permissions"]["pull_requests"] = json!("read");
        assert_eq!(verify(changed), Err(GitHubProviderError::Scope));
        let mut changed = response.clone();
        changed["repositories"] =
            json!([{"id": 12, "owner": {"id": 8}}, {"id": 13, "owner": {"id": 8}}]);
        assert_eq!(verify(changed), Err(GitHubProviderError::Scope));
        let mut changed = response.clone();
        changed["repositories"][0]["owner"]["id"] = json!(9);
        assert_eq!(verify(changed), Err(GitHubProviderError::Scope));
        assert_eq!(
            verify(json!({"permissions": response["permissions"]})),
            Err(GitHubProviderError::InvalidResponse)
        );
        Ok(())
    }

    #[test]
    fn invalid_inputs_cannot_become_provider_path_or_credential_components() {
        assert_eq!(validate_client_id("Iv1.8a61f9b3a7aba766"), Ok(()));
        assert_eq!(
            validate_client_id("x/../../user"),
            Err(GitHubProviderError::Rejected)
        );
        assert!(!validate_app_slug("other/user"));
        assert!(credential("a\nb", None).is_err());
        assert!(expiry(i64::MAX, Some(1)).is_err());
        assert!(invalid_refresh(
            &oauth2::basic::BasicErrorResponseType::Extension("bad_refresh_token".to_owned())
        ));
    }
}
