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
        reservation: reserved.map(|reservation| wire::WorkSessionStart {
            session_id: reservation.id,
            generation_id: reservation.generation,
            task_id: reservation.task_id,
            title: reservation.title,
            goal: reservation.goal,
            handover: reservation.handover,
            requested_directory: reservation.requested_directory,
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
        _ => return Err(Status::invalid_argument("Work session outcome is required")),
    };
    control
        .service
        .record_work_session_terminal(
            scope(route, &authenticated),
            &generation.generation_id,
            outcome,
        )
        .await
        .map_err(status)?;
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
