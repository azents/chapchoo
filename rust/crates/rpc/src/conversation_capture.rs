//! Component-only captured observation transfer; no endpoint dispatches native work.
mod answers;
mod assembly;
mod authentication;
mod input;
mod models;
mod native_hooks;
mod observations;
mod setup;
mod stops;
mod task_dispatch;
mod voice_context;
mod work_sessions;
use crate::{
    ConnectorAttachmentServices,
    ingress::{actor, id},
    status::status,
};
use chapchoo_crypto::SecretDigest;
use chapchoo_domain::{
    ConversationSource, EventOccurrenceId, NativeConversationId, SnapshotId, SourcePosition,
};
use chapchoo_protocol::conversations::{
    self as wire,
    connector_attachment_pickup_server::{
        ConnectorAttachmentPickup, ConnectorAttachmentPickupServer,
    },
    connector_attachment_transfer_server::ConnectorAttachmentTransferServer,
    connector_capture_server::{ConnectorCapture, ConnectorCaptureServer},
};
use chapchoo_service::{
    ConnectorAttachmentData, ConnectorSource, ConversationDeliveryTarget, ConversationService,
    ConversationSummary, ExecutionAuthenticationService, SourceBinding,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use tonic::{Request, Response, Status};

#[derive(Debug, Clone)]
pub struct ConversationCaptureServices {
    service: Arc<ConversationService>,
    admission: Arc<AtomicBool>,
    assembly: Arc<assembly::Assembler>,
    authentication: Arc<ExecutionAuthenticationService>,
    attachments: Option<ConnectorAttachmentServices>,
    attachment_pickup: bool,
}
impl ConversationCaptureServices {
    pub fn new(
        service: Arc<ConversationService>,
        admission: Arc<AtomicBool>,
        authentication: Arc<ExecutionAuthenticationService>,
    ) -> Self {
        Self {
            service,
            admission,
            assembly: Arc::default(),
            authentication,
            attachments: None,
            attachment_pickup: false,
        }
    }
    /// Configure the companion byte plane only in compositions with an
    /// attachment store. The optional service shares Control's drain gate.
    pub fn with_attachment_data(mut self, data: ConnectorAttachmentData) -> Self {
        self.attachments = Some(ConnectorAttachmentServices::new(
            data,
            self.admission.clone(),
        ));
        self
    }
    pub fn attachment_transfer_server(
        &self,
    ) -> Option<ConnectorAttachmentTransferServer<ConnectorAttachmentServices>> {
        self.attachments
            .as_ref()
            .map(ConnectorAttachmentServices::server)
    }
    /// This does not enable device forwarding. Compose only with Connectors
    /// qualified to retain and report the originals of a proven native pickup.
    pub fn with_attachment_pickup(mut self) -> Self {
        self.attachment_pickup = true;
        self
    }
    pub fn attachment_pickup_server(
        &self,
    ) -> Option<ConnectorAttachmentPickupServer<AttachmentPickupServices>> {
        self.attachment_pickup.then(|| {
            ConnectorAttachmentPickupServer::new(AttachmentPickupServices(self.clone()))
                .max_decoding_message_size(ATTACHMENT_PICKUP_REPORT_BYTES)
                .max_encoding_message_size(64 * 1024)
        })
    }
    pub fn server(&self) -> ConnectorCaptureServer<Self> {
        ConnectorCaptureServer::new(self.clone())
            .max_decoding_message_size(64 * 1024)
            .max_encoding_message_size(64 * 1024)
    }
    fn admit(&self) -> Result<(), Status> {
        if self.admission.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(Status::unavailable("Control is draining"))
        }
    }
}
// Fewer than 586 members can fit the native admission estimate. Even with
// current worst-case distinct paths and both identity tokens, 4 MiB suffices.
pub const ATTACHMENT_PICKUP_REPORT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct AttachmentPickupServices(ConversationCaptureServices);

#[tonic::async_trait]
impl ConnectorAttachmentPickup for AttachmentPickupServices {
    async fn report_attachment_pickup(
        &self,
        request: Request<wire::AttachmentPickupReport>,
    ) -> Result<Response<wire::InputReportAcknowledgement>, Status> {
        input::report_attachment_pickup(&self.0, request).await
    }
    async fn report_attachment_insertion(
        &self,
        request: Request<wire::AttachmentInsertionReport>,
    ) -> Result<Response<wire::InputInsertionReceipt>, Status> {
        input::report_attachment_insertion(&self.0, request).await
    }
}

fn source<'a>(value: &'a wire::CaptureSource, credential: &'a SecretDigest) -> ConnectorSource<'a> {
    ConnectorSource {
        session_id: &value.session_id,
        control_id: &value.control_id,
        connection_id: &value.connection_id,
        credential,
    }
}
fn snapshot(value: String) -> Result<SnapshotId, Status> {
    SnapshotId::parse(value).map_err(|_| Status::invalid_argument("Captured snapshot is invalid"))
}
fn position(value: wire::SourcePosition) -> Result<SourcePosition, Status> {
    SourcePosition::new(
        value.ordinal,
        EventOccurrenceId::parse(value.occurrence_id)
            .map_err(|_| Status::invalid_argument("Captured occurrence is invalid"))?,
    )
    .map_err(|_| Status::invalid_argument("Captured position is invalid"))
}
fn wire_position(value: &SourcePosition) -> wire::SourcePosition {
    wire::SourcePosition {
        ordinal: value.ordinal(),
        occurrence_id: value.occurrence().as_str().into(),
    }
}
fn assembly_status(error: assembly::Error) -> Status {
    match error {
        assembly::Error::Invalid => Status::invalid_argument("Capture piece is invalid"),
        assembly::Error::Conflict => {
            Status::aborted("Capture piece conflicts with its retained transfer")
        }
        assembly::Error::Capacity => {
            Status::resource_exhausted("Capture assembly capacity is exhausted")
        }
        assembly::Error::Missing => Status::failed_precondition(
            "Capture transfer is absent; restart byte transfer from the retained source",
        ),
        assembly::Error::Unavailable => Status::unavailable("Capture assembly is unavailable"),
    }
}
fn state(value: ConversationSummary) -> wire::CaptureState {
    wire::CaptureState {
        conversation_id: value.id,
        status: match value.source {
            ConversationSource::NotStarted => wire::CaptureStatus::NotStarted,
            ConversationSource::Loading { .. } => wire::CaptureStatus::Loading,
            ConversationSource::Ready { .. } => wire::CaptureStatus::Ready,
        } as i32,
        snapshot_id: value.source.snapshot().map(|value| value.as_str().into()),
        native_session_id: value.native_session_id.map(|value| value.as_str().into()),
        position: value.source.position().map(wire_position),
    }
}
#[tonic::async_trait]
impl ConnectorCapture for ConversationCaptureServices {
    async fn reserve_work_session(
        &self,
        request: Request<wire::WorkSessionRoute>,
    ) -> Result<Response<wire::OptionalWorkSessionStart>, Status> {
        work_sessions::reserve(self, request).await
    }

    async fn begin_work_session(
        &self,
        request: Request<wire::WorkSessionGeneration>,
    ) -> Result<Response<wire::WorkSessionLaunchAdmission>, Status> {
        work_sessions::begin(self, request).await
    }

    async fn observe_work_session_start(
        &self,
        request: Request<wire::WorkSessionStarted>,
    ) -> Result<Response<()>, Status> {
        work_sessions::observe_start(self, request).await
    }
    async fn rebind_work_session(
        &self,
        request: Request<wire::WorkSessionRebind>,
    ) -> Result<Response<()>, Status> {
        work_sessions::rebind(self, request).await
    }
    async fn append_work_session_capture(
        &self,
        request: Request<wire::WorkSessionCapturePiece>,
    ) -> Result<Response<wire::CapturePieceResult>, Status> {
        work_sessions::append(self, request).await
    }
    async fn check_work_session_stop(
        &self,
        request: Request<wire::WorkSessionGeneration>,
    ) -> Result<Response<wire::WorkSessionStopStatus>, Status> {
        work_sessions::stop_status(self, request).await
    }

    async fn claim_work_instruction(
        &self,
        request: Request<wire::WorkSessionGeneration>,
    ) -> Result<Response<wire::OptionalWorkInstruction>, Status> {
        work_sessions::claim_instruction(self, request).await
    }
    async fn begin_work_instruction(
        &self,
        request: Request<wire::WorkInstructionStart>,
    ) -> Result<Response<wire::WorkSessionLaunchAdmission>, Status> {
        work_sessions::begin_instruction(self, request).await
    }
    async fn settle_work_instruction(
        &self,
        request: Request<wire::WorkInstructionSettlement>,
    ) -> Result<Response<()>, Status> {
        work_sessions::settle_instruction(self, request).await
    }
    async fn poll_work_session_request(
        &self,
        request: Request<wire::WorkSessionRequest>,
    ) -> Result<Response<wire::WorkSessionRequestAnswer>, Status> {
        work_sessions::poll_request(self, request).await
    }
    async fn accept_work_session_report(
        &self,
        request: Request<wire::WorkSessionReport>,
    ) -> Result<Response<wire::WorkSessionReportReceipt>, Status> {
        work_sessions::accept_report(self, request).await
    }
    async fn reserve_work_inbox(
        &self,
        request: Request<wire::WorkInboxReceiver>,
    ) -> Result<Response<wire::OptionalWorkInboxNotice>, Status> {
        work_sessions::reserve_inbox(self, request).await
    }
    async fn check_work_inbox(
        &self,
        request: Request<wire::WorkInboxDelivery>,
    ) -> Result<Response<wire::WorkInboxEligibility>, Status> {
        work_sessions::check_inbox(self, request).await
    }
    async fn settle_work_inbox(
        &self,
        request: Request<wire::WorkInboxSettlement>,
    ) -> Result<Response<()>, Status> {
        work_sessions::settle_inbox(self, request).await
    }
    async fn report_work_session_terminal(
        &self,
        request: Request<wire::WorkSessionEnded>,
    ) -> Result<Response<()>, Status> {
        work_sessions::end(self, request).await
    }

    async fn begin_task_review(
        &self,
        request: Request<wire::TaskDispatchRequest>,
    ) -> Result<Response<wire::OptionalTaskReview>, Status> {
        task_dispatch::begin_review(self, request).await
    }

    async fn settle_task_review(
        &self,
        request: Request<wire::TaskReviewReport>,
    ) -> Result<Response<()>, Status> {
        task_dispatch::settle_review(self, request).await
    }

    async fn begin_task_dispatch(
        &self,
        request: Request<wire::TaskDispatchRequest>,
    ) -> Result<Response<wire::OptionalTaskDispatch>, Status> {
        task_dispatch::begin(self, request).await
    }

    async fn check_task_dispatch(
        &self,
        request: Request<wire::TaskDispatchCheck>,
    ) -> Result<Response<()>, Status> {
        task_dispatch::check(self, request).await
    }

    async fn decline_task_dispatch(
        &self,
        request: Request<wire::TaskDispatchDecline>,
    ) -> Result<Response<()>, Status> {
        task_dispatch::decline(self, request).await
    }

    async fn read_project_instructions(
        &self,
        request: Request<wire::ProjectInstructionsRequest>,
    ) -> Result<Response<wire::ProjectInstructionEvidence>, Status> {
        self.admit()?;
        let credential = actor(&request)?;
        let value = request.into_inner();
        let origin = value
            .source
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Execution source is required"))?;
        let evidence = self
            .service
            .project_instructions(
                &source(origin, &credential),
                &value.agent_id,
                &value.conversation_id,
                &value.operation_id,
            )
            .await
            .map_err(status)?;
        let mut evidence = crate::project_instructions::evidence(evidence);
        evidence.task_guidance = Some(crate::project_instructions::task_guidance());
        Ok(Response::new(evidence))
    }
    async fn get_authentication_binding(
        &self,
        request: Request<wire::ExecutionAuthenticationReference>,
    ) -> Result<Response<wire::OptionalAppliedAuthentication>, Status> {
        authentication::binding(self, request).await
    }
    async fn begin_authentication(
        &self,
        request: Request<wire::BeginAuthenticationRequest>,
    ) -> Result<Response<wire::AppliedAuthentication>, Status> {
        authentication::begin(self, request).await
    }
    async fn acquire_authentication(
        &self,
        request: Request<wire::ExecutionAuthenticationReference>,
    ) -> Result<Response<wire::ExecutionAuthenticationProgress>, Status> {
        authentication::acquire(self, request).await
    }
    async fn read_authentication(
        &self,
        request: Request<wire::AuthenticationReadRequest>,
    ) -> Result<Response<wire::AuthenticationPiece>, Status> {
        authentication::read(self, request).await
    }
    async fn check_authentication(
        &self,
        request: Request<wire::AuthenticationHandoffCheck>,
    ) -> Result<Response<()>, Status> {
        authentication::check(self, request).await
    }
    async fn pull_answer(
        &self,
        request: Request<wire::AnswerChunkRequest>,
    ) -> Result<Response<wire::AnswerChunk>, Status> {
        answers::pull(self, request).await
    }
    async fn report_answer(
        &self,
        request: Request<wire::AnswerReport>,
    ) -> Result<Response<()>, Status> {
        answers::report(self, request).await
    }
    async fn check_stop(&self, request: Request<wire::StopCheck>) -> Result<Response<()>, Status> {
        stops::check(self, request).await
    }
    async fn check_call_lease(
        &self,
        request: Request<wire::ConnectorCallLeaseCheck>,
    ) -> Result<Response<wire::ConnectorCallLeaseGrant>, Status> {
        self.admit()?;
        let credential = actor(&request)?;
        let value = request.into_inner();
        let origin = value
            .source
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Call source is required"))?;
        use chapchoo_service::VoiceContextRequest;
        let context = match (
            value.startup_context_version,
            value.expected_applied_operation_id.as_deref(),
        ) {
            (0, None) => VoiceContextRequest::Validate,
            (0, Some(operation)) => VoiceContextRequest::ValidateApplied(operation),
            (1, None) => VoiceContextRequest::Prepare,
            _ => {
                return Err(Status::invalid_argument(
                    "Voice context version is unsupported",
                ));
            }
        };
        let grant = self
            .service
            .voice_execution_grant(
                &source(origin, &credential),
                &value.agent_id,
                &value.conversation_id,
                &value.call_id,
                context,
            )
            .await
            .map_err(status)?;
        let grant = wire::ConnectorCallLeaseGrant {
            target: Some(wire::NativeTarget {
                snapshot_id: grant.snapshot.as_str().into(),
                native_session_id: grant.native_session.as_str().into(),
            }),
            launch_operation_id: grant.operation_id,
            execution_id: grant.execution_id,
            authentication_id: grant.authentication_id,
            remaining_ms: grant.remaining_ms,
            startup: grant.startup.map(voice_context::compose).transpose()?,
        };
        if prost::Message::encoded_len(&grant) > 64 * 1024 {
            return Err(Status::resource_exhausted(
                "Voice context exceeds the call size limit",
            ));
        }
        Ok(Response::new(grant))
    }
    async fn report_stop(
        &self,
        request: Request<wire::StopReport>,
    ) -> Result<Response<()>, Status> {
        stops::report(self, request).await
    }
    async fn report_native(
        &self,
        request: Request<wire::NativeStateReport>,
    ) -> Result<Response<()>, Status> {
        observations::native(self, request).await
    }
    async fn report_model(
        &self,
        request: Request<wire::ModelObservationReport>,
    ) -> Result<Response<()>, Status> {
        models::observe(self, request).await
    }
    async fn reserve_model_start(
        &self,
        request: Request<wire::ModelStartRequest>,
    ) -> Result<Response<wire::ModelStartAdmission>, Status> {
        models::reserve(self, request).await
    }
    async fn settle_model_start(
        &self,
        request: Request<wire::ModelStartReport>,
    ) -> Result<Response<()>, Status> {
        models::settle(self, request).await
    }
    async fn report_native_hook(
        &self,
        request: Request<wire::NativeHookReport>,
    ) -> Result<Response<wire::NativeHookOutcome>, Status> {
        native_hooks::report(self, request).await
    }
    async fn read_goal_context(
        &self,
        request: Request<wire::GoalContextRequest>,
    ) -> Result<Response<wire::GoalContext>, Status> {
        native_hooks::restore_context(self, request).await
    }
    async fn begin_continuation(
        &self,
        request: Request<wire::ContinuationHandoff>,
    ) -> Result<Response<wire::ContinuationGrant>, Status> {
        native_hooks::begin(self, request).await
    }
    async fn close_continuation(
        &self,
        request: Request<wire::ContinuationHandoff>,
    ) -> Result<Response<()>, Status> {
        native_hooks::close(self, request).await
    }
    async fn report_request(
        &self,
        request: Request<wire::LiveRequestReport>,
    ) -> Result<Response<wire::LiveRequestObservation>, Status> {
        observations::request(self, request).await
    }
    async fn pull_input(
        &self,
        request: Request<wire::InputChunkRequest>,
    ) -> Result<Response<wire::InputChunk>, Status> {
        input::pull(self, request).await
    }
    async fn pull_staged_input(
        &self,
        request: Request<wire::StagedInputChunkRequest>,
    ) -> Result<Response<wire::InputChunk>, Status> {
        input::pull_staged(self, request).await
    }
    async fn report_input(
        &self,
        request: Request<wire::InputReport>,
    ) -> Result<Response<wire::InputReportAcknowledgement>, Status> {
        input::report(self, request).await
    }
    async fn report_input_insertion(
        &self,
        request: Request<wire::InputInsertionReport>,
    ) -> Result<Response<wire::InputInsertionReceipt>, Status> {
        input::report_insertion(self, request).await
    }
    async fn seal_input_publications(
        &self,
        request: Request<wire::InputPublicationDrain>,
    ) -> Result<Response<()>, Status> {
        self.admit()?;
        let credential = actor(&request)?;
        let value = request.into_inner();
        let source = value
            .source
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Input source is required"))?;
        let target = value
            .target
            .ok_or_else(|| Status::invalid_argument("Native target is required"))?;
        let target = ConversationDeliveryTarget {
            snapshot: snapshot(target.snapshot_id)?,
            native_session: NativeConversationId::parse(target.native_session_id)
                .map_err(|_| Status::invalid_argument("Native target is invalid"))?,
        };
        self.service
            .seal_input_publication_drain(
                &self::source(source, &credential),
                &chapchoo_service::ConversationMessageScope {
                    agent_id: &value.agent_id,
                    conversation_id: &value.conversation_id,
                },
                &value.execution_id,
                &target,
                value.settled_count,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(()))
    }
    async fn check_setup(
        &self,
        request: Request<wire::SetupCheck>,
    ) -> Result<Response<()>, Status> {
        setup::check(self, request).await
    }
    async fn report_setup(
        &self,
        request: Request<wire::SetupReport>,
    ) -> Result<Response<()>, Status> {
        setup::report(self, request).await
    }
    async fn current(
        &self,
        request: Request<wire::CurrentCaptureRequest>,
    ) -> Result<Response<wire::CurrentCaptureState>, Status> {
        self.admit()?;
        let credential = actor(&request)?;
        let value = request.into_inner();
        let origin = value
            .source
            .ok_or_else(|| Status::invalid_argument("Capture source is required"))?;
        let conversation = self
            .service
            .current_captured_source(&source(&origin, &credential))
            .await
            .map_err(status)?;
        Ok(Response::new(wire::CurrentCaptureState {
            conversation: conversation.map(state),
            attachment_upload_available: None,
        }))
    }
    async fn inspect(
        &self,
        request: Request<wire::CaptureRequest>,
    ) -> Result<Response<wire::CaptureState>, Status> {
        self.admit()?;
        let credential = actor(&request)?;
        let value = request.into_inner();
        let origin = value
            .source
            .ok_or_else(|| Status::invalid_argument("Capture source is required"))?;
        Ok(Response::new(state(
            self.service
                .captured_source(&source(&origin, &credential), &value.conversation_id)
                .await
                .map_err(status)?,
        )))
    }
    async fn bind(
        &self,
        request: Request<wire::BindCaptureRequest>,
    ) -> Result<Response<wire::CaptureState>, Status> {
        self.admit()?;
        let credential = actor(&request)?;
        let value = request.into_inner();
        let origin = value
            .source
            .ok_or_else(|| Status::invalid_argument("Capture source is required"))?;
        let binding = SourceBinding {
            conversation_id: value.conversation_id,
            expected_previous: value
                .expected_previous_snapshot_id
                .map(snapshot)
                .transpose()?,
            snapshot: snapshot(value.snapshot_id)?,
            native_session: NativeConversationId::parse(value.native_session_id)
                .map_err(|_| Status::invalid_argument("Native conversation is invalid"))?,
        };
        Ok(Response::new(state(
            self.service
                .bind_capture(&source(&origin, &credential), &binding)
                .await
                .map_err(status)?,
        )))
    }
    async fn append(
        &self,
        request: Request<wire::CapturePiece>,
    ) -> Result<Response<wire::CapturePieceResult>, Status> {
        self.admit()?;
        let credential = actor(&request)?;
        let value = request.into_inner();
        id(&value.transfer_id)?;
        let origin = value
            .source
            .ok_or_else(|| Status::invalid_argument("Capture source is required"))?;
        let snapshot = snapshot(value.snapshot_id)?;
        let position = position(
            value
                .position
                .ok_or_else(|| Status::invalid_argument("Captured position is required"))?,
        )?;
        let current = self
            .service
            .captured_source(&source(&origin, &credential), &value.conversation_id)
            .await
            .map_err(status)?;
        if current.source.snapshot() != Some(&snapshot) {
            return Err(Status::aborted("Captured source changed"));
        }
        let progress = self
            .assembly
            .append(
                assembly::EventIdentity {
                    session: origin.session_id.clone(),
                    control: origin.control_id.clone(),
                    connection: origin.connection_id.clone(),
                    conversation: value.conversation_id,
                    snapshot,
                    position,
                    transfer: value.transfer_id,
                    total: value.total_bytes,
                },
                value.offset,
                &value.content,
                Instant::now(),
            )
            .map_err(assembly_status)?;
        let outcome = match progress {
            assembly::Progress::Accepted(next_offset) => {
                wire::capture_piece_result::Outcome::Accepted(wire::PieceAccepted { next_offset })
            }
            assembly::Progress::Complete(event) => {
                // Event owns its byte/slot permits through normalization and DB
                // commit. Cancelled or partial transfer never publishes a pair.
                self.service
                    .ingest(
                        &source(&origin, &credential),
                        &event.identity.conversation,
                        &event.identity.snapshot,
                        &event.identity.position,
                        &event.bytes,
                    )
                    .await
                    .map_err(status)?;
                wire::capture_piece_result::Outcome::Published(wire::PairPublished {
                    position: Some(wire_position(&event.identity.position)),
                })
            }
        };
        Ok(Response::new(wire::CapturePieceResult {
            outcome: Some(outcome),
        }))
    }
    async fn complete(
        &self,
        request: Request<wire::CompleteCaptureRequest>,
    ) -> Result<Response<wire::CaptureState>, Status> {
        self.admit()?;
        let credential = actor(&request)?;
        let value = request.into_inner();
        let origin = value
            .source
            .ok_or_else(|| Status::invalid_argument("Capture source is required"))?;
        let snapshot = snapshot(value.snapshot_id)?;
        let boundary = value.boundary.map(position).transpose()?;
        Ok(Response::new(state(
            self.service
                .complete_capture(
                    &source(&origin, &credential),
                    &value.conversation_id,
                    &snapshot,
                    boundary.as_ref(),
                )
                .await
                .map_err(status)?,
        )))
    }
}
