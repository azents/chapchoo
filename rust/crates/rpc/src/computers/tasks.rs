//! Typed Client projections for private Agent responsibilities.

use super::*;
use chapchoo_service::OwnerAdmission;
use chapchoo_service::{AgentTaskCommand, AgentTaskMutation, AgentTaskState, AgentTaskSummary};

const DEFAULT_LIMIT: u32 = 30;
const MAX_LIMIT: u32 = 50;
const DOCUMENT_CHUNK_BYTES: usize = 32 * 1024;

async fn list(
    service: &ComputersService,
    actor: OwnerAdmission<'_>,
    value: wire::AgentTaskPageRequest,
) -> Result<Response<wire::AgentTaskPage>, Status> {
    let limit = match value.limit {
        0 => DEFAULT_LIMIT,
        n if n <= MAX_LIMIT => n,
        _ => return Err(Status::invalid_argument("Task page limit is too large")),
    };
    let page = service
        .agent_tasks(
            actor,
            &value.agent_id,
            value.before.as_deref(),
            i64::from(limit),
            AcceptanceTime::System,
        )
        .await
        .map_err(status)?;
    let attention = if value.before.is_none() {
        match service
            .agent_task_attention(actor, &value.agent_id, AcceptanceTime::System)
            .await
            .map_err(status)?
        {
            Some(chapchoo_service::TaskOwnerAttention::Approval) => {
                wire::AgentTaskAttention::Approval
            }
            Some(chapchoo_service::TaskOwnerAttention::Connection) => {
                wire::AgentTaskAttention::Connection
            }
            None => wire::AgentTaskAttention::Unspecified,
        }
    } else {
        wire::AgentTaskAttention::Unspecified
    };
    Ok(Response::new(wire::AgentTaskPage {
        tasks: page.tasks.into_iter().map(summary).collect(),
        next_cursor: page.next_cursor,
        attention: attention.into(),
        open_count: page.open_count,
        completed_count: page.completed_count,
    }))
}

async fn detail(
    service: &ComputersService,
    actor: OwnerAdmission<'_>,
    value: wire::AgentTaskRequest,
) -> Result<Response<wire::AgentTaskDetail>, Status> {
    let task = service
        .agent_task(
            actor,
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

async fn read_document(
    service: &ComputersService,
    actor: OwnerAdmission<'_>,
    value: wire::AgentTaskDocumentRequest,
) -> Result<Response<wire::AgentTaskDocumentChunk>, Status> {
    let scope = value
        .task
        .ok_or_else(|| Status::invalid_argument("Task is required"))?;
    let task = service
        .agent_task(
            actor,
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

async fn change(
    service: &ComputersService,
    actor: OwnerAdmission<'_>,
    value: wire::AgentTaskChange,
) -> Result<Response<wire::AgentTaskChangeReceipt>, Status> {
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
            actor,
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
        summary: value.summary,
        completed_at_ms: value.completed_at_ms,
        last_checked_at_ms: value.last_checked_at_ms,
        next_at_ms: value.next_at_ms,
        running: value.running,
    }
}

async fn activity(
    service: &ComputersService,
    actor: OwnerAdmission<'_>,
    value: wire::AgentTaskActivityRequest,
) -> Result<Response<wire::AgentTaskActivity>, Status> {
    use chapchoo_service::{
        TaskExecutionCause as Cause, TaskExecutionState as State, TaskOwnerScope, TaskReviewOutcome,
    };
    let limit = match value.limit {
        0 => 5,
        limit @ 1..=5 => limit,
        _ => {
            return Err(Status::invalid_argument(
                "Task activity page limit is too large",
            ));
        }
    };
    let scope = value
        .task
        .ok_or_else(|| Status::invalid_argument("Task is required"))?;
    let page = service
        .agent_task_activity(
            actor,
            &TaskOwnerScope {
                agent_id: &scope.agent_id,
                task_id: &scope.task_id,
            },
            value.before.as_deref(),
            i64::from(limit),
            AcceptanceTime::System,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::AgentTaskActivity {
        schedules: page.schedules.into_iter().map(schedule).collect(),
        executions: page
            .executions
            .into_iter()
            .map(|run| {
                let state = match run.state {
                    State::Queued => wire::AgentTaskExecutionState::Queued,
                    State::Running => wire::AgentTaskExecutionState::Running,
                    State::Succeeded => wire::AgentTaskExecutionState::Succeeded,
                    State::Failed => wire::AgentTaskExecutionState::Failed,
                    State::Cancelled => wire::AgentTaskExecutionState::Cancelled,
                    State::Skipped => wire::AgentTaskExecutionState::Skipped,
                };
                let cause = match run.cause {
                    Cause::Schedule => wire::AgentTaskExecutionCause::Schedule,
                    Cause::Manual => wire::AgentTaskExecutionCause::Manual,
                    Cause::Review => wire::AgentTaskExecutionCause::Review,
                    Cause::Event => wire::AgentTaskExecutionCause::Event,
                };
                wire::AgentTaskExecution {
                    run_id: run.id,
                    state: state as i32,
                    cause: cause as i32,
                    due_at_ms: run.due_at,
                    admitted_at_ms: run.admitted_at,
                    finished_at_ms: run.finished_at,
                    evidence: run.evidence,
                    report_message_id: run.report_message_id,
                }
            })
            .collect(),
        next_cursor: page.next_cursor,
        can_run_once: page.can_run_once,
        conversation_id: page.conversation_id,
        last_checked_at_ms: page.last_checked_at,
        review: page.review.map(|review| wire::AgentTaskReviewSummary {
            reviewed_at_ms: review.at,
            outcome: (match review.outcome {
                TaskReviewOutcome::Selected => wire::AgentTaskReviewOutcome::Selected,
                TaskReviewOutcome::Wait => wire::AgentTaskReviewOutcome::Wait,
                TaskReviewOutcome::Failed => wire::AgentTaskReviewOutcome::Failed,
            }) as i32,
        }),
    }))
}

fn schedule(value: chapchoo_service::TaskScheduleSummary) -> wire::AgentTaskSchedule {
    use chapchoo_domain::TaskRecurrence;
    use wire::AgentTaskRecurrence as Recurrence;
    let (recurrence, seconds) = match value.definition.recurrence {
        TaskRecurrence::Once => (Recurrence::Once, None),
        TaskRecurrence::ElapsedSeconds(seconds) => (Recurrence::ElapsedSeconds, Some(seconds)),
        TaskRecurrence::Daily => (Recurrence::Daily, None),
        TaskRecurrence::Weekdays => (Recurrence::Weekdays, None),
        TaskRecurrence::Weekly => (Recurrence::Weekly, None),
        TaskRecurrence::Monthly => (Recurrence::Monthly, None),
        TaskRecurrence::LastDayOfMonth => (Recurrence::LastDayOfMonth, None),
    };
    wire::AgentTaskSchedule {
        schedule_id: value.id,
        title: value.definition.title,
        time_zone: value.definition.time_zone,
        recurrence: recurrence as i32,
        elapsed_seconds: seconds,
        next_at_ms: value.next_at,
        pending_at_ms: value.pending_at,
        calendar_needs_resolution: value.calendar_needs_resolution,
        fixed_reminder: matches!(
            value.definition.purpose,
            chapchoo_service::AgentTaskSchedulePurpose::FixedReminder { .. }
        ),
    }
}

async fn execution(
    service: &ComputersService,
    actor: OwnerAdmission<'_>,
    value: wire::AgentTaskExecutionCommand,
) -> Result<Response<wire::AgentTaskExecutionReceipt>, Status> {
    use chapchoo_service::{TaskExecutionAction, TaskOwnerScope};
    use wire::agent_task_execution_command::Action;
    let scope = value
        .task
        .ok_or_else(|| Status::invalid_argument("Task is required"))?;
    let action = value
        .action
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Execution action is required"))?;
    let action = match action {
        Action::RunOnceRevision(revision) => TaskExecutionAction::RunOnce {
            revision: *revision,
        },
        Action::StopRunId(run_id) => TaskExecutionAction::Stop { run_id },
    };
    let run_id = service
        .control_task_execution(
            actor,
            &TaskOwnerScope {
                agent_id: &scope.agent_id,
                task_id: &scope.task_id,
            },
            &value.request_id,
            action,
            AcceptanceTime::System,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::AgentTaskExecutionReceipt { run_id }))
}

/// The same task adapter serves authenticated Client sessions and the local owner.
pub struct TaskClient<'a> {
    service: &'a ComputersService,
    actor: OwnerAdmission<'a>,
}

impl std::fmt::Debug for TaskClient<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("TaskClient([REDACTED])")
    }
}

impl<'a> TaskClient<'a> {
    pub fn new(service: &'a ComputersService, actor: OwnerAdmission<'a>) -> Self {
        Self { service, actor }
    }

    pub async fn list_tasks(
        &self,
        request: Request<wire::AgentTaskPageRequest>,
    ) -> Result<Response<wire::AgentTaskPage>, Status> {
        list(self.service, self.actor, request.into_inner()).await
    }

    pub async fn get_task(
        &self,
        request: Request<wire::AgentTaskRequest>,
    ) -> Result<Response<wire::AgentTaskDetail>, Status> {
        detail(self.service, self.actor, request.into_inner()).await
    }

    pub async fn read_task_document(
        &self,
        request: Request<wire::AgentTaskDocumentRequest>,
    ) -> Result<Response<wire::AgentTaskDocumentChunk>, Status> {
        read_document(self.service, self.actor, request.into_inner()).await
    }

    pub async fn task_activity(
        &self,
        request: Request<wire::AgentTaskActivityRequest>,
    ) -> Result<Response<wire::AgentTaskActivity>, Status> {
        activity(self.service, self.actor, request.into_inner()).await
    }

    pub async fn control_task_execution(
        &self,
        request: Request<wire::AgentTaskExecutionCommand>,
    ) -> Result<Response<wire::AgentTaskExecutionReceipt>, Status> {
        execution(self.service, self.actor, request.into_inner()).await
    }

    pub async fn change_task(
        &self,
        request: Request<wire::AgentTaskChange>,
    ) -> Result<Response<wire::AgentTaskChangeReceipt>, Status> {
        change(self.service, self.actor, request.into_inner()).await
    }
}
