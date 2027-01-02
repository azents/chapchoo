use super::*;
use chapchoo_service::{
    ConversationRequestKind, WorkRequestObservation, WorkSessionLaunchAdmission, WorkSessionRoute,
    WorkSessionTerminal,
};

fn read_origin(route: &wire::WorkSessionRoute) -> Result<&wire::CaptureSource, Status> {
    route
        .source
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Work session source is required"))
}

fn scope<'a>(
    route: &'a wire::WorkSessionRoute,
    source: &'a ConnectorSource<'a>,
) -> WorkSessionRoute<'a> {
    WorkSessionRoute {
        source,
        agent_id: &route.agent_id,
        main_conversation_id: &route.main_conversation_id,
    }
}

fn generation_route(
    generation: &wire::WorkSessionGeneration,
) -> Result<&wire::WorkSessionRoute, Status> {
    generation
        .route
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Work session route is required"))
}

pub(super) async fn reserve(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkSessionRoute>,
) -> Result<Response<wire::OptionalWorkSessionStart>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let route = request.into_inner();
    let authenticated = source(read_origin(&route)?, &credential);
    let reserved = control
        .service
        .reserve_work_session(scope(&route, &authenticated))
        .await
        .map_err(status)?;
    Ok(Response::new(wire::OptionalWorkSessionStart {
        reservation: reserved.map(|reservation| {
            let (resume_target, resume_position) = match reservation.resume {
                Some((target, position)) => (
                    Some(wire::NativeTarget {
                        snapshot_id: target.snapshot.as_str().to_owned(),
                        native_session_id: target.native_session.as_str().to_owned(),
                    }),
                    position.as_ref().map(wire_position),
                ),
                None => (None, None),
            };
            wire::WorkSessionStart {
                session_id: reservation.id,
                generation_id: reservation.generation,
                task_id: reservation.task_id,
                title: reservation.title,
                goal: reservation.goal,
                handover: reservation.handover,
                requested_directory: reservation.requested_directory,
                resume_target,
                resume_position,
            }
        }),
    }))
}

pub(super) async fn begin(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkSessionGeneration>,
) -> Result<Response<wire::WorkSessionLaunchAdmission>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let generation = request.into_inner();
    let route = generation_route(&generation)?;
    let authenticated = source(read_origin(route)?, &credential);
    let result = control
        .service
        .begin_work_session(scope(route, &authenticated), &generation.generation_id)
        .await
        .map_err(status)?;
    Ok(Response::new(wire::WorkSessionLaunchAdmission {
        launch_granted: result == WorkSessionLaunchAdmission::Granted,
    }))
}

pub(super) async fn observe_start(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkSessionStarted>,
) -> Result<Response<()>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let report = request.into_inner();
    let generation = report
        .generation
        .ok_or_else(|| Status::invalid_argument("Work session generation is required"))?;
    let route = generation_route(&generation)?;
    let authenticated = source(read_origin(route)?, &credential);
    let target = report
        .target
        .ok_or_else(|| Status::invalid_argument("Native work session target is required"))?;
    let thread = NativeConversationId::parse(target.native_session_id)
        .map_err(|_| Status::invalid_argument("Native work session ID is invalid"))?;
    let captured = snapshot(target.snapshot_id)?;
    control
        .service
        .observe_work_session_start(
            scope(route, &authenticated),
            &generation.generation_id,
            &thread,
            &captured,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(()))
}

pub(super) async fn rebind(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkSessionRebind>,
) -> Result<Response<()>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let rebind = request.into_inner();
    let running = rebind
        .running
        .ok_or_else(|| Status::invalid_argument("Running work session is required"))?;
    let generation = running
        .generation
        .ok_or_else(|| Status::invalid_argument("Work session generation is required"))?;
    let route = generation_route(&generation)?;
    let authenticated = source(read_origin(route)?, &credential);
    let target = running
        .target
        .ok_or_else(|| Status::invalid_argument("Native work session target is required"))?;
    let thread = NativeConversationId::parse(target.native_session_id)
        .map_err(|_| Status::invalid_argument("Native work session ID is invalid"))?;
    let captured = snapshot(target.snapshot_id)?;
    control
        .service
        .rebind_work_session(
            scope(route, &authenticated),
            &generation.generation_id,
            &rebind.previous_connection_id,
            &thread,
            &captured,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(()))
}

pub(super) async fn end(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkSessionEnded>,
) -> Result<Response<()>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let report = request.into_inner();
    let generation = report
        .generation
        .ok_or_else(|| Status::invalid_argument("Work session generation is required"))?;
    let route = generation_route(&generation)?;
    let authenticated = source(read_origin(route)?, &credential);
    let outcome = match wire::WorkSessionTerminal::try_from(report.outcome) {
        Ok(wire::WorkSessionTerminal::Finished) => WorkSessionTerminal::Finished,
        Ok(wire::WorkSessionTerminal::Failed) => WorkSessionTerminal::Failed,
        Ok(wire::WorkSessionTerminal::Uncertain) => WorkSessionTerminal::Uncertain,
        Ok(wire::WorkSessionTerminal::Stopped) => WorkSessionTerminal::Stopped,
        Ok(wire::WorkSessionTerminal::Interrupted) => WorkSessionTerminal::Interrupted,
        _ => return Err(Status::invalid_argument("Work session outcome is required")),
    };
    let scope = scope(route, &authenticated);
    if let Some(connection) = report.unopened_connection_id {
        control
            .service
            .abandon_work_session_launch(scope, &generation.generation_id, &connection, outcome)
            .await
            .map_err(status)?;
    } else {
        control
            .service
            .record_work_session_terminal(scope, &generation.generation_id, outcome)
            .await
            .map_err(status)?;
    }
    Ok(Response::new(()))
}

pub(super) async fn stop_status(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkSessionGeneration>,
) -> Result<Response<wire::WorkSessionStopStatus>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let generation = request.into_inner();
    let route = generation_route(&generation)?;
    let authenticated = source(read_origin(route)?, &credential);
    let requested = control
        .service
        .work_session_stop_requested(scope(route, &authenticated), &generation.generation_id)
        .await
        .map_err(status)?;
    Ok(Response::new(wire::WorkSessionStopStatus { requested }))
}

pub(super) async fn poll_request(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkSessionRequest>,
) -> Result<Response<wire::WorkSessionRequestAnswer>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    id(&value.responder_token)?;
    let generation = value
        .generation
        .ok_or_else(|| Status::invalid_argument("Work session generation is required"))?;
    let route = generation_route(&generation)?;
    let authenticated = source(read_origin(route)?, &credential);
    let route = scope(route, &authenticated);
    if !value.open {
        control
            .service
            .close_work_request(route, &generation.generation_id, &value.responder_token)
            .await
            .map_err(status)?;
        return Ok(Response::new(wire::WorkSessionRequestAnswer {
            answer: None,
        }));
    }
    let occurrence = position(
        value
            .position
            .ok_or_else(|| Status::invalid_argument("Native request position is required"))?,
    )?;
    let kind = match wire::RequestKind::try_from(value.kind) {
        Ok(wire::RequestKind::Permission) => ConversationRequestKind::Permission,
        Ok(wire::RequestKind::Form) => ConversationRequestKind::Form,
        _ => {
            return Err(Status::invalid_argument(
                "Original request kind is required",
            ));
        }
    };
    let answer = control
        .service
        .poll_work_request(
            route,
            &generation.generation_id,
            &WorkRequestObservation {
                responder: &value.responder_token,
                occurrence: &occurrence,
                kind,
                question: &value.original_question,
                remaining_ms: value.permission_remaining_ms,
            },
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::WorkSessionRequestAnswer { answer }))
}

pub(super) async fn accept_report(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkSessionReport>,
) -> Result<Response<wire::WorkSessionReportReceipt>, Status> {
    use chapchoo_service::{WorkReport, WorkReportKind};
    control.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    let generation = value
        .generation
        .ok_or_else(|| Status::invalid_argument("Work session generation is required"))?;
    let route = generation_route(&generation)?;
    let authenticated = source(read_origin(route)?, &credential);
    let event = EventOccurrenceId::parse(value.source_event_id)
        .map_err(|_| Status::invalid_argument("Native report identity is invalid"))?;
    let body = chapchoo_domain::ConversationText::parse(value.body)
        .map_err(|_| Status::invalid_argument("Work session report is invalid"))?;
    let kind = match wire::WorkSessionReportKind::try_from(value.kind) {
        Ok(wire::WorkSessionReportKind::Progress) => WorkReportKind::Progress,
        Ok(wire::WorkSessionReportKind::Question) => WorkReportKind::Question,
        Ok(wire::WorkSessionReportKind::Result) => WorkReportKind::Result,
        Ok(wire::WorkSessionReportKind::Failure) => WorkReportKind::Failure,
        _ => {
            return Err(Status::invalid_argument(
                "Work session report kind is required",
            ));
        }
    };
    let inbox_id = control
        .service
        .accept_work_report(
            scope(route, &authenticated),
            &generation.generation_id,
            &WorkReport {
                event: &event,
                kind,
                body: &body,
            },
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::WorkSessionReportReceipt { inbox_id }))
}

pub(super) async fn append(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkSessionCapturePiece>,
) -> Result<Response<wire::CapturePieceResult>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    id(&value.transfer_id)?;
    let generation = value
        .generation
        .ok_or_else(|| Status::invalid_argument("Work session generation is required"))?;
    let route = generation_route(&generation)?;
    let origin = read_origin(route)?;
    let authenticated = source(origin, &credential);
    let route = scope(route, &authenticated);
    let snapshot = snapshot(value.snapshot_id)?;
    let position = position(
        value
            .position
            .ok_or_else(|| Status::invalid_argument("Captured position is required"))?,
    )?;
    let native = control
        .service
        .work_session_source(route, &generation.generation_id, &snapshot)
        .await
        .map_err(status)?;
    let progress = control
        .assembly
        .append(
            assembly::EventIdentity {
                session: origin.session_id.clone(),
                control: origin.control_id.clone(),
                connection: origin.connection_id.clone(),
                conversation: generation.generation_id.clone(),
                snapshot,
                position,
                transfer: value.transfer_id,
                total: value.total_bytes,
            },
            value.offset,
            &value.content,
            Instant::now(),
        )
        .map_err(super::assembly_status)?;
    let outcome = match progress {
        assembly::Progress::Accepted(next_offset) => {
            wire::capture_piece_result::Outcome::Accepted(wire::PieceAccepted { next_offset })
        }
        assembly::Progress::Complete(event) => {
            control
                .service
                .ingest_work_session_capture(
                    route,
                    &event.identity.conversation,
                    &event.identity.snapshot,
                    &native,
                    &event.identity.position,
                    event.bytes,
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

fn receiver(
    value: &wire::WorkInboxReceiver,
) -> Result<(&wire::WorkSessionRoute, ConversationDeliveryTarget), Status> {
    let route = value
        .route
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Main inbox route is required"))?;
    let raw = value
        .target
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Main inbox native target is required"))?;
    let target = ConversationDeliveryTarget {
        snapshot: snapshot(raw.snapshot_id.clone())?,
        native_session: NativeConversationId::parse(raw.native_session_id.clone())
            .map_err(|_| Status::invalid_argument("Main inbox thread is invalid"))?,
    };
    Ok((route, target))
}

pub(super) async fn reserve_inbox(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkInboxReceiver>,
) -> Result<Response<wire::OptionalWorkInboxNotice>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    let (route, target) = receiver(&value)?;
    let authenticated = source(read_origin(route)?, &credential);
    let notice = control
        .service
        .reserve_work_inbox(scope(route, &authenticated), &target)
        .await
        .map_err(status)?;
    Ok(Response::new(wire::OptionalWorkInboxNotice {
        notice: notice.map(|notice| wire::WorkInboxNotice {
            id: notice.id,
            attempt: notice.attempt,
            task_id: notice.task_id,
            session_id: notice.session_id,
            title: notice.title,
            kind: notice.kind,
            body: notice.body.as_str().to_owned(),
        }),
    }))
}

pub(super) async fn check_inbox(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkInboxDelivery>,
) -> Result<Response<wire::WorkInboxEligibility>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    let (route, target) = receiver(
        value
            .receiver
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Inbox receiver is required"))?,
    )?;
    let authenticated = source(read_origin(route)?, &credential);
    let allowed = control
        .service
        .check_work_inbox(
            scope(route, &authenticated),
            &target,
            &value.id,
            &value.attempt,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::WorkInboxEligibility { allowed }))
}

pub(super) async fn settle_inbox(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkInboxSettlement>,
) -> Result<Response<()>, Status> {
    use chapchoo_service::WorkInboxOutcome;
    control.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    let delivery = value
        .delivery
        .ok_or_else(|| Status::invalid_argument("Main inbox delivery is required"))?;
    let (route, target) = receiver(
        delivery
            .receiver
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Inbox receiver is required"))?,
    )?;
    let authenticated = source(read_origin(route)?, &credential);
    let outcome = match wire::WorkInboxOutcome::try_from(value.outcome) {
        Ok(wire::WorkInboxOutcome::Inserted) => WorkInboxOutcome::Inserted,
        Ok(wire::WorkInboxOutcome::HeldBeforeInsertion) => WorkInboxOutcome::HeldBeforeInsertion,
        Ok(wire::WorkInboxOutcome::Uncertain) => WorkInboxOutcome::Uncertain,
        _ => return Err(Status::invalid_argument("Main inbox outcome is required")),
    };
    control
        .service
        .settle_work_inbox(
            scope(route, &authenticated),
            &target,
            &delivery.id,
            &delivery.attempt,
            outcome,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(()))
}

pub(super) async fn claim_instruction(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkSessionGeneration>,
) -> Result<Response<wire::OptionalWorkInstruction>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let generation = request.into_inner();
    let route = generation_route(&generation)?;
    let authenticated = source(read_origin(route)?, &credential);
    let instruction = control
        .service
        .claim_work_instruction(scope(route, &authenticated), &generation.generation_id)
        .await
        .map_err(status)?;
    Ok(Response::new(wire::OptionalWorkInstruction {
        instruction: instruction.map(|instruction| wire::WorkInstruction {
            id: instruction.id,
            text: instruction.text.as_str().to_owned(),
            author_is_owner: instruction.author_is_owner,
        }),
    }))
}

pub(super) async fn begin_instruction(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkInstructionStart>,
) -> Result<Response<wire::WorkSessionLaunchAdmission>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    let generation = value
        .generation
        .ok_or_else(|| Status::invalid_argument("Work instruction generation is required"))?;
    let route = generation_route(&generation)?;
    let authenticated = source(read_origin(route)?, &credential);
    let launch_granted = control
        .service
        .begin_work_instruction(
            scope(route, &authenticated),
            &generation.generation_id,
            &value.instruction_id,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::WorkSessionLaunchAdmission {
        launch_granted,
    }))
}

pub(super) async fn settle_instruction(
    control: &ConversationCaptureServices,
    request: Request<wire::WorkInstructionSettlement>,
) -> Result<Response<()>, Status> {
    use chapchoo_service::WorkInboxOutcome;
    control.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    let generation = value
        .generation
        .ok_or_else(|| Status::invalid_argument("Work instruction generation is required"))?;
    let route = generation_route(&generation)?;
    let authenticated = source(read_origin(route)?, &credential);
    let outcome = match wire::WorkInboxOutcome::try_from(value.outcome) {
        Ok(wire::WorkInboxOutcome::Inserted) => WorkInboxOutcome::Inserted,
        Ok(wire::WorkInboxOutcome::HeldBeforeInsertion) => WorkInboxOutcome::HeldBeforeInsertion,
        Ok(wire::WorkInboxOutcome::Uncertain) => WorkInboxOutcome::Uncertain,
        _ => {
            return Err(Status::invalid_argument(
                "Work instruction outcome is required",
            ));
        }
    };
    control
        .service
        .settle_work_instruction(
            scope(route, &authenticated),
            &generation.generation_id,
            &value.instruction_id,
            outcome,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(()))
}
