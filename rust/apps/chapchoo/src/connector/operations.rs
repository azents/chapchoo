//! Stream-independent native operation waiters and bounded later-result publication.
mod answers;
mod attachments;
pub(super) use attachments::publish_attachment_insertion;
mod captions;
pub(super) use attachments::AttachmentRoute;
mod leases;
mod reported;
mod voice;
use super::*;
use chapchoo_domain::{ExistingCodexPath, HarnessSupply, NativeConversationId, SnapshotId};
use chapchoo_harness::{
    NativeHandle, NativeSetupFailure, NativeSetupIntent, NativeSetupObservation,
    NativeSetupOperation, NativeSetupRequest, NativeTextTarget,
};
use chapchoo_protocol::conversations::{
    self as c, connector_capture_client::ConnectorCaptureClient,
};
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    task::JoinSet,
};
pub(super) use voice::VoiceDispatch;

fn operation_deadline(expires_at: Option<i64>) -> Result<tokio::time::Instant, AppError> {
    const LIMIT_MS: i64 = 300_000;
    let now = tokio::time::Instant::now();
    let remaining = match expires_at {
        Some(expiry) => {
            let wall_now =
                i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
            expiry.saturating_sub(wall_now).clamp(0, LIMIT_MS)
        }
        None => LIMIT_MS,
    };
    Ok(now + Duration::from_millis(u64::try_from(remaining)?))
}

pub(super) async fn publish_input_insertion(
    client: &mut ConnectorCaptureClient<Channel>,
    source: c::CaptureSource,
    key: &BearerSecret,
    command: c::InputCommand,
    publication_id: String,
    native_item_id: String,
) -> Result<(), AppError> {
    let acknowledgement = client
        .report_input_insertion(request(
            c::InputInsertionReport {
                source: Some(source),
                command: Some(command),
                publication_id,
                event: Some(c::input_insertion_report::Event::NativeItemId(
                    native_item_id,
                )),
            },
            key,
        )?)
        .await?
        .into_inner();
    if acknowledgement.message_id.is_empty() {
        return Err("Input insertion acknowledgement is missing its message".into());
    }
    Ok(())
}

#[derive(Clone)]
enum Report {
    Answer(c::AnswerReport),
    Stop(c::StopReport),
    Setup(c::SetupReport),
    Input(c::InputReport),
}
type Pending = (Report, leases::OperationPermit);
#[derive(Default)]
struct Publication {
    failed: Vec<Pending>,
    settled: Vec<Pending>,
}
pub(super) struct Operations {
    native: NativeHandle,
    slots: Arc<Semaphore>,
    input_report_slots: Arc<Semaphore>,
    voice_slot: Arc<Semaphore>,
    voice_retirement: voice::RetirementFence,
    captions: captions::Captions,
    tasks: JoinSet<Option<Pending>>,
    pending: VecDeque<Pending>,
    publishing: JoinSet<Publication>,
    releasing: JoinSet<Option<Pending>>,
    settled: Vec<Pending>,
    active: leases::Active,
    payload: Arc<Semaphore>,
    stop: CancellationToken,
    authentication: super::authentication_sync::AuthenticationSync,
    tools_route: super::server_tools::CurrentRoute,
    ordering: super::server_tools::Ordering,
    models: super::models::Reports,
    agent_files: Option<super::server_tools::AgentFiles>,
}
impl Operations {
    pub(super) fn stop(&mut self, command: c::StopCommand) -> Result<bool, AppError> {
        let permit = match self.admit(leases::Kind::Stop, &command.operation_id)? {
            Some(permit) => permit,
            None => return Ok(false),
        };
        let target = command
            .target
            .as_ref()
            .ok_or("Stop work target is required")?;
        let source = target
            .source
            .as_ref()
            .ok_or("Stop native target is required")?;
        let native = chapchoo_harness::NativeWorkTarget {
            snapshot: SnapshotId::parse(source.snapshot_id.clone())?,
            native_session: NativeConversationId::parse(source.native_session_id.clone())?,
            work_id: target.work_id.clone(),
        };
        let rx = match self.native.admit_stop(command.operation_id.clone(), native) {
            Ok(rx) => rx,
            Err(chapchoo_harness::Error::NotAdmitted) => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        self.tasks.spawn(async move {
            let published = match rx.await {
                Ok(Ok(chapchoo_harness::NativeStopObservation::CancelPublished)) => true,
                Ok(Ok(chapchoo_harness::NativeStopObservation::Rejected)) => false,
                _ => return None,
            };
            Some((
                Report::Stop(c::StopReport {
                    source: None,
                    command: Some(command),
                    cancel_published: published,
                }),
                permit,
            ))
        });
        Ok(true)
    }
    pub(super) fn new(native: NativeHandle) -> Self {
        Self {
            authentication: super::authentication_sync::AuthenticationSync::new(native.clone()),
            tools_route: super::server_tools::CurrentRoute::default(),
            ordering: super::server_tools::Ordering::default(),
            models: super::models::Reports::default(),
            agent_files: None,
            native,
            slots: Arc::new(Semaphore::new(32)),
            input_report_slots: Arc::new(Semaphore::new(8)),
            voice_slot: Arc::new(Semaphore::new(1)),
            voice_retirement: voice::RetirementFence::default(),
            captions: captions::Captions::default(),
            tasks: JoinSet::new(),
            pending: VecDeque::new(),
            publishing: JoinSet::new(),
            releasing: JoinSet::new(),
            settled: Vec::new(),
            active: Default::default(),
            payload: Arc::new(Semaphore::new(32 * 1024 * 1024)),
            stop: CancellationToken::new(),
        }
    }
    pub(super) fn set_agent_files(&mut self, files: Option<super::server_tools::AgentFiles>) {
        self.agent_files = files;
    }
    pub(super) fn input_ordering(&self) -> super::server_tools::Ordering {
        self.ordering.clone()
    }
    pub(super) fn model_reports(&self) -> super::models::Reports {
        self.models.clone()
    }
    pub(super) fn input_payload_capacity(&self) -> Arc<Semaphore> {
        self.payload.clone()
    }
    pub(super) fn tool_route(
        &self,
        channel: Channel,
        source: c::CaptureSource,
        key: &BearerSecret,
        observe_agent_files: bool,
    ) -> Result<super::server_tools::RouteLease, AppError> {
        self.tools_route
            .open(channel, source, key, observe_agent_files)?;
        Ok(self.tools_route.lease())
    }
    pub(super) fn install_agent_files(
        &self,
        connection_id: &str,
        files: super::server_tools::AgentFiles,
    ) {
        self.tools_route.install_agent_files(connection_id, files);
    }
    pub(super) fn setup(
        &mut self,
        command: c::SetupCommand,
        channel: Channel,
        origin: c::CaptureSource,
        key: &BearerSecret,
    ) -> Result<bool, AppError> {
        let Some(setup_route) = self.tools_route.setup_route(&origin) else {
            return Ok(false);
        };
        let expires_at = operation_deadline(command.expires_at)?;
        let permit = match self.admit(leases::Kind::Setup, &command.operation_id)? {
            Some(permit) => permit,
            None => return Ok(false),
        };
        let supply = match command
            .supply
            .as_ref()
            .and_then(|supply| supply.choice.as_ref())
        {
            Some(c::harness_supply::Choice::Managed(())) => HarnessSupply::Managed,
            Some(c::harness_supply::Choice::ExistingCodexPath(path)) => {
                HarnessSupply::Existing(ExistingCodexPath::parse(path.clone())?)
            }
            None => return Err("Setup supply is required".into()),
        };
        let intent = match command.context.as_ref() {
            Some(c::setup_command::Context::Initial(value)) => NativeSetupIntent::Initial {
                allow_fresh: value.allow_fresh,
                require_retained_source: value.require_retained_source,
            },
            Some(c::setup_command::Context::Existing(value)) => {
                NativeSetupIntent::Existing(NativeTextTarget {
                    snapshot: SnapshotId::parse(value.snapshot_id.clone())?,
                    native_session: NativeConversationId::parse(value.native_session_id.clone())?,
                })
            }
            None => return Err("Setup context is required".into()),
        };
        let scope = chapchoo_harness::NativeToolScope {
            agent_id: command.agent_id.clone(),
            conversation_id: command.conversation_id.clone(),
        };
        let native = self.native.clone();
        let route = self.tools_route.clone();
        let ordering = self.ordering.clone();
        let agent_files = self.agent_files.clone();
        let key = BearerSecret::parse(key.expose().to_owned())?;
        self.tasks.spawn(async move {
            // The authenticated Control command already passed check_command.
            // A retained result is an observation, never authority to prepare
            // again on the replacement route.
            let setup_request = NativeSetupRequest {
                operation_id: command.operation_id.clone(),
                scope: scope.clone(),
                supply: supply.clone(),
                intent: intent.clone(),
            };
            let observed = native.setup_observation(setup_request.clone()).await.ok()?;
            let (observed, connection_id, external_tools_applied) =
                if matches!(observed.outcome, NativeSetupObservation::Unseen) {
                    let connection_id = origin.connection_id.clone();
                    let mut client = ConnectorCaptureClient::new(channel.clone())
                        .max_decoding_message_size(64 * 1024)
                        .max_encoding_message_size(64 * 1024);
                    let check = request(
                        c::SetupCheck {
                            source: Some(origin.clone()),
                            command: Some(command.clone()),
                        },
                        &key,
                    )
                    .ok()?;
                    client.check_setup(check).await.ok()?;
                    if !setup_route.is_open() {
                        return None;
                    }
                    let prepared = async {
                        let authentication = Arc::new(super::authentication::Authentication::new(
                            channel,
                            origin.clone(),
                            &key,
                            &command,
                        )?);
                        let evidence = client
                            .read_project_instructions(request(
                                c::ProjectInstructionsRequest {
                                    source: Some(origin.clone()),
                                    agent_id: command.agent_id.clone(),
                                    conversation_id: command.conversation_id.clone(),
                                    operation_id: command.operation_id.clone(),
                                },
                                &key,
                            )?)
                            .await?
                            .into_inner();
                        if evidence.agent_id != command.agent_id
                            || evidence.conversation_id != command.conversation_id
                            || evidence.operation_id != command.operation_id
                        {
                            return Err::<_, AppError>(
                                "Project instruction selection changed".into(),
                            );
                        }
                        let sources = evidence
                            .sources
                            .into_iter()
                            .map(|source| {
                                let kind = match c::InstructionSourceKind::try_from(source.kind)? {
                                    c::InstructionSourceKind::Product => {
                                        chapchoo_domain::InstructionSourceKind::Product
                                    }
                                    c::InstructionSourceKind::Function => {
                                        chapchoo_domain::InstructionSourceKind::Function
                                    }
                                    c::InstructionSourceKind::Owner => {
                                        chapchoo_domain::InstructionSourceKind::Owner
                                    }
                                    c::InstructionSourceKind::Execution => {
                                        chapchoo_domain::InstructionSourceKind::Execution
                                    }
                                    c::InstructionSourceKind::Unspecified => {
                                        return Err::<_, AppError>(
                                            "Instruction source is required".into(),
                                        );
                                    }
                                };
                                Ok(chapchoo_domain::InstructionSource {
                                    kind,
                                    text: source.text,
                                })
                            })
                            .collect::<Result<Vec<_>, AppError>>()?;
                        let instructions = chapchoo_domain::ProjectInstructions::new(sources)?;
                        if instructions.document() != evidence.rendered_document {
                            return Err(
                                "Project instruction document does not match its originals".into(),
                            );
                        }
                        let task_guidance = evidence.task_guidance.and_then(|material| {
                            let hash = material.sha256.try_into().ok()?;
                            chapchoo_harness::TaskGuidance::new(
                                material.revision,
                                material.content,
                                hash,
                            )
                            .ok()
                        });
                        let (tools, github_profile) =
                            super::server_tools::Provider::new(route, scope.clone(), ordering)
                                .with_agent_files(agent_files)
                                .with_task_guidance(task_guidance)
                                .with_expected_catalog(&evidence.tool_catalog)?
                                .with_setup_route(setup_route.clone(), connection_id.clone())
                                .select_external(
                                    origin,
                                    evidence.execution_id.clone(),
                                    evidence.operation_id,
                                )
                                .observe_github_computer(&evidence.execution_id)
                                .await;
                        let rx = native.admit_setup_with_authentication(
                            NativeSetupOperation {
                                operation_id: command.operation_id.clone(),
                                scope,
                                supply,
                                intent,
                                instructions,
                                tool_catalog: evidence.tool_catalog,
                                github_profile,
                            },
                            authentication,
                            Arc::new(tools),
                            expires_at,
                        )?;
                        Ok(rx)
                    }
                    .await;
                    let observed = match prepared {
                        Ok(rx) => rx.await.ok()?.ok()?,
                        Err(_) if setup_route.is_open() => {
                            NativeSetupObservation::Failed(NativeSetupFailure::BeforeNativeLaunch)
                        }
                        Err(_) => return None,
                    };
                    if matches!(observed, NativeSetupObservation::Ready(_)) {
                        let recovered = native.setup_observation(setup_request).await.ok()?;
                        if recovered.outcome != observed {
                            return None;
                        }
                        (
                            observed,
                            recovered.connection_id,
                            recovered.external_tools_applied,
                        )
                    } else {
                        (observed, None, false)
                    }
                } else {
                    (
                        observed.outcome,
                        observed.connection_id,
                        observed.external_tools_applied,
                    )
                };
            let (result, application_connection_id, codex_launch_failure) = match observed {
                NativeSetupObservation::Ready(target) => (
                    c::setup_report::Result::Ready(c::NativeTarget {
                        snapshot_id: target.snapshot.as_str().into(),
                        native_session_id: target.native_session.as_str().into(),
                    }),
                    Some(connection_id?),
                    c::CodexLaunchFailure::Unspecified,
                ),
                NativeSetupObservation::Failed(failure) => (
                    c::setup_report::Result::Failed(match failure {
                        NativeSetupFailure::NotAdmitted => c::SetupFailure::NotAdmitted,
                        NativeSetupFailure::BeforeNativeLaunch
                        | NativeSetupFailure::CodexSpawnFailed
                        | NativeSetupFailure::CodexExecutableMissing => {
                            c::SetupFailure::BeforeNativeLaunch
                        }
                        NativeSetupFailure::NativeRejected => c::SetupFailure::NativeRejected,
                        NativeSetupFailure::SourceUnavailable => c::SetupFailure::SourceUnavailable,
                        NativeSetupFailure::RetirementUnknown => c::SetupFailure::RetirementUnknown,
                    } as i32),
                    None,
                    match failure {
                        NativeSetupFailure::CodexSpawnFailed => c::CodexLaunchFailure::SpawnFailed,
                        NativeSetupFailure::CodexExecutableMissing => {
                            c::CodexLaunchFailure::ExecutableMissing
                        }
                        _ => c::CodexLaunchFailure::Unspecified,
                    },
                ),
                // A lost local result is possible delivery, not a known failure.
                NativeSetupObservation::PossibleForwarding | NativeSetupObservation::Unseen => {
                    return None;
                }
            };
            Some((
                Report::Setup(c::SetupReport {
                    source: None,
                    agent_id: command.agent_id,
                    conversation_id: command.conversation_id,
                    operation_id: command.operation_id,
                    result: Some(result),
                    application_connection_id,
                    external_tools_applied,
                    codex_launch_failure: codex_launch_failure as i32,
                }),
                permit,
            ))
        });
        Ok(true)
    }
    pub(super) fn input(
        &mut self,
        command: c::InputCommand,
        channel: Channel,
        origin: c::CaptureSource,
        key: &BearerSecret,
    ) -> Result<bool, AppError> {
        let mut permit = match self.admit(leases::Kind::Input, &command.operation_id)? {
            Some(permit) => permit,
            None => return Ok(false),
        };
        let value = command
            .target
            .as_ref()
            .ok_or("Native input target is required")?;
        let target = NativeTextTarget {
            snapshot: SnapshotId::parse(value.snapshot_id.clone())?,
            native_session: NativeConversationId::parse(value.native_session_id.clone())?,
        };
        let key = BearerSecret::parse(key.expose().to_owned())?;
        let native = self.native.clone();
        let payload = self.payload.clone();
        let stop = self.stop.clone();
        let ordering = self.ordering.clone();
        let current_route = self.tools_route.clone();
        let models = self.models.clone();
        let voice_retirement = self.voice_retirement.clone();
        let input_report_slots = self.input_report_slots.clone();
        let publication_deadline = command
            .publication
            .as_ref()
            .map(|publication| operation_deadline(Some(publication.expires_at)))
            .transpose()?;
        self.tasks.spawn(async move {
            let outcome = async {
                use chapchoo_harness::{NativeInputObservation, NativePromptAcceptance};
                if command.publication.is_none() {
                    let observed = native
                        .input_observation(command.operation_id.clone(), target.clone())
                        .await?;
                    if let NativeInputObservation::Known(result) = observed {
                        return Ok::<_, AppError>(result);
                    }
                    if !matches!(observed, NativeInputObservation::Unseen) {
                        return Err("Native input outcome remains uncertain".into());
                    }
                }
                let mut admitted_route = current_route
                    .try_snapshot()?
                    .filter(|route| route.source == origin && route.key.digest() == key.digest())
                    .ok_or("Input transfer route has changed")?;
                let mut client = ConnectorCaptureClient::new(channel)
                    .max_decoding_message_size(64 * 1024)
                    .max_encoding_message_size(64 * 1024);
                let mut bytes = Vec::new();
                let mut total = None;
                let mut budget = None;
                loop {
                    if stop.is_cancelled() {
                        return Err("Input transfer stopped before native dispatch".into());
                    }
                    let offset = u32::try_from(bytes.len())?;
                    let chunk = client
                        .pull_input(request(
                            c::InputChunkRequest {
                                source: Some(origin.clone()),
                                command: Some(command.clone()),
                                offset,
                                guards_model_start: true,
                            },
                            &key,
                        )?)
                        .await?
                        .into_inner();
                    if chunk.offset != offset
                        || chunk.total_bytes == 0
                        || chunk.total_bytes > 16 * 1024 * 1024
                        || chunk.content.is_empty()
                        || chunk.content.len() > 32768
                        || offset
                            .checked_add(u32::try_from(chunk.content.len())?)
                            .is_none_or(|end| end > chunk.total_bytes)
                        || total.is_some_and(|total| total != chunk.total_bytes)
                    {
                        return Err("Input transfer identity is inconsistent".into());
                    }
                    if total.is_none() {
                        budget = Some(payload.clone().try_acquire_many_owned(chunk.total_bytes)?);
                        bytes.try_reserve_exact(chunk.total_bytes as usize)?;
                        total = Some(chunk.total_bytes);
                    }
                    bytes.extend(chunk.content);
                    if bytes.len() == chunk.total_bytes as usize {
                        break;
                    }
                }
                if stop.is_cancelled() {
                    return Err("Input stopped before native dispatch".into());
                }
                let total = u32::try_from(bytes.len())?;
                voice_retirement
                    .before_delivery(&target, &origin, &key, &mut client)
                    .await?;
                let boundary_request = || {
                    request(
                        c::InputChunkRequest {
                            source: Some(origin.clone()),
                            command: Some(command.clone()),
                            offset: total,
                            guards_model_start: true,
                        },
                        &key,
                    )
                };
                let boundary = client.pull_input(boundary_request()?).await?.into_inner();
                if boundary.offset != total
                    || boundary.total_bytes != total
                    || !boundary.content.is_empty()
                {
                    return Err("Input transfer completion is inconsistent".into());
                }
                let text = chapchoo_domain::ConversationText::parse(String::from_utf8(bytes)?)?;
                let binding = native
                    .authentication_binding()
                    .await?
                    .ok_or("Native input owner is absent")?;
                if binding.agent_id != command.agent_id
                    || binding.conversation_id != command.conversation_id
                {
                    return Err("Native input owner conflicts".into());
                }
                let ticket = permit
                    .ordering
                    .insert(ordering.begin(&binding, &command.operation_id)?);
                let operation = chapchoo_harness::NativeInputOperation {
                    operation_id: command.operation_id.clone(),
                    target,
                    text,
                };
                if let Some(publication) = &command.publication {
                    let dispatch = models.dispatch(
                        admitted_route.channel.clone(),
                        admitted_route.source.clone(),
                        &admitted_route.key,
                        admitted_route.restore_route.clone(),
                    )?;
                    let deadline = publication_deadline.ok_or("Missing publication deadline")?;
                    ticket.attempting(true);
                    return Ok(native
                        .prompt_independently(
                            operation,
                            chapchoo_harness::InputPublication {
                                agent_id: binding.agent_id.clone(),
                                conversation_id: binding.conversation_id.clone(),
                                execution_id: binding.execution_id.clone(),
                                operation_id: command.operation_id.clone(),
                                marker: publication.id.clone(),
                                admission_order: publication.admission_order,
                                attachment: None,
                            },
                            binding,
                            dispatch,
                            deadline,
                        )
                        .await?);
                }
                let result = loop {
                    let dispatch = models.dispatch(
                        admitted_route.channel.clone(),
                        admitted_route.source.clone(),
                        &admitted_route.key,
                        admitted_route.restore_route.clone(),
                    )?;
                    ticket.attempting(true);
                    match native
                        .prompt_for_owner(operation.clone(), binding.clone(), dispatch)
                        .await
                    {
                        Err(chapchoo_harness::Error::EndingDecisionPending) => {
                            ticket.attempting(false);
                        }
                        outcome => break outcome?,
                    }
                    // ACP explicitly did not consume the input. Revalidate
                    // the original grant before another possible publication.
                    loop {
                        if stop.is_cancelled() {
                            return Err("Input transfer stopped before native dispatch".into());
                        }
                        if native.pending_ending().await?.is_none()
                            && let Some(route) = current_route.try_snapshot()?
                        {
                            let mut live = ConnectorCaptureClient::new(route.channel.clone())
                                .max_decoding_message_size(64 * 1024)
                                .max_encoding_message_size(64 * 1024);
                            let result = live
                                .pull_input(request(
                                    c::InputChunkRequest {
                                        source: Some(route.source.clone()),
                                        command: Some(command.clone()),
                                        offset: total,
                                        guards_model_start: true,
                                    },
                                    &route.key,
                                )?)
                                .await;
                            match result {
                                Ok(response) => {
                                    let boundary = response.into_inner();
                                    if boundary.offset != total
                                        || boundary.total_bytes != total
                                        || !boundary.content.is_empty()
                                    {
                                        return Err(
                                            "Deferred input transfer completion conflicts".into()
                                        );
                                    }
                                    admitted_route = route;
                                    break;
                                }
                                Err(status)
                                    if matches!(
                                        status.code(),
                                        tonic::Code::Unavailable
                                            | tonic::Code::DeadlineExceeded
                                            | tonic::Code::Cancelled
                                            | tonic::Code::Unauthenticated
                                    ) => {}
                                Err(status) => return Err(status.into()),
                            }
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                };
                drop(budget);
                match result {
                    NativePromptAcceptance::Inserted { .. }
                    | NativePromptAcceptance::Steered
                    | NativePromptAcceptance::Failed => Ok(result),
                }
            };
            let outcome = match publication_deadline {
                Some(deadline) => tokio::time::timeout_at(deadline, outcome)
                    .await
                    .unwrap_or_else(|error| Err(error.into())),
                None => outcome.await,
            };
            if let Some(publication) = &command.publication {
                let mut ticket = permit.ordering.take();
                drop(permit);
                if let Some(ticket) = ticket.as_mut()
                    && ticket
                        .settle_independent(&publication.id)
                        .await
                        .unwrap_or(false)
                {
                    // Journal replay publishes the insertion without occupying
                    // another invocation slot or relying on the native reply.
                    return None;
                }
                if matches!(
                    outcome,
                    Ok(chapchoo_harness::NativePromptAcceptance::Inserted { .. })
                ) {
                    return None;
                }
                drop(ticket);
                let Ok(_report_slot) = input_report_slots.try_acquire_owned() else {
                    return None;
                };
                let Ok(Some(route)) = current_route.try_snapshot() else {
                    return None;
                };
                let mut client = ConnectorCaptureClient::new(route.channel)
                    .max_decoding_message_size(64 * 1024)
                    .max_encoding_message_size(64 * 1024);
                if let Ok(report) = request(
                    c::InputReport {
                        source: Some(route.source),
                        command: Some(command),
                        result: Some(c::input_report::Result::AttemptError(())),
                    },
                    &route.key,
                ) {
                    // The Store's sweep covers a lost failure report.
                    let _ =
                        tokio::time::timeout(Duration::from_secs(3), client.report_input(report))
                            .await;
                }
                return None;
            }
            let result = match outcome {
                Ok(chapchoo_harness::NativePromptAcceptance::Inserted { native_message_id }) => {
                    c::input_report::Result::InsertedNativeMessageId(native_message_id)
                }
                Ok(chapchoo_harness::NativePromptAcceptance::Steered) => {
                    c::input_report::Result::Steered(())
                }
                Ok(chapchoo_harness::NativePromptAcceptance::Failed) => {
                    c::input_report::Result::Failed(())
                }
                // End the queue attempt without asserting native nonexecution.
                Err(_) => c::input_report::Result::AttemptError(()),
            };
            Some((
                Report::Input(c::InputReport {
                    source: None,
                    command: Some(command),
                    result: Some(result),
                }),
                permit,
            ))
        });
        Ok(true)
    }
    pub(super) fn publish(
        &mut self,
        channel: Channel,
        origin: c::CaptureSource,
        key: &BearerSecret,
    ) -> Result<(), AppError> {
        self.authentication
            .schedule(channel.clone(), origin.clone(), key)?;
        self.publish_reports(channel, origin, key)
    }

    /// The command loop owns both receipt collection and native release.
    pub(super) async fn next_report(&mut self) -> Option<Result<(), AppError>> {
        let completed = self.tasks.join_next().await?;
        Some(
            completed
                .map(|report| self.pending.extend(report))
                .map_err(Into::into),
        )
    }

    pub(super) fn publish_reports(
        &mut self,
        channel: Channel,
        origin: c::CaptureSource,
        key: &BearerSecret,
    ) -> Result<(), AppError> {
        while let Some(result) = self.tasks.try_join_next() {
            if let Some(report) = result? {
                self.pending.push_back(report);
            }
        }
        while let Some(result) = self.publishing.try_join_next() {
            let result = result?;
            self.pending.extend(result.failed);
            self.settled.extend(result.settled);
        }
        while let Some(result) = self.releasing.try_join_next() {
            if let Some(pending) = result? {
                self.settled.push(pending);
            }
        }
        // Enqueue release on the command-checking loop, never in the background
        // report task. A check already awaiting its response still sees the held
        // invocation lease before any native release can be enqueued.
        for pending in std::mem::take(&mut self.settled) {
            if matches!(&pending.0, Report::Input(report)
                if matches!(report.result, Some(c::input_report::Result::AttemptError(()))))
            {
                // The server closed the queue attempt, but no known native
                // observation exists to release or replace in the registry.
                continue;
            }
            match self.native.admit_reported(pending.0.native_report()?) {
                Ok(receiver) => {
                    self.releasing.spawn(async move {
                        match receiver.await {
                            Ok(Ok(())) => None,
                            _ => Some(pending),
                        }
                    });
                }
                Err(_) => self.settled.push(pending),
            }
        }
        if !self.publishing.is_empty() || self.pending.is_empty() {
            return Ok(());
        }
        let key = BearerSecret::parse(key.expose().to_owned())?;
        // An unsuccessful attempt rejoins at the back without overtaking
        // reports that already hold their own invocation lease.
        let Some((report, permit)) = self.pending.pop_front() else {
            return Ok(());
        };
        self.publishing.spawn(async move {
            let mut publication = Publication::default();
            let mut client = ConnectorCaptureClient::new(channel)
                .max_encoding_message_size(64 * 1024)
                .max_decoding_message_size(64 * 1024);
            let result = match &report {
                Report::Answer(report) => {
                    let mut report = report.clone();
                    report.source = Some(origin.clone());
                    match request(report, &key) {
                        Ok(request) => client.report_answer(request).await.map(|_| false),
                        Err(_) => Err(tonic::Status::unavailable(
                            "Answer report request could not be prepared",
                        )),
                    }
                }
                Report::Stop(report) => {
                    let mut report = report.clone();
                    report.source = Some(origin.clone());
                    match request(report, &key) {
                        Ok(request) => client.report_stop(request).await.map(|_| false),
                        Err(_) => Err(tonic::Status::unavailable(
                            "Stop report request could not be prepared",
                        )),
                    }
                }
                Report::Setup(report) => {
                    let mut report = report.clone();
                    report.source = Some(origin.clone());
                    match request(report, &key) {
                        Ok(request) => client.report_setup(request).await.map(|_| false),
                        Err(_) => Err(tonic::Status::unavailable(
                            "Operation report request could not be prepared",
                        )),
                    }
                }
                Report::Input(report) => {
                    let mut report = report.clone();
                    report.source = Some(origin.clone());
                    match request(report, &key) {
                        Ok(request) => client
                            .report_input(request)
                            .await
                            .map(|reply| reply.into_inner().user_receipt_recorded),
                        Err(_) => Err(tonic::Status::unavailable(
                            "Operation report request could not be prepared",
                        )),
                    }
                }
            };
            publication.record((report, permit), result);
            publication
        });
        Ok(())
    }
    pub(super) async fn finish(mut self) -> Result<(), AppError> {
        self.tools_route.withdraw();
        self.stop.cancel();
        let mut result = self.authentication.finish().await;
        while let Some(completed) = self.tasks.join_next().await {
            if let Err(error) = completed {
                result = crate::completion::complete(result, Err(error.into()));
            }
        }
        while let Some(completed) = self.publishing.join_next().await {
            if let Err(error) = completed {
                result = crate::completion::complete(result, Err(error.into()));
            }
        }
        while let Some(completed) = self.releasing.join_next().await {
            if let Err(error) = completed {
                result = crate::completion::complete(result, Err(error.into()));
            }
        }
        result
    }
}
