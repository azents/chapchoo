//! Exact, execution-local App Server ingress and operations.
use super::{
    Publication, Thread, TurnOptions, call, events, forms, initialize, model_catalog, permissions,
    service_tier, tools, wire,
};
use crate::{CaptureLog, NativeMcpDeclaration, ProtocolStage, runtime::*};
use chapchoo_domain::ConversationPermissionMode;
use serde_json::{Value, json};
use std::{
    future::Future,
    path::Path,
    sync::{Mutex as SyncMutex, OnceLock, Weak},
};
use tokio::io::{AsyncRead, AsyncWrite};

struct Ingress {
    capture: CaptureLog,
    observations: Arc<Observations>,
    root: OnceLock<Root>,
    requests: SyncMutex<BTreeMap<String, LiveRequest>>,
    file_changes: SyncMutex<BTreeMap<String, String>>,
    private_inputs: SyncMutex<std::collections::BTreeSet<String>>,
    signaling: Arc<SyncMutex<super::voice_signal::Gate>>,
    captions: SyncMutex<Option<CaptionFeed>>,
    worker: bool,
}

type ActiveThreadRoutes = BTreeMap<String, Weak<Ingress>>;
struct ThreadRoutes(SyncMutex<Option<ActiveThreadRoutes>>);

// An owned driver can end while callers still retain LiveThread handles.
struct RouteDriver(Arc<ThreadRoutes>);

impl Drop for RouteDriver {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl ThreadRoutes {
    fn new() -> Self {
        Self(SyncMutex::new(Some(BTreeMap::new())))
    }

    fn register(&self, thread: &NativeConversationId, target: &Arc<Ingress>) -> Result<(), Error> {
        let mut routes = self.0.lock().map_err(|_| Error::Protocol)?;
        let routes = routes.as_mut().ok_or(Error::Process)?;
        routes.retain(|_, route| route.strong_count() != 0);
        if routes.contains_key(thread.as_str()) {
            return Err(Error::CaptureConflict);
        }
        routes.insert(thread.as_str().to_owned(), Arc::downgrade(target));
        Ok(())
    }

    fn record(&self, raw: &str, frame: Value) -> Result<Option<wire::ServerReply>, Error> {
        let Some(thread) = frame["params"]["threadId"].as_str() else {
            return Ok(None);
        };
        let route = self
            .0
            .lock()
            .map_err(|_| Error::Protocol)?
            .as_ref()
            .and_then(|routes| routes.get(thread))
            .and_then(Weak::upgrade);
        route.map_or(Ok(None), |ingress| ingress.record(raw, frame))
    }

    fn close(&self) {
        let routes = self.0.lock().ok().and_then(|mut routes| routes.take());
        for ingress in routes
            .into_iter()
            .flat_map(BTreeMap::into_values)
            .filter_map(|route| route.upgrade())
        {
            if let Ok(mut feed) = ingress.captions.lock() {
                *feed = None;
            }
            if let Ok(mut gate) = ingress.signaling.lock() {
                *gate = super::voice_signal::Gate::default();
            }
        }
    }
}

struct CaptionFeed {
    lane: crate::codex_captions::CodexCaptionLane,
    sender: tokio::sync::watch::Sender<crate::CaptionWindow>,
}

struct LiveRequest {
    rpc_id: wire::RequestId,
    turn: String,
    position: chapchoo_domain::SourcePosition,
    kind: RequestKind,
}

enum RequestKind {
    Permission(tools::Approval),
    Form(forms::Form),
}

impl LiveRequest {
    fn current(&self, turn: Option<&str>) -> bool {
        Some(self.turn.as_str()) == turn
            && match &self.kind {
                RequestKind::Permission(approval) => !approval.cancelled(),
                RequestKind::Form(form) => !form.cancelled(),
            }
    }
}

struct Root {
    target: NativeTextTarget,
    insertions: events::Insertions,
    mcp_servers: std::collections::BTreeSet<String>,
    activity_sources: super::progress::ToolSources,
}

#[derive(Clone)]
pub(in crate::runtime) struct Connection {
    client: Arc<wire::Client>,
    routes: Arc<ThreadRoutes>,
    ingress: Arc<Ingress>,
    permissions: PermissionAuthority,
}

struct AppServerSocket {
    client: Arc<wire::Client>,
    routes: Arc<ThreadRoutes>,
    permissions: PermissionAuthority,
}

pub(in crate::runtime) struct InitializedConnection(AppServerSocket);

#[derive(Clone, Copy)]
enum PermissionAuthority {
    Hosted,
    #[cfg(target_os = "macos")]
    Native,
}

#[derive(Clone)]
pub(in crate::runtime) struct LiveThread {
    connection: Connection,
    id: NativeConversationId,
    options: NativeModelOptions,
    full_access_at_open: bool,
    cwd: std::path::PathBuf,
}

impl Connection {
    pub(in crate::runtime) fn connect(
        read: impl AsyncRead + Unpin,
        write: impl AsyncWrite + Unpin,
        done: CancellationToken,
        capture: CaptureLog,
        observations: Arc<Observations>,
    ) -> (Self, impl Future<Output = Result<(), Error>>) {
        let ingress = Arc::new(Ingress::new(capture, observations));
        let (socket, driver) = AppServerSocket::connect(read, write, done);
        (
            Self {
                client: socket.client,
                routes: socket.routes,
                ingress,
                permissions: socket.permissions,
            },
            driver,
        )
    }

    #[cfg(target_os = "macos")]
    pub(in crate::runtime) fn using_native_permissions(mut self) -> Self {
        self.permissions = PermissionAuthority::Native;
        self
    }

    pub(in crate::runtime) async fn open(
        self,
        cwd: &Path,
        context: &NativeContext,
        declarations: &[&NativeMcpDeclaration],
        initial_key: Option<&str>,
        empty_scope: bool,
    ) -> Result<LiveThread, Error> {
        let ingress = self.ingress.clone();
        self.initialize(initial_key)
            .await?
            .open(cwd, context, declarations, ingress, empty_scope)
            .await
    }

    pub(in crate::runtime) async fn initialize(
        self,
        initial_key: Option<&str>,
    ) -> Result<InitializedConnection, Error> {
        initialize(&self.client, initial_key).await?;
        Ok(InitializedConnection(AppServerSocket {
            client: self.client,
            routes: self.routes,
            permissions: self.permissions,
        }))
    }
}

impl AppServerSocket {
    fn connect(
        read: impl AsyncRead + Unpin,
        write: impl AsyncWrite + Unpin,
        done: CancellationToken,
    ) -> (Self, impl Future<Output = Result<(), Error>>) {
        let routes = Arc::new(ThreadRoutes::new());
        let receive = routes.clone();
        let lifetime = RouteDriver(routes.clone());
        let (client, driver) = wire::connect_with_requests(read, write, done, move |raw, frame| {
            receive.record(raw, frame)
        });
        (
            Self {
                client: Arc::new(client),
                routes,
                permissions: PermissionAuthority::Hosted,
            },
            async move {
                let _routes = lifetime;
                driver.await
            },
        )
    }
}

impl InitializedConnection {
    pub(in crate::runtime) fn connect_worker<'key, R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
        read: R,
        write: W,
        done: CancellationToken,
        initial_key: Option<&'key str>,
        native_permissions: bool,
    ) -> (
        impl Future<Output = Result<Self, Error>> + use<'key, R, W>,
        impl Future<Output = Result<(), Error>> + use<R, W>,
    ) {
        let (socket, driver) = AppServerSocket::connect(read, write, done);
        #[cfg(target_os = "macos")]
        let socket = if native_permissions {
            AppServerSocket {
                permissions: PermissionAuthority::Native,
                ..socket
            }
        } else {
            socket
        };
        #[cfg(not(target_os = "macos"))]
        let _ = native_permissions;
        let ready = async move {
            initialize(&socket.client, initial_key).await?;
            Ok(Self(socket))
        };
        (ready, driver)
    }

    pub(in crate::runtime) async fn open_work_session(
        &self,
        cwd: &Path,
        context: &NativeContext,
        declarations: &[&NativeMcpDeclaration],
        capture: CaptureLog,
        observations: Arc<Observations>,
    ) -> Result<LiveThread, Error> {
        self.open(
            cwd,
            context,
            declarations,
            Arc::new(Ingress {
                worker: true,
                ..Ingress::new(capture, observations)
            }),
            false,
        )
        .await
    }

    async fn open(
        &self,
        cwd: &Path,
        context: &NativeContext,
        declarations: &[&NativeMcpDeclaration],
        ingress: Arc<Ingress>,
        empty_scope: bool,
    ) -> Result<LiveThread, Error> {
        let connection = Connection {
            client: self.0.client.clone(),
            routes: self.0.routes.clone(),
            ingress,
            permissions: self.0.permissions,
        };
        let existing = match context {
            NativeContext::New => None,
            NativeContext::Resume {
                session,
                replay: CaptureReplay::AlreadyCaptured,
            } => Some(session),
            NativeContext::Resume {
                replay: CaptureReplay::FromStart,
                ..
            } => return Err(Error::CaptureConflict),
        };
        let opened = Thread::open(
            &connection.client,
            cwd,
            existing,
            declarations,
            matches!(connection.permissions, PermissionAuthority::Hosted),
        )
        .await?;
        let id = opened.id;
        let full_access_at_open = opened.full_access;
        if existing.is_none() {
            call(
                &connection.client,
                ProtocolStage::Session,
                "thread/name/set",
                json!({
                    "threadId": id.as_str(), "name": "Agent project",
                }),
            )
            .await?;
        }
        let (catalogue, permission_modes) = tokio::join!(
            tokio::time::timeout(Duration::from_secs(5), model_catalog(&connection.client)),
            tokio::time::timeout(
                Duration::from_secs(5),
                permissions::discover(&connection.client, cwd, id.as_str()),
            ),
        );
        let permission_modes = permission_modes
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        let options = catalogue
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
            .into_iter()
            .map(|candidate| NativeModelChoice {
                capabilities: Some(candidate.capabilities()),
                id: candidate.id,
                label: candidate.label,
            })
            .collect::<Vec<_>>();
        let current = options
            .iter()
            .find(|choice| Some(&choice.id) == opened.model.as_ref())
            .cloned();
        call(
            &connection.client,
            ProtocolStage::ServerTools,
            "mcpServerStatus/list",
            json!({
                "threadId": id.as_str(), "serverName": "chapchoo",
            }),
        )
        .await?;
        connection.ingress.bind(&id, declarations, empty_scope)?;
        connection.routes.register(&id, &connection.ingress)?;
        if opened.identified_idle {
            connection
                .ingress
                .observations
                .record_initial_app_server_idle(&connection.ingress.capture, &id)?;
        }
        Ok(LiveThread {
            connection,
            id,
            full_access_at_open,
            cwd: cwd.to_path_buf(),
            options: NativeModelOptions {
                option_id: "model".into(),
                current,
                options,
                permission_modes,
            },
        })
    }
}

impl Ingress {
    fn new(capture: CaptureLog, observations: Arc<Observations>) -> Self {
        Self {
            capture,
            observations,
            root: OnceLock::new(),
            requests: SyncMutex::default(),
            file_changes: SyncMutex::default(),
            private_inputs: SyncMutex::default(),
            signaling: Arc::new(SyncMutex::default()),
            captions: SyncMutex::default(),
            worker: false,
        }
    }

    fn bind(
        &self,
        id: &NativeConversationId,
        declarations: &[&NativeMcpDeclaration],
        empty_scope: bool,
    ) -> Result<(), Error> {
        self.capture.bind_native(id)?;
        let snapshot = self.capture.snapshot()?;
        self.observations
            .bind(snapshot.clone(), id.clone(), empty_scope)?;
        self.root
            .set(Root {
                target: NativeTextTarget {
                    snapshot,
                    native_session: id.clone(),
                },
                insertions: events::Insertions::new(id.clone()),
                mcp_servers: declarations
                    .iter()
                    .map(|declaration| declaration.name().to_owned())
                    .collect(),
                activity_sources: super::progress::ToolSources::new(declarations),
            })
            .map_err(|_| Error::CaptureConflict)
    }

    fn record(&self, raw: &str, frame: Value) -> Result<Option<wire::ServerReply>, Error> {
        let Some(root) = self.root.get() else {
            return Ok(None);
        };
        if frame["params"]["threadId"].as_str() != Some(root.target.native_session.as_str()) {
            return Ok(None);
        }
        let method = frame["method"].as_str().ok_or(Error::Protocol)?;
        if method.starts_with("thread/realtime/") {
            if frame.get("id").is_none() {
                self.signaling
                    .lock()
                    .map_err(|_| Error::Protocol)?
                    .observe(method, &frame["params"]);
            }
            let mut feed = self.captions.lock().map_err(|_| Error::Protocol)?;
            if let Some(active) = feed.as_mut() {
                if let Some(delta) = active.lane.observe(&frame) {
                    active.sender.send_modify(|window| window.append(delta));
                }
                if active.lane.ended() || active.sender.is_closed() {
                    // An authorized last pull can read the prior bounded window
                    // from its receiver. No further events enter this lane.
                    *feed = None;
                }
            }
            // No raw realtime payload enters the generic work/capture lanes.
            return Ok(None);
        }
        if let Some(id) = frame.get("id") {
            let rpc_id = wire::request_id(id)?;
            return self.observations.with_interactive_work(|turn| {
                let Some(turn) = turn else { return Ok(None) };
                let changes = self.file_changes.lock().map_err(|_| Error::Protocol)?;
                let locations = frame["params"]["itemId"]
                    .as_str()
                    .and_then(|id| changes.get(id))
                    .map(String::as_str);
                let approval = tools::Approval::decode(
                    &root.target,
                    turn,
                    &frame,
                    locations,
                    &root.mcp_servers,
                );
                let form = match method {
                    "mcpServer/elicitation/request" if approval.is_none() => forms::Form::offer(
                        root.target.native_session.as_str(),
                        turn,
                        frame["params"].clone(),
                    ),
                    "item/tool/requestUserInput" => forms::Form::user_input(
                        root.target.native_session.as_str(),
                        turn,
                        frame["params"].clone(),
                    ),
                    _ => None,
                };
                if approval.is_none() && form.is_none() {
                    return Ok(None);
                }
                let mut pending = self.requests.lock().map_err(|_| Error::Protocol)?;
                pending.retain(|_, request| request.current(Some(turn)));
                let position = self.capture.append(raw, None)?;
                let (kind, reply) = if let Some(details) = approval {
                    let (approval, reply) = tools::Approval::prepare(
                        root.target.clone(),
                        position.clone(),
                        turn,
                        details,
                        self.worker,
                    );
                    (RequestKind::Permission(approval), reply)
                } else {
                    let (form, reply) = form.ok_or(Error::Protocol)?;
                    (RequestKind::Form(form), reply)
                };
                pending.insert(
                    observations::token("request")?,
                    LiveRequest {
                        rpc_id,
                        turn: turn.to_owned(),
                        position,
                        kind,
                    },
                );
                self.observations.changed();
                Ok(Some(reply))
            });
        }
        match method {
            "serverRequest/resolved" => {
                let rpc_id = wire::request_id(&frame["params"]["requestId"])?;
                let mut pending = self.requests.lock().map_err(|_| Error::Protocol)?;
                let before = pending.len();
                pending.retain(|_, request| request.rpc_id != rpc_id);
                if pending.len() != before {
                    self.observations.changed();
                }
            }
            "turn/started" | "turn/completed" => {
                self.observations.with_work(|turn| {
                    if method == "turn/completed" && frame["params"]["turn"]["id"].as_str() == turn
                    {
                        self.file_changes
                            .lock()
                            .map_err(|_| Error::Protocol)?
                            .clear();
                    }
                    Ok(())
                })?;
                let projected = {
                    let mut private = self.private_inputs.lock().map_err(|_| Error::Protocol)?;
                    let projected =
                        super::voice_capture::turn_without_private_items(&frame, &private);
                    if method == "turn/completed" {
                        private.clear();
                    }
                    projected
                };
                self.observations.record_app_server_turn(
                    &self.capture,
                    projected.as_deref().unwrap_or(raw),
                    &root.target,
                )?
            }
            "turn/plan/updated" if self.worker => {
                self.observations.with_work(|turn| {
                    if turn.is_some() && frame["params"]["turnId"].as_str() == turn {
                        self.capture.append(raw, None)?;
                    }
                    Ok(())
                })?;
            }
            "item/started" | "item/completed" | "item/agentMessage/delta" => {
                if super::voice_capture::is_native_delegation(&frame["params"]["item"])
                    || super::voice_capture::is_private_work_tool(&frame["params"]["item"])
                {
                    return Ok(None);
                }
                root.insertions.observe_verified(&self.capture, &frame)?;
                if matches!(method, "item/started" | "item/completed")
                    && let Some(turn) = frame["params"]["turnId"].as_str()
                {
                    self.observations.record_app_server_item(
                        &root.target.native_session,
                        turn,
                        &frame["params"]["item"],
                        method == "item/completed",
                    )?;
                    self.observations.record_chat_item(
                        turn,
                        &frame["params"]["item"],
                        method == "item/completed",
                        &root.activity_sources,
                    )?;
                }
                self.observations.with_work(|turn| {
                    if turn.is_some() && frame["params"]["turnId"].as_str() == turn {
                        if method == "item/started" {
                            let item = &frame["params"]["item"];
                            root.insertions.observe(&frame, |operation| {
                                if operation.starts_with(chapchoo_domain::AGENT_TASK_INSERTION_PREFIX)
                                    || operation.starts_with(chapchoo_domain::WORK_INBOX_INSERTION_PREFIX)
                                    || operation.starts_with(chapchoo_domain::WORK_INSTRUCTION_INSERTION_PREFIX)
                                {
                                    let id = item["id"].as_str().ok_or(Error::Protocol)?;
                                    let evidence = json!({
                                        "method": "item/started",
                                        "params": {
                                            "threadId": root.target.native_session.as_str(),
                                            "turnId": turn,
                                            "item": {"type": "userMessage", "id": id, "clientId": operation}
                                        }
                                    });
                                    self.capture.append(&evidence.to_string(), None)?;
                                    self.private_inputs.lock().map_err(|_| Error::Protocol)?.insert(id.to_owned());
                                }
                                Ok(())
                            })?;
                            // Keep the first anchor while a tool runs. Text already streams by delta.
                            if !matches!(item["type"].as_str(), Some("userMessage" | "agentMessage" | "fileChange"))
                                && item["id"].as_str().is_some_and(super::valid_key)
                            {
                                self.capture.append(raw, None)?;
                            }
                            if item["type"] == "fileChange"
                                && let Some(id) =
                                    item["id"].as_str().filter(|id| super::valid_key(id))
                                && let Some(locations) = tools::file_change_locations(item)
                            {
                                let mut changes =
                                    self.file_changes.lock().map_err(|_| Error::Protocol)?;
                                if changes.len() < 64 && !changes.contains_key(id) {
                                    self.capture.append(raw, None)?;
                                    changes.insert(id.to_owned(), locations);
                                }
                            }
                        } else {
                            if method == "item/completed"
                                && frame["params"]["item"]["type"] == "userMessage"
                                && let Some(item) = frame["params"]["item"]["id"].as_str()
                                && self.private_inputs.lock().map_err(|_| Error::Protocol)?.contains(item)
                            {
                                return Ok(());
                            }
                            if method == "item/completed"
                                && frame["params"]["item"]["type"] == "fileChange"
                                && let Some(id) = frame["params"]["item"]["id"].as_str()
                            {
                                self.file_changes
                                    .lock()
                                    .map_err(|_| Error::Protocol)?
                                    .remove(id);
                            }
                            self.capture.append(raw, None)?;
                        }
                    }
                    Ok(())
                })?;
            }
            _ => {}
        }
        Ok(None)
    }
}

impl LiveThread {
    pub(in crate::runtime) fn checked_voice_offer(
        &self,
        target: NativeTextTarget,
        session: String,
        offer: zeroize::Zeroizing<String>,
        context: voice::NativeVoiceContext,
        mut lifetime: tokio::sync::oneshot::Receiver<()>,
        retired: tokio::sync::watch::Sender<bool>,
    ) -> Result<voice::Pending, Error> {
        #[derive(serde::Deserialize)]
        struct EffectiveConfig {
            config: VoiceConfig,
        }
        #[derive(serde::Deserialize)]
        struct VoiceConfig {
            experimental_realtime_ws_backend_prompt: Option<String>,
        }
        let reply = self
            .connection
            .client
            .enqueue("config/read", json!({"includeLayers":false,"cwd":self.cwd}))?;
        let thread = self.clone();
        Ok(Box::pin(async move {
            let pending = async {
                let result = tokio::select! {
                    biased;
                    _ = &mut lifetime => return Err(Error::NotAdmitted),
                    result = reply.receive() => result.map_err(|_| Error::NotAdmitted)?,
                };
                let config = serde_json::from_value::<EffectiveConfig>(result)
                    .map_err(|_| Error::Protocol)?;
                if config
                    .config
                    .experimental_realtime_ws_backend_prompt
                    .is_some_and(|prompt| !prompt.trim().is_empty())
                {
                    return Err(Error::NotAdmitted);
                }
                thread.offer(
                    &target,
                    session,
                    &offer,
                    &context,
                    lifetime,
                    Some(retired.clone()),
                )
            }
            .await;
            if pending.is_err() {
                retired.send_replace(true);
            }
            pending?.await
        }))
    }

    pub(in crate::runtime) fn offer(
        &self,
        target: &NativeTextTarget,
        session: String,
        offer: &str,
        context: &voice::NativeVoiceContext,
        lifetime: tokio::sync::oneshot::Receiver<()>,
        retired: Option<tokio::sync::watch::Sender<bool>>,
    ) -> Result<super::super::voice::Pending, Error> {
        if self
            .connection
            .ingress
            .root
            .get()
            .is_none_or(|root| &root.target != target)
            || offer.is_empty()
            || offer.len() > super::voice_signal::MAX_SDP
        {
            return Err(Error::NotAdmitted);
        }
        let gate = &self.connection.ingress.signaling;
        let (reply,answer)=gate.lock().map_err(|_|Error::Protocol)?.begin_with_retirement(&session,retired,||{
            self.connection.client.enqueue("thread/realtime/start",json!({
                "threadId":self.id(),"realtimeSessionId":session,"version":"v3","outputModality":"audio",
                "realtimeStartInstructions":"If the voice participant asks to end this call and the chapchoo hang_up tool is available, invoke it with no arguments. Saying that the call ended does not end it.",
                "prompt":context.prompt,"initialItems":context.items,
                "includeStartupContext":false,"flushTranscriptTailOnSessionEnd":true,
                "clientManagedHandoffs":false,"transport":{"type":"webrtc","sdp":offer}
            }))
        })?;
        let weak = Arc::downgrade(gate);
        let cleanup_gate = weak.clone();
        let client = Arc::downgrade(&self.connection.client);
        let id = session.clone();
        let thread = self.id.clone();
        tokio::spawn(async move {
            let _ended = lifetime.await;
            loop {
                let (Some(gate), Some(client)) = (cleanup_gate.upgrade(), client.upgrade()) else {
                    return;
                };
                if client.is_closed() {
                    return;
                }
                let stop = match gate.lock() {
                    Ok(mut g) => g.stop(&id, || {
                        client.enqueue("thread/realtime/stop", json!({"threadId":thread.as_str()}))
                    }),
                    Err(_) => return,
                };
                match stop {
                    // Recheck this generation after known non-dispatch or
                    // explicit rejection. Never replay an uncertain stop.
                    Ok(Some(reply)) => match reply.receive().await {
                        Ok(_) => {
                            if let Ok(mut g) = gate.lock() {
                                g.stop_accepted(&id);
                            }
                            return;
                        }
                        Err(wire::CallFailure::Rejected(_)) => {
                            if let Ok(mut g) = gate.lock() {
                                g.stop_rejected(&id);
                            }
                        }
                        _ => return,
                    },
                    Err(Error::NotAdmitted) => {}
                    _ => return,
                }
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        });
        // Consume the start reply even if the external waiter disappears.
        let start = tokio::spawn(async move {
            match reply.receive().await {
                Ok(_) => {
                    if let Some(g) = weak.upgrade() {
                        g.lock()
                            .map_err(|_| Error::Protocol)?
                            .acknowledged(&session);
                    }
                    Ok(())
                }
                Err(wire::CallFailure::Rejected(code)) => {
                    if let Some(g) = weak.upgrade() {
                        g.lock().map_err(|_| Error::Protocol)?.rejected(&session);
                    }
                    Err(Error::ProtocolRejected {
                        stage: ProtocolStage::Session,
                        code,
                    })
                }
                Err(wire::CallFailure::Uncertain) => Err(Error::DeliveryUncertain),
            }
        });
        Ok(Box::pin(async move {
            start.await.map_err(|_| Error::DeliveryUncertain)??;
            answer.await.map_err(|_| Error::DeliveryUncertain)
        }))
    }

    pub(in crate::runtime) fn watch_captions(
        &self,
        target: &NativeTextTarget,
        session: String,
    ) -> Result<tokio::sync::watch::Receiver<crate::CaptionWindow>, Error> {
        let ingress = &self.connection.ingress;
        if self.is_closed() || ingress.root.get().is_none_or(|root| &root.target != target) {
            return Err(Error::NotAdmitted);
        }
        let lane = crate::codex_captions::CodexCaptionLane::new(self.id.clone(), session)?;
        let mut feed = ingress.captions.lock().map_err(|_| Error::Protocol)?;
        if feed.as_ref().is_some_and(|f| !f.sender.is_closed()) {
            return Err(Error::NotAdmitted);
        }
        let (sender, receiver) = tokio::sync::watch::channel(crate::CaptionWindow::default());
        *feed = Some(CaptionFeed { lane, sender });
        Ok(receiver)
    }

    pub(in crate::runtime) fn id(&self) -> &str {
        self.id.as_str()
    }
    pub(in crate::runtime) fn is_closed(&self) -> bool {
        self.connection.client.is_closed()
    }

    fn thread(&self) -> Thread<'_> {
        Thread {
            link: &self.connection.client,
            id: self.id.clone(),
            model: None,
            full_access: self.full_access_at_open,
            identified_idle: false,
        }
    }

    pub(in crate::runtime) async fn verify_task_skill(
        &self,
        skill: &Arc<task_guidance::ManagedSkill>,
    ) -> Result<(), Error> {
        call(
            &self.connection.client,
            ProtocolStage::Session,
            "skills/extraRoots/set",
            json!({"extraRoots": [skill.root()]}),
        )
        .await?;
        self.discover_task_skill(skill).await
    }

    pub(in crate::runtime) async fn discover_task_skill(
        &self,
        skill: &Arc<task_guidance::ManagedSkill>,
    ) -> Result<(), Error> {
        #[derive(serde::Deserialize)]
        struct List {
            data: Vec<Skills>,
        }
        #[derive(serde::Deserialize)]
        struct Skills {
            cwd: std::path::PathBuf,
            skills: Vec<Skill>,
        }
        #[derive(serde::Deserialize)]
        struct Skill {
            name: String,
            path: std::path::PathBuf,
            enabled: bool,
        }
        let link = &self.connection.client;
        let discovered: List = serde_json::from_value(
            call(
                link,
                ProtocolStage::Session,
                "skills/list",
                json!({"cwds": [&self.cwd], "forceReload": true}),
            )
            .await?,
        )
        .map_err(|_| Error::Protocol)?;
        let path = skill.path();
        let matches = discovered
            .data
            .iter()
            .filter(|entry| entry.cwd == self.cwd)
            .flat_map(|entry| &entry.skills)
            .filter(|entry| {
                entry.enabled && entry.name == task_guidance::NAME && entry.path == path
            })
            .count();
        if matches != 1 {
            return Err(Error::NotAdmitted);
        }
        skill.verify_on_disk().await
    }

    pub(in crate::runtime) fn models(&self) -> Option<NativeModelOptions> {
        (!self.options.options.is_empty() || !self.options.permission_modes.is_empty())
            .then(|| self.options.clone())
    }

    #[cfg(test)]
    pub(in crate::runtime) fn enqueue_prompt(
        &self,
        text: &ConversationText,
        model: Option<&str>,
        tuning: &chapchoo_domain::ConversationModelTuning,
    ) -> Result<impl Future<Output = Result<String, Error>> + use<>, Error> {
        let pending = self.enqueue_typed_prompt(text, model, tuning, None, None)?;
        Ok(async move { Ok(pending.await?.item) })
    }

    pub(in crate::runtime) fn enqueue_typed_prompt(
        &self,
        text: &ConversationText,
        model: Option<&str>,
        tuning: &chapchoo_domain::ConversationModelTuning,
        task: Option<task_guidance::TaskInput<'_>>,
        grant: Option<(&crate::InputPublication, tokio::time::Instant)>,
    ) -> Result<impl Future<Output = Result<events::Inserted, Error>> + use<>, Error> {
        if model.is_some_and(|id| {
            !self
                .options
                .options
                .iter()
                .any(|candidate| candidate.id == id)
        }) {
            return Err(Error::NotAdmitted);
        }
        if tuning.has_model_tuning()
            && !self.options.options.iter().any(|candidate| {
                Some(candidate.id.as_str()) == model
                    && candidate
                        .capabilities
                        .as_ref()
                        .is_some_and(|options| options.accepts(tuning))
            })
        {
            return Err(Error::NotAdmitted);
        }
        let permission_modes = &self.options.permission_modes;
        let permissions = match tuning.permission_mode {
            Some(mode) if permission_modes.contains(&mode) => Some(mode.into()),
            Some(_) => return Err(Error::NotAdmitted),
            None => {
                let permissions =
                    ConversationPermissionMode::default_from(permission_modes).map(Into::into);
                if permissions.is_none() && self.full_access_at_open {
                    return Err(Error::NotAdmitted);
                }
                permissions
            }
        };
        let root = self
            .connection
            .ingress
            .root
            .get()
            .ok_or(Error::NotAdmitted)?;
        self.thread().submit_with_options(
            &root.insertions,
            text,
            TurnOptions {
                model,
                effort: tuning.effort.as_deref(),
                tier: tuning.speed.map(service_tier),
                permissions,
                task,
                publication: grant.map(|(grant, deadline)| Publication {
                    capture: &self.connection.ingress.capture,
                    target: &root.target,
                    grant,
                    deadline,
                }),
            },
        )
    }

    pub(in crate::runtime) fn present_private_notice(
        &self,
        target: &NativeTextTarget,
        marker: &str,
        text: &ConversationText,
    ) -> Result<impl Future<Output = Result<(), Error>> + use<>, Error> {
        let ingress = &self.connection.ingress;
        let root = ingress
            .root
            .get()
            .filter(|root| &root.target == target)
            .ok_or(Error::NotAdmitted)?;
        let mode = ConversationPermissionMode::AskForApproval;
        if self.is_closed() || !self.options.permission_modes.contains(&mode) {
            return Err(Error::NotAdmitted);
        }
        let pending = ingress.observations.with_work(|work| {
            if work.is_some() {
                return Err(Error::NotAdmitted);
            }
            self.thread()
                .present_private_notice(&root.insertions, marker, text, mode.into())
        })?;
        Ok(async move {
            tokio::time::timeout(Duration::from_secs(10), pending)
                .await
                .map_err(|_| Error::DeliveryUncertain)??;
            Ok(())
        })
    }

    pub(in crate::runtime) fn apply_work_instruction(
        &self,
        turn: Option<&str>,
        marker: &str,
        text: &ConversationText,
    ) -> Result<impl Future<Output = Result<String, Error>> + use<>, Error> {
        let ingress = &self.connection.ingress;
        if !ingress.worker || self.is_closed() {
            return Err(Error::NotAdmitted);
        }
        let root = ingress.root.get().ok_or(Error::NotAdmitted)?;
        let pending = ingress.observations.with_work(|current| {
            if current != turn {
                return Err(Error::NotAdmitted);
            }
            let pending: std::pin::Pin<
                Box<dyn Future<Output = Result<events::Inserted, Error>> + Send>,
            > = match turn {
                Some(turn) => Box::pin(self.thread().steer_work_instruction(
                    &root.insertions,
                    turn,
                    marker,
                    text,
                )?),
                None => {
                    let permission = ConversationPermissionMode::AskForApproval;
                    if !self.options.permission_modes.contains(&permission) {
                        return Err(Error::NotAdmitted);
                    }
                    Box::pin(self.thread().present_private_notice(
                        &root.insertions,
                        marker,
                        text,
                        permission.into(),
                    )?)
                }
            };
            Ok(pending)
        })?;
        Ok(async move {
            let inserted = tokio::time::timeout(Duration::from_secs(10), pending)
                .await
                .map_err(|_| Error::DeliveryUncertain)??;
            Ok(inserted.turn)
        })
    }

    pub(in crate::runtime) fn steer_task(
        &self,
        text: &ConversationText,
        expected_turn: &str,
        task: task_guidance::TaskInput<'_>,
    ) -> Result<impl Future<Output = Result<events::Inserted, Error>> + use<>, Error> {
        let ingress = &self.connection.ingress;
        let root = ingress.root.get().ok_or(Error::NotAdmitted)?;
        ingress.observations.with_interactive_work(|turn| {
            if turn != Some(expected_turn) {
                return Err(Error::NotAdmitted);
            }
            self.thread().steer_with_options(
                &root.insertions,
                expected_turn,
                text,
                Some(task),
                None,
            )
        })
    }

    pub(in crate::runtime) fn steering(
        &self,
        text: &ConversationText,
        grant: Option<(&crate::InputPublication, tokio::time::Instant)>,
    ) -> Result<Option<impl Future<Output = Result<String, Error>> + use<>>, Error> {
        let ingress = &self.connection.ingress;
        let root = ingress.root.get().ok_or(Error::NotAdmitted)?;
        ingress.observations.with_work(|turn| {
            turn.map(|turn| {
                let publication = grant.map(|(grant, deadline)| Publication {
                    capture: &ingress.capture,
                    target: &root.target,
                    grant,
                    deadline,
                });
                let pending = self
                    .thread()
                    .steer(&root.insertions, turn, text, publication)?;
                Ok(async move { Ok(pending.await?.item) })
            })
            .transpose()
        })
    }

    pub(in crate::runtime) fn stop(&self, turn: &str) -> Result<(), Error> {
        let _receipt = self.thread().interrupt(turn)?;
        Ok(())
    }

    pub(in crate::runtime) async fn interrupt_work_session(&self, turn: &str) -> Result<(), Error> {
        let receipt = self.thread().interrupt(turn)?;
        match tokio::time::timeout(Duration::from_secs(2), receipt.receive()).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(wire::CallFailure::Rejected(_))) => Err(Error::NotAdmitted),
            _ => Err(Error::DeliveryUncertain),
        }
    }

    pub(in crate::runtime) async fn close(&self) {
        let ingress = &self.connection.ingress;
        if let Ok(Some(receipt)) = ingress
            .observations
            .with_work(|turn| turn.map(|turn| self.thread().interrupt(turn)).transpose())
        {
            let _ = tokio::time::timeout(Duration::from_secs(2), receipt.receive()).await;
        }
    }
    pub(in crate::runtime) fn begin_ingress_drain(&self) -> super::wire::IngressDrain {
        self.connection.client.begin_ingress_drain()
    }

    pub(in crate::runtime) fn pending(&self) -> Result<Vec<InteractiveRequest>, Error> {
        let ingress = &self.connection.ingress;
        ingress.observations.with_interactive_work(|turn| {
            let Some(turn) = turn else {
                return Ok(Vec::new());
            };
            let mut requests = ingress.requests.lock().map_err(|_| Error::Protocol)?;
            requests.retain(|_, request| request.current(Some(turn)));
            Ok(requests
                .iter()
                .map(|(id, request)| match &request.kind {
                    RequestKind::Permission(approval) => InteractiveRequest::Permission {
                        id: id.clone(),
                        occurrence: request.position.clone(),
                        request: approval.question(self.id()),
                    },
                    RequestKind::Form(form) => InteractiveRequest::Form {
                        id: id.clone(),
                        occurrence: request.position.clone(),
                        request: form.request.clone(),
                    },
                })
                .collect())
        })
    }

    pub(in crate::runtime) fn permission_remaining_ms(
        &self,
        id: &str,
        position: &chapchoo_domain::SourcePosition,
    ) -> Result<Option<i64>, Error> {
        let requests = self
            .connection
            .ingress
            .requests
            .lock()
            .map_err(|_| Error::Protocol)?;
        Ok(requests.get(id).and_then(|pending| match &pending.kind {
            RequestKind::Permission(approval) if &pending.position == position => {
                approval.permission_remaining_ms()
            }
            _ => None,
        }))
    }

    pub(in crate::runtime) fn respond(
        &self,
        response: InteractiveResponse,
        exact: Option<&chapchoo_domain::SourcePosition>,
    ) -> Result<(), Error> {
        self.respond_with_expiry(response, exact, false)
    }

    pub(in crate::runtime) fn respond_with_expiry(
        &self,
        response: InteractiveResponse,
        exact: Option<&chapchoo_domain::SourcePosition>,
        expiry: bool,
    ) -> Result<(), Error> {
        let id = match &response {
            InteractiveResponse::Permission { id, .. } | InteractiveResponse::Form { id, .. } => {
                id.clone()
            }
        };
        let ingress = &self.connection.ingress;
        let root = ingress.root.get().ok_or(Error::NotAdmitted)?;
        let publish = |turn: Option<&str>| {
            let mut requests = ingress.requests.lock().map_err(|_| Error::Protocol)?;
            let request = requests.get_mut(&id).ok_or(Error::NotAdmitted)?;
            if !request.current(turn) || exact.is_some_and(|position| *position != request.position)
            {
                return Err(Error::NotAdmitted);
            }
            match (&mut request.kind, response) {
                (
                    RequestKind::Permission(approval),
                    InteractiveResponse::Permission { response, .. },
                ) => {
                    let choice = match response.outcome {
                        schema::RequestPermissionOutcome::Selected(ref selected) => {
                            tools::Choice::Selected(selected.option_id.0.as_ref())
                        }
                        schema::RequestPermissionOutcome::Cancelled(_) => tools::Choice::Cancelled,
                        _ => return Err(Error::NotAdmitted),
                    };
                    approval.answer(
                        &root.target,
                        &request.position,
                        turn.ok_or(Error::NotAdmitted)?,
                        choice,
                    )?;
                    requests.remove(&id);
                }
                (RequestKind::Form(form), InteractiveResponse::Form { response, .. }) => {
                    let reply = form.prepare_reply(response)?;
                    let Some(LiveRequest {
                        kind: RequestKind::Form(form),
                        ..
                    }) = requests.remove(&id)
                    else {
                        return Err(Error::Protocol);
                    };
                    form.answer(reply)?;
                }
                _ => return Err(Error::NotAdmitted),
            }
            Ok(())
        };
        if expiry {
            ingress.observations.with_expiry_cancellation(publish)
        } else {
            ingress.observations.with_interactive_work(publish)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn one_app_server_initialization_opens_two_scoped_work_threads()
    -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, duplex, split};

        tokio::time::timeout(Duration::from_secs(10), async {
            let saved = tempfile::tempdir()?;
            let storage = crate::NativeStorage::open(&saved.path().canonicalize()?)?;
            let first =
                CaptureLog::create_work_session(&storage, &format!("WS{}A", "A".repeat(21)))?;
            let second =
                CaptureLog::create_work_session(&storage, &format!("WS{}A", "Q".repeat(21)))?;
            let investigation = storage.workspace().join("investigation");
            let review = storage.workspace().join("review");
            std::fs::create_dir(&investigation)?;
            std::fs::create_dir(&review)?;
            let (host, fixture) = duplex(16 * 1024);
            let (read, write) = split(host);
            let done = CancellationToken::new();
            let (connection, driver) = Connection::connect(
                read,
                write,
                done.clone(),
                first.clone(),
                Arc::new(Observations::default()),
            );
            let driver = tokio::spawn(driver);
            let fixture = tokio::spawn(async move {
                let (read, mut write) = split(fixture);
                let mut input = BufReader::new(read).lines();
                let mut handshakes = 0;
                let mut directories = Vec::new();
                while let Some(line) = input.next_line().await? {
                    let command: Value = serde_json::from_str(&line)?;
                    let result = match command["method"].as_str() {
                        Some("initialized") => continue,
                        Some("initialize") => {
                            handshakes += 1;
                            json!({})
                        }
                        Some("thread/name/set") => json!({}),
                        Some("thread/start") => {
                            let directory =
                                command["params"]["cwd"].as_str().ok_or("Missing cwd")?;
                            let name = Path::new(directory)
                                .file_name()
                                .and_then(|name| name.to_str())
                                .ok_or("Missing session directory")?;
                            directories.push(directory.to_owned());
                            json!({"thread":{"id":name},"model":"fixture"})
                        }
                        Some(
                            "model/list"
                            | "permissionProfile/list"
                            | "experimentalFeature/list"
                            | "mcpServerStatus/list",
                        ) => {
                            json!({"data":[],"nextCursor":null})
                        }
                        Some("configRequirements/read") => json!({"requirements":null}),
                        _ => return Err("Unexpected App Server method".into()),
                    };
                    let mut response = json!({"id":command["id"],"result":result}).to_string();
                    response.push('\n');
                    write.write_all(response.as_bytes()).await?;
                }
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>((handshakes, directories))
            });
            let main_ingress = connection.ingress.clone();
            let ready = connection.initialize(None).await?;
            let left = ready
                .open(&investigation, &NativeContext::New, &[], main_ingress, true)
                .await?;
            let right_ingress = Arc::new(Ingress::new(
                second.clone(),
                Arc::new(Observations::default()),
            ));
            let right = ready
                .open(&review, &NativeContext::New, &[], right_ingress, true)
                .await?;
            assert_eq!(left.id(), "investigation");
            assert_eq!(right.id(), "review");
            assert_eq!(
                first
                    .native_session()?
                    .ok_or("Missing investigation")?
                    .as_str(),
                left.id()
            );
            assert_eq!(
                second.native_session()?.ok_or("Missing review")?.as_str(),
                right.id()
            );
            done.cancel();
            driver.await??;
            let (handshakes, directories) = fixture.await??;
            assert_eq!(handshakes, 1);
            assert_eq!(
                directories,
                [investigation.to_string_lossy(), review.to_string_lossy()]
            );
            Ok(())
        })
        .await?
    }

    #[test]
    fn shared_ingress_keeps_sibling_turns_and_retirement_separate()
    -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let saved = tempfile::tempdir()?;
        let storage = crate::NativeStorage::open(&saved.path().canonicalize()?)?;
        let make = |id: &str, thread: &NativeConversationId| -> Result<_, Error> {
            let log = CaptureLog::create_work_session(&storage, id)?;
            let ingress = Arc::new(Ingress::new(log, Arc::new(Observations::default())));
            ingress.bind(thread, &[], false)?;
            Ok(ingress)
        };
        let investigation = NativeConversationId::parse("investigation".into())?;
        let review = NativeConversationId::parse("review".into())?;
        let first = make(&format!("WS{}A", "A".repeat(21)), &investigation)?;
        let second = make(&format!("WS{}A", "Q".repeat(21)), &review)?;
        let routes = ThreadRoutes::new();
        routes.register(&investigation, &first)?;
        routes.register(&review, &second)?;
        assert!(routes.register(&investigation, &second).is_err());

        let notify = |method, thread, status| {
            let frame = json!({"method": method, "params": {
                "threadId": thread, "turn": {"id": "same-turn", "status": status}
            }});
            routes.record(&frame.to_string(), frame)
        };
        notify("turn/started", "investigation", "inProgress")?;
        notify("turn/started", "review", "inProgress")?;
        notify("turn/completed", "investigation", "interrupted")?;
        first.observations.with_work(|turn| {
            assert_eq!(turn, None);
            Ok(())
        })?;
        second.observations.with_work(|turn| {
            assert_eq!(turn, Some("same-turn"));
            Ok(())
        })?;

        drop(first);
        assert!(notify("turn/started", "investigation", "inProgress")?.is_none());
        let mut history = second.capture.begin(&second.capture.snapshot()?, None)?;
        let event = history.next_event()?.ok_or("Missing review event")?;
        assert!(event.raw.contains("\"threadId\":\"review\""));
        assert!(history.next_event()?.is_none());
        routes.close();
        assert!(routes.register(&review, &second).is_err());
        Ok(())
    }
}
