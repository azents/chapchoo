//! App-owned execution for Agents assigned by a connected installation.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use chapchoo::connector::{LocalAttachmentIdentity, StandaloneConnector};
use chapchoo_crypto::BearerSecret;
use chapchoo_protocol::computers::{self as wire, agents_client::AgentsClient};
use prost::Message;
use serde::Deserialize;
use tauri::{AppHandle, Manager, State};
use tokio::{
    sync::{Mutex, Notify},
    task::{JoinHandle, JoinSet},
};
use tokio_util::sync::CancellationToken;
use tonic::transport::Channel;

use super::{
    connections::{ClientState, Error, authorized, grpc},
    control_channel,
    operations::Scope,
    registry::{AccountKey, Credential, MacIdentity},
};

const RECONCILE: Duration = Duration::from_secs(10);
const SLOW_SHUTDOWN: Duration = Duration::from_secs(25);

#[derive(Default)]
pub(crate) struct MacHost {
    closing: CancellationToken,
    accounts: Mutex<Accounts>,
    // Scoped to this app lifetime. A Connector cannot be replaced while the
    // exact native owner still holds or cannot confirm release of its workspace.
    execution_owners: Mutex<BTreeSet<(AccountKey, String)>>,
}

#[derive(Default)]
struct Accounts {
    hosts: BTreeMap<AccountKey, HostTask>,
    suspended: BTreeSet<(String, Option<String>)>,
}

struct HostTask {
    host: Arc<AccountHost>,
    task: JoinHandle<()>,
}

struct AccountHost {
    account: AccountKey,
    origin: String,
    stop: CancellationToken,
    changed: Notify,
    maintenance: std::sync::atomic::AtomicBool,
    mutation: Mutex<()>,
}

impl std::fmt::Debug for MacHost {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("MacHost")
    }
}

impl MacHost {
    pub(crate) fn start(app: AppHandle) {
        let _worker = tauri::async_runtime::spawn(async move {
            let mac = app.state::<Self>();
            let mut tick = tokio::time::interval(RECONCILE);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    () = mac.closing.cancelled() => return,
                    _ = tick.tick() => {}
                }
                let Ok(accounts) = app.state::<ClientState>().saved_mac_accounts().await else {
                    continue;
                };
                for (key, origin) in accounts {
                    let _ = mac.account(&app, key, origin).await;
                }
            }
        });
    }

    async fn account(
        &self,
        app: &AppHandle,
        key: AccountKey,
        origin: String,
    ) -> Result<Arc<AccountHost>, Error> {
        let mut accounts = self.accounts.lock().await;
        if self.closing.is_cancelled()
            || accounts.suspended.iter().any(|(address, id)| {
                address == &key.installation_address
                    && id.as_ref().is_none_or(|id| id == &key.account_id)
            })
        {
            return Err(Error::AccountRemoved);
        }
        if let Some(entry) = accounts.hosts.get(&key)
            && entry.host.origin == origin
        {
            return Ok(entry.host.clone());
        }
        if let Some(previous) = accounts.hosts.remove(&key) {
            stop_hosts(vec![previous]).await;
        }
        if self.closing.is_cancelled() {
            return Err(Error::AccountRemoved);
        }
        let host = Arc::new(AccountHost {
            account: key.clone(),
            origin,
            stop: self.closing.child_token(),
            changed: Notify::new(),
            maintenance: Default::default(),
            mutation: Mutex::new(()),
        });
        let task = tokio::spawn(host.clone().run(app.clone()));
        accounts.hosts.insert(
            key,
            HostTask {
                host: host.clone(),
                task,
            },
        );
        Ok(host)
    }

    pub(crate) async fn suspend(&self, address: &str, account: Option<&str>) {
        let mut accounts = self.accounts.lock().await;
        accounts
            .suspended
            .insert((address.to_owned(), account.map(str::to_owned)));
        let keys: Vec<_> = accounts
            .hosts
            .keys()
            .filter(|key| {
                key.installation_address == address && account.is_none_or(|id| key.account_id == id)
            })
            .cloned()
            .collect();
        let tasks = keys
            .iter()
            .filter_map(|key| accounts.hosts.remove(key))
            .collect();
        // Shutdown must also wait for hosts removed by an in-flight disconnect.
        stop_hosts(tasks).await;
        drop(accounts);
    }

    pub(crate) async fn resume(&self, address: &str, account: Option<&str>) {
        self.accounts
            .lock()
            .await
            .suspended
            .remove(&(address.to_owned(), account.map(str::to_owned)));
    }

    pub(crate) fn close(&self) {
        self.closing.cancel();
    }

    pub(crate) async fn shutdown(&self) {
        self.close();
        let tasks = std::mem::take(&mut self.accounts.lock().await.hosts)
            .into_values()
            .collect();
        stop_hosts(tasks).await;
    }
}

async fn stop_hosts(tasks: Vec<HostTask>) {
    let mut joins = JoinSet::new();
    for entry in tasks {
        entry.host.stop.cancel();
        joins.spawn(async move {
            // An operation already admitted locally can finish its durable save.
            drop(entry.host.mutation.lock().await);
            let _ = entry.task.await;
        });
    }
    while joins.join_next().await.is_some() {}
}

impl AccountHost {
    async fn run(self: Arc<Self>, app: AppHandle) {
        let mut active = BTreeMap::<String, Execution>::new();
        let mut last_failure = None;
        let mut tick = tokio::time::interval(RECONCILE);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                () = self.stop.cancelled() => break,
                () = self.changed.notified() => {}
                _ = tick.tick() => {}
            }
            // Reconciliation can take ownership of executions being retired.
            // Let it finish joining them before honoring the app shutdown.
            let result = self.reconcile(&app, &mut active).await;
            let failure = result.as_ref().err().copied();
            if failure != last_failure {
                if let Some(error) = failure {
                    tracing::warn!(%error, "Could not reconcile the Mac execution host");
                } else {
                    tracing::info!("Mac execution host reconciliation recovered");
                }
                last_failure = failure;
            }
            if matches!(
                result,
                Err(Error::SignInRequired
                    | Error::AccountRemoved
                    | Error::SessionChanged
                    | Error::Keychain)
            ) {
                stop_executions(std::mem::take(&mut active).into_values()).await;
            }
        }
        stop_executions(active.into_values()).await;
    }

    async fn reconcile(
        &self,
        app: &AppHandle,
        active: &mut BTreeMap<String, Execution>,
    ) -> Result<(), Error> {
        let state = app.state::<ClientState>();
        let _mutation = self.mutation.lock().await;
        if self.stop.is_cancelled() {
            return Ok(());
        }
        if self.maintenance.load(std::sync::atomic::Ordering::Acquire) {
            stop_executions(std::mem::take(active).into_values()).await;
            return Ok(());
        }
        let Some(mut identity) = mac_identity(&state, &self.account, false).await? else {
            return Ok(());
        };
        let (client, credential) = state.channel_for(&self.account, &self.origin).await?;
        identity.server = Some(fingerprint(client.clone()).await?);
        let mut agents = AgentsClient::new(client);
        let assignments = assignments(&mut agents, &credential, &identity, &self.stop).await?;
        let current: BTreeMap<_, _> = assignments
            .iter()
            .map(|item| (item.agent_id.as_str(), item.execution_id.as_deref()))
            .collect();
        let obsolete: Vec<_> = active
            .iter()
            .filter(|(agent, execution)| {
                execution.task.is_finished()
                    || current.get(agent.as_str()).copied().flatten() != Some(execution.id.as_str())
            })
            .map(|(agent, _)| agent.clone())
            .collect();
        let stopped: Vec<_> = obsolete
            .iter()
            .filter_map(|agent| active.remove(agent))
            .collect();
        stop_executions(stopped).await;
        let mut control = None;
        for item in assignments {
            if self.stop.is_cancelled() {
                return Ok(());
            }
            if active.contains_key(&item.agent_id)
                || app
                    .state::<MacHost>()
                    .execution_owners
                    .lock()
                    .await
                    .contains(&(self.account.clone(), item.agent_id.clone()))
            {
                continue;
            }
            if control.is_none() {
                control = Some(self.control().await?);
            }
            let channel = control.as_ref().ok_or(Error::MacUnavailable)?.clone();
            identity.publish_binding(&item.computer_id)?;
            let ready = if item.workspace_ready {
                Ok(())
            } else {
                report_workspace(
                    &mut agents,
                    &credential,
                    &identity,
                    &item.agent_id,
                    &item.name,
                    &item.handle,
                    true,
                )
                .await
                .map(|_| ())
            };
            let execution = match ready {
                Ok(()) => {
                    self.attach(app, &mut agents, &credential, &identity, &item, channel)
                        .await
                }
                Err(error) => Err(error),
            };
            match execution {
                Ok(execution) => {
                    active.insert(item.agent_id, execution);
                }
                Err(Error::SignInRequired | Error::AccountRemoved | Error::SessionChanged) => {
                    return Err(Error::SignInRequired);
                }
                Err(error) => tracing::warn!(%error, "Could not attach a Mac Agent's Connector"),
            }
        }
        Ok(())
    }

    async fn control(&self) -> Result<Channel, Error> {
        control_channel(&self.account.installation_address, &self.origin)
            .await?
            .ok_or(Error::MacUnavailable)
    }

    async fn attach(
        &self,
        app: &AppHandle,
        agents: &mut AgentsClient<Channel>,
        credential: &Credential,
        identity: &MacIdentity,
        assignment: &wire::MacAssignment,
        control: Channel,
    ) -> Result<Execution, Error> {
        let agent = assignment.agent_id.clone();
        let (placement, attachments) =
            workspace(identity, &agent, crate::workspaces::Open::Execution).await?;
        let crate::workspaces::Placement {
            storage,
            witness,
            recovery,
        } = placement;
        let data = identity
            .directory
            .parent()
            .and_then(std::path::Path::parent)
            .ok_or(Error::Storage)?
            .to_owned();
        let session = credential.binding.generation;
        let current = assignment.execution_id.clone();
        let catalog = data.clone();
        let root = data.clone();
        let (request_id, expected_execution_id) = tokio::task::spawn_blocking(move || {
            crate::workspaces::reservation(&root, witness, session, current, None)
        })
        .await
        .map_err(|_| Error::Storage)?
        .map_err(|_| Error::WorkspaceUnavailable)?;
        let result = grpc(agents.reserve_mac_execution(authorized(
            credential,
            wire::ReserveMacExecutionRequest {
                agent_id: agent.clone(),
                mac: Some(mac_proof(identity)),
                binding_secret: witness.to_vec(),
                request_id: request_id.clone(),
                expected_execution_id,
                recovery_execution_id: recovery.clone(),
            },
        )?))
        .await?
        .into_inner();
        let id = result.execution_id;
        let accepted = id.clone();
        tokio::task::spawn_blocking(move || {
            crate::workspaces::reservation(
                &data,
                witness,
                session,
                None,
                Some((request_id, accepted)),
            )
        })
        .await
        .map_err(|_| Error::Storage)?
        .map_err(|_| Error::WorkspaceUnavailable)?;
        let storage = crate::workspaces::track_runtime(&catalog, storage, &id, recovery.as_deref())
            .map_err(|_| Error::WorkspaceUnavailable)?;
        let native = crate::standalone::mac_native_owner(app, storage.clone())
            .await
            .map_err(|_| Error::MacUnavailable)?;
        let result_execution_id = id.clone();
        let key = BearerSecret::parse(result.initial_key).map_err(|_| Error::UnexpectedResponse)?;
        let stop = self.stop.child_token();
        let cancellation = stop.clone();
        let app = app.clone();
        let account = self.account.clone();
        let origin = self.origin.clone();
        let mac = mac_proof(identity);
        let ownership = (account.clone(), agent.clone());
        app.state::<MacHost>()
            .execution_owners
            .lock()
            .await
            .insert(ownership.clone());
        let task = tokio::spawn(async move {
            let held = storage.clone();
            let health = attachments.clone();
            let request = wire::ReleaseMacExecutionRequest {
                agent_id: agent,
                mac: Some(mac),
                execution_id: result_execution_id,
                app_server_exited: false,
            };
            let (retirement, mut proof) = tokio::sync::oneshot::channel();
            let run = chapchoo::connector::run_standalone(
                control.clone(),
                control,
                result.session_id,
                key,
                cancellation.clone(),
                StandaloneConnector {
                    storage,
                    native,
                    attachments: Some(attachments),
                    retirement: Some(retirement),
                    restart_operation: None,
                },
            );
            let result = run.await;
            let app_server_exited = proof.try_recv().is_ok();
            if app_server_exited {
                app.state::<MacHost>()
                    .execution_owners
                    .lock()
                    .await
                    .remove(&ownership);
            }
            if result.is_err() {
                tracing::warn!("A Mac Agent Connector completed with an error");
            }
            if health.was_suspended() || held.attachment_workspace().is_err() {
                return;
            }
            let workspace = held.workspace();
            let id = request.execution_id.clone();
            let agent = request.agent_id.clone();
            if !matches!(
                tokio::task::spawn_blocking(move || crate::workspaces::allow_retirement(
                    &catalog,
                    &workspace,
                    &agent,
                    &id,
                    app_server_exited
                ))
                .await,
                Ok(Ok(true))
            ) {
                return;
            }
            release(
                &app,
                &account,
                &origin,
                wire::ReleaseMacExecutionRequest {
                    app_server_exited,
                    ..request
                },
            )
            .await;
        });
        Ok(Execution { id, stop, task })
    }
}

async fn release(
    app: &AppHandle,
    account: &AccountKey,
    origin: &str,
    request: wire::ReleaseMacExecutionRequest,
) {
    let state = app.state::<ClientState>();
    let result = async {
        let (channel, credential) = state.channel_for(account, origin).await?;
        grpc(AgentsClient::new(channel).release_mac_execution(authorized(&credential, request)?))
            .await?;
        Ok::<(), Error>(())
    }
    .await;
    if result.is_err() {
        tracing::warn!("Could not publish the exact Mac Agent execution retirement");
    }
}

struct Execution {
    id: String,
    stop: CancellationToken,
    task: JoinHandle<()>,
}

async fn stop_executions(executions: impl IntoIterator<Item = Execution>) {
    let mut joins = JoinSet::new();
    for Execution { stop, task, .. } in executions {
        stop.cancel();
        joins.spawn(await_execution_shutdown(
            task,
            tokio::time::sleep(SLOW_SHUTDOWN),
        ));
    }
    while joins.join_next().await.is_some() {}
}

async fn await_execution_shutdown(
    mut task: JoinHandle<()>,
    slow: impl std::future::Future<Output = ()>,
) {
    let result = tokio::select! {
        biased;
        result = &mut task => result,
        () = slow => {
            tracing::warn!("Still waiting for the exact Mac Agent Connector to finish shutdown");
            task.await
        }
    };
    if result.is_err() {
        tracing::warn!("Mac Agent Connector task ended without confirming its shutdown");
    }
}

async fn mac_identity(
    state: &ClientState,
    account: &AccountKey,
    create: bool,
) -> Result<Option<MacIdentity>, Error> {
    let account = account.clone();
    state
        .repository(move |repository| repository.mac_identity(&account, create))
        .await
}

fn mac_proof(identity: &MacIdentity) -> wire::MacComputerProof {
    wire::MacComputerProof {
        protocol_epoch: 2,
        continuity_proof: identity.proof.expose().to_owned(),
        expected_computer_id: identity.computer_id.clone(),
    }
}

async fn assignments(
    agents: &mut AgentsClient<Channel>,
    credential: &Credential,
    identity: &MacIdentity,
    stop: &CancellationToken,
) -> Result<Vec<wire::MacAssignment>, Error> {
    let mut items = Vec::new();
    let mut after = None;
    let mut visited = BTreeSet::new();
    loop {
        if stop.is_cancelled() {
            return Err(Error::AccountRemoved);
        }
        let page = grpc(agents.list_mac_assignments(authorized(
            credential,
            wire::MacAssignmentRequest {
                mac: Some(mac_proof(identity)),
                page: Some(wire::Page {
                    limit: 20,
                    after: after.clone(),
                }),
            },
        )?))
        .await?
        .into_inner();
        if page.protocol_epoch != 2 {
            return Err(Error::MacUnavailable);
        }
        items.extend(page.items);
        let Some(next) = page.next_after else {
            return Ok(items);
        };
        if !visited.insert(next.clone()) {
            return Err(Error::UnexpectedResponse);
        }
        after = Some(next);
    }
}

async fn fingerprint(client: Channel) -> Result<[u8; 16], Error> {
    use chapchoo_protocol::accounts::client_installation_client::ClientInstallationClient;
    grpc(ClientInstallationClient::new(client).get_fingerprint(()))
        .await?
        .into_inner()
        .fingerprint
        .try_into()
        .map_err(|_| Error::UnexpectedResponse)
}
async fn workspace(
    identity: &MacIdentity,
    agent: &str,
    access: crate::workspaces::Open,
) -> Result<(crate::workspaces::Placement, LocalAttachmentIdentity), Error> {
    let scope = crate::workspaces::Hosted {
        server: identity.server.ok_or(Error::UnexpectedResponse)?,
        account: identity.key.account_id.clone(),
        address: identity.key.installation_address.clone(),
        computer: identity
            .computer_id
            .clone()
            .ok_or(Error::UnexpectedResponse)?,
    };
    let directory = identity.directory.clone();
    let agent = agent.to_owned();
    tokio::task::spawn_blocking(move || {
        let data = directory
            .parent()
            .and_then(std::path::Path::parent)
            .ok_or(Error::Storage)?;
        let placement = crate::workspaces::open_placement(data, &agent, access, Some(scope))
            .map_err(|_| Error::WorkspaceUnavailable)?;
        let attachments = crate::workspaces::attachments(data, &placement.storage)
            .map_err(|_| Error::WorkspaceUnavailable)?;
        Ok((placement, attachments))
    })
    .await
    .map_err(|_| Error::WorkspaceUnavailable)?
}

async fn report_workspace(
    agents: &mut AgentsClient<Channel>,
    credential: &Credential,
    identity: &MacIdentity,
    agent: &str,
    name: &str,
    handle: &str,
    pending: bool,
) -> Result<wire::Agent, Error> {
    let workspace = workspace(
        identity,
        agent,
        crate::workspaces::Open::Ordinary(
            pending.then(|| crate::workspaces::Profile::new(name, handle)),
        ),
    )
    .await;
    if !pending && let Err(error) = workspace {
        return Err(error);
    }
    let requested = wire::FinishMacWorkspaceRequest {
        agent_id: agent.to_owned(),
        mac: Some(mac_proof(identity)),
        binding_secret: workspace
            .as_ref()
            .ok()
            .map(|(placement, _)| placement.witness.to_vec()),
    };
    let saved = grpc(agents.finish_mac_workspace(authorized(credential, requested)?)).await?;
    workspace?;
    Ok(saved.into_inner())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MacAgentDraft {
    request_id: String,
    name: String,
    handle: String,
    image_id: String,
    palette_key: String,
    authentication_id: String,
}

#[tauri::command]
pub(crate) async fn desktop_mac_host_available(
    state: State<'_, ClientState>,
    scope: Scope,
) -> Result<bool, Error> {
    if state
        .channel_for(&scope.account, &scope.client_api_url)
        .await
        .is_err()
    {
        return Ok(false);
    }
    Ok(matches!(
        control_channel(&scope.account.installation_address, &scope.client_api_url).await,
        Ok(Some(_))
    ))
}

#[tauri::command]
pub(crate) async fn desktop_create_mac_agent(
    app: AppHandle,
    state: State<'_, ClientState>,
    mac: State<'_, MacHost>,
    scope: Scope,
    draft: MacAgentDraft,
) -> Result<Vec<u8>, Error> {
    state
        .channel_for(&scope.account, &scope.client_api_url)
        .await?;
    let host = mac
        .account(&app, scope.account, scope.client_api_url)
        .await?;
    let _mutation = host.mutation.lock().await;
    if host.stop.is_cancelled() {
        return Err(Error::AccountRemoved);
    }
    let (channel, credential) = state.channel_for(&host.account, &host.origin).await?;
    host.control().await?;
    let mut identity = mac_identity(&state, &host.account, true)
        .await?
        .ok_or(Error::Keychain)?;
    identity.server = Some(fingerprint(channel.clone()).await?);
    let mut agents = AgentsClient::new(channel);
    assignments(&mut agents, &credential, &identity, &host.stop).await?;
    let result = grpc(agents.create(authorized(
        &credential,
        wire::CreateAgentRequest {
            request_id: draft.request_id,
            name: draft.name,
            team_id: scope.workspace_id,
            handle: draft.handle,
            profile_image_id: draft.image_id,
            palette_key: draft.palette_key,
            authentication_id: draft.authentication_id,
            environment: Some(wire::create_agent_request::Environment::Mac(mac_proof(
                &identity,
            ))),
        },
    )?))
    .await?
    .into_inner();
    let (agent, pending) = match result.outcome {
        Some(wire::create_agent_result::Outcome::Agent(agent)) => (agent, false),
        Some(wire::create_agent_result::Outcome::PreparingWorkspace(agent)) => (agent, true),
        Some(wire::create_agent_result::Outcome::Removed(_)) => return Err(Error::Conflict),
        None => return Err(Error::UnexpectedResponse),
    };
    identity.publish_binding(&agent.computer.as_ref().ok_or(Error::UnexpectedResponse)?.id)?;
    let saved = report_workspace(
        &mut agents,
        &credential,
        &identity,
        &agent.id,
        &agent.name,
        &agent.handle,
        pending,
    )
    .await?;
    host.changed.notify_one();
    Ok(saved.encode_to_vec())
}

use crate::workspaces::Hosted;
use chapchoo_persistence::{MacMove, MacMoveAction, MacMoveState};

async fn participant(
    app: &AppHandle,
    scope: &Hosted,
) -> Result<
    (
        Arc<AccountHost>,
        AgentsClient<Channel>,
        Credential,
        MacIdentity,
    ),
    Error,
> {
    let key = AccountKey {
        installation_address: scope.address.clone(),
        account_id: scope.account.clone(),
    };
    let entry = app
        .state::<MacHost>()
        .accounts
        .lock()
        .await
        .hosts
        .get(&key)
        .ok_or(Error::MacUnavailable)?
        .host
        .clone();
    let state = app.state::<ClientState>();
    let mut identity = mac_identity(&state, &key, false)
        .await?
        .ok_or(Error::MacUnavailable)?;
    let (channel, credential) = state.channel_for(&key, &entry.origin).await?;
    if identity.computer_id.as_ref() != Some(&scope.computer)
        || fingerprint(channel.clone()).await? != scope.server
    {
        return Err(Error::Conflict);
    }
    identity.server = Some(scope.server);
    Ok((entry, AgentsClient::new(channel), credential, identity))
}

pub(crate) async fn workspace_members(
    app: &AppHandle,
    scope: &Hosted,
) -> Result<BTreeMap<String, Option<String>>, Error> {
    let (entry, mut client, credential, identity) = participant(app, scope).await?;
    let _lock = entry.mutation.lock().await;
    let rows = assignments(&mut client, &credential, &identity, &entry.stop).await?;
    Ok(rows
        .into_iter()
        .map(|a| (a.agent_id, a.execution_id))
        .collect())
}

pub(crate) async fn maintenance(
    app: &AppHandle,
    scope: &Hosted,
    request: &MacMove,
) -> Result<MacMoveState, Error> {
    let (entry, mut client, credential, identity) = participant(app, scope).await?;
    let _lock = entry.mutation.lock().await;
    let result = grpc(
        client.mac_maintenance(authorized(
            &credential,
            wire::MacMaintenanceRequest {
                mac: Some(mac_proof(&identity)),
                move_id: request.id.clone(),
                action: match request.action {
                    MacMoveAction::Begin => 1,
                    MacMoveAction::Inspect => 2,
                    MacMoveAction::End => 3,
                },
                participants: request
                    .participants
                    .iter()
                    .map(
                        |(agent, execution)| wire::mac_maintenance_request::Participant {
                            agent_id: agent.clone(),
                            execution_id: execution.clone(),
                        },
                    )
                    .collect(),
            },
        )?),
    )
    .await?
    .into_inner();
    if result.ended {
        entry
            .maintenance
            .store(false, std::sync::atomic::Ordering::Release);
        entry.changed.notify_one();
    }
    let owned = app
        .state::<MacHost>()
        .execution_owners
        .lock()
        .await
        .iter()
        .any(|(key, _)| key == &entry.account);
    Ok(MacMoveState {
        ended: result.ended,
        drained: result.drained,
        released: result.released && !owned,
    })
}

pub(crate) async fn replay_exit(
    app: &AppHandle,
    scope: &Hosted,
    agent: &str,
    execution: &str,
) -> Result<(), Error> {
    let (entry, mut client, credential, identity) = participant(app, scope).await?;
    let _lock = entry.mutation.lock().await;
    grpc(client.release_mac_execution(authorized(
        &credential,
        wire::ReleaseMacExecutionRequest {
            agent_id: agent.into(),
            mac: Some(mac_proof(&identity)),
            execution_id: execution.into(),
            app_server_exited: true,
        },
    )?))
    .await?;
    Ok(())
}

pub(crate) async fn retire(app: &AppHandle, scope: &Hosted) -> Result<(), Error> {
    let (entry, _, _, _) = participant(app, scope).await?;
    entry
        .maintenance
        .store(true, std::sync::atomic::Ordering::Release);
    entry.changed.notify_one();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_slow_connector_keeps_its_native_shutdown_task_owned()
    -> Result<(), Box<dyn std::error::Error>> {
        let (release, retired) = tokio::sync::oneshot::channel();
        let (finished, confirmed) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            if retired.await.is_ok() {
                let _ = finished.send(());
            }
        });
        let mut shutdown = std::pin::pin!(await_execution_shutdown(task, std::future::ready(())));
        std::future::poll_fn(|context| {
            assert!(shutdown.as_mut().poll(context).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        release.send(()).map_err(|_| "Connector task was aborted")?;
        shutdown.await;
        confirmed.await?;
        Ok(())
    }

    #[tokio::test]
    async fn quit_waits_for_an_account_already_draining() -> Result<(), Box<dyn std::error::Error>>
    {
        let manager = Arc::new(MacHost::default());
        let key = AccountKey {
            installation_address: "https://fixture.invalid".into(),
            account_id: "account".into(),
        };
        let host = Arc::new(AccountHost {
            account: key.clone(),
            origin: key.installation_address.clone(),
            stop: manager.closing.child_token(),
            changed: Notify::new(),
            maintenance: Default::default(),
            mutation: Mutex::new(()),
        });
        let (draining, started) = tokio::sync::oneshot::channel();
        let (retire, finished) = tokio::sync::oneshot::channel();
        let worker = host.clone();
        let task = tokio::spawn(async move {
            worker.stop.cancelled().await;
            // Reconciliation might already be waiting at this lock.
            let _mutation = worker.mutation.lock().await;
            let _ = draining.send(());
            let _ = finished.await;
        });
        manager
            .accounts
            .lock()
            .await
            .hosts
            .insert(key.clone(), HostTask { host, task });
        let disconnecting = manager.clone();
        let disconnect = tokio::spawn(async move {
            disconnecting
                .suspend(&key.installation_address, Some(&key.account_id))
                .await;
        });
        started.await?;
        assert!(manager.accounts.try_lock().is_err());
        let quitting = manager.clone();
        let quit = tokio::spawn(async move { quitting.shutdown().await });
        retire
            .send(())
            .map_err(|_| "Retirement observer disappeared")?;
        disconnect.await?;
        quit.await?;
        assert!(manager.accounts.lock().await.hosts.is_empty());
        Ok(())
    }
}
