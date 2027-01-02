//! Owner-only conversation observations, saved supply and exact-work Stop.
mod answers;
pub(crate) use answers::decode as decode_typed_answer;
mod input;
mod messages;
mod notification_delivery;
mod notification_state;
mod records;
mod transfer;
mod voice;
use crate::{
    ingress::{actor, now},
    status::status,
};
use chapchoo_domain::{
    ConversationSource, ExistingCodexPath, HarnessSupply, NativeConversationId, SnapshotId,
};
use chapchoo_protocol::conversations::{
    self as wire,
    conversations_server::{Conversations, ConversationsServer},
};
use chapchoo_service::{
    AcceptanceTime, ConversationDeliveryTarget, ConversationForeground, ConversationInputService,
    ConversationService, ConversationStopReceipt, ConversationStopService, ConversationStopState,
    ConversationWorkTarget, SaveHarnessSupply,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tonic::{Request, Response, Status};

fn chat_progress(activity: chapchoo_service::ChatProgress) -> wire::ChatProgress {
    use chapchoo_service::ChatProgress as A;
    use wire::ChatActivityKind as K;
    let (kind, display_name) = match activity {
        A::Thinking => (K::Thinking, None),
        A::Computer => (K::Computer, None),
        A::Writing => (K::Writing, None),
        A::External(name) => (K::External, name),
        A::GitHub => (K::GitHub, None),
        A::OtherBuiltin => (K::OtherBuiltin, None),
    };
    wire::ChatProgress {
        kind: kind as i32,
        display_name,
    }
}
#[derive(Clone)]
enum Caller {
    Session(chapchoo_crypto::SecretDigest),
    Local(chapchoo_service::LocalOwner, [u8; 32]),
}
impl Caller {
    fn admission(&self) -> chapchoo_service::OwnerAdmission<'_> {
        match self {
            Self::Session(token) => token.into(),
            Self::Local(owner, _) => owner.into(),
        }
    }
    fn session(&self) -> Result<&chapchoo_crypto::SecretDigest, Status> {
        match self {
            Self::Session(token) => Ok(token),
            Self::Local(_, _) => Err(Status::unimplemented("Hosted supply settings")),
        }
    }
    fn transfer_key(&self) -> [u8; 32] {
        match self {
            Self::Session(token) => *token.as_bytes(),
            Self::Local(_, scope) => *scope,
        }
    }
}

#[derive(Debug, Clone)]
struct LocalClient {
    owner: chapchoo_service::LocalOwner,
    scope: chapchoo_crypto::SecretDigest,
    uploads: bool,
}

#[derive(Debug, Clone)]
pub struct ConversationServices {
    voice: Option<voice::Signaling>,
    local: Option<LocalClient>,
    notifications: Option<chapchoo_service::Notifications>,
    conversation: Arc<ConversationService>,
    inputs: Arc<ConversationInputService>,
    answers: Arc<chapchoo_service::ConversationAnswerService>,
    stops: Arc<ConversationStopService>,
    admission: Arc<AtomicBool>,
    uploads: Arc<transfer::Assembler<input::Identity>>,
    independent_inputs_required: bool,
    answer_uploads: Arc<transfer::Assembler<answers::Identity>>,
    answer_readers: Arc<tokio::sync::Semaphore>,
    attachment_uploads: Option<crate::ChatAttachmentUploadServices>,
    drain: Arc<ConversationDrain>,
}
impl ConversationServices {
    pub fn new(
        conversation: Arc<ConversationService>,
        inputs: Arc<ConversationInputService>,
        stops: Arc<ConversationStopService>,
        answers: Arc<chapchoo_service::ConversationAnswerService>,
        admission: Arc<AtomicBool>,
    ) -> Self {
        Self {
            local: None,
            voice: None,
            notifications: None,
            conversation,
            inputs,
            stops,
            answers,
            admission,
            uploads: Arc::default(),
            independent_inputs_required: false,
            answer_uploads: Arc::default(),
            answer_readers: Arc::new(tokio::sync::Semaphore::new(1)),
            attachment_uploads: None,
            drain: Arc::default(),
        }
    }
    /// Activate the versioned admission contract on live client routes.
    pub fn require_independent_inputs(mut self) -> Self {
        self.independent_inputs_required = true;
        self
    }
    /// Construct once per authenticated inner connection. Drop its partial
    /// uploads with that connection. No caller metadata selects a local owner.
    pub fn for_local_connection(
        mut self,
        owner: chapchoo_service::LocalOwner,
        uploads: bool,
    ) -> Result<Self, Status> {
        let scope = chapchoo_crypto::BearerSecret::generate()
            .map_err(|_| Status::unavailable("Transfer scope unavailable"))?
            .digest();
        self.local = Some(LocalClient {
            owner,
            scope,
            uploads,
        });
        self.uploads = Arc::default();
        self.answer_uploads = Arc::default();
        Ok(self)
    }
    fn caller<T>(&self, request: &Request<T>) -> Result<Caller, Status> {
        match &self.local {
            Some(local) => Ok(Caller::Local(local.owner.clone(), *local.scope.as_bytes())),
            None => actor(request).map(Caller::Session),
        }
    }
    /// Composition installs this only with a configured attachment byte store.
    pub fn with_attachment_uploads(mut self, uploads: crate::ChatAttachmentUploadServices) -> Self {
        self.attachment_uploads = Some(uploads);
        self
    }
    pub(crate) fn attachment_uploads(&self) -> Option<&crate::ChatAttachmentUploadServices> {
        self.attachment_uploads.as_ref()
    }
    pub fn server(&self) -> ConversationsServer<Self> {
        ConversationsServer::new(self.clone())
            .max_decoding_message_size(64 * 1024)
            // At most 25 receipts, each with an attachment set bounded by
            // admission's native envelope. Body reads keep their own bounds.
            .max_encoding_message_size(16 * 1024 * 1024)
    }
    pub fn with_notifications(mut self, notifications: chapchoo_service::Notifications) -> Self {
        self.notifications = Some(notifications);
        self
    }
    pub fn close(&self) {
        self.inputs.close();
        self.stops.close();
        self.answers.close();
    }
    pub async fn finish(&self) -> Result<(), chapchoo_service::ServiceError> {
        self.close();
        self.drain
            .finish(
                self.inputs.finish(),
                self.stops.finish(),
                self.answers.finish(),
            )
            .await
    }
    fn admit(&self) -> Result<(), Status> {
        if self.admission.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(Status::unavailable("Conversation service is draining"))
        }
    }
}
type DrainResult = Result<(), chapchoo_service::ServiceError>;
#[derive(Debug, Default)]
struct ConversationDrain(tokio::sync::Mutex<[Option<chapchoo_service::ServiceError>; 3]>);
impl ConversationDrain {
    async fn finish(
        &self,
        input: impl Future<Output = DrainResult>,
        stop: impl Future<Output = DrainResult>,
        answer: impl Future<Output = DrainResult>,
    ) -> DrainResult {
        async fn retain(
            slot: &mut Option<chapchoo_service::ServiceError>,
            drain: impl Future<Output = DrainResult>,
        ) {
            if let Err(error) = drain.await {
                *slot = Some(error);
            }
        }
        let mut retained = self.0.lock().await;
        let [input_slot, stop_slot, answer_slot] = &mut *retained;
        // Record each result in its owner's slot before yielding to the other drains.
        tokio::join!(
            retain(input_slot, input),
            retain(stop_slot, stop),
            retain(answer_slot, answer)
        );
        let mut failures = std::mem::take(&mut *retained)
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        match failures.len() {
            0 => Ok(()),
            1 => Err(failures.remove(0)),
            _ => Err(chapchoo_service::ServiceError::infrastructure(Failures(
                failures,
            ))),
        }
    }
}
#[cfg(test)]
mod drain_tests;

#[derive(Debug)]
struct Failures(Vec<chapchoo_service::ServiceError>);
impl std::fmt::Display for Failures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Conversation operation processing retained multiple failures")
    }
}
impl std::error::Error for Failures {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0
            .first()
            .map(|error| error as &(dyn std::error::Error + 'static))
    }
}
pub(crate) fn supply(value: Option<wire::HarnessSupply>) -> Result<HarnessSupply, Status> {
    match value.and_then(|value| value.choice) {
        Some(wire::harness_supply::Choice::Managed(())) => Ok(HarnessSupply::Managed),
        Some(wire::harness_supply::Choice::ExistingCodexPath(path)) => Ok(HarnessSupply::Existing(
            ExistingCodexPath::parse(path)
                .map_err(|_| Status::invalid_argument("Codex executable path is invalid"))?,
        )),
        None => Err(Status::invalid_argument("Supply choice is required")),
    }
}
fn wire_supply(value: HarnessSupply) -> wire::HarnessSupply {
    wire::HarnessSupply {
        choice: Some(match value {
            HarnessSupply::Managed => wire::harness_supply::Choice::Managed(()),
            HarnessSupply::Existing(path) => {
                wire::harness_supply::Choice::ExistingCodexPath(path.as_str().into())
            }
        }),
    }
}
fn native(value: &ConversationDeliveryTarget) -> wire::NativeTarget {
    wire::NativeTarget {
        snapshot_id: value.snapshot.as_str().into(),
        native_session_id: value.native_session.as_str().into(),
    }
}
fn startup_preparation(
    observed: chapchoo_service::ConnectionStartupObservation,
) -> wire::InputPreparation {
    use chapchoo_service::{
        ConversationPreparationFailure as Failure, ConversationPreparationOutcome as Outcome,
        ConversationPreparationState as State,
    };
    let facts = observed.facts;
    wire::InputPreparation {
        startup_generation: Some(observed.operation_id),
        startup_expires_at: Some(observed.expires_at),
        requested_supply: Some(wire_supply(facts.requested_supply)),
        observation: Some(match facts.state {
            State::PossibleForwarding => {
                wire::input_preparation::Observation::PossibleForwarding(())
            }
            State::Known(Outcome::SessionReady(target)) => {
                wire::input_preparation::Observation::SessionReady(native(&target))
            }
            State::Known(Outcome::Failed(failure)) => {
                wire::input_preparation::Observation::Failed(match failure {
                    Failure::NotAdmitted => wire::SetupFailure::NotAdmitted,
                    Failure::BeforeNativeLaunch
                    | Failure::CodexSpawnFailed
                    | Failure::CodexExecutableMissing => wire::SetupFailure::BeforeNativeLaunch,
                    Failure::NativeRejected => wire::SetupFailure::NativeRejected,
                    Failure::SourceUnavailable => wire::SetupFailure::SourceUnavailable,
                    Failure::RetirementUnknown => wire::SetupFailure::RetirementUnknown,
                } as i32)
            }
        }),
    }
}
pub(crate) fn work(value: Option<wire::WorkTarget>) -> Result<ConversationWorkTarget, Status> {
    let value = value.ok_or_else(|| Status::invalid_argument("Exact work target is required"))?;
    let source = value
        .source
        .ok_or_else(|| Status::invalid_argument("Source target is required"))?;
    Ok(ConversationWorkTarget {
        source: ConversationDeliveryTarget {
            snapshot: SnapshotId::parse(source.snapshot_id)
                .map_err(|_| Status::invalid_argument("Snapshot is invalid"))?,
            native_session: NativeConversationId::parse(source.native_session_id)
                .map_err(|_| Status::invalid_argument("Native session is invalid"))?,
        },
        work_id: value.work_id,
    })
}
fn stop_receipt(value: ConversationStopReceipt) -> wire::StopReceipt {
    wire::StopReceipt {
        id: value.id,
        conversation_id: value.conversation_id,
        request_id: value.request_id,
        target: Some(wire::WorkTarget {
            source: Some(native(&value.target.source)),
            work_id: value.target.work_id,
        }),
        state: match value.state {
            ConversationStopState::PossibleForwarding => wire::StopState::PossibleForwarding,
            ConversationStopState::CancelPublished => wire::StopState::CancelPublished,
            ConversationStopState::Rejected => wire::StopState::Rejected,
        } as i32,
    }
}
#[tonic::async_trait]
impl Conversations for ConversationServices {
    type ReadMessagePageStream = messages::MessagePageStream;

    async fn read_call_captions(
        &self,
        request: Request<wire::CallCaptionRead>,
    ) -> Result<Response<wire::CallCaptionBatch>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let signaling = self
            .voice
            .as_ref()
            .ok_or_else(|| Status::unavailable("Call host is unavailable"))?;
        Ok(Response::new(
            signaling.captions(&actor, request.into_inner()).await?,
        ))
    }

    async fn exchange_call_offer(
        &self,
        request: Request<wire::OwnerCallOffer>,
    ) -> Result<Response<wire::OwnerCallAnswer>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let signaling = self
            .voice
            .as_ref()
            .ok_or_else(|| Status::unavailable("Voice signaling is unavailable"))?;
        Ok(Response::new(
            signaling.exchange(&actor, request.into_inner()).await?,
        ))
    }

    async fn call_lease(
        &self,
        request: Request<wire::OwnerCallLeaseRequest>,
    ) -> Result<Response<wire::OwnerCallLeaseResult>, Status> {
        use chapchoo_service::{CallLeaseAction as Lease, VoiceCallOutcome, VoiceCallScope};
        use wire::{owner_call_lease_request::Action, owner_call_lease_result::Outcome};
        self.admit()?;
        let actor = self.caller(&request)?;
        let req = request.into_inner();
        let action = match req
            .action
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Call action is required"))?
        {
            Action::StartAttemptId(id) => Lease::Start(id),
            Action::RenewCallId(id) => Lease::Renew(id),
            Action::EndCallId(id) => Lease::End(id),
        };
        if let Lease::End(id) = action
            && let Some(signaling) = &self.voice
        {
            signaling
                .retain_before_end(
                    &actor,
                    wire::CallCaptionRead {
                        agent_id: req.agent_id.clone(),
                        conversation_id: req.conversation_id.clone(),
                        tab_id: req.tab_id.clone(),
                        call_id: id.to_owned(),
                    },
                )
                .await;
        }
        let outcome = self
            .conversation
            .call_lease(
                actor.admission(),
                VoiceCallScope {
                    agent_id: &req.agent_id,
                    conversation_id: &req.conversation_id,
                    tab_id: &req.tab_id,
                },
                action,
                now()?,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(wire::OwnerCallLeaseResult {
            outcome: Some(match outcome {
                VoiceCallOutcome::Admitted {
                    call,
                    expires_at,
                    remaining_ms,
                } => Outcome::Admitted(wire::ActiveCallLease {
                    call_id: call,
                    expires_at,
                    remaining_ms,
                }),
                VoiceCallOutcome::Current {
                    call,
                    expires_at,
                    remaining_ms,
                } => Outcome::Current(wire::ActiveCallLease {
                    call_id: call,
                    expires_at,
                    remaining_ms,
                }),
                VoiceCallOutcome::Busy => Outcome::Busy(()),
                VoiceCallOutcome::Retired => Outcome::Retired(()),
                VoiceCallOutcome::Inspected { .. } => {
                    return Err(Status::internal("Invalid call lease result"));
                }
            }),
        }))
    }

    async fn system_prompt(
        &self,
        request: Request<wire::OwnerConversationRequest>,
    ) -> Result<Response<wire::CurrentSystemPrompt>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let evidence = self
            .conversation
            .latest_system_prompt(actor.admission(), &value.agent_id, now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(wire::CurrentSystemPrompt {
            prompt: evidence.map(crate::project_instructions::evidence),
        }))
    }
    async fn read_message_page(
        &self,
        request: Request<wire::OwnerMessagesRequest>,
    ) -> Result<Response<Self::ReadMessagePageStream>, Status> {
        messages::page(self, request).await
    }
    async fn read_notification_state(
        &self,
        request: Request<wire::NotificationStateRequest>,
    ) -> Result<Response<wire::NotificationStatePage>, Status> {
        notification_state::read(self, request).await
    }
    async fn advance_read_position(
        &self,
        request: Request<wire::AdvanceReadPositionRequest>,
    ) -> Result<Response<wire::AgentNotificationState>, Status> {
        notification_state::advance(self, request).await
    }
    async fn set_agent_mute(
        &self,
        request: Request<wire::SetAgentMuteRequest>,
    ) -> Result<Response<wire::AgentNotificationState>, Status> {
        notification_state::mute(self, request).await
    }
    async fn list_notification_delivery_choices(
        &self,
        request: Request<wire::NotificationClient>,
    ) -> Result<Response<wire::NotificationDeliveryChoices>, Status> {
        notification_delivery::choices(self, request).await
    }
    async fn bind_notification_destination(
        &self,
        request: Request<wire::BindNotificationDestinationRequest>,
    ) -> Result<Response<wire::NotificationRegistration>, Status> {
        notification_delivery::bind(self, request).await
    }
    async fn remove_notification_destination(
        &self,
        request: Request<wire::NotificationRegistration>,
    ) -> Result<Response<()>, Status> {
        notification_delivery::remove(self, request).await
    }
    async fn wait_for_local_notification(
        &self,
        request: Request<wire::NotificationRegistration>,
    ) -> Result<Response<wire::LocalNotification>, Status> {
        notification_delivery::wait(self, request).await
    }
    async fn inputs(
        &self,
        request: Request<wire::OwnerInputsRequest>,
    ) -> Result<Response<wire::RetainedInputs>, Status> {
        input::list(self, request).await
    }
    async fn read_input(
        &self,
        request: Request<wire::OwnerInputRead>,
    ) -> Result<Response<wire::FieldChunk>, Status> {
        input::read(self, request).await
    }
    async fn delete_input(
        &self,
        request: Request<wire::OwnerDeleteInput>,
    ) -> Result<Response<()>, Status> {
        input::delete(self, request).await
    }
    async fn retry_input(
        &self,
        request: Request<wire::OwnerRetryInput>,
    ) -> Result<Response<wire::InputAcceptance>, Status> {
        input::retry(self, request).await
    }
    async fn latest_plan(
        &self,
        request: Request<wire::RecordSource>,
    ) -> Result<Response<wire::RecordRegion>, Status> {
        records::latest_plan(self, request).await
    }
    async fn request_answer(
        &self,
        request: Request<wire::OwnerRequestAnswer>,
    ) -> Result<Response<wire::OwnerAnswerStatus>, Status> {
        answers::historical(self, request).await
    }
    async fn read_answer(
        &self,
        request: Request<wire::OwnerAnswerRead>,
    ) -> Result<Response<wire::FieldChunk>, Status> {
        answers::read(self, request).await
    }
    async fn live_requests(
        &self,
        request: Request<wire::OwnerLiveRequests>,
    ) -> Result<Response<wire::LiveRequestList>, Status> {
        answers::live(self, request).await
    }
    async fn submit_answer(
        &self,
        request: Request<wire::OwnerAnswerPiece>,
    ) -> Result<Response<wire::OwnerAnswerProgress>, Status> {
        answers::submit(self, request).await
    }
    async fn answer_result(
        &self,
        request: Request<wire::OwnerAnswerResultRequest>,
    ) -> Result<Response<wire::OwnerAnswerStatus>, Status> {
        answers::result(self, request).await
    }
    async fn records(
        &self,
        request: Request<wire::OwnerRecordsRequest>,
    ) -> Result<Response<wire::RecordRegion>, Status> {
        records::region(self, request).await
    }
    async fn fields(
        &self,
        request: Request<wire::OwnerFieldsRequest>,
    ) -> Result<Response<wire::RecordFields>, Status> {
        records::fields(self, request).await
    }
    async fn read_field(
        &self,
        request: Request<wire::OwnerFieldRead>,
    ) -> Result<Response<wire::FieldChunk>, Status> {
        records::read(self, request).await
    }
    async fn submit_input(
        &self,
        request: Request<wire::OwnerInputPiece>,
    ) -> Result<Response<wire::OwnerInputProgress>, Status> {
        input::submit(self, request).await
    }
    async fn submit_attached_input(
        &self,
        request: Request<wire::OwnerAttachedInputPiece>,
    ) -> Result<Response<wire::OwnerInputProgress>, Status> {
        input::submit_attached(self, request).await
    }
    async fn input_result(
        &self,
        request: Request<wire::OwnerInputResultRequest>,
    ) -> Result<Response<wire::OwnerInputStatus>, Status> {
        input::result(self, request).await
    }
    async fn submit_independent_input(
        &self,
        request: Request<wire::OwnerIndependentInputPiece>,
    ) -> Result<Response<wire::OwnerInputProgress>, Status> {
        input::submit_independent(self, request).await
    }
    async fn read_input_attempt(
        &self,
        request: Request<wire::OwnerInputAttemptRead>,
    ) -> Result<Response<wire::OwnerInputAttempt>, Status> {
        input::read_attempt(self, request).await
    }
    async fn close_input_attempt(
        &self,
        request: Request<wire::OwnerInputAttemptClose>,
    ) -> Result<Response<wire::OwnerInputAttempt>, Status> {
        input::close_attempt(self, request).await
    }
    async fn input_target(
        &self,
        request: Request<wire::OwnerConversationRequest>,
    ) -> Result<Response<wire::CurrentCaptureState>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let current = self
            .conversation
            .owner_conversation(actor.admission(), &value.agent_id, now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(wire::CurrentCaptureState {
            conversation: current.map(|current| wire::CaptureState {
                conversation_id: current.id,
                status: match current.source {
                    ConversationSource::NotStarted => wire::CaptureStatus::NotStarted,
                    ConversationSource::Loading { .. } => wire::CaptureStatus::Loading,
                    ConversationSource::Ready { .. } => wire::CaptureStatus::Ready,
                } as i32,
                snapshot_id: current.source.snapshot().map(|value| value.as_str().into()),
                native_session_id: None,
                position: None,
            }),
            attachment_upload_available: match self.attachment_uploads() {
                Some(attachments) => match &actor {
                    Caller::Session(token) => {
                        Some(attachments.upload_available(token, &value.agent_id).await)
                    }
                    Caller::Local(_, _) => None,
                },
                None => self.local.as_ref().map(|local| local.uploads),
            },
        }))
    }
    async fn current(
        &self,
        request: Request<wire::OwnerConversationRequest>,
    ) -> Result<Response<wire::OwnerConversation>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let now = now()?;
        let workspace_maintenance = Some(
            self.conversation
                .workspace_maintenance(actor.admission(), &value.agent_id, now)
                .await
                .map_err(status)?,
        );
        let saved_authentication_id = self
            .conversation
            .saved_authentication_id(actor.admission(), &value.agent_id, now)
            .await
            .map_err(status)?;
        let Some(current) = self
            .conversation
            .owner_conversation(actor.admission(), &value.agent_id, now)
            .await
            .map_err(status)?
        else {
            return Ok(Response::new(wire::OwnerConversation {
                workspace_maintenance,
                saved_authentication_id,
                attachment_upload_available: match self.attachment_uploads() {
                    Some(attachments) => match &actor {
                        Caller::Session(token) => {
                            Some(attachments.upload_available(token, &value.agent_id).await)
                        }
                        Caller::Local(_, _) => None,
                    },
                    None => self.local.as_ref().map(|local| local.uploads),
                },
                ..Default::default()
            }));
        };
        let startup = self
            .conversation
            .connection_startup(actor.admission(), &value.agent_id, now)
            .await
            .map_err(status)?
            .map(startup_preparation);
        let codex_launch_failure = match self
            .conversation
            .codex_launch_failure(actor.admission(), &value.agent_id, &current.id, now)
            .await
            .map_err(status)?
        {
            Some(chapchoo_service::CodexLaunchFailure::SpawnFailed) => {
                wire::CodexLaunchFailure::SpawnFailed
            }
            Some(chapchoo_service::CodexLaunchFailure::ExecutableMissing) => {
                wire::CodexLaunchFailure::ExecutableMissing
            }
            None => wire::CodexLaunchFailure::Unspecified,
        };
        let observed = self
            .conversation
            .native_observation(actor.admission(), &value.agent_id, &current.id, now)
            .await
            .map_err(status)?;
        if observed.as_ref().is_some_and(|observed| {
            current.source.snapshot() != Some(&observed.target.snapshot)
                || current.native_session_id.as_ref() != Some(&observed.target.native_session)
        }) {
            return Err(Status::aborted(
                "Conversation source changed during observation read",
            ));
        }
        let observed_native = observed.map(|observed| wire::ObservedNative {
            target: Some(native(&observed.target)),
            position: Some(wire::SourcePosition {
                ordinal: observed.position.ordinal(),
                occurrence_id: observed.position.occurrence().as_str().into(),
            }),
            foreground: match observed.foreground {
                ConversationForeground::Idle => wire::Foreground::Idle,
                ConversationForeground::Running => wire::Foreground::Running,
                ConversationForeground::RequiresAction => wire::Foreground::RequiresAction,
                ConversationForeground::OtherActive => wire::Foreground::OtherActive,
            } as i32,
            work_id: observed.work_id,
            preparation: observed.preparation.map(|value| wire::NativePreparation {
                freshness: match value.freshness {
                    chapchoo_service::ConversationPreparationFreshness::Current => {
                        wire::PreparationFreshness::Current
                    }
                    chapchoo_service::ConversationPreparationFreshness::TransientLookupFailure => {
                        wire::PreparationFreshness::TransientLookupFailure
                    }
                } as i32,
                node: value.node,
                adapter: value.adapter,
                codex: value.codex,
                github_computer_revision: None,
            }),
            authentication_id: observed.authentication_id,
            applied_supply: observed.applied_supply.map(wire_supply),
            progress: observed.chat_progress.map(chat_progress),
        });
        let (work, waiting_for_input) = self
            .conversation
            .work_presentation(
                actor.admission(),
                &chapchoo_service::ConversationMessageScope {
                    agent_id: &value.agent_id,
                    conversation_id: &current.id,
                },
                now,
            )
            .await
            .map_err(status)?;
        let work = work.map(|work| wire::ConversationWorkSummary {
            id: work.id,
            title: work.title.as_str().into(),
            tasks: work
                .tasks
                .into_iter()
                .map(|task| wire::ConversationWorkTask {
                    text: task.text.as_str().into(),
                    status: match task.status {
                        chapchoo_domain::WorkTaskStatus::Pending => {
                            wire::ConversationWorkTaskStatus::Pending
                        }
                        chapchoo_domain::WorkTaskStatus::InProgress => {
                            wire::ConversationWorkTaskStatus::InProgress
                        }
                        chapchoo_domain::WorkTaskStatus::Completed => {
                            wire::ConversationWorkTaskStatus::Completed
                        }
                    } as i32,
                })
                .collect(),
            waiting_for_input: work.waiting_for_input,
        });
        let conversation = wire::CaptureState {
            conversation_id: current.id,
            status: match current.source {
                ConversationSource::NotStarted => wire::CaptureStatus::NotStarted,
                ConversationSource::Loading { .. } => wire::CaptureStatus::Loading,
                ConversationSource::Ready { .. } => wire::CaptureStatus::Ready,
            } as i32,
            snapshot_id: current
                .source
                .snapshot()
                .map(|snapshot| snapshot.as_str().into()),
            native_session_id: current
                .native_session_id
                .map(|native| native.as_str().into()),
            position: current
                .source
                .position()
                .map(|position| wire::SourcePosition {
                    ordinal: position.ordinal(),
                    occurrence_id: position.occurrence().as_str().into(),
                }),
        };
        Ok(Response::new(wire::OwnerConversation {
            workspace_maintenance,
            conversation: Some(conversation),
            observed_native,
            saved_authentication_id,
            startup,
            work,
            waiting_for_input,
            codex_launch_failure: codex_launch_failure as i32,
            attachment_upload_available: match self.attachment_uploads() {
                Some(attachments) => match &actor {
                    Caller::Session(token) => {
                        Some(attachments.upload_available(token, &value.agent_id).await)
                    }
                    Caller::Local(_, _) => None,
                },
                None => self.local.as_ref().map(|local| local.uploads),
            },
        }))
    }
    async fn model(
        &self,
        request: Request<wire::OwnerConversationRequest>,
    ) -> Result<Response<wire::OwnerConversationModel>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let model = self
            .conversation
            .model(actor.admission(), &value.agent_id, now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(crate::conversation_models::projection(model)))
    }
    async fn save_model(
        &self,
        request: Request<wire::OwnerModelSave>,
    ) -> Result<Response<wire::ModelSaveReceipt>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let save = chapchoo_service::ConversationModelSave {
            target: crate::conversation_models::target(value.target)?,
            request_id: value.request_id,
            expected_request_id: value.expected_request_id,
            model_id: value.model_id,
            tuning: crate::conversation_models::tuning(value.tuning)?,
        };
        let result = self
            .conversation
            .save_model(actor.admission(), &value.agent_id, &save, now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(crate::conversation_models::receipt(result)))
    }
    async fn model_save_result(
        &self,
        request: Request<wire::OwnerModelSaveResult>,
    ) -> Result<Response<wire::OptionalModelSaveReceipt>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let result = self
            .conversation
            .model_save_result(
                actor.admission(),
                &value.agent_id,
                &value.request_id,
                now()?,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(wire::OptionalModelSaveReceipt {
            receipt: result.map(crate::conversation_models::receipt),
        }))
    }
    async fn get_supply(
        &self,
        request: Request<wire::OwnerConversationRequest>,
    ) -> Result<Response<wire::SavedSupply>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let saved = self
            .conversation
            .saved_supply(actor.session()?, &value.agent_id, now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(wire::SavedSupply {
            supply: Some(wire_supply(saved.supply)),
            request_id: saved.saved.map(|saved| saved.request_id),
        }))
    }
    async fn save_supply(
        &self,
        request: Request<wire::SaveSupplyRequest>,
    ) -> Result<Response<wire::SavedSupply>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let draft = SaveHarnessSupply {
            agent_id: value.agent_id,
            request_id: value.request_id,
            expected_request_id: value.expected_request_id,
            supply: supply(value.supply)?,
        };
        let saved = self
            .conversation
            .save_supply(actor.session()?, &draft, now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(wire::SavedSupply {
            supply: Some(wire_supply(draft.supply)),
            request_id: Some(saved.request_id),
        }))
    }
    async fn supply_save_result(
        &self,
        request: Request<wire::SupplySaveResultRequest>,
    ) -> Result<Response<wire::OptionalSavedSupply>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let saved = self
            .conversation
            .supply_save_result(actor.session()?, &value.agent_id, &value.request_id, now()?)
            .await
            .map_err(status)?;
        Ok(Response::new(wire::OptionalSavedSupply {
            receipt: saved.map(|saved| wire::SavedSupply {
                supply: Some(wire_supply(saved.supply)),
                request_id: saved.saved.map(|receipt| receipt.request_id),
            }),
        }))
    }
    async fn stop(
        &self,
        request: Request<wire::OwnerStopRequest>,
    ) -> Result<Response<wire::StopReceipt>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let receipt = match actor {
            Caller::Session(token) => {
                self.stops
                    .accept(
                        token,
                        value.agent_id,
                        value.conversation_id,
                        value.request_id,
                        work(value.target)?,
                        AcceptanceTime::System,
                    )
                    .await
            }
            Caller::Local(owner, _) => {
                self.stops
                    .accept_local(
                        owner,
                        value.agent_id,
                        value.conversation_id,
                        value.request_id,
                        work(value.target)?,
                        AcceptanceTime::System,
                    )
                    .await
            }
        }
        .map_err(status)?;
        Ok(Response::new(stop_receipt(receipt)))
    }
    async fn stop_all_work(
        &self,
        request: Request<wire::OwnerAllStopRequest>,
    ) -> Result<Response<wire::OptionalStopReceipt>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let receipt = match actor {
            Caller::Session(token) => {
                self.stops
                    .accept_all(
                        token,
                        value.agent_id,
                        value.request_id,
                        AcceptanceTime::System,
                    )
                    .await
            }
            Caller::Local(owner, _) => {
                self.stops
                    .accept_local_all(
                        owner,
                        value.agent_id,
                        value.request_id,
                        AcceptanceTime::System,
                    )
                    .await
            }
        }
        .map_err(status)?;
        Ok(Response::new(wire::OptionalStopReceipt {
            receipt: receipt.map(stop_receipt),
        }))
    }
    async fn stop_result(
        &self,
        request: Request<wire::OwnerStopResultRequest>,
    ) -> Result<Response<wire::OptionalStopReceipt>, Status> {
        self.admit()?;
        let actor = self.caller(&request)?;
        let value = request.into_inner();
        let receipt = self
            .stops
            .current(
                actor.admission(),
                &value.agent_id,
                &value.conversation_id,
                &value.request_id,
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(wire::OptionalStopReceipt {
            receipt: receipt.map(stop_receipt),
        }))
    }
}

/// Standalone Desktop uses the same owner admission without opening a loopback channel.
pub async fn owners_stop_all_local(
    stops: &ConversationStopService,
    owner: &chapchoo_service::LocalOwner,
    value: wire::OwnerAllStopRequest,
) -> Result<(), Status> {
    stops
        .accept_local_all(
            owner.clone(),
            value.agent_id,
            value.request_id,
            AcceptanceTime::System,
        )
        .await
        .map_err(status)?;
    Ok(())
}
