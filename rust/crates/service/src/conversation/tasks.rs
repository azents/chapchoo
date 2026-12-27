//! Typed task management by the current working Agent.

use super::*;
use crate::{ConversationMessageScope, MAX_TOOL_PAYLOAD, server_tools::ServerToolValidation};
use chapchoo_persistence::{
    AgentTaskAuthority, AgentTaskCommand, AgentTaskContent, AgentTaskMutation,
    AgentTaskScheduleDefinition, TaskResultBatch, TaskResultInput,
};
use serde::Deserialize;
use serde_json::{Value, json};

const PAGE_SIZE: i64 = 10;
const PAGE_SIZE_USIZE: usize = 10;
const CHUNK_BYTES: usize = 4096;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    before: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Section {
    Instruction,
    WorkingDocument,
    Handover,
    Schedules,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    task_id: String,
    section: Section,
    offset: usize,
    revision: Option<i64>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Save {
    Create {
        request_id: String,
        content: AgentTaskContent,
    },
    Replace {
        request_id: String,
        task_id: String,
        revision: i64,
        content: AgentTaskContent,
    },
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Pause {
        request_id: String,
        task_id: String,
        revision: i64,
        resume_at_ms: Option<i64>,
    },
    Resume {
        request_id: String,
        task_id: String,
        revision: i64,
    },
    Complete {
        request_id: String,
        task_id: String,
        revision: i64,
    },
    Reopen {
        request_id: String,
        task_id: String,
        revision: i64,
    },
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Schedule {
    Create {
        request_id: String,
        task_id: String,
        revision: i64,
        schedule: AgentTaskScheduleDefinition,
    },
    MoveOccurrence {
        request_id: String,
        task_id: String,
        revision: i64,
        schedule_id: String,
        original_at_ms: i64,
        moved_at_ms: i64,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Results {
    dispatch_id: String,
    results: Vec<TaskResultInput>,
}

pub(crate) struct TaskTool(TaskOperation);

enum TaskOperation {
    List(List),
    Read(Read),
    Save(Save),
    Change(Change),
    Schedule(Schedule),
    Results(Results),
}

impl TaskTool {
    pub(crate) fn decode(name: &str, arguments: &[u8]) -> Result<Self, ServerToolValidation> {
        let decoded = match name {
            "list_tasks" => serde_json::from_slice(arguments).map(TaskOperation::List),
            "read_task" => serde_json::from_slice(arguments).map(TaskOperation::Read),
            "save_task" => serde_json::from_slice(arguments).map(TaskOperation::Save),
            "change_task" => serde_json::from_slice(arguments).map(TaskOperation::Change),
            "schedule_task" => serde_json::from_slice(arguments).map(TaskOperation::Schedule),
            "submit_task_results" => serde_json::from_slice(arguments).map(TaskOperation::Results),
            _ => return Err(ServerToolValidation::UnknownTool),
        };
        decoded
            .map(Self)
            .map_err(|_| ServerToolValidation::InvalidArguments)
    }
}

impl ConversationService {
    pub async fn begin_task_dispatch(
        &self,
        source: &ConnectorSource<'_>,
        scope: &crate::TaskDispatchScope<'_>,
    ) -> Result<Option<crate::TaskDispatch>, ServiceError> {
        Ok(self.store.begin_agent_task_dispatch(source, scope).await?)
    }

    pub async fn check_task_dispatch(
        &self,
        source: &ConnectorSource<'_>,
        scope: &crate::TaskDispatchScope<'_>,
        operation: &str,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .check_agent_task_dispatch(source, scope, operation)
            .await?)
    }

    pub async fn decline_task_dispatch(
        &self,
        source: &ConnectorSource<'_>,
        scope: &crate::TaskDispatchScope<'_>,
        operation: &str,
        skill_unavailable: bool,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .decline_agent_task_dispatch(source, scope, operation, skill_unavailable)
            .await?)
    }

    pub async fn begin_task_review(
        &self,
        source: &ConnectorSource<'_>,
        scope: &crate::TaskDispatchScope<'_>,
    ) -> Result<Option<crate::TaskReview>, ServiceError> {
        Ok(self.store.begin_agent_task_review(source, scope).await?)
    }

    pub async fn settle_task_review(
        &self,
        source: &ConnectorSource<'_>,
        scope: &crate::TaskDispatchScope<'_>,
        review: &str,
        decisions: Option<&[crate::TaskReviewDecision]>,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .settle_agent_task_review(source, scope, review, decisions)
            .await?)
    }

    pub(crate) async fn execute_task_tool(
        &self,
        source: &ConnectorSource<'_>,
        scope: &ConversationMessageScope<'_>,
        tool: TaskTool,
    ) -> Result<Vec<u8>, ServiceError> {
        let authority = AgentTaskAuthority::WorkingAgent {
            source,
            conversation_id: scope.conversation_id,
        };
        let agent = scope.agent_id;
        let value = match tool.0 {
            TaskOperation::List(query) => {
                let page = self
                    .store
                    .agent_tasks_as(authority, agent, query.before.as_deref(), PAGE_SIZE)
                    .await?;
                serde_json::to_value(page).map_err(ServiceError::infrastructure)?
            }
            TaskOperation::Read(query) => {
                let task = self
                    .store
                    .agent_task_as(authority, agent, &query.task_id)
                    .await?;
                if query
                    .revision
                    .is_some_and(|revision| revision != task.summary.revision)
                {
                    return Err(ServiceError::domain(DomainReason::Conflict));
                }
                if query.offset != 0 && query.revision.is_none() {
                    return Err(ServiceError::domain(DomainReason::InvalidInput));
                }
                let section = match query.section {
                    Section::Instruction => Some(task.content.instruction.as_str()),
                    Section::WorkingDocument => task.content.working_document.as_deref(),
                    Section::Handover => task.content.handover.as_deref(),
                    Section::Schedules => {
                        let timings = self
                            .store
                            .agent_task_schedule_timings(authority, agent, &query.task_id)
                            .await?;
                        let mut schedules = Vec::new();
                        for row in timings.iter().skip(query.offset).take(PAGE_SIZE_USIZE) {
                            let definition: AgentTaskScheduleDefinition =
                                serde_json::from_str(&row.definition)
                                    .map_err(ServiceError::infrastructure)?;
                            let purpose = match definition.purpose {
                                chapchoo_persistence::AgentTaskSchedulePurpose::FixedReminder {
                                    ..
                                } => "fixed_reminder",
                                chapchoo_persistence::AgentTaskSchedulePurpose::AgentAction {
                                    ..
                                } => "agent_action",
                            };
                            schedules.push(json!({
                                "schedule_id": row.id(), "title": definition.title, "time_zone": definition.time_zone,
                                "first_at_ms": definition.first_at_ms, "recurrence": definition.recurrence,
                                "before_task_due_ms": definition.before_task_due_ms,
                                "next_at_ms": row.next_at, "pending_at_ms": row.pending_at,
                                "moved_original_at_ms": row.original_at, "moved_at_ms": row.moved_at,
                                "purpose": purpose,
                            }));
                        }
                        let end = query.offset.saturating_add(schedules.len());
                        return result(json!({
                            "task":task.summary, "schedules":schedules,
                            "next_offset": (end < timings.len()).then_some(end)
                        }));
                    }
                };
                let (text, next_offset) = task_chunk(section, query.offset)?;
                json!({
                    "task": task.summary, "text": text, "next_offset": next_offset,
                    "observation_until_ms": task.content.observation_until_ms,
                    "review_enabled": task.content.review_enabled
                })
            }
            TaskOperation::Save(save) => {
                let (request_id, command) = match save {
                    Save::Create {
                        request_id,
                        content,
                    } => (request_id, AgentTaskCommand::Create(content)),
                    Save::Replace {
                        request_id,
                        task_id,
                        revision,
                        content,
                    } => (
                        request_id,
                        AgentTaskCommand::Change {
                            task_id,
                            expected_revision: revision,
                            mutation: AgentTaskMutation::ReplaceContent(content),
                        },
                    ),
                };
                let receipt = self
                    .store
                    .apply_agent_task_command_as(authority, agent, &request_id, command)
                    .await?;
                serde_json::to_value(receipt).map_err(ServiceError::infrastructure)?
            }
            TaskOperation::Change(change) => {
                let (request_id, task_id, expected_revision, mutation) = match change {
                    Change::Pause {
                        request_id,
                        task_id,
                        revision,
                        resume_at_ms,
                    } => (
                        request_id,
                        task_id,
                        revision,
                        AgentTaskMutation::Pause { resume_at_ms },
                    ),
                    Change::Resume {
                        request_id,
                        task_id,
                        revision,
                    } => (request_id, task_id, revision, AgentTaskMutation::Resume),
                    Change::Complete {
                        request_id,
                        task_id,
                        revision,
                    } => (request_id, task_id, revision, AgentTaskMutation::Complete),
                    Change::Reopen {
                        request_id,
                        task_id,
                        revision,
                    } => (request_id, task_id, revision, AgentTaskMutation::Reopen),
                };
                let receipt = self
                    .store
                    .apply_agent_task_command_as(
                        authority,
                        agent,
                        &request_id,
                        AgentTaskCommand::Change {
                            task_id,
                            expected_revision,
                            mutation,
                        },
                    )
                    .await?;
                serde_json::to_value(receipt).map_err(ServiceError::infrastructure)?
            }
            TaskOperation::Results(results) => {
                let recorded = tokio::time::timeout(std::time::Duration::from_secs(4), async {
                    let mut retry = tokio::time::interval(std::time::Duration::from_millis(100));
                    loop {
                        retry.tick().await;
                        match self
                            .store
                            .submit_agent_task_results(
                                source,
                                scope,
                                &results.dispatch_id,
                                &results.results,
                            )
                            .await?
                        {
                            TaskResultBatch::PendingInsertion => continue,
                            TaskResultBatch::Recorded(receipts) => {
                                return Ok::<_, ServiceError>(receipts);
                            }
                        }
                    }
                })
                .await;
                match recorded {
                    Ok(records) => json!({"results": records?}),
                    Err(_) => return serde_json::to_vec(&json!({
                        "content":[{"type":"text","text":"The task delivery receipt has not arrived. Retry the identical result submission."}],
                        "isError":true,
                    })).map_err(ServiceError::infrastructure),
                }
            }
            TaskOperation::Schedule(Schedule::Create {
                request_id,
                task_id,
                revision,
                schedule,
            }) => {
                let id = self
                    .store
                    .create_agent_task_schedule_as(
                        authority,
                        agent,
                        &task_id,
                        &request_id,
                        &schedule,
                        Some(revision),
                    )
                    .await?;
                json!({"schedule_id": id})
            }
            TaskOperation::Schedule(Schedule::MoveOccurrence {
                request_id,
                task_id,
                revision,
                schedule_id,
                original_at_ms,
                moved_at_ms,
            }) => {
                self.store
                    .move_agent_task_occurrence(
                        authority,
                        agent,
                        &chapchoo_persistence::OccurrenceMove {
                            task_id: &task_id,
                            schedule_id: &schedule_id,
                            request_id: &request_id,
                            task_revision: revision,
                            original_at_ms,
                            moved_at_ms,
                        },
                    )
                    .await?;
                json!({"schedule_id": schedule_id, "original_at_ms": original_at_ms, "moved_at_ms": moved_at_ms})
            }
        };
        result(value)
    }
}

fn task_chunk(
    section: Option<&str>,
    offset: usize,
) -> Result<(Option<&str>, Option<usize>), ServiceError> {
    let Some(text) = section else {
        return (offset == 0)
            .then_some((None, None))
            .ok_or_else(|| ServiceError::domain(DomainReason::InvalidInput));
    };
    if !text.is_char_boundary(offset) {
        return Err(ServiceError::domain(DomainReason::InvalidInput));
    }
    let end = text.floor_char_boundary(offset.saturating_add(CHUNK_BYTES).min(text.len()));
    Ok((Some(&text[offset..end]), (end < text.len()).then_some(end)))
}

fn result(value: Value) -> Result<Vec<u8>, ServiceError> {
    let encoded = serde_json::to_vec(&json!({
        "content": [{"type": "text", "text": "Task request accepted. See structured content."}],
        "structuredContent": value,
        "isError": false,
    }))
    .map_err(ServiceError::infrastructure)?;
    if encoded.len() > MAX_TOOL_PAYLOAD {
        return Err(ServiceError::domain(DomainReason::InvalidInput));
    }
    Ok(encoded)
}
