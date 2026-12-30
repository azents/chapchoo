mod heartbeat;

use super::{
    DesktopError, DesktopResult,
    chat::files::{self, LocalChatFiles},
    installation::Installation,
    now, prepare_workspace,
};
use chapchoo_crypto::BearerSecret;
use chapchoo_domain::{ExistingCodexPath, HarnessSupply};
use chapchoo_harness::{MacCodexPreparer, NativeOwner, NativeStorage, Retirement};
use chapchoo_persistence::{ConnectorSessionDraft, LocalOwner, StandaloneCodexSource, Store};
use chapchoo_rpc::{
    ComponentAuthenticationServices, ComponentConnectionServices, ConversationCaptureServices,
    ConversationControlProcessor, PeerDelivery, ServerToolServices, memory_transport_pair,
    reconcile_connection_startups,
};
use chapchoo_service::{
    AttachmentRetirementWorker, AttachmentRetryVerifier, AuthenticationService, ComputersService,
    ConnectorAttachmentData, ConversationAnswerService, ConversationInputService,
    ConversationService, ConversationStopService, ConversationToolBackend, DomainReason,
    ExecutionAuthenticationService, ExternalMcpRuntime, ServerTools,
};
use std::{
    collections::HashMap,
    fs::File,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{Mutex, watch},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;
use tonic::transport::{Channel, Server};

pub(crate) struct Host {
    pub store: Store,
    pub owner: LocalOwner,
    pub account: String,
    pub team: String,
    pub root: PathBuf,
    pub device: AuthenticationService,
    pub input: Arc<ConversationInputService>,
    pub answers: Arc<ConversationAnswerService>,
    pub answer_readers: tokio::sync::Semaphore,
    pub(super) attachments: Option<LocalChatFiles>,
    pub stops: Arc<ConversationStopService>,
    pub conversation: Arc<ConversationService>,
    preparer: Arc<MacCodexPreparer>,
    codex_source: watch::Sender<StandaloneCodexSource>,
    source_update: Mutex<()>,
    _lock: Arc<File>,
    executions: Mutex<HashMap<String, Arc<ExecutionSlot>>>,
    pub(super) admission: Arc<AtomicBool>,
    pub(super) unavailable: CancellationToken,
    stop: CancellationToken,
    startup_stop: watch::Sender<bool>,
    control: Channel,
    tools: Channel,
    workers: Mutex<Vec<JoinHandle<()>>>,
    pub(super) computers: Arc<ComputersService>,
    pub(super) delivery: PeerDelivery,
    control_id: watch::Receiver<String>,
    monitor: Mutex<Option<JoinHandle<()>>>,
    streams: ComponentConnectionServices,
    credentials: Arc<ExecutionAuthenticationService>,
    server_tools: ServerToolServices,
}

struct Execution {
    workspace: PathBuf,
    health: chapchoo::connector::LocalAttachmentIdentity,
    id: String,
    stop: CancellationToken,
    task: JoinHandle<Result<Retirement, chapchoo::AppError>>,
}

#[derive(Default)]
struct ExecutionSlot {
    current: Mutex<Option<Execution>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExecutionStart {
    OpenConversation,
    Input,
}

impl Host {
    pub(super) async fn open_installation(installation: Installation) -> DesktopResult<Self> {
        let Installation {
            root,
            cache,
            store,
            lock,
        } = installation;
        let installation = store.bootstrap_standalone(now()?).await?;
        let owner = installation.owner;
        let (codex_source, _) = watch::channel(installation.codex_source);
        recover_owned_storage(&root, &store, &owner).await?;
        let preparer = Arc::new(MacCodexPreparer::new(&cache).map_err(|_| DesktopError::Runtime)?);
        let admission = Arc::new(AtomicBool::new(true));
        let computers = Arc::new(ComputersService::new(store.clone()));
        let conversation = Arc::new(ConversationService::new(store.clone()));
        let registration = computers.register_control("http://chapchoo.memory").await?;
        let (publish, current) = watch::channel(registration.id.clone());
        let streams = ComponentConnectionServices::new(
            computers.clone(),
            registration.id.clone(),
            admission.clone(),
        )
        .with_standalone_registration(current.clone());
        let auth = ComponentAuthenticationServices::new(
            computers.clone(),
            registration.id.clone(),
            streams.clone(),
        )
        .with_admission(admission.clone());
        let delivery = PeerDelivery::new(computers.clone()).with_local_connectors(streams.clone());
        let client = Arc::new(
            chapchoo_openai_auth::OpenAiDeviceClient::new()
                .map_err(|_| DesktopError::Unavailable)?,
        );
        let device = AuthenticationService::new(store.clone(), client.clone(), 16)?;
        let credentials = Arc::new(ExecutionAuthenticationService::new(
            store.clone(),
            client.clone(),
            client,
            16,
        )?);
        let attachments = tokio::task::spawn_blocking({
            let root = root.clone();
            let store = store.clone();
            move || LocalChatFiles::open(store, &root)
        })
        .await
        .map_err(|_| DesktopError::Unavailable)?
        .ok();
        let external = ExternalMcpRuntime::new(store.clone());
        let mut capture = ConversationCaptureServices::new(
            Arc::new(
                conversation
                    .as_ref()
                    .clone()
                    .with_external_previews(external.clone()),
            ),
            admission.clone(),
            credentials.clone(),
        );
        let mut tool_owner =
            ServerTools::new(Arc::new(ConversationToolBackend::new(conversation.clone())));
        let mut processor = ConversationControlProcessor::new(
            computers.clone(),
            conversation.clone(),
            delivery.clone(),
            admission.clone(),
        );
        if let Some(files) = &attachments {
            let data = ConnectorAttachmentData::new(
                store.clone(),
                files.bytes(),
                files::CAPACITY,
                files::DEADLINE,
            )
            .ok_or(DesktopError::Unavailable)?;
            capture = capture.with_attachment_data(data).with_attachment_pickup();
            tool_owner =
                tool_owner.with_attachment_publication(files.bytes(), files::PREVIEW_BYTES);
            processor = processor
                .with_attachment_staging(|_, _| true)
                .with_attachment_forwarding(|_, _| true);
        }
        let server_tools =
            ServerToolServices::new(tool_owner, admission.clone()).with_external(external);
        let (server_tools, attachment_previews) = if attachments.is_some() {
            let (tools, preview) = server_tools.with_attachment_ingress();
            (tools, Some(preview.server()))
        } else {
            (server_tools, None)
        };
        let processor = Arc::new(processor);
        let mut input = ConversationInputService::new(store.clone(), processor.clone(), 32)?;
        if let Some(files) = &attachments {
            let verifier =
                AttachmentRetryVerifier::new(files.bytes(), files::CAPACITY, files::DEADLINE)
                    .ok_or(DesktopError::Unavailable)?;
            input = input.with_attachment_retry(verifier);
        }
        let answers = ConversationAnswerService::new(conversation.clone(), processor.clone())?;
        let stops = ConversationStopService::new(store.clone(), processor)?;
        let (control, tools, incoming) = memory_transport_pair();
        let stop = CancellationToken::new();
        let (startup_stop, startup_rx) = watch::channel(false);
        let mut workers = Vec::new();
        workers.push(tokio::spawn(chapchoo::task_scheduling::run(
            store.clone(),
            admission.clone(),
            stop.clone(),
        )));
        if let Some(files) = &attachments {
            let mut retire = AttachmentRetirementWorker::start(files.bytes())?;
            let stop = stop.clone();
            workers.push(tokio::spawn(async move {
                stop.cancelled().await;
                if retire.finish().await.is_err() {
                    tracing::warn!("Desktop attachment retirement drain was incomplete");
                }
            }));
        }

        let server_stop = stop.clone();
        let serving = admission.clone();
        let connector = streams.connector_server();
        let tool_server = server_tools.server();
        let attachment_transfer = capture.attachment_transfer_server();
        let attachment_pickup = capture.attachment_pickup_server();
        workers.push(tokio::spawn(async move {
            let result = Server::builder()
                .add_service(auth.connector_server())
                .add_service(connector)
                .add_service(capture.server())
                .add_service(tool_server)
                .add_optional_service(attachment_transfer)
                .add_optional_service(attachment_pickup)
                .add_optional_service(attachment_previews)
                .serve_with_incoming_shutdown(incoming, server_stop.cancelled_owned())
                .await;
            serving.store(false, Ordering::Release);
            if result.is_err() {
                tracing::error!("Private desktop Connector transport stopped");
            }
        }));
        workers.push(tokio::spawn(reconcile_connection_startups(
            computers.clone(),
            conversation.clone(),
            delivery.clone(),
            admission.clone(),
            startup_rx,
        )));
        let unavailable = CancellationToken::new();
        let failure = unavailable.clone();
        let monitor_stop = stop.clone();
        let monitored = computers.clone();
        let mut control_id = registration.id;
        let monitor_store = store.clone();
        let monitor_owner = owner.clone();
        let mut expires_at = registration.expires_at;
        let monitor_admission = admission.clone();
        let monitor_streams = streams.clone();
        let monitor = tokio::spawn(async move {
            let interval = Duration::from_millis(u64::from(monitored.policy().heartbeat_ms));
            let mut due = tokio::time::Instant::now() + interval;
            let mut sample = heartbeat::Observation::default();
            let reason = loop {
                tokio::select! {
                    biased;
                    () = monitor_stop.cancelled() => return,
                    () = tokio::time::sleep_until(due) => {}
                }
                let started = tokio::time::Instant::now();
                sample.late = sample.late.max(started.saturating_duration_since(due));
                let mut result = monitored.renew_control(&control_id).await;
                if result
                    .as_ref()
                    .is_err_and(|error| error.reason() == DomainReason::InvalidTransition)
                    && monitor_admission.load(Ordering::Acquire)
                    && monitor_streams.ensure_healthy().is_ok()
                {
                    // Only the locked installation can distinguish an expired
                    // registration from a deliberate drain on database time.
                    result = monitor_store
                        .replace_expired_local_control(
                            &monitor_owner,
                            &control_id,
                            monitored.policy().directory,
                        )
                        .await
                        .map_err(chapchoo_service::ServiceError::from);
                }
                sample.transaction = sample.transaction.max(started.elapsed());
                match &result {
                    Ok(renewed) => {
                        if renewed.id != control_id {
                            let previous = publish.send_replace(renewed.id.clone());
                            control_id.clone_from(&renewed.id);
                            if monitored
                                .withdraw_drained_control_connections(&previous)
                                .await
                                .is_err()
                            {
                                tracing::warn!("Could not remove expired private routes");
                            }
                            let cache = cache.clone();
                            let observation = std::mem::take(&mut sample);
                            if tokio::task::spawn_blocking(move || {
                                observation.record(&cache, "expired_replaced", expires_at)
                            })
                            .await
                            .is_err()
                            {
                                tracing::warn!("Desktop Control diagnostics worker failed");
                            }
                        }
                        expires_at = renewed.expires_at;
                        due = started + interval;
                    }
                    Err(error) => {
                        let remaining = now().map_or(0, |time| expires_at.saturating_sub(time));
                        let Some(delay) = heartbeat::retry_delay(error.reason(), remaining) else {
                            break if remaining <= 0 {
                                "expired"
                            } else {
                                "registration_rejected"
                            };
                        };
                        sample.retries = sample.retries.saturating_add(1);
                        due = tokio::time::Instant::now() + delay;
                    }
                }
                if monitor_streams.ensure_healthy().is_err() {
                    break "stream_unhealthy";
                }
                if result.is_ok() {
                    sample = heartbeat::Observation::default();
                }
            };
            monitor_admission.store(false, Ordering::Release);
            failure.cancel();
            tracing::warn!(reason, "Desktop Control needs a new registration");
            if tokio::task::spawn_blocking(move || sample.record(&cache, reason, expires_at))
                .await
                .is_err()
            {
                tracing::warn!("Desktop Control diagnostics worker failed");
            }
        });
        Ok(Self {
            unavailable,
            store,
            owner,
            account: installation.user_id,
            team: installation.personal_space_id,
            root,
            device,
            input: Arc::new(input),
            answers: Arc::new(answers),
            answer_readers: tokio::sync::Semaphore::new(1),
            attachments,
            stops: Arc::new(stops),
            conversation,
            preparer,
            codex_source,
            source_update: Mutex::new(()),
            _lock: lock,
            executions: Mutex::new(HashMap::new()),
            admission,
            stop,
            startup_stop,
            control,
            tools,
            workers: Mutex::new(workers),
            computers,
            delivery,
            control_id: current,
            monitor: Mutex::new(Some(monitor)),
            streams,
            credentials,
            server_tools,
        })
    }

    pub fn check(&self) -> DesktopResult<()> {
        if !self.admission.load(Ordering::Acquire) {
            return Err(DesktopError::Unavailable);
        }
        Ok(())
    }

    pub async fn set_codex_source(&self, source: StandaloneCodexSource) -> DesktopResult<()> {
        let _update = self.source_update.lock().await;
        self.check()?;
        self.store
            .set_standalone_codex_source(&self.owner, source)
            .await?;
        self.codex_source.send_replace(source);
        Ok(())
    }

    pub(super) fn native_mac_owner(&self, storage: NativeStorage) -> DesktopResult<NativeOwner> {
        let source = self.codex_source.subscribe();
        NativeOwner::new_standalone(storage, self.preparer.clone(), move || {
            native_supply(*source.borrow())
        })
        .map_err(|_| DesktopError::Runtime)
    }

    pub async fn has_execution(&self, agent: &str) -> bool {
        let slot = self.executions.lock().await.get(agent).cloned();
        if let Some(slot) = slot {
            return slot
                .current
                .lock()
                .await
                .as_ref()
                .is_some_and(|execution| !execution.task.is_finished());
        }
        false
    }

    pub async fn prepare_open_conversation(&self, agent: &str) -> DesktopResult<()> {
        self.start_execution(agent, ExecutionStart::OpenConversation)
            .await
    }

    pub async fn ensure_execution(&self, agent: &str) -> DesktopResult<()> {
        self.start_execution(agent, ExecutionStart::Input).await
    }

    async fn start_execution(&self, agent: &str, start: ExecutionStart) -> DesktopResult<()> {
        self.store.local_agent(&self.owner, agent, now()?).await?;
        let slot = {
            let mut slots = self.executions.lock().await;
            self.check()?;
            slots.entry(agent.to_owned()).or_default().clone()
        };
        let mut execution = slot.current.lock().await;
        self.check()?;
        let root = self.root.clone();
        let id = agent.to_owned();
        let crate::workspaces::Placement {
            storage, recovery, ..
        } = tokio::task::spawn_blocking(move || {
            crate::workspaces::open_placement(&root, &id, crate::workspaces::Open::Execution, None)
        })
        .await
        .map_err(|_| DesktopError::Workspace)?
        .map_err(|_| DesktopError::Workspace)?;
        if execution
            .as_ref()
            .is_some_and(|execution| !execution.task.is_finished())
        {
            return Ok(());
        }
        if start == ExecutionStart::OpenConversation
            && recovery.is_none()
            && self
                .store
                .has_local_pending_input(&self.owner, agent, now()?)
                .await?
        {
            return Ok(());
        }
        if let Some(execution) = execution.take() {
            finish_execution(&self.store, &self.owner, agent, execution).await?;
        }
        let source = self.codex_source.subscribe();
        let selected = *source.borrow();
        if selected == StandaloneCodexSource::Local {
            let selection = native_supply(selected).map_err(local_codex_error)?;
            self.preparer
                .prepare(&storage, &selection)
                .await
                .map_err(local_codex_error)?;
        }
        self.check()?;
        let restart_operation = self.store.local_restart_operation(&self.owner, agent)?;
        let session = self
            .store
            .reserve_workspace_execution(
                &self.owner,
                agent,
                &ConnectorSessionDraft {
                    request_id: request_id()?,
                    initial_key: BearerSecret::generate().map_err(|_| DesktopError::Runtime)?,
                },
                now()?,
                recovery.as_deref(),
            )
            .await?;
        let storage = crate::workspaces::track_runtime(
            &self.root,
            storage,
            &session.execution_id,
            recovery.as_deref(),
        )
        .map_err(|_| DesktopError::Workspace)?;
        let native = self.native_mac_owner(storage.clone())?;
        let stop = CancellationToken::new();
        let attachments = crate::workspaces::attachments(&self.root, &storage)
            .map_err(|_| DesktopError::Workspace)?;
        let workspace = storage.workspace();
        let task = tokio::spawn(chapchoo::connector::run_standalone(
            self.control.clone(),
            self.tools.clone(),
            session.id,
            session.initial_key,
            stop.clone(),
            chapchoo::connector::StandaloneConnector {
                storage,
                native,
                attachments: Some(attachments.clone()),
                retirement: None,
                restart_operation,
            },
        ));
        *execution = Some(Execution {
            workspace,
            health: attachments,
            id: session.execution_id,
            stop,
            task,
        });
        Ok(())
    }

    pub(crate) async fn retire_placement(&self, agent: &str, expected: &str) -> DesktopResult<()> {
        let slot = self
            .executions
            .lock()
            .await
            .get(agent)
            .cloned()
            .ok_or(DesktopError::Workspace)?;
        let mut current = slot.current.lock().await;
        if current.as_ref().is_none_or(|e| e.id != expected) {
            return Err(DesktopError::Workspace);
        }
        let execution = current.take().ok_or(DesktopError::Workspace)?;
        execution.stop.cancel();
        execution
            .task
            .await
            .map_err(|_| DesktopError::Workspace)?
            .map_err(|_| DesktopError::Workspace)?;
        if !crate::workspaces::allow_retirement(
            &self.root,
            &execution.workspace,
            agent,
            expected,
            true,
        )
        .map_err(|_| DesktopError::Workspace)?
        {
            return Err(DesktopError::Workspace);
        }
        self.store
            .release_local_execution(&self.owner, agent, expected, now()?)
            .await?;
        Ok(())
    }

    // Only populated slots represent open conversations. A placement retired
    // by the user has no current execution, and stays closed.
    pub(super) async fn open_agents(&self) -> Vec<String> {
        let slots = self.executions.lock().await.clone();
        let mut agents = Vec::new();
        for (agent, slot) in slots {
            if slot
                .current
                .lock()
                .await
                .as_ref()
                .is_some_and(|e| !e.health.was_suspended())
            {
                agents.push(agent);
            }
        }
        agents
    }

    pub async fn shutdown(&self) {
        self.admission.store(false, Ordering::Release);
        self.unavailable.cancel();
        let _ = self.startup_stop.send(true);
        if let Some(files) = &self.attachments {
            files.close().await;
        }
        self.input.close();
        self.answers.close();
        self.stops.close();
        self.device.close();
        self.credentials.close();
        let executions = std::mem::take(&mut *self.executions.lock().await);
        let mut cleanup = tokio::task::JoinSet::new();
        for (agent, slot) in executions {
            let store = self.store.clone();
            let owner = self.owner.clone();
            cleanup.spawn(async move {
                let Some(execution) = slot.current.lock().await.take() else {
                    return Ok(());
                };
                execution.stop.cancel();
                finish_execution(&store, &owner, &agent, execution).await
            });
        }
        while let Some(outcome) = cleanup.join_next().await {
            if !matches!(outcome, Ok(Ok(()))) {
                tracing::warn!("Could not release a desktop Connector binding during shutdown");
            }
        }
        self.stop.cancel();
        // A replacement already in SQLite must finish publishing before Quit
        // selects the final registration to drain.
        if let Some(monitor) = self.monitor.lock().await.take()
            && monitor.await.is_err()
        {
            tracing::warn!("Desktop Control monitor stopped unexpectedly");
        }
        let control_id = self.control_id.borrow().clone();
        let directory = self.computers.drain_control(&control_id).await;
        let streams = self.streams.drain().await;
        let cleanup = self
            .computers
            .withdraw_drained_control_connections(&control_id)
            .await;
        if directory.is_err() || streams.is_err() || cleanup.is_err() {
            tracing::warn!("Desktop Control drain was incomplete");
        }
        let outcomes = tokio::join!(
            self.input.finish(),
            self.answers.finish(),
            self.stops.finish(),
            self.device.finish(),
            self.credentials.finish(),
            self.server_tools.finish(),
        );
        if outcomes.0.is_err()
            || outcomes.1.is_err()
            || outcomes.2.is_err()
            || outcomes.3.is_err()
            || outcomes.4.is_err()
            || outcomes.5.is_err()
        {
            tracing::warn!("Desktop work drain was incomplete");
        }
        for worker in std::mem::take(&mut *self.workers.lock().await) {
            let _ = worker.await;
        }
    }
}

async fn finish_execution(
    store: &Store,
    owner: &LocalOwner,
    agent: &str,
    execution: Execution,
) -> DesktopResult<()> {
    let Execution {
        workspace: _,
        health,
        id,
        stop,
        mut task,
    } = execution;
    stop.cancel();
    match tokio::time::timeout(Duration::from_secs(25), &mut task).await {
        Ok(Ok(Ok(_))) => {}
        Ok(_) => tracing::warn!("Desktop Connector shutdown did not finish cleanly"),
        Err(_) => {
            task.abort();
            let _ = task.await;
            tracing::warn!("Desktop Connector shutdown timed out");
        }
    }
    // Preserve the binding only for an interrupted placement. An explicit
    // application shutdown must still retire ordinary pending work.
    if health.was_suspended() || store.workspace_maintenance(owner, agent, now()?).await? {
        return Ok(());
    }
    store
        .release_local_execution(owner, agent, &id, now()?)
        .await?;
    Ok(())
}

async fn recover_owned_storage(
    root: &Path,
    store: &Store,
    owner: &LocalOwner,
) -> DesktopResult<()> {
    let mut cursor = None;
    loop {
        let pending = store
            .pending_local_workspaces(owner, cursor.as_deref(), 100)
            .await?;
        if pending.is_empty() {
            break;
        }
        for intent in &pending {
            if prepare_workspace(root.to_owned(), store, owner, intent)
                .await
                .is_err()
            {
                tracing::warn!("Preserved an interrupted Agent workspace save");
            }
        }
        cursor = pending
            .last()
            .map(chapchoo_persistence::LocalWorkspaceIntent::agent_id);
    }
    let mut cursor = None;
    loop {
        let agents = store
            .local_agents(owner, cursor.as_deref(), 100, now()?)
            .await?;
        if agents.is_empty() {
            break;
        }
        for agent in &agents {
            if let Some(execution) = store.local_execution_id(owner, &agent.id).await?
                && !store
                    .has_local_pending_input(owner, &agent.id, now()?)
                    .await?
                && !store
                    .workspace_maintenance(owner, &agent.id, now()?)
                    .await?
                && crate::workspaces::local(root, &agent.id).is_ok()
            {
                let result = store
                    .release_local_execution(owner, &agent.id, &execution, now()?)
                    .await;
                if result.is_err() {
                    tracing::warn!("Could not release a previous desktop Connector binding");
                }
            }
        }
        cursor = agents.last().map(|agent| agent.id.clone());
    }
    Ok(())
}

fn native_supply(source: StandaloneCodexSource) -> Result<HarnessSupply, chapchoo_harness::Error> {
    match source {
        StandaloneCodexSource::Managed => Ok(HarnessSupply::Managed),
        StandaloneCodexSource::Local => existing_codex().map(HarnessSupply::Existing),
    }
}

fn local_codex_error(error: chapchoo_harness::Error) -> DesktopError {
    match error {
        chapchoo_harness::Error::CodexExecutableMissing => DesktopError::LocalCodexMissing,
        _ => DesktopError::LocalCodexIncompatible,
    }
}

fn existing_codex() -> Result<ExistingCodexPath, chapchoo_harness::Error> {
    let mut search: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    search.extend(["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"].map(PathBuf::from));
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        search.extend([home.join(".local/bin"), home.join(".npm-global/bin")]);
    }
    for directory in search {
        let candidate = directory.join("codex");
        if candidate.is_absolute()
            && candidate.is_file()
            && let Some(path) = candidate.to_str()
        {
            return ExistingCodexPath::parse(path.to_owned())
                .map_err(|_| chapchoo_harness::Error::Incompatible);
        }
    }
    Err(chapchoo_harness::Error::CodexExecutableMissing)
}

pub(super) fn request_id() -> DesktopResult<String> {
    Ok(BearerSecret::generate()
        .map_err(|_| DesktopError::Runtime)?
        .expose()
        .to_owned())
}

#[cfg(test)]
mod tests;
