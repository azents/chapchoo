use super::*;
use chapchoo_service::{
    AgentNotificationState, ConversationMessageScope, NotificationStateFilter, ReadPositionAdvance,
    ReceiptPosition,
};

fn wire_position(position: ReceiptPosition) -> wire::ReceiptPosition {
    wire::ReceiptPosition {
        receipt_id: position.receipt_id,
        order: position.order,
    }
}

fn domain_position(position: wire::ReceiptPosition) -> ReceiptPosition {
    ReceiptPosition {
        receipt_id: position.receipt_id,
        order: position.order,
    }
}

fn wire_state(state: AgentNotificationState) -> wire::AgentNotificationState {
    wire::AgentNotificationState {
        agent_id: state.agent_id,
        conversation_id: state.conversation_id,
        read_through: state.read_through,
        first_unread: state.first_unread.map(wire_position),
        unread_count: state.unread_count,
        muted: state.muted,
    }
}

pub(super) async fn read(
    services: &ConversationServices,
    request: Request<wire::NotificationStateRequest>,
) -> Result<Response<wire::NotificationStatePage>, Status> {
    services.admit()?;
    let caller = services.caller(&request)?;
    let request = request.into_inner();
    let page = services
        .conversation
        .notification_state(
            caller.admission(),
            NotificationStateFilter {
                team_id: request.team_id.as_deref(),
                agent_id: request.agent_id.as_deref(),
                after_agent_id: request.after_agent_id.as_deref(),
                limit: request.limit,
            },
            now()?,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::NotificationStatePage {
        agents: page.agents.into_iter().map(wire_state).collect(),
        next_agent_id: page.next_agent_id,
        unread_total: page.unread_total,
    }))
}

pub(super) async fn advance(
    services: &ConversationServices,
    request: Request<wire::AdvanceReadPositionRequest>,
) -> Result<Response<wire::AgentNotificationState>, Status> {
    services.admit()?;
    let caller = services.caller(&request)?;
    let request = request.into_inner();
    let scope = request
        .scope
        .ok_or_else(|| Status::invalid_argument("Message scope is required"))?;
    let through = request.through.map(domain_position);
    let visible = request
        .visible
        .map(|range| {
            range
                .first
                .zip(range.last)
                .map(|(first, last)| (domain_position(first), domain_position(last)))
                .ok_or_else(|| Status::invalid_argument("Visible range requires both receipts"))
        })
        .transpose()?;
    let state = services
        .conversation
        .advance_read_position(
            caller.admission(),
            ReadPositionAdvance {
                scope: ConversationMessageScope {
                    agent_id: &scope.agent_id,
                    conversation_id: &scope.conversation_id,
                },
                through: through.as_ref(),
                visible: visible.as_ref().map(|(first, last)| (first, last)),
            },
            now()?,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire_state(state)))
}

pub(super) async fn mute(
    services: &ConversationServices,
    request: Request<wire::SetAgentMuteRequest>,
) -> Result<Response<wire::AgentNotificationState>, Status> {
    services.admit()?;
    let caller = services.caller(&request)?;
    let request = request.into_inner();
    let state = services
        .conversation
        .set_agent_mute(caller.admission(), &request.agent_id, request.muted, now()?)
        .await
        .map_err(status)?;
    Ok(Response::new(wire_state(state)))
}
