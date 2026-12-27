//! Private, durable Agent responsibilities and their owner commands.

use super::*;
use crate::{ConnectorSource, OwnerAdmission};
use chapchoo_crypto::payload_fingerprint;
use diesel::{QueryableByName, sql_types::Bool};
use serde::Serialize;

pub(super) const MAX_PAGE_SIZE: i64 = 100;
const MAX_TITLE_BYTES: usize = 512;
const MAX_INSTRUCTION_BYTES: usize = 16 * 1024;
const MAX_DOCUMENT_BYTES: usize = 64 * 1024;
const MAX_HANDOVER_BYTES: usize = 16 * 1024;
const MAX_CHANGE_SUMMARY_BYTES: usize = 8 * 1024;

/// A product owner or the current execution bound to its working conversation.
#[derive(Clone, Copy)]
pub enum AgentTaskAuthority<'a> {
    Owner {
        actor: OwnerAdmission<'a>,
        now: i64,
    },
    WorkingAgent {
        source: &'a ConnectorSource<'a>,
        conversation_id: &'a str,
    },
}

impl fmt::Debug for AgentTaskAuthority<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AgentTaskAuthority([REDACTED])")
    }
}

macro_rules! admit_agent_task {
    ($store:expr, $connection:expr, $dialect:expr, $authority:expr, $agent:expr) => {{
        match $authority {
            AgentTaskAuthority::Owner { actor, now } => {
                let context = $crate::conversations::authority::product_owned_agent!(
                    $store,
                    $connection,
                    $dialect,
                    actor,
                    $agent,
                    now
                );
                if context.desired_state == "DELETING" {
                    return Err(StoreError::NotFound);
                }
            }
            AgentTaskAuthority::WorkingAgent {
                source,
                conversation_id,
            } => {
                let conversation = EntityId::from_dto(EntityKind::Conversation, conversation_id)?;
                let context = $crate::conversations::records::source_conversation!(
                    $connection,
                    $dialect,
                    source,
                    conversation
                );
                if context.agent_id != $agent {
                    return Err(StoreError::NotFound);
                }
            }
        }
    }};
}
pub(super) use admit_agent_task;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AgentTaskState {
    Active,
    Paused { resume_at_ms: Option<i64> },
    Completed,
}

#[derive(Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentTaskContent {
    pub title: String,
    pub instruction: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub working_document: Option<String>,
    pub handover: Option<String>,
    pub change_summary: Option<String>,
    pub due_at_ms: Option<i64>,
    pub observation_until_ms: Option<i64>,
    pub review_enabled: bool,
}

fn valid_text(value: &str, limit: usize, required: bool) -> bool {
    value.len() <= limit && !value.contains('\0') && (!required || !value.trim().is_empty())
}

pub(super) fn valid_display_line(value: &str) -> bool {
    valid_text(value, MAX_TITLE_BYTES, true) && !value.chars().any(char::is_control)
}

impl AgentTaskContent {
    fn validate(&self) -> Result<(), StoreError> {
        if !valid_text(&self.title, MAX_TITLE_BYTES, true)
            || !valid_text(&self.instruction, MAX_INSTRUCTION_BYTES, true)
            || self
                .summary
                .as_deref()
                .is_some_and(|value| !valid_display_line(value))
            || [self.due_at_ms, self.observation_until_ms]
                .into_iter()
                .flatten()
                .any(|at| !chapchoo_domain::TaskScheduleTime::valid_timestamp(at))
            || [
                (&self.working_document, MAX_DOCUMENT_BYTES),
                (&self.handover, MAX_HANDOVER_BYTES),
                (&self.change_summary, MAX_CHANGE_SUMMARY_BYTES),
            ]
            .into_iter()
            .any(|(value, limit)| {
                value
                    .as_ref()
                    .is_some_and(|value| !valid_text(value, limit, false))
            })
        {
            return Err(StoreError::InvalidInput);
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct AgentTaskSummary {
    pub id: String,
    pub title: String,
    pub revision: i64,
    pub state: AgentTaskState,
    pub due_at_ms: Option<i64>,
    pub created_at_ms: i64,
    pub changed_at_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_checked_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct AgentTask {
    pub summary: AgentTaskSummary,
    pub content: AgentTaskContent,
}

#[derive(Debug, Serialize)]
pub struct AgentTaskPage {
    pub tasks: Vec<AgentTaskSummary>,
    pub next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_count: Option<u32>,
}

#[derive(Debug, Serialize)]
pub enum AgentTaskMutation {
    ReplaceContent(AgentTaskContent),
    Pause { resume_at_ms: Option<i64> },
    Resume,
    Complete,
    Reopen,
    ConfirmDelete,
}

#[derive(Serialize)]
pub enum AgentTaskCommand {
    Create(AgentTaskContent),
    Change {
        task_id: String,
        expected_revision: i64,
        mutation: AgentTaskMutation,
    },
}

#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct AgentTaskReceipt {
    pub task_id: String,
    pub revision: i64,
    pub deleted: bool,
}

#[derive(diesel::QueryableByName)]
pub(super) struct SummaryRow {
    #[diesel(sql_type=IdentitySql)]
    pub(super) id: EntityId,
    #[diesel(sql_type=Text)]
    title: String,
    #[diesel(sql_type=BigInt)]
    revision: i64,
    #[diesel(sql_type=Text)]
    state: String,
    #[diesel(sql_type=Nullable<BigInt>)]
    resume_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    due_at: Option<i64>,
    #[diesel(sql_type=BigInt)]
    created_at: i64,
    #[diesel(sql_type=BigInt)]
    changed_at: i64,
    #[diesel(sql_type=Nullable<Text>)]
    summary: Option<String>,
    #[diesel(sql_type=Nullable<BigInt>)]
    completed_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    last_checked_at: Option<i64>,
}

impl SummaryRow {
    fn state(&self) -> Result<AgentTaskState, StoreError> {
        match self.state.as_str() {
            "ACTIVE" => Ok(AgentTaskState::Active),
            "PAUSED" => Ok(AgentTaskState::Paused {
                resume_at_ms: self.resume_at,
            }),
            "COMPLETED" => Ok(AgentTaskState::Completed),
            _ => Err(StoreError::Integrity),
        }
    }

    pub(super) fn into_summary(self) -> Result<AgentTaskSummary, StoreError> {
        let state = self.state()?;
        Ok(AgentTaskSummary {
            id: self.id.to_dto(EntityKind::AgentTask),
            title: self.title,
            revision: self.revision,
            state,
            due_at_ms: self.due_at,
            created_at_ms: self.created_at,
            changed_at_ms: self.changed_at,
            summary: self.summary,
            completed_at_ms: self.completed_at,
            last_checked_at_ms: self.last_checked_at,
            next_at_ms: None,
            running: None,
        })
    }
}

#[derive(diesel::QueryableByName)]
struct TaskRow {
    #[diesel(embed)]
    summary: SummaryRow,
    #[diesel(sql_type=Text)]
    instruction: String,
    #[diesel(sql_type=Nullable<Text>)]
    working_document: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    handover: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    change_summary: Option<String>,
    #[diesel(sql_type=Nullable<BigInt>)]
    observation_until: Option<i64>,
    #[diesel(sql_type=Bool)]
    review_enabled: bool,
}

impl TaskRow {
    fn into_task(self) -> Result<AgentTask, StoreError> {
        let summary = self.summary.into_summary()?;
        let content = AgentTaskContent {
            title: summary.title.clone(),
            instruction: self.instruction,
            summary: summary.summary.clone(),
            working_document: self.working_document,
            handover: self.handover,
            change_summary: self.change_summary,
            due_at_ms: summary.due_at_ms,
            observation_until_ms: self.observation_until,
            review_enabled: self.review_enabled,
        };
        Ok(AgentTask { summary, content })
    }
}

#[derive(diesel::QueryableByName)]
struct ReceiptRow {
    #[diesel(sql_type=IdentitySql)]
    task_id: EntityId,
    #[diesel(sql_type=Binary)]
    payload_hash: Vec<u8>,
    #[diesel(sql_type=BigInt)]
    revision: i64,
    #[diesel(sql_type=Bool)]
    deleted: bool,
}

impl ReceiptRow {
    fn into_receipt(self, fingerprint: [u8; 32]) -> Result<AgentTaskReceipt, StoreError> {
        if self.payload_hash != fingerprint {
            return Err(StoreError::Conflict);
        }
        Ok(AgentTaskReceipt {
            task_id: self.task_id.to_dto(EntityKind::AgentTask),
            revision: self.revision,
            deleted: self.deleted,
        })
    }
}

fn transition(
    state: AgentTaskState,
    mutation: &AgentTaskMutation,
    now: i64,
) -> Result<(&'static str, Option<i64>), StoreError> {
    match (state, mutation) {
        (
            AgentTaskState::Active | AgentTaskState::Paused { .. },
            AgentTaskMutation::Pause { resume_at_ms },
        ) if resume_at_ms.is_none_or(|at| {
            at > now && chapchoo_domain::TaskScheduleTime::valid_timestamp(at)
        }) =>
        {
            Ok(("PAUSED", *resume_at_ms))
        }
        (AgentTaskState::Paused { .. }, AgentTaskMutation::Resume)
        | (AgentTaskState::Completed, AgentTaskMutation::Reopen) => Ok(("ACTIVE", None)),
        (AgentTaskState::Active | AgentTaskState::Paused { .. }, AgentTaskMutation::Complete) => {
            Ok(("COMPLETED", None))
        }
        _ => Err(StoreError::InvalidTransition),
    }
}

pub(super) const SUMMARY_COLUMNS: &str = "id,title,revision,state,resume_at,due_at,created_at,changed_at,summary,completed_at,last_checked_at";

impl Store {
    pub async fn agent_tasks<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        before: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<AgentTaskPage, StoreError> {
        self.owner_agent_task_page(actor.into(), agent_id, before, limit, now)
            .await
    }

    pub async fn agent_tasks_as(
        &self,
        authority: AgentTaskAuthority<'_>,
        agent_id: &str,
        before: Option<&str>,
        limit: i64,
    ) -> Result<AgentTaskPage, StoreError> {
        if !(1..=MAX_PAGE_SIZE).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let cursor = before
            .map(|id| EntityId::from_dto(EntityKind::AgentTask, id))
            .transpose()?;
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            let rows = diesel::sql_query(dialect.query(&format!(
                "SELECT {SUMMARY_COLUMNS} FROM agent_tasks WHERE agent_id=?
                 AND (? IS NULL OR id<?) ORDER BY id DESC LIMIT ?"
            )))
            .bind::<IdentitySql, _>(agent)
            .bind::<Nullable<IdentitySql>, _>(cursor)
            .bind::<Nullable<IdentitySql>, _>(cursor)
            .bind::<BigInt, _>(limit + 1)
            .load::<SummaryRow>(connection)
            .await?;
            let has_next = i64::try_from(rows.len()).map_err(|_| StoreError::InvalidInput)? > limit;
            let tasks = rows
                .into_iter()
                .take(usize::try_from(limit).map_err(|_| StoreError::InvalidInput)?)
                .map(SummaryRow::into_summary)
                .collect::<Result<Vec<_>, _>>()?;
            let next_cursor = tasks.last().filter(|_| has_next).map(|row| row.id.clone());
            Ok(AgentTaskPage {
                tasks,
                next_cursor,
                open_count: None,
                completed_count: None,
            })
        })
    }

    pub async fn agent_task<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        task_id: &str,
        now: i64,
    ) -> Result<AgentTask, StoreError> {
        self.agent_task_as(
            AgentTaskAuthority::Owner {
                actor: actor.into(),
                now,
            },
            agent_id,
            task_id,
        )
        .await
    }

    pub async fn agent_task_as(
        &self,
        authority: AgentTaskAuthority<'_>,
        agent_id: &str,
        task_id: &str,
    ) -> Result<AgentTask, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, task_id)?;
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            diesel::sql_query(dialect.query(&format!(
                "SELECT {SUMMARY_COLUMNS},instruction,working_document,handover,change_summary,observation_until,review_enabled
                 FROM agent_tasks WHERE agent_id=? AND id=?"
            )))
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .get_result::<TaskRow>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?
            .into_task()
        })
    }

    pub async fn apply_agent_task_command<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        request_id: &str,
        command: AgentTaskCommand,
        now: i64,
    ) -> Result<AgentTaskReceipt, StoreError> {
        self.apply_agent_task_command_as(
            AgentTaskAuthority::Owner {
                actor: actor.into(),
                now,
            },
            agent_id,
            request_id,
            command,
        )
        .await
    }

    pub async fn apply_agent_task_command_as(
        &self,
        authority: AgentTaskAuthority<'_>,
        agent_id: &str,
        request_id: &str,
        command: AgentTaskCommand,
    ) -> Result<AgentTaskReceipt, StoreError> {
        if !(1..=128).contains(&request_id.len())
            || !request_id.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(StoreError::InvalidInput);
        }
        if let AgentTaskCommand::Change { task_id, .. } = &command {
            EntityId::from_dto(EntityKind::AgentTask, task_id)?;
        }
        match &command {
            AgentTaskCommand::Create(content)
            | AgentTaskCommand::Change {
                mutation: AgentTaskMutation::ReplaceContent(content),
                ..
            } => {
                content.validate()?;
            }
            AgentTaskCommand::Change { .. } => {}
        }
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        if matches!(authority, AgentTaskAuthority::WorkingAgent { .. })
            && matches!(
                command,
                AgentTaskCommand::Change {
                    mutation: AgentTaskMutation::ConfirmDelete,
                    ..
                }
            )
        {
            return Err(StoreError::InvalidTransition);
        }
        let payload = serde_json::to_vec(&command).map_err(|_| StoreError::InvalidInput)?;
        let fingerprint = payload_fingerprint("agent-task-command-v1", &[&payload]);
        operation!(self, notify Agent(agent_id), |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            if let Some(receipt) = diesel::sql_query(dialect.query(
                "SELECT task_id,payload_hash,revision,deleted FROM agent_task_commands WHERE agent_id=? AND request_id=?"
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<Text, _>(request_id)
            .get_result::<ReceiptRow>(connection)
            .await
            .optional()? {
                return receipt.into_receipt(fingerprint);
            }
            let changed_at = crate::directory::database_now!(connection, dialect);
            let (task_id, revision, deleted) = match &command {
                AgentTaskCommand::Create(content) => {
                    let id = EntityId::generate(changed_at)?;
                    diesel::sql_query(dialect.query(
                        "INSERT INTO agent_tasks
                          (id,agent_id,revision,state,title,instruction,working_document,handover,change_summary,due_at,observation_until,review_enabled,created_at,changed_at,summary)
                         VALUES (?,?,1,'ACTIVE',?,?,?,?,?,?,?,?,?,?,?)"
                    ))
                    .bind::<IdentitySql, _>(id)
                    .bind::<IdentitySql, _>(agent)
                    .bind::<Text, _>(&content.title)
                    .bind::<Text, _>(&content.instruction)
                    .bind::<Nullable<Text>, _>(content.working_document.as_deref())
                    .bind::<Nullable<Text>, _>(content.handover.as_deref())
                    .bind::<Nullable<Text>, _>(content.change_summary.as_deref())
                    .bind::<Nullable<BigInt>, _>(content.due_at_ms)
                    .bind::<Nullable<BigInt>, _>(content.observation_until_ms)
                    .bind::<Bool, _>(content.review_enabled)
                    .bind::<BigInt, _>(changed_at)
                    .bind::<BigInt, _>(changed_at)
                    .bind::<Nullable<Text>, _>(content.summary.as_deref())
                    .execute(connection)
                    .await?;
                    (id, 1, false)
                }
                AgentTaskCommand::Change { task_id, expected_revision, mutation } => {
                    let id = EntityId::from_dto(EntityKind::AgentTask, task_id)?;
                    let current = diesel::sql_query(dialect.query(&format!(
                        "SELECT {SUMMARY_COLUMNS} FROM agent_tasks WHERE agent_id=? AND id=?"
                    )))
                    .bind::<IdentitySql, _>(agent)
                    .bind::<IdentitySql, _>(id)
                    .get_result::<SummaryRow>(connection)
                    .await
                    .optional()?
                    .ok_or(StoreError::NotFound)?;
                    if current.revision != *expected_revision {
                        return Err(StoreError::Conflict);
                    }
                    let revision = current.revision.checked_add(1).ok_or(StoreError::Conflict)?;
                    let changed_at = changed_at.max(current.changed_at);
                    let deleted = matches!(mutation, AgentTaskMutation::ConfirmDelete);
                    match mutation {
                        AgentTaskMutation::ConfirmDelete => {
                            diesel::sql_query(dialect.query("DELETE FROM agent_tasks WHERE id=?"))
                                .bind::<IdentitySql, _>(id)
                                .execute(connection)
                                .await?;
                        }
                        AgentTaskMutation::ReplaceContent(content) => {
                            if content.due_at_ms != current.due_at {
                                super::task_schedules::retime_relative_checkpoints!(
                                    connection, dialect, id, content.due_at_ms
                                );
                            }
                            diesel::sql_query(dialect.query(
                                "UPDATE agent_tasks SET title=?,instruction=?,working_document=?,handover=?,change_summary=?,due_at=?,observation_until=?,review_enabled=?,revision=?,changed_at=?,summary=COALESCE(?,summary) WHERE id=?"
                            ))
                            .bind::<Text, _>(&content.title)
                            .bind::<Text, _>(&content.instruction)
                            .bind::<Nullable<Text>, _>(content.working_document.as_deref())
                            .bind::<Nullable<Text>, _>(content.handover.as_deref())
                            .bind::<Nullable<Text>, _>(content.change_summary.as_deref())
                            .bind::<Nullable<BigInt>, _>(content.due_at_ms)
                            .bind::<Nullable<BigInt>, _>(content.observation_until_ms)
                    .bind::<Bool, _>(content.review_enabled)
                            .bind::<BigInt, _>(revision)
                            .bind::<BigInt, _>(changed_at)
                            .bind::<Nullable<Text>, _>(content.summary.as_deref())
                            .bind::<IdentitySql, _>(id)
                            .execute(connection)
                            .await?;
                        }
                        _ => {
                            let owner = matches!(authority, AgentTaskAuthority::Owner { .. });
                            if matches!(mutation, AgentTaskMutation::Complete) && !owner {
                                let unfinished = diesel::sql_query(dialect.query(
                                    "SELECT (EXISTS(SELECT 1 FROM agent_task_runs WHERE task_id=? AND
                                          (finished_at IS NULL OR (report_body IS NOT NULL AND chat_message_id IS NULL)))
                                         OR EXISTS(SELECT 1 FROM agent_task_schedules WHERE task_id=? AND
                                           (next_at IS NOT NULL OR pending_at IS NOT NULL OR EXISTS(
                                               SELECT 1 FROM agent_task_occurrence_moves m WHERE m.schedule_id=agent_task_schedules.id
                                                 AND m.is_current=TRUE AND m.consumed=FALSE)))) AS present"
                                )).bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(id)
                                  .get_result::<super::task_recovery::Present>(connection).await?.present;
                                if unfinished {
                                    return Err(StoreError::InvalidTransition);
                                }
                            }
                            let (state, resume_at) = transition(current.state()?, mutation, changed_at)?;
                            let cutoff = matches!(mutation, AgentTaskMutation::Resume | AgentTaskMutation::Reopen).then_some(changed_at.saturating_sub(1));
                            diesel::sql_query(dialect.query(
                                "UPDATE agent_tasks SET state=?,resume_at=?,revision=?,changed_at=?,schedule_cutoff=COALESCE(?,schedule_cutoff),completed_at=? WHERE id=?"
                            ))
                            .bind::<Text, _>(state)
                            .bind::<Nullable<BigInt>, _>(resume_at)
                            .bind::<BigInt, _>(revision)
                            .bind::<BigInt, _>(changed_at)
                            .bind::<Nullable<BigInt>, _>(cutoff)
                            .bind::<Nullable<BigInt>, _>((state == "COMPLETED").then_some(changed_at))
                            .bind::<IdentitySql, _>(id)
                            .execute(connection)
                            .await?;
                            if matches!(mutation, AgentTaskMutation::Complete) && owner {
                                diesel::sql_query(dialect.query(
                                    "UPDATE agent_task_runs SET
                                       finished_at=CASE WHEN admitted_at>? THEN admitted_at ELSE ? END,
                                       result='CANCELLED',result_evidence='The owner completed the task.'
                                     WHERE task_id=? AND finished_at IS NULL"
                                ))
                                .bind::<BigInt, _>(changed_at)
                                .bind::<BigInt, _>(changed_at)
                                .bind::<IdentitySql, _>(id)
                                .execute(connection)
                                .await?;
                                diesel::sql_query(dialect.query(
                                    "UPDATE agent_task_schedules SET next_at=NULL,pending_at=NULL WHERE task_id=?"
                                ))
                                .bind::<IdentitySql, _>(id)
                                .execute(connection)
                                .await?;
                                diesel::sql_query(dialect.query(
                                    "UPDATE agent_task_occurrence_moves SET consumed=TRUE WHERE schedule_id IN (
                                         SELECT id FROM agent_task_schedules WHERE task_id=?) AND consumed=FALSE"
                                )).bind::<IdentitySql,_>(id).execute(connection).await?;
                            }
                        }
                    }
                    (id, revision, deleted)
                }
            };
            let reviewed_content = match &command {
                AgentTaskCommand::Create(content)
                | AgentTaskCommand::Change { mutation: AgentTaskMutation::ReplaceContent(content), .. }
                    if content.review_enabled => Some(content),
                _ => None,
            };
            if let Some(content) = reviewed_content {
                diesel::sql_query(dialect.query(
                    "INSERT INTO agent_task_review_clocks(agent_id,anchor_at) VALUES(?,?) ON CONFLICT(agent_id) DO NOTHING"
                )).bind::<IdentitySql,_>(agent).bind::<BigInt,_>(changed_at).execute(connection).await?;
                if matches!(command, AgentTaskCommand::Change{..}) && content.change_summary.as_ref().is_some_and(|text| !text.trim().is_empty()) {
                    let early = changed_at.saturating_add(5 * 60 * 1000);
                    diesel::sql_query(dialect.query(
                        "UPDATE agent_tasks SET review_early_at=? WHERE id=? AND (review_early_at IS NULL OR review_early_at>?)"
                    )).bind::<BigInt,_>(early).bind::<IdentitySql,_>(task_id).bind::<BigInt,_>(early)
                      .execute(connection).await?;
                }
            }
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_task_commands (agent_id,request_id,payload_hash,task_id,revision,deleted) VALUES (?,?,?,?,?,?)"
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<Text, _>(request_id)
            .bind::<Binary, _>(fingerprint.as_slice())
            .bind::<IdentitySql, _>(task_id)
            .bind::<BigInt, _>(revision)
            .bind::<Bool, _>(deleted)
            .execute(connection)
            .await?;
            Ok(AgentTaskReceipt { task_id: task_id.to_dto(EntityKind::AgentTask), revision, deleted })
        })
    }
}

impl fmt::Debug for AgentTaskContent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AgentTaskContent([REDACTED])")
    }
}

impl fmt::Debug for AgentTaskSummary {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AgentTaskSummary([REDACTED])")
    }
}

impl fmt::Debug for AgentTaskCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AgentTaskCommand([REDACTED])")
    }
}

impl fmt::Debug for AgentTaskReceipt {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AgentTaskReceipt([REDACTED])")
    }
}
