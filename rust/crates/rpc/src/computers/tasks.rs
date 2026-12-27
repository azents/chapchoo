//! Typed Client projections for private Agent responsibilities.

use super::*;
use chapchoo_service::{AgentTaskCommand, AgentTaskMutation, AgentTaskState, AgentTaskSummary};

const DEFAULT_LIMIT: u32 = 30;
const MAX_LIMIT: u32 = 50;
const DOCUMENT_CHUNK_BYTES: usize = 32 * 1024;

pub(super) async fn list(
    service: &ComputersService,
    request: Request<wire::AgentTaskPageRequest>,
) -> Result<Response<wire::AgentTaskPage>, Status> {
    let actor = input::actor(&request)?;
    let value = request.into_inner();
    let limit = match value.limit {
        0 => DEFAULT_LIMIT,
        n if n <= MAX_LIMIT => n,
        _ => return Err(Status::invalid_argument("Task page limit is too large")),
    };
    let page = service
        .agent_tasks(
            &actor,
            &value.agent_id,
            value.before.as_deref(),
            i64::from(limit),
            AcceptanceTime::System,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::AgentTaskPage {
        tasks: page.tasks.into_iter().map(summary).collect(),
        next_cursor: page.next_cursor,
    }))
}

pub(super) async fn detail(
    service: &ComputersService,
    request: Request<wire::AgentTaskRequest>,
) -> Result<Response<wire::AgentTaskDetail>, Status> {
    let actor = input::actor(&request)?;
    let value = request.into_inner();
    let task = service
        .agent_task(
            &actor,
            &value.agent_id,
            &value.task_id,
            AcceptanceTime::System,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::AgentTaskDetail {
        summary: Some(summary(task.summary)),
        instruction: task.content.instruction,
        has_working_document: task.content.working_document.is_some(),
        has_handover: task.content.handover.is_some(),
        observation_until_ms: task.content.observation_until_ms,
    }))
}

pub(super) async fn read_document(
    service: &ComputersService,
    request: Request<wire::AgentTaskDocumentRequest>,
) -> Result<Response<wire::AgentTaskDocumentChunk>, Status> {
    let actor = input::actor(&request)?;
    let value = request.into_inner();
    let scope = value
        .task
        .ok_or_else(|| Status::invalid_argument("Task is required"))?;
    let task = service
        .agent_task(
            &actor,
            &scope.agent_id,
            &scope.task_id,
            AcceptanceTime::System,
        )
        .await
        .map_err(status)?;
    if task.summary.revision != value.expected_revision {
        return Err(Status::aborted("Task has changed"));
    }
    let content = match wire::AgentTaskDocumentField::try_from(value.field) {
        Ok(wire::AgentTaskDocumentField::WorkingDocument) => task.content.working_document,
        Ok(wire::AgentTaskDocumentField::Handover) => task.content.handover,
        _ => return Err(Status::invalid_argument("Task document field is invalid")),
    }
    .ok_or_else(|| Status::not_found("Task document is absent"))?;
    let offset = usize::try_from(value.offset)
        .map_err(|_| Status::invalid_argument("Invalid document offset"))?;
    let left = content
        .as_bytes()
        .get(offset..)
        .ok_or_else(|| Status::invalid_argument("Invalid document offset"))?;
    Ok(Response::new(wire::AgentTaskDocumentChunk {
        total_bytes: u32::try_from(content.len())
            .map_err(|_| Status::internal("Invalid document size"))?,
        bytes: left[..left.len().min(DOCUMENT_CHUNK_BYTES)].to_vec(),
    }))
}

pub(super) async fn change(
    service: &ComputersService,
    request: Request<wire::AgentTaskChange>,
) -> Result<Response<wire::AgentTaskChangeReceipt>, Status> {
    let actor = input::actor(&request)?;
    let value = request.into_inner();
    let scope = value
        .task
        .ok_or_else(|| Status::invalid_argument("Task is required"))?;
    use wire::agent_task_change::Action;
    let mutation = match value
        .action
        .ok_or_else(|| Status::invalid_argument("Task action is required"))?
    {
        Action::Pause(pause) => AgentTaskMutation::Pause {
            resume_at_ms: pause.resume_at_ms,
        },
        Action::Resume(()) => AgentTaskMutation::Resume,
        Action::Complete(()) => AgentTaskMutation::Complete,
        Action::Reopen(()) => AgentTaskMutation::Reopen,
        Action::ConfirmDelete(()) => AgentTaskMutation::ConfirmDelete,
    };
    let result = service
        .change_agent_task(
            &actor,
            &scope.agent_id,
            &value.request_id,
            AgentTaskCommand::Change {
                task_id: scope.task_id,
                expected_revision: value.expected_revision,
                mutation,
            },
            AcceptanceTime::System,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::AgentTaskChangeReceipt {
        task_id: result.task_id,
        revision: result.revision,
        deleted: result.deleted,
    }))
}

fn summary(value: AgentTaskSummary) -> wire::AgentTaskSummary {
    let (state, resume_at) = match value.state {
        AgentTaskState::Active => (wire::AgentTaskState::Active, None),
        AgentTaskState::Paused { resume_at_ms } => (wire::AgentTaskState::Paused, resume_at_ms),
        AgentTaskState::Completed => (wire::AgentTaskState::Completed, None),
    };
    wire::AgentTaskSummary {
        task_id: value.id,
        title: value.title,
        revision: value.revision,
        state: state as i32,
        resume_at_ms: resume_at,
        due_at_ms: value.due_at_ms,
        changed_at_ms: value.changed_at_ms,
    }
}
