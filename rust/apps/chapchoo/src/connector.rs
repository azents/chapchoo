//! Independently authenticated execution connectivity; never substrate power proof.
mod attachment_stages;
mod authentication;
mod authentication_sync;
mod capture_sync;
mod hosted_identity;
#[cfg(target_os = "macos")]
mod mac_identity;
#[cfg(target_os = "macos")]
pub use mac_identity::{LocalAttachmentIdentity, MacReferences};
mod models;
mod operations;
mod original_reads;
mod server_tools;
mod system_input;
use crate::AppError;
use chapchoo_crypto::BearerSecret;
use chapchoo_harness::{NativeOwner, NativeStorage, Retirement};
use chapchoo_protocol::control::{
    self as wire, connector_authentication_client::ConnectorAuthenticationClient,
    connector_connection_client::ConnectorConnectionClient,
};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;
use tonic::{
    Code, Request, Status,
    transport::{Channel, Endpoint},
};

fn request<T>(value: T, key: &BearerSecret) -> Result<Request<T>, AppError> {
    let mut request = Request::new(value);
    request
        .metadata_mut()
        .insert("authorization", format!("Bearer {}", key.expose()).parse()?);
    request.set_timeout(Duration::from_secs(10));
    Ok(request)
}
fn mutation_id() -> Result<String, AppError> {
    Ok(BearerSecret::generate()?
        .digest()
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}
fn endpoint(value: &str) -> Result<Endpoint, AppError> {
    let parsed = url::Url::parse(value)?;
    if parsed.scheme() != "http"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.path() != "/"
    {
        return Err(
            "Connector requires an explicit trusted-network HTTP/2 Control endpoint".into(),
        );
    }
    Ok(Endpoint::from_shared(value.to_owned())?
        .connect_timeout(Duration::from_secs(5))
        .buffer_size(8)
        .concurrency_limit(8))
}
struct KubernetesMountProbe {
    pod_uid: String,
    root: std::os::fd::OwnedFd,
    directory: chapchoo_harness::AttachmentDirectory,
    workspace: std::path::PathBuf,
}

impl KubernetesMountProbe {
    fn original_source(
        &self,
        observation: &wire::ConnectorSavedMount,
    ) -> Option<std::sync::Arc<original_reads::OriginalSource>> {
        let volume = hosted_identity::SavedVolume::kubernetes(&observation.ext4_root)?;
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsFd;
            let root = self.root.as_fd().try_clone_to_owned().ok()?;
            Some(std::sync::Arc::new(original_reads::OriginalSource {
                directory: self.directory.clone(),
                workspace: self.workspace.clone(),
                identify: volume.identifier(root),
                volume,
            }))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (&self.directory, &self.workspace, volume);
            None
        }
    }
}

/// This process owns one execution-scoped Connector session. The initial key is
/// supplied by the execution's dedicated bootstrap Secret, never a Provider key.
pub async fn run(
    endpoint_url: &str,
    session_id: String,
    initial_key: BearerSecret,
    stop: CancellationToken,
    storage: chapchoo_harness::NativeStorage,
    docker_saved_volume: Option<String>,
    kubernetes_pod_uid: Option<String>,
) -> Result<(), AppError> {
    let workspace = storage.workspace();
    let mount_probe = kubernetes_pod_uid
        .filter(|_| docker_saved_volume.is_none())
        .and_then(|pod_uid| {
            Some(KubernetesMountProbe {
                pod_uid,
                root: storage.saved_descriptor().ok()?,
                directory: storage.attachment_workspace().ok()?,
                workspace: workspace.clone(),
            })
        });
    // A deployment-qualified identity implementation is required on both
    // attachment lanes. An unqualified execution keeps its text tools.
    #[cfg(target_os = "linux")]
    let original_source = match docker_saved_volume.as_deref() {
        Some(witness) => {
            let volume = hosted_identity::SavedVolume::docker(witness)?;
            Some(std::sync::Arc::new(original_reads::OriginalSource {
                identify: volume.identifier(storage.saved_descriptor()?),
                directory: storage.attachment_workspace()?,
                workspace: workspace.clone(),
                volume,
            }))
        }
        None => None,
    };
    #[cfg(not(target_os = "linux"))]
    let original_source: Option<std::sync::Arc<original_reads::OriginalSource>> = {
        let _ = docker_saved_volume;
        None
    };
    let channels = ConnectorChannels {
        control: endpoint(endpoint_url)?.connect_lazy(),
        tools: endpoint(endpoint_url)?
            .buffer_size(128)
            .concurrency_limit(128)
            .connect_lazy(),
    };
    let native = NativeOwner::new(storage.clone())?;
    run_owned(
        channels,
        session_id,
        initial_key,
        stop,
        storage,
        native,
        Sources {
            original_source,
            mount_probe,
            retirement: None,
            restart: None,
        },
    )
    .await?;
    Ok(())
}

/// One execution-owned Connector using the desktop host's private channels.
#[cfg(target_os = "macos")]
pub async fn run_standalone(
    control: Channel,
    tools: Channel,
    session_id: String,
    initial_key: BearerSecret,
    stop: CancellationToken,
    runtime: StandaloneConnector,
) -> Result<Retirement, AppError> {
    let original_source = runtime
        .attachments
        .as_ref()
        .and_then(|identity| identity.connector_source(&runtime.storage).ok())
        .map(std::sync::Arc::new);
    let (retirement, mut proof) = tokio::sync::oneshot::channel();
    let storage = runtime.storage.clone();
    let cancel = stop.child_token();
    let running = run_owned(
        ConnectorChannels { control, tools },
        session_id,
        initial_key,
        cancel.clone(),
        runtime.storage,
        runtime.native,
        Sources {
            original_source,
            mount_probe: None,
            retirement: Some(retirement),
            restart: runtime.restart_operation,
        },
    );
    tokio::pin!(running);
    let outcome = loop {
        tokio::select! {
            result = &mut running => break result,
            () = tokio::time::sleep(std::time::Duration::from_secs(1)) => {
                let held=storage.clone();
                let valid=tokio::task::spawn_blocking(move || held.attachment_workspace().is_ok()).await;
                if !matches!(valid,Ok(true)) {
                    cancel.cancel();
                    if let Some(identity)=&runtime.attachments { identity.suspend(false).await; }
                    break running.await;
                }
            }
        }
    };
    // Cleanup of the transport may fail independently of native process exit.
    if let Ok(retired) = proof.try_recv() {
        if let Some(identity) = &runtime.attachments
            && identity.was_suspended()
        {
            identity.suspend(true).await;
        }
        if let Some(observer) = runtime.retirement {
            let _ = observer.send(retired);
        }
    }
    outcome
}

#[cfg(target_os = "macos")]
pub struct StandaloneConnector {
    pub storage: NativeStorage,
    pub native: NativeOwner,
    pub attachments: Option<LocalAttachmentIdentity>,
    pub restart_operation: Option<String>,
    pub retirement: Option<tokio::sync::oneshot::Sender<Retirement>>,
}

#[cfg(target_os = "macos")]
impl std::fmt::Debug for StandaloneConnector {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("StandaloneConnector([REDACTED])")
    }
}

struct ConnectorChannels {
    control: Channel,
    tools: Channel,
}

struct Sources {
    original_source: Option<std::sync::Arc<original_reads::OriginalSource>>,
    mount_probe: Option<KubernetesMountProbe>,
    retirement: Option<tokio::sync::oneshot::Sender<Retirement>>,
    restart: Option<String>,
}

async fn run_owned(
    channels: ConnectorChannels,
    session_id: String,
    initial_key: BearerSecret,
    stop: CancellationToken,
    storage: NativeStorage,
    native: NativeOwner,
    Sources {
        original_source,
        mount_probe,
        retirement,
        restart,
    }: Sources,
) -> Result<Retirement, AppError> {
    let identify = original_source
        .as_ref()
        .map(|source| source.identify.clone());
    let agent_files = match identify
        .clone()
        .map(|identify| server_tools::AgentFiles::new(&storage, identify))
        .transpose()
    {
        Ok(agent_files) => agent_files,
        Err(error) => {
            return crate::completion::complete(
                Err(error),
                finish_native(native, retirement)
                    .await
                    .map(|_| ())
                    .map_err(Into::into),
            );
        }
    };
    // This owner survives every operational key/stream replacement. Reads and
    // connectivity do not start native work; source-qualified commands do later.
    let mut operations = operations::Operations::new(native.handle());
    operations.set_agent_files(agent_files);
    let mut stages = attachment_stages::AttachmentStages::new(
        storage.workspace(),
        operations.input_payload_capacity(),
        identify,
    );
    let mut capture_sync = capture_sync::CaptureSync::new(
        native.handle(),
        operations.input_ordering(),
        operations.model_reports(),
    );
    capture_sync.restart =
        restart.map(|operation| std::sync::Arc::new(std::sync::Mutex::new(Some(operation))));
    let shutdown = native.shutdown_witness();
    let primary = reconnect(
        channels,
        session_id,
        initial_key,
        stop,
        &mut capture_sync,
        (
            &mut operations,
            &mut stages,
            original_source.as_ref(),
            mount_probe.as_ref(),
            &shutdown,
        ),
    )
    .await;
    let workers_cleanup = capture_sync.finish_workers().await;
    let (capture_cleanup, operation_cleanup, staging_cleanup, cleanup) = tokio::join!(
        capture_sync.finish(),
        operations.finish(),
        stages.finish(),
        finish_native(native, retirement)
    );
    let primary = crate::completion::complete(primary, capture_cleanup);
    let primary = crate::completion::complete(primary, workers_cleanup);
    let primary = crate::completion::complete(primary, operation_cleanup);
    let primary = crate::completion::complete(primary, staging_cleanup);
    match (primary, cleanup) {
        (Err(primary), Err(cleanup)) => Err(ConnectorCleanupFailure { primary, cleanup }.into()),
        (Err(primary), Ok(_)) => Err(primary),
        (Ok(()), Err(cleanup)) => Err(cleanup.into()),
        (Ok(()), Ok(retirement)) => Ok(retirement),
    }
}
async fn finish_native(
    native: NativeOwner,
    retirement: Option<tokio::sync::oneshot::Sender<Retirement>>,
) -> Result<Retirement, chapchoo_harness::Error> {
    let outcome = native.finish().await;
    if let (Some(observer), Ok(proof)) = (retirement, &outcome) {
        let _ = observer.send(*proof);
    }
    outcome
}

struct ConnectorCleanupFailure {
    primary: AppError,
    cleanup: chapchoo_harness::Error,
}
impl std::fmt::Debug for ConnectorCleanupFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectorCleanupFailure")
            .field("cleanup", &self.cleanup)
            .finish_non_exhaustive()
    }
}
impl std::fmt::Display for ConnectorCleanupFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Connector failed and native retirement is unconfirmed")
    }
}
impl std::error::Error for ConnectorCleanupFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.primary.as_ref())
    }
}
async fn reconnect(
    channels: ConnectorChannels,
    session_id: String,
    initial_key: BearerSecret,
    stop: CancellationToken,
    capture_sync: &mut capture_sync::CaptureSync,
    workers: (
        &mut operations::Operations,
        &mut attachment_stages::AttachmentStages,
        Option<&std::sync::Arc<original_reads::OriginalSource>>,
        Option<&KubernetesMountProbe>,
        &chapchoo_harness::NativeShutdown,
    ),
) -> Result<(), AppError> {
    let (operations, stages, original_source, mount_probe, shutdown) = workers;
    let ConnectorChannels {
        control: channel,
        tools: tools_channel,
    } = channels;
    let mut authentication = ConnectorAuthenticationClient::new(channel.clone())
        .max_decoding_message_size(64 * 1024)
        .max_encoding_message_size(64 * 1024);
    // The server can recover a committed bootstrap response by its exact request ID.
    // Losing the connection after commit must not retire the execution or rotate the key.
    let exchange = wire::ConnectorKeyRequest {
        session_id: session_id.clone(),
        request_id: mutation_id()?,
    };
    let mut attempts = 0;
    let exchanged = loop {
        attempts += 1;
        let request = request(exchange.clone(), &initial_key)?;
        let result = check_while_running(&stop, authentication.exchange(request)).await;
        match result {
            Some(Ok(response)) => break response.into_inner(),
            Some(Err(status))
                if attempts < 3
                    && matches!(status.code(), Code::Unavailable | Code::DeadlineExceeded) =>
            {
                if check_while_running(&stop, tokio::time::sleep(Duration::from_secs(1)))
                    .await
                    .is_none()
                {
                    return Ok(());
                }
            }
            Some(Err(status)) => return Err(status.into()),
            None => return Ok(()),
        }
    };
    let mut key = BearerSecret::parse(exchanged.token)?;
    let mut proactive =
        tokio::time::Instant::now() + refresh_delay(exchanged.proactive_after.as_ref())?;
    loop {
        let outcome = connected(
            (channel.clone(), tools_channel.clone()),
            &mut authentication,
            &session_id,
            &mut key,
            &mut proactive,
            &stop,
            (
                capture_sync,
                operations,
                stages,
                original_source,
                mount_probe,
                shutdown,
            ),
        )
        .await;
        // The process retains in-flight writes until completion, but this
        // stream no longer owns or may use its staged paths.
        stages.withdraw();
        if mount_probe.is_some() {
            stages.set_identifier(None);
        }
        if let Err(error) = outcome
            && (error.downcast_ref::<tokio::task::JoinError>().is_some()
                || error.downcast_ref::<Status>().is_some_and(|e| {
                    matches!(
                        e.code(),
                        tonic::Code::Unauthenticated | tonic::Code::PermissionDenied
                    )
                }))
        {
            return Err(error);
        }
        if stop.is_cancelled() {
            return Ok(());
        }
        // Reconnect is a new stream admission, never resumption of old calls.
        tokio::select! {_=stop.cancelled()=>return Ok(()),_=tokio::time::sleep(Duration::from_secs(1))=>{}}
    }
}
fn refresh_delay(value: Option<&prost_types::Timestamp>) -> Result<Duration, AppError> {
    let value = value.ok_or("Credential refresh time is missing")?;
    let target = i128::from(value.seconds) * 1000 + i128::from(value.nanos) / 1_000_000;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    Ok(Duration::from_millis(u64::try_from(
        (target - i128::try_from(now)?).max(0),
    )?))
}
async fn connected(
    channels: (Channel, Channel),
    authentication: &mut ConnectorAuthenticationClient<Channel>,
    session: &str,
    key: &mut BearerSecret,
    proactive: &mut tokio::time::Instant,
    stop: &CancellationToken,
    workers: (
        &mut capture_sync::CaptureSync,
        &mut operations::Operations,
        &mut attachment_stages::AttachmentStages,
        Option<&std::sync::Arc<original_reads::OriginalSource>>,
        Option<&KubernetesMountProbe>,
        &chapchoo_harness::NativeShutdown,
    ),
) -> Result<(), AppError> {
    let (channel, tools_channel) = channels;
    let (capture_sync, operations, stages, original_source, mount_probe, shutdown) = workers;
    let mut original_reads = original_reads::OriginalReads::default();
    let (sender, receiver) = mpsc::channel(8);
    sender
        .send(wire::ConnectorFrame {
            payload: Some(wire::connector_frame::Payload::Hello(
                wire::ConnectorHello {
                    session_id: session.into(),
                    voice_context_version: 1,
                    independent_input_version: 1,
                    work_session_version: capture_sync::WORK_SESSION_VERSION,
                },
            )),
        })
        .await?;
    let mut client = ConnectorConnectionClient::new(channel.clone())
        .max_decoding_message_size(64 * 1024)
        .max_encoding_message_size(64 * 1024);
    // Streaming lifetime has no unary ten-second timeout. Hello and individual
    // command/auth operations retain bounded deadlines.
    let mut open = Request::new(ReceiverStream::new(receiver));
    open.metadata_mut()
        .insert("authorization", format!("Bearer {}", key.expose()).parse()?);
    let mut stream = tokio::select! {
        biased;
        () = stop.cancelled() => return Ok(()),
        result = tokio::time::timeout(Duration::from_secs(10), client.open(open)) => result??.into_inner(),
    };
    let first = tokio::select! {
        biased;
        () = stop.cancelled() => return Ok(()),
        result = tokio::time::timeout(Duration::from_secs(10), stream.message()) =>
            result??.ok_or("Connector acceptance is missing")?,
    };
    let Some(wire::control_frame::Payload::Connected(connected)) = first.payload else {
        return Err("Expected Connector acceptance".into());
    };
    if connected.heartbeat_interval_ms == 0
        || connected.validity_ms <= connected.heartbeat_interval_ms
    {
        return Err("Connector heartbeat policy is invalid".into());
    }
    let _tool_route = operations.tool_route(
        tools_channel,
        chapchoo_protocol::conversations::CaptureSource {
            session_id: session.into(),
            control_id: connected.instance_id.clone(),
            connection_id: connected.connection_id.clone(),
        },
        key,
        mount_probe.is_some(),
    )?;
    let continuation_route = chapchoo_harness::ContinuationRouteLease::open();
    let voice_stream = CancellationToken::new();
    let _voice_stream_lifetime = voice_stream.clone().drop_guard();
    let mut heartbeat = tokio::time::interval(Duration::from_millis(u64::from(
        connected.heartbeat_interval_ms,
    )));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let renewal = tokio::time::sleep_until(*proactive);
    tokio::pin!(renewal);
    let mut last_heartbeat = tokio::time::Instant::now();
    let mut capture_tick = tokio::time::interval(Duration::from_millis(500));
    capture_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let observe_mount = async {
        let probe = mount_probe?;
        hosted_identity::observe_saved_mount(Some(&probe.pod_uid), Some(&probe.root)).await
    };
    tokio::pin!(observe_mount);
    let mut observe_pending = mount_probe.is_some();
    let mut saved_mount = None;
    let mut kubernetes_original = None;
    loop {
        tokio::select! {
            _=stop.cancelled()=>break,
            result=&mut observe_mount, if observe_pending=>{
                observe_pending=false;
                kubernetes_original = result.as_ref().and_then(|proof| mount_probe?.original_source(proof));
                stages.set_identifier(kubernetes_original.as_ref().map(|source| source.identify.clone()));
                if let Some(source) = &kubernetes_original {
                    operations.install_agent_files(
                        &connected.connection_id,
                        server_tools::AgentFiles::from_workspace(
                            source.directory.clone(),
                            source.workspace.clone(),
                            source.identify.clone(),
                        ),
                    );
                }
                // Publish only a witness usable by this route's original
                // reader and staging identifier.
                saved_mount=result.filter(|_| kubernetes_original.is_some());
            }
            Some(completed)=operations.next_report()=>{
                completed?;
                operations.publish_reports(channel.clone(),chapchoo_protocol::conversations::CaptureSource {
                    session_id:session.into(),control_id:connected.instance_id.clone(),connection_id:connected.connection_id.clone(),
                },key)?;
            }
            _=capture_tick.tick()=>{
                stages.sweep().await?;
                capture_sync.schedule(channel.clone(),chapchoo_protocol::conversations::CaptureSource {
                    session_id:session.into(),control_id:connected.instance_id.clone(),connection_id:connected.connection_id.clone(),
                },key,continuation_route.route())?;
                operations.publish(channel.clone(),chapchoo_protocol::conversations::CaptureSource {
                    session_id:session.into(),control_id:connected.instance_id.clone(),connection_id:connected.connection_id.clone(),
                },key)?;
            }
            _=&mut renewal=>{
                let result=authentication.refresh(request(wire::ConnectorKeyRequest{session_id:session.into(),request_id:mutation_id()?},key)?).await?.into_inner();
                *key=BearerSecret::parse(result.token)?;
                *proactive=tokio::time::Instant::now()+refresh_delay(result.proactive_after.as_ref())?;
                // The route was admitted with the old key. Reconnect with the new
                // credential before its bounded overlap expires.
                return Ok(());
            }
            _=heartbeat.tick()=>{
                original_reads.expire();
                if last_heartbeat.elapsed()>=Duration::from_millis(u64::from(connected.validity_ms)){return Err("Connector heartbeat acknowledgement expired".into());}
                sender.try_send(wire::ConnectorFrame{payload:Some(wire::connector_frame::Payload::Heartbeat(wire::Heartbeat{connection_id:connected.connection_id.clone(),saved_mount:saved_mount.clone()}))})?;
            }
            frame=stream.message()=>{
                let frame=frame?.ok_or("Connector stream closed")?;
                match frame.payload {
                    Some(wire::control_frame::Payload::Heartbeat(heartbeat)) if heartbeat.connection_id==connected.connection_id=>last_heartbeat=tokio::time::Instant::now(),
                    Some(wire::control_frame::Payload::Connector(command))=>{
                        if command.remaining_ms==0||command.identity.as_ref().is_none_or(|id|id.connection_id!=connected.connection_id){continue;}
                        let command_window=Duration::from_millis(u64::from(command.remaining_ms.min(10_000)));
                        let command_deadline=tokio::time::Instant::now()+command_window;
                        let mut check=request(wire::ConnectorCommandCheck{source:Some(wire::ConnectorConnectionCheck{session_id:session.into(),instance_id:connected.instance_id.clone(),connection_id:connected.connection_id.clone()}),command:Some(command.clone())},key)?;
                        check.set_timeout(command_window);
                        let Some(checked) = check_while_running(stop, authentication.check_command(check)).await else {
                            break;
                        };
                        if checked.is_err(){continue;}
                        if stop.is_cancelled(){break;}
                        let context=command.computer.ok_or("Connector Computer context is missing")?;
                        let source=chapchoo_protocol::conversations::CaptureSource {
                            session_id:session.into(),control_id:connected.instance_id.clone(),connection_id:connected.connection_id.clone(),
                        };
                        let mut staged_attachments=None;
                        let mut shared_original=None;
                        let mut call_captions=None;
                        let admitted=match command.operation {
                            Some(wire::connector_command::Operation::CallCaptions(read))=>{
                                call_captions=operations.read_captions(&read,&source,&context.execution_id);
                                Some(call_captions.is_some())
                            },
                            Some(wire::connector_command::Operation::Observe(_))=>None,
                            Some(wire::connector_command::Operation::VoiceOffer(offer))=>{
                                if let Some(identity)=command.identity.clone() && operations.voice(operations::VoiceDispatch{
                                    offer,source,identity,execution:context.execution_id.clone(),channel:channel.clone(),sender:sender.clone(),
                                    stream:voice_stream.clone(),deadline:command_deadline
                                },key)?{continue}
                                Some(false)
                            },
                            Some(wire::connector_command::Operation::ReadSharedOriginal(read))=>{
                                shared_original=original_reads.read(original_source.or(kubernetes_original.as_ref()),read).await;
                                None
                            },
                            Some(wire::connector_command::Operation::StageAttachments(stage))=>Some(stages.admit(
                                command.identity.as_ref(),stage,source,key,channel.clone(),
                                attachment_stages::StageAdmission{
                                    execution_id:&context.execution_id,
                                    command_deadline,
                                    transfer_window:Duration::from_millis(u64::from(connected.validity_ms)),
                                    generation:continuation_route.route(),
                                },
                            )?),
                            Some(wire::connector_command::Operation::ObserveStagedAttachments(observation))=>{
                                staged_attachments=stages.observe(&observation,&source,(&context.execution_id,&continuation_route.route()));
                                None
                            },
                            Some(wire::connector_command::Operation::ForwardStagedAttachments(forward))=>{
                                if let Some(call)=command.identity.as_ref() {
                                    Some(stages.prepare_forward(forward,&source,(call,&context.execution_id,command_deadline,&continuation_route.route()),(channel.clone(),key),operations)?)
                                } else {
                                    Some(false)
                                }
                            },
                            Some(wire::connector_command::Operation::Stop(stop_command))=>{
                                let mut client=chapchoo_protocol::conversations::connector_capture_client::ConnectorCaptureClient::new(channel.clone())
                                    .max_decoding_message_size(64*1024).max_encoding_message_size(64*1024);
                                let check=request(chapchoo_protocol::conversations::StopCheck {source:Some(chapchoo_protocol::conversations::CaptureSource {session_id:session.into(),control_id:connected.instance_id.clone(),connection_id:connected.connection_id.clone()}),command:Some(stop_command.clone())},key)?;
                                let Some(checked) = check_while_running(stop, client.check_stop(check)).await else {
                                    break;
                                };
                                if stop.is_cancelled(){break;}
                                if checked.is_err() {Some(false)} else {Some(operations.stop(stop_command)?)}
                            },
                            Some(wire::connector_command::Operation::Answer(answer))=>Some(operations.answer(answer,channel.clone(),chapchoo_protocol::conversations::CaptureSource {
                                session_id:session.into(),control_id:connected.instance_id.clone(),connection_id:connected.connection_id.clone(),
                            },key)?),
                            Some(wire::connector_command::Operation::Input(input))=>Some(operations.input(input,channel.clone(),chapchoo_protocol::conversations::CaptureSource {
                                session_id:session.into(),control_id:connected.instance_id.clone(),connection_id:connected.connection_id.clone(),
                            },key)?),
                            Some(wire::connector_command::Operation::Setup(setup))=>Some(operations.setup(setup,channel.clone(),chapchoo_protocol::conversations::CaptureSource {
                                session_id:session.into(),control_id:connected.instance_id.clone(),connection_id:connected.connection_id.clone(),
                            },key)?),
                            None=>continue,
                        };
                        sender.try_send(wire::ConnectorFrame{payload:Some(wire::connector_frame::Payload::Result(wire::ConnectorResult{identity:command.identity,execution_id:context.execution_id,ready:true,admitted,staged_attachments,shared_original,voice_answer_sdp:None,voice_adapter_unsupported:false,call_captions}))})?;
                    }
                    Some(wire::control_frame::Payload::Cancel(cancel))=>stages.cancel_call(cancel.identity.as_ref()),
                    _=>return Err("Unexpected Connector frame".into()),
                }
            }
        }
    }
    stages.withdraw();
    drop(continuation_route);
    drop(_tool_route);
    let eligible_source = chapchoo_protocol::conversations::CaptureSource {
        session_id: session.into(),
        control_id: connected.instance_id,
        connection_id: connected.connection_id,
    };
    if capture_sync
        .retire_and_drain_inputs(shutdown.clone(), channel, eligible_source, key)
        .await
        .is_err()
    {
        tracing::debug!("Native input publications remain retained after retirement");
    }
    Ok(())
}

/// A previously received frame supplies no new native authority after shutdown.
async fn check_while_running<T>(
    stop: &CancellationToken,
    check: impl std::future::Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        biased;
        _ = stop.cancelled() => None,
        checked = check => Some(checked),
    }
}

#[cfg(test)]
mod shutdown_tests {
    use super::*;

    #[tokio::test]
    async fn quitting_with_a_command_check_in_flight_never_admits_it() {
        let stop = CancellationToken::new();
        let (response, checked) = tokio::sync::oneshot::channel();
        let mut admission = std::pin::pin!(check_while_running(&stop, checked));
        std::future::poll_fn(|context| {
            assert!(admission.as_mut().poll(context).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        stop.cancel();
        let _ = response.send(());
        assert!(admission.await.is_none());
    }
}
