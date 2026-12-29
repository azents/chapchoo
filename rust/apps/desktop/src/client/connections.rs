use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

use chapchoo_crypto::BearerSecret;
use chapchoo_protocol::accounts::{
    self, DomainReason, authentication_client::AuthenticationClient,
    team_management_client::TeamManagementClient,
};
use serde::Serialize;
use tauri::State;
use tonic::{Code, Request, Status, transport::Channel};
use zeroize::Zeroizing;

use super::{
    REQUEST_TIMEOUT, ValidationError, VerifiedDestination, allows_loopback, client_channel,
    is_loopback, parse_address,
    registry::{
        AccountKey, Binding, Credential, Keychain, MacKeychain, Repository, RetiredCredential,
    },
    verify_installation,
};

const VALIDATION_LIFETIME: Duration = Duration::from_secs(300);
const MAX_RENEWAL_INTERVAL_SECONDS: i64 = 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Error {
    #[error(transparent)]
    Validation(#[from] ValidationError),
    #[error("Validate the server again before signing in.")]
    ValidationExpired,
    #[error("Sign-in is already in progress.")]
    SigningIn,
    #[error("The email or password was rejected.")]
    InvalidCredentials,
    #[error("Sign in with the account selected for recovery.")]
    DifferentAccount,
    #[error("Sign in again to recover this connection.")]
    SignInRequired,
    #[error("This server connection was removed.")]
    AccountRemoved,
    #[error("The account session changed. Try again.")]
    SessionChanged,
    #[error("Chapchoo could not access this account in Keychain.")]
    Keychain,
    #[error("Chapchoo could not save or read its server connections.")]
    Storage,
    #[error("The Chapchoo server is temporarily unavailable.")]
    Transport,
    #[error("The workspace is unavailable to this account.")]
    AccessDenied,
    #[error("Check the value and try again.")]
    InvalidInput,
    #[error("This Mac could not be verified as an execution environment.")]
    MacUnavailable,
    #[error("The Agent workspace could not be prepared. Retry the same save.")]
    WorkspaceUnavailable,
    #[error("The server returned an unexpected result.")]
    UnexpectedResponse,
    #[error("The attachment exceeds the file limit.")]
    AttachmentFileBytes,
    #[error("The attachments exceed the message limit.")]
    AttachmentMessageBytes,
    #[error("The message exceeds the attachment count limit.")]
    AttachmentCount,
    #[error("The record changed before the request completed.")]
    Conflict,
}

#[derive(Clone, Debug)]
struct Attempt {
    id: String,
    destination: Option<VerifiedDestination>,
    expires_at: Instant,
    signing_in: bool,
}

type AccountLease = tokio::sync::Mutex<()>;

struct LoginAttempt {
    stored: Arc<Mutex<Option<Attempt>>>,
    id: String,
}

impl LoginAttempt {
    fn acquire(
        stored: Arc<Mutex<Option<Attempt>>>,
        id: String,
    ) -> Result<(Self, VerifiedDestination), Error> {
        let mut active = stored.lock().map_err(|_| Error::Storage)?;
        let destination = current_attempt(active.as_ref(), &id)?;
        let attempt = active.as_mut().ok_or(Error::ValidationExpired)?;
        if attempt.signing_in {
            return Err(Error::SigningIn);
        }
        attempt.signing_in = true;
        drop(active);
        Ok((Self { stored, id }, destination))
    }
}

impl Drop for LoginAttempt {
    fn drop(&mut self) {
        if let Ok(mut active) = self.stored.lock()
            && let Some(attempt) = active.as_mut().filter(|attempt| attempt.id == self.id)
        {
            attempt.signing_in = false;
        }
    }
}

pub(crate) struct ClientState {
    pub(super) watch: super::changes::Watch,
    directory: PathBuf,
    pub(super) message_cache: super::message_cache::Cache,
    attempt: Arc<Mutex<Option<Attempt>>>,
    leases: Mutex<BTreeMap<AccountKey, Weak<AccountLease>>>,
    cleaning: Arc<Mutex<BTreeSet<RetiredCredential>>>,
    channels: Mutex<BTreeMap<String, Arc<tokio::sync::OnceCell<Channel>>>>,
}

impl std::fmt::Debug for ClientState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ClientState")
            .finish_non_exhaustive()
    }
}

impl ClientState {
    pub(crate) fn new(directory: PathBuf, cache: PathBuf) -> Self {
        Self {
            directory,
            watch: super::changes::Watch::default(),
            message_cache: super::message_cache::Cache::new(cache),
            attempt: Arc::new(Mutex::new(None)),
            leases: Mutex::new(BTreeMap::new()),
            cleaning: Arc::new(Mutex::new(BTreeSet::new())),
            channels: Mutex::new(BTreeMap::new()),
        }
    }

    pub(super) async fn repository<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut Repository) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let directory = self.directory.clone();
        tokio::task::spawn_blocking(move || operation(&mut Repository::open(directory)?))
            .await
            .map_err(|_| Error::Storage)?
    }

    fn account_lease(&self, key: &AccountKey) -> Result<Arc<AccountLease>, Error> {
        let mut leases = self.leases.lock().map_err(|_| Error::Storage)?;
        leases.retain(|_, lease| lease.strong_count() > 0);
        if let Some(lock) = leases.get(key).and_then(Weak::upgrade) {
            return Ok(lock);
        }
        let lock = Arc::new(AccountLease::new(()));
        leases.insert(key.clone(), Arc::downgrade(&lock));
        Ok(lock)
    }

    async fn credential(&self, key: &AccountKey) -> Result<Credential, Error> {
        let owned = key.clone();
        self.repository(move |repository| repository.credential(&MacKeychain, &owned))
            .await
    }

    async fn session(&self, key: &AccountKey) -> Result<Credential, Error> {
        let lease = self.account_lease(key)?;
        let _held = lease.lock().await;
        self.session_under_lease(key).await
    }

    pub(super) async fn saved_mac_accounts(&self) -> Result<Vec<(AccountKey, String)>, Error> {
        self.repository(|repository| {
            Ok(repository
                .registry
                .servers
                .iter()
                .flat_map(|(address, server)| {
                    server.accounts.iter().filter_map(|(id, account)| {
                        account.committed.as_ref().map(|binding| {
                            (
                                AccountKey {
                                    installation_address: address.clone(),
                                    account_id: id.clone(),
                                },
                                binding.client_api_url.clone(),
                            )
                        })
                    })
                })
                .collect())
        })
        .await
    }

    pub(super) async fn channel_for(
        &self,
        key: &AccountKey,
        expected_api: &str,
    ) -> Result<(Channel, Credential), Error> {
        let credential = self.session(key).await?;
        if credential.binding.client_api_url != expected_api {
            return Err(Error::SessionChanged);
        }
        let transport = self
            .channels
            .lock()
            .map_err(|_| Error::Storage)?
            .entry(credential.binding.client_api_url.clone())
            .or_insert_with(|| Arc::new(tokio::sync::OnceCell::new()))
            .clone();
        let channel = transport
            .get_or_try_init(|| credential_channel(&credential))
            .await?
            .clone();
        Ok((channel, credential))
    }

    async fn session_under_lease(&self, key: &AccountKey) -> Result<Credential, Error> {
        let credential = self.credential(key).await?;
        let now = now_seconds();
        if now >= credential.expires_at {
            return Err(Error::SignInRequired);
        }
        if now < credential.renew_at {
            return Ok(credential);
        }
        let mut authentication = AuthenticationClient::new(credential_channel(&credential).await?);
        let result = grpc(authentication.renew(accounts::RenewRequest {
            token: credential.token.clone(),
        }))
        .await?
        .into_inner();
        let (user, renewed) = read_session(result, credential.binding.client_api_url.clone())?;
        if user.id != key.account_id {
            return Err(Error::SignInRequired);
        }
        let key_for_save = key.clone();
        let cleanup = self
            .repository(move |repository| {
                repository.store_credential(
                    &MacKeychain,
                    &key_for_save,
                    user.email,
                    Some(&credential.binding),
                    renewed,
                )?;
                Ok(repository.registry.cleanup.clone())
            })
            .await?;
        self.clean_retired(cleanup, false);
        self.credential(key).await
    }

    fn clean_retired(&self, mut retired: Vec<RetiredCredential>, revoke: bool) {
        let Ok(mut cleaning) = self.cleaning.lock() else {
            return;
        };
        retired.retain(|item| cleaning.insert(item.clone()));
        if retired.is_empty() {
            return;
        }
        drop(cleaning);
        let cleaning = self.cleaning.clone();
        let directory = self.directory.clone();
        let _cleanup = tauri::async_runtime::spawn_blocking(move || {
            let mut cleaned = Vec::new();
            let mut revocations = Vec::new();
            for item in &retired {
                if revoke
                    && let Ok(Some(credential)) = MacKeychain.get(&item.account, &item.binding)
                {
                    revocations.push(credential);
                }
                if MacKeychain.delete(&item.account, &item.binding).is_ok() {
                    cleaned.push(item.clone());
                }
            }
            logout_removed(revocations);
            if !cleaned.is_empty()
                && let Ok(mut repository) = Repository::open(directory)
            {
                let _ = repository.record_cleanup(&cleaned);
            }
            if let Ok(mut active) = cleaning.lock() {
                active.retain(|item| !retired.contains(item));
            }
        });
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ValidationTicket {
    ticket_id: String,
    #[serde(flatten)]
    destination: VerifiedDestination,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Connection {
    installation_address: String,
    name: String,
    accounts: Vec<Account>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Account {
    account_id: String,
    email: String,
    client_api_url: String,
    workspace_id: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Workspace {
    id: String,
    name: String,
}

fn current_attempt(
    attempt: Option<&Attempt>,
    ticket_id: &str,
) -> Result<VerifiedDestination, Error> {
    attempt
        .filter(|attempt| attempt.id == ticket_id && Instant::now() < attempt.expires_at)
        .and_then(|attempt| attempt.destination.clone())
        .ok_or(Error::ValidationExpired)
}

#[tauri::command]
pub(crate) async fn desktop_validate_connection(
    state: State<'_, ClientState>,
    address: String,
) -> Result<ValidationTicket, Error> {
    let ticket_id = BearerSecret::generate()
        .map_err(|_| Error::Storage)?
        .expose()
        .to_owned();
    *state.attempt.lock().map_err(|_| Error::Storage)? = Some(Attempt {
        id: ticket_id.clone(),
        destination: None,
        expires_at: Instant::now() + VALIDATION_LIFETIME,
        signing_in: false,
    });
    let destination = verify_installation(&address, allows_loopback()).await?;
    let mut active = state.attempt.lock().map_err(|_| Error::Storage)?;
    let attempt = active
        .as_mut()
        .filter(|attempt| attempt.id == ticket_id)
        .ok_or(Error::ValidationExpired)?;
    attempt.destination = Some(destination.clone());
    Ok(ValidationTicket {
        ticket_id,
        destination,
    })
}

#[tauri::command]
pub(crate) fn desktop_client_cancel_validation(
    state: State<'_, ClientState>,
    ticket_id: String,
) -> Result<(), Error> {
    let mut attempt = state.attempt.lock().map_err(|_| Error::Storage)?;
    if attempt
        .as_ref()
        .is_some_and(|active| active.id == ticket_id)
    {
        *attempt = None;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn desktop_client_login(
    state: State<'_, ClientState>,
    mac: State<'_, super::mac_host::MacHost>,
    ticket_id: String,
    email: String,
    password: String,
    expected_account_id: Option<String>,
) -> Result<AccountKey, Error> {
    let password = Zeroizing::new(password);
    let (_signing_in, destination) =
        LoginAttempt::acquire(state.attempt.clone(), ticket_id.clone())?;
    let channel = pinned_channel(&destination.client_api_url).await?;
    let result = grpc(AuthenticationClient::new(channel).password_login(
        accounts::PasswordLoginRequest {
            email,
            password: password.to_string(),
        },
    ))
    .await?
    .into_inner();
    let (user, credential) = read_session(result, destination.client_api_url)?;
    if expected_account_id.is_some_and(|expected| expected != user.id) {
        logout_removed(vec![credential]);
        return Err(Error::DifferentAccount);
    }
    let key = AccountKey {
        installation_address: destination.installation_address,
        account_id: user.id,
    };
    let owned = key.clone();
    let attempt = state.attempt.clone();
    let cleanup = state
        .repository(move |repository| {
            let mut active = attempt.lock().map_err(|_| Error::Storage)?;
            if let Err(error) = current_attempt(active.as_ref(), &ticket_id) {
                logout_removed(vec![credential]);
                return Err(error);
            }
            repository.store_credential(&MacKeychain, &owned, user.email, None, credential)?;
            *active = None;
            Ok(repository.registry.cleanup.clone())
        })
        .await?;
    state.clean_retired(cleanup, false);
    mac.suspend(&key.installation_address, Some(&key.account_id))
        .await;
    mac.resume(&key.installation_address, Some(&key.account_id))
        .await;
    Ok(key)
}

#[tauri::command]
pub(crate) async fn desktop_client_connections(
    state: State<'_, ClientState>,
) -> Result<Vec<Connection>, Error> {
    let (connections, cleanup) = state
        .repository(|repository| {
            repository.recover(&MacKeychain)?;
            let connections = repository
                .registry
                .servers
                .iter()
                .filter_map(|(address, server)| {
                    let accounts = server
                        .accounts
                        .iter()
                        .filter_map(|(id, account)| {
                            let binding = account.committed.as_ref()?;
                            Some(Account {
                                account_id: id.clone(),
                                email: account.email.clone(),
                                client_api_url: binding.client_api_url.clone(),
                                workspace_id: account.workspace_id.clone(),
                            })
                        })
                        .collect::<Vec<_>>();
                    (!accounts.is_empty()).then(|| Connection {
                        installation_address: address.clone(),
                        name: server.name.clone(),
                        accounts,
                    })
                })
                .collect();
            Ok((connections, repository.registry.cleanup.clone()))
        })
        .await?;
    state.clean_retired(cleanup, false);
    Ok(connections)
}

#[tauri::command]
pub(crate) async fn desktop_client_rename_server(
    state: State<'_, ClientState>,
    installation_address: String,
    name: String,
) -> Result<(), Error> {
    let name = name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(Error::InvalidInput);
    }
    state
        .repository(move |repository| {
            repository
                .registry
                .servers
                .get_mut(&installation_address)
                .ok_or(Error::AccountRemoved)?
                .name = name;
            repository.save()
        })
        .await
}

#[tauri::command]
pub(crate) async fn desktop_client_disconnect(
    state: State<'_, ClientState>,
    mac: State<'_, super::mac_host::MacHost>,
    notifications: State<'_, super::notifications::NativeNotifications>,
    installation_address: String,
    account_id: Option<String>,
) -> Result<(), Error> {
    mac.suspend(&installation_address, account_id.as_deref())
        .await;
    let attempt = state.attempt.clone();
    let cached_address = installation_address.clone();
    let cached_account = account_id.clone();
    let removed = state
        .repository(move |repository| {
            let mut active = attempt.lock().map_err(|_| Error::Storage)?;
            if active
                .as_ref()
                .and_then(|attempt| attempt.destination.as_ref())
                .is_some_and(|destination| destination.installation_address == installation_address)
            {
                *active = None;
            }
            repository.remove(&installation_address, account_id.as_deref())
        })
        .await;
    mac.resume(&cached_address, cached_account.as_deref()).await;
    let removed = removed?;
    notifications.remove_account_alerts(cached_address.clone(), cached_account.clone());
    super::notifications::retire_account(cached_address.clone(), cached_account.clone()).await;
    let cache = state.message_cache.clone();
    let _ = tokio::task::spawn_blocking(move || {
        cache.purge(&cached_address, cached_account.as_deref())
    })
    .await;
    state.clean_retired(removed, true);
    Ok(())
}

fn logout_removed(removed: Vec<Credential>) {
    if !removed.is_empty() {
        let _logout = tauri::async_runtime::spawn(async move {
            let _ = tokio::time::timeout(REQUEST_TIMEOUT, async {
                for credential in removed {
                    if let (Ok(channel), Ok(request)) = (
                        credential_channel(&credential).await,
                        authorized(&credential, ()),
                    ) {
                        let _ = AuthenticationClient::new(channel).logout(request).await;
                    }
                }
            })
            .await;
        });
    }
}

#[tauri::command]
pub(crate) async fn desktop_client_workspaces(
    state: State<'_, ClientState>,
    key: AccountKey,
) -> Result<Vec<Workspace>, Error> {
    let credential = state.session(&key).await?;
    let channel = credential_channel(&credential).await?;
    let mut authentication = AuthenticationClient::new(channel.clone());
    let mut teams = TeamManagementClient::new(channel);
    let (identity, workspaces) = tokio::try_join!(
        grpc(authentication.identity(authorized(&credential, ())?)),
        grpc(teams.list_teams(authorized(&credential, ())?)),
    )?;
    if identity.into_inner().id != key.account_id {
        return Err(Error::SignInRequired);
    }
    Ok(workspaces
        .into_inner()
        .items
        .into_iter()
        .map(|team| Workspace {
            id: team.id,
            name: team.name,
        })
        .collect())
}

#[tauri::command]
pub(crate) async fn desktop_client_select_workspace(
    state: State<'_, ClientState>,
    key: AccountKey,
    workspace_id: String,
) -> Result<(), Error> {
    let lease = state.account_lease(&key)?;
    let _held = lease.lock().await;
    let credential = state.session_under_lease(&key).await?;
    let channel = credential_channel(&credential).await?;
    let request = authorized(
        &credential,
        accounts::TeamRequest {
            team_id: workspace_id.clone(),
        },
    )?;
    grpc(TeamManagementClient::new(channel).get_team(request)).await?;
    state
        .repository(move |repository| {
            repository.set_workspace(&key, &credential.binding, workspace_id)
        })
        .await
}

fn read_session(
    mut session: accounts::AuthSession,
    client_api_url: String,
) -> Result<(accounts::User, Credential), Error> {
    let token = Zeroizing::new(std::mem::take(&mut session.token));
    let user = session
        .user
        .filter(|user| !user.id.is_empty())
        .ok_or(Error::UnexpectedResponse)?;
    let now = now_seconds();
    let expires_at = session.expires_at.ok_or(Error::UnexpectedResponse)?.seconds;
    let expires_at = session
        .absolute_expires_at
        .map_or(expires_at, |cap| expires_at.min(cap.seconds));
    if expires_at <= now || token.is_empty() {
        return Err(Error::UnexpectedResponse);
    }
    let renew_after = expires_at
        .saturating_sub(now)
        .saturating_div(2)
        .clamp(1, MAX_RENEWAL_INTERVAL_SECONDS);
    let credential = Credential {
        binding: Binding {
            client_api_url,
            generation: 0,
        },
        token: token.to_string(),
        expires_at,
        renew_at: now.saturating_add(renew_after),
    };
    Ok((user, credential))
}

fn now_seconds() -> i64 {
    jiff::Timestamp::now().as_second()
}

async fn pinned_channel(origin: &str) -> Result<Channel, Error> {
    let url = parse_address(origin)?;
    if url.path() != "/" || (url.scheme() == "http" && !(allows_loopback() && is_loopback(&url))) {
        return Err(Error::Transport);
    }
    client_channel(&url).await.map_err(|_| Error::Transport)
}

async fn credential_channel(credential: &Credential) -> Result<Channel, Error> {
    pinned_channel(&credential.binding.client_api_url).await
}

pub(super) fn authorized<T>(credential: &Credential, body: T) -> Result<Request<T>, Error> {
    let mut request = Request::new(body);
    let value = Zeroizing::new(format!("Bearer {}", credential.token));
    let mut headers: tonic::metadata::MetadataValue<_> =
        value.parse().map_err(|_| Error::Keychain)?;
    headers.set_sensitive(true);
    request.metadata_mut().insert("authorization", headers);
    Ok(request)
}

pub(super) async fn grpc<T>(
    call: impl std::future::Future<Output = Result<tonic::Response<T>, Status>>,
) -> Result<tonic::Response<T>, Error> {
    tokio::time::timeout(REQUEST_TIMEOUT, call)
        .await
        .map_err(|_| Error::Transport)?
        .map_err(rpc_error)
}

pub(super) fn rpc_error(status: Status) -> Error {
    let reason = status
        .metadata()
        .get(chapchoo_rpc::DOMAIN_REASON_METADATA)
        .and_then(|value| value.to_str().ok())
        .and_then(DomainReason::from_str_name);
    match reason {
        Some(DomainReason::InvalidCredentials) => return Error::InvalidCredentials,
        Some(DomainReason::InvalidSession) => return Error::SignInRequired,
        Some(DomainReason::AttachmentFileBytes) => return Error::AttachmentFileBytes,
        Some(DomainReason::AttachmentMessageBytes) => return Error::AttachmentMessageBytes,
        Some(DomainReason::AttachmentCount) => return Error::AttachmentCount,
        _ => {}
    }
    match status.code() {
        Code::PermissionDenied | Code::NotFound => Error::AccessDenied,
        Code::InvalidArgument => Error::InvalidInput,
        Code::Aborted | Code::AlreadyExists | Code::FailedPrecondition => Error::Conflict,
        Code::Unavailable | Code::DeadlineExceeded | Code::ResourceExhausted => Error::Transport,
        _ => Error::UnexpectedResponse,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        future::{Future, poll_fn},
        task::Poll,
    };

    use super::*;

    #[tokio::test]
    async fn a_later_workspace_selection_waits_for_the_same_account_only() -> Result<(), Error> {
        let client = ClientState::new(PathBuf::new(), PathBuf::new());
        let primary = AccountKey {
            installation_address: "https://one.example.invalid".to_owned(),
            account_id: "shared-fixture-id".to_owned(),
        };
        let other = AccountKey {
            installation_address: "https://two.example.invalid".to_owned(),
            account_id: primary.account_id.clone(),
        };
        let initial = client.account_lease(&primary)?.lock_owned().await;
        let independent = client
            .account_lease(&other)?
            .try_lock_owned()
            .map_err(|_| Error::Storage)?;
        let mut later = std::pin::pin!(client.account_lease(&primary)?.lock_owned());
        poll_fn(|context| {
            assert!(later.as_mut().poll(context).is_pending());
            Poll::Ready(())
        })
        .await;
        drop(initial);
        let _next = later.await;
        drop(independent);
        Ok(())
    }
}
