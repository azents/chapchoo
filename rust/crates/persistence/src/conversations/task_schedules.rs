//! Durable schedule cursors and independently admitted occurrences.

use super::{
    authority::owned_agent_user,
    tasks::{AgentTaskAuthority, admit_agent_task},
    *,
};
use crate::OwnerAdmission;
use chapchoo_domain::{LocalTimeResolution, TaskRecurrence, TaskScheduleTime};
use diesel::sql_types::Bool;
use serde::{Deserialize, Serialize};

mod occurrences;
pub use occurrences::{OccurrenceMove, TaskScheduleTiming};

const MAX_DUE_SCAN: i64 = 100;
const DIRECT_REMINDER_GRACE_MS: i64 = 30_000;
const MAX_ACTION_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskReportPolicy {
    EveryOccurrence,
    OnChange,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentTaskSchedulePurpose {
    FixedReminder {
        message: String,
    },
    AgentAction {
        instruction: String,
        report: TaskReportPolicy,
    },
}

impl fmt::Debug for AgentTaskSchedulePurpose {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AgentTaskSchedulePurpose([REDACTED])")
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentTaskScheduleDefinition {
    pub first_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_task_due_ms: Option<i64>,
    pub time_zone: String,
    pub recurrence: TaskRecurrence,
    pub resolution: LocalTimeResolution,
    pub end_at_ms: Option<i64>,
    pub purpose: AgentTaskSchedulePurpose,
}

impl fmt::Debug for AgentTaskScheduleDefinition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AgentTaskScheduleDefinition([REDACTED])")
    }
}

impl AgentTaskScheduleDefinition {
    pub(super) fn time_at(
        &self,
        first_at_ms: i64,
    ) -> Result<TaskScheduleTime, chapchoo_domain::InvalidTaskSchedule> {
        TaskScheduleTime::new(
            first_at_ms,
            &self.time_zone,
            self.recurrence,
            self.resolution,
            self.end_at_ms,
        )
    }

    fn validate(&self) -> Result<(), StoreError> {
        let text = match &self.purpose {
            AgentTaskSchedulePurpose::FixedReminder { message } => message,
            AgentTaskSchedulePurpose::AgentAction { instruction, .. } => instruction,
        };
        if text.len() > MAX_ACTION_BYTES
            || text.trim().is_empty()
            || text.contains('\0')
            || self
                .title
                .as_deref()
                .is_some_and(|title| !super::tasks::valid_display_line(title))
        {
            return Err(StoreError::InvalidInput);
        }
        if let Some(lead) = self.before_task_due_ms
            && (lead <= 0
                || self.recurrence != TaskRecurrence::Once
                || self.end_at_ms.is_some()
                || !matches!(self.purpose, AgentTaskSchedulePurpose::AgentAction { .. }))
        {
            return Err(StoreError::InvalidInput);
        }
        self.time_at(self.first_at_ms)
            .map_err(|_| StoreError::InvalidInput)?;
        Ok(())
    }

    pub(super) fn first_at(&self, task_due: Option<i64>) -> Result<i64, StoreError> {
        match self.before_task_due_ms {
            Some(lead) => task_due
                .and_then(|due| due.checked_sub(lead))
                .ok_or(StoreError::InvalidInput),
            None => Ok(self.first_at_ms),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct AgentTaskRunAdmission {
    pub id: String,
    pub task_id: String,
    pub schedule_id: String,
    pub due_at_ms: i64,
    pub admitted_at_ms: i64,
    pub definition: AgentTaskScheduleDefinition,
}

impl fmt::Debug for AgentTaskRunAdmission {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AgentTaskRunAdmission([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
pub(super) struct IdRow {
    #[diesel(sql_type=IdentitySql)]
    pub(super) id: EntityId,
}

#[derive(diesel::QueryableByName)]
struct ScheduleTaskRevision {
    #[diesel(sql_type=BigInt)]
    revision: i64,
    #[diesel(sql_type=Nullable<BigInt>)]
    due_at: Option<i64>,
}

#[derive(diesel::QueryableByName)]
struct ScheduleOwner {
    #[diesel(sql_type=IdentitySql)]
    agent_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    owner_user_id: EntityId,
}

#[derive(diesel::QueryableByName)]
struct TimedResume {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    agent_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    owner_user_id: EntityId,
}

#[derive(diesel::QueryableByName)]
struct ScheduleRow {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    task_id: EntityId,
    #[diesel(sql_type=Text)]
    definition: String,
    #[diesel(sql_type=Nullable<BigInt>)]
    next_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    pending_at: Option<i64>,
    #[diesel(sql_type=Bool)]
    busy: bool,
    #[diesel(sql_type=Nullable<BigInt>)]
    schedule_cutoff: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    task_due_at: Option<i64>,
}

#[derive(diesel::QueryableByName)]
pub(super) struct OutstandingSchedule {
    #[diesel(sql_type=IdentitySql)]
    pub(super) id: EntityId,
    #[diesel(sql_type=Text)]
    pub(super) definition: String,
}

macro_rules! retime_relative_checkpoints {
    ($connection:expr, $dialect:expr, $task:expr, $task_due:expr) => {{
        use $crate::conversations::task_schedules::{AgentTaskScheduleDefinition, OutstandingSchedule};
        let schedules = diesel::sql_query($dialect.query(
            "SELECT id,definition FROM agent_task_schedules
             WHERE task_id=? AND (next_at IS NOT NULL OR pending_at IS NOT NULL)",
        ))
        .bind::<IdentitySql, _>($task)
        .load::<OutstandingSchedule>($connection)
        .await?;
        for schedule in schedules {
            let definition: AgentTaskScheduleDefinition =
                serde_json::from_str(&schedule.definition).map_err(|_| StoreError::Integrity)?;
            if definition.before_task_due_ms.is_none() {
                continue;
            }
            let checkpoint = definition.first_at($task_due)?;
            definition.time_at(checkpoint).map_err(|_| StoreError::InvalidInput)?;
            diesel::sql_query($dialect.query(
                "UPDATE agent_task_schedules SET next_at=?,pending_at=NULL,calendar_problem=NULL WHERE id=?",
            ))
            .bind::<BigInt, _>(checkpoint)
            .bind::<IdentitySql, _>(schedule.id)
            .execute($connection)
            .await?;
        }
    }};
}
pub(super) use retime_relative_checkpoints;

impl Store {
    /// Store one owner-approved schedule. Trades a request identity for a stable schedule ID.
    pub async fn create_agent_task_schedule<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        task_id: &str,
        operation_id: &str,
        definition: &AgentTaskScheduleDefinition,
        now: i64,
    ) -> Result<String, StoreError> {
        self.create_agent_task_schedule_as(
            AgentTaskAuthority::Owner {
                actor: actor.into(),
                now,
            },
            agent_id,
            task_id,
            operation_id,
            definition,
            None,
        )
        .await
    }

    pub async fn create_agent_task_schedule_as(
        &self,
        authority: AgentTaskAuthority<'_>,
        agent_id: &str,
        task_id: &str,
        operation_id: &str,
        definition: &AgentTaskScheduleDefinition,
        expected_revision: Option<i64>,
    ) -> Result<String, StoreError> {
        request_id(operation_id)?;
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, task_id)?;
        definition.validate()?;
        let encoded = serde_json::to_string(definition).map_err(|_| StoreError::InvalidInput)?;
        operation!(self, notify Agent(agent_id), |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            let current = diesel::sql_query(dialect.query(
                "SELECT revision,due_at FROM agent_tasks WHERE id=? AND agent_id=? AND state IN ('ACTIVE','PAUSED')"
            ))
            .bind::<IdentitySql, _>(task)
            .bind::<IdentitySql, _>(agent)
            .get_result::<ScheduleTaskRevision>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            if let Some(row) = diesel::sql_query(dialect.query(
                "SELECT id,task_id,definition,next_at,pending_at,FALSE AS busy,
                    CAST(NULL AS BIGINT) AS schedule_cutoff,CAST(NULL AS BIGINT) AS task_due_at
                 FROM agent_task_schedules WHERE task_id=? AND request_id=?"
            ))
            .bind::<IdentitySql, _>(task)
            .bind::<Text, _>(operation_id)
            .get_result::<ScheduleRow>(connection)
            .await
            .optional()? {
                if row.definition != encoded {
                    return Err(StoreError::Conflict);
                }
                return Ok(row.id.to_dto(EntityKind::AgentTaskSchedule));
            }
            if expected_revision.is_some_and(|expected| current.revision != expected) {
                return Err(StoreError::Conflict);
            }
            if definition.first_at(current.due_at)? != definition.first_at_ms {
                return Err(StoreError::InvalidInput);
            }
            let accepted_at = crate::directory::database_now!(connection, dialect);
            let id = EntityId::generate(accepted_at)?;
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_task_schedules (id,task_id,request_id,definition,next_at,agent_action) VALUES (?,?,?,?,?,?)"
            ))
            .bind::<IdentitySql, _>(id)
            .bind::<IdentitySql, _>(task)
            .bind::<Text, _>(operation_id)
            .bind::<Text, _>(&encoded)
            .bind::<BigInt, _>(definition.first_at_ms)
            .bind::<Bool, _>(matches!(definition.purpose, AgentTaskSchedulePurpose::AgentAction { .. }))
            .execute(connection)
            .await?;
            Ok(id.to_dto(EntityKind::AgentTaskSchedule))
        })
    }

    /// Authoritative current instant for internal due-work processing.
    pub async fn agent_task_clock(&self) -> Result<i64, StoreError> {
        operation!(self, |connection, dialect| {
            Ok(crate::directory::database_now!(connection, dialect))
        })
    }

    /// Select still-live fixed reminders that fell within this Control's
    /// continuous observation window. Earlier work requires relevance review.
    pub async fn ready_agent_task_reminders(&self, limit: i64) -> Result<Vec<String>, StoreError> {
        if !(1..=MAX_DUE_SCAN).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let rows = diesel::sql_query(dialect.query(
                "SELECT r.id FROM agent_task_runs r JOIN agent_tasks t ON t.id=r.task_id
                 JOIN agents a ON a.id=t.agent_id JOIN computers c ON c.id=a.computer_id
                 JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
                 WHERE r.server_publishable=TRUE AND r.finished_at IS NULL
                   AND t.state IN ('ACTIVE','PAUSED') AND c.desired_state<>'DELETING'
                   AND NOT EXISTS (
                     SELECT 1 FROM mac_agent_workspaces w WHERE w.agent_id=a.id AND w.state<>'READY'
                   )
                 ORDER BY r.due_at,r.id LIMIT ?",
            ))
            .bind::<BigInt, _>(limit)
            .load::<IdRow>(connection)
            .await?;
            Ok(rows
                .into_iter()
                .map(|row| row.id.to_dto(EntityKind::AgentTaskRun))
                .collect())
        })
    }

    /// Admit due resumptions independently and keep the agreed pause boundary.
    pub async fn resume_due_agent_tasks(&self, limit: i64) -> Result<(), StoreError> {
        if !(1..=MAX_DUE_SCAN).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        let candidates = operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let rows = diesel::sql_query(dialect.query(
                "SELECT t.id,a.id AS agent_id,a.owner_user_id
                 FROM agent_tasks t JOIN agents a ON a.id=t.agent_id JOIN computers c ON c.id=a.computer_id
                 JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
                 WHERE t.state='PAUSED' AND t.resume_at<=? AND c.desired_state<>'DELETING'
                   AND NOT EXISTS (
                     SELECT 1 FROM mac_agent_workspaces w WHERE w.agent_id=a.id AND w.state<>'READY'
                   )
                 ORDER BY t.resume_at,t.id LIMIT ?"
            ))
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(limit)
            .load::<TimedResume>(connection)
            .await?;
            Ok::<_, StoreError>(rows)
        })?;
        for candidate in candidates {
            operation!(self, notify_after changes, |connection, dialect| {
                let owner = match async {
                    let connection = &mut *connection;
                    Ok::<_, StoreError>(owned_agent_user!(
                        connection, dialect, candidate.owner_user_id, candidate.agent_id
                    ))
                }.await {
                    Ok(owner) => owner,
                    Err(StoreError::NotFound) => return Ok(()),
                    Err(error) => return Err(error),
                };
                if owner.desired_state == "DELETING" {
                    return Ok(());
                }
                let now = crate::directory::database_now!(connection, dialect);
                let resumed = diesel::sql_query(dialect.query(
                    "UPDATE agent_tasks SET
                      state='ACTIVE',schedule_cutoff=resume_at-1,resume_at=NULL,
                      revision=revision+1,changed_at=CASE WHEN changed_at>? THEN changed_at ELSE ? END
                     WHERE id=? AND agent_id=? AND state='PAUSED' AND resume_at<=? AND revision<9223372036854775807"
                ))
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .bind::<IdentitySql, _>(candidate.id)
                .bind::<IdentitySql, _>(candidate.agent_id)
                .bind::<BigInt, _>(now)
                .execute(connection)
                .await?;
                if resumed != 0 {
                    changes.push(chapchoo_changes::Change::Agent(
                        candidate.agent_id.to_dto(EntityKind::Agent)
                    ));
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Internal Control scan. A candidate confers no authority to perform work.
    pub async fn due_agent_task_schedules(&self, limit: i64) -> Result<Vec<String>, StoreError> {
        if !(1..=MAX_DUE_SCAN).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let rows = diesel::sql_query(dialect.query(
                "SELECT s.id FROM agent_task_schedules s
                 JOIN agent_tasks t ON t.id=s.task_id
                 JOIN agents a ON a.id=t.agent_id JOIN computers c ON c.id=a.computer_id
                 JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
                 WHERE t.state='ACTIVE' AND c.desired_state<>'DELETING'
                   AND NOT EXISTS (
                     SELECT 1 FROM mac_agent_workspaces w WHERE w.agent_id=a.id AND w.state<>'READY'
                   )
                   AND (s.next_at<=? OR EXISTS(SELECT 1 FROM agent_task_occurrence_moves m
                         WHERE m.schedule_id=s.id AND m.is_current=TRUE AND m.consumed=FALSE AND m.moved_at<=?)
                     OR (s.pending_at IS NOT NULL AND NOT EXISTS (
                       SELECT 1 FROM agent_task_runs r WHERE r.schedule_id=s.id AND r.finished_at IS NULL
                   )))
                 ORDER BY COALESCE(s.pending_at,s.next_at),s.id LIMIT ?"
            ))
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(limit)
            .load::<IdRow>(connection)
            .await?;
            Ok(rows
                .into_iter()
                .map(|row| row.id.to_dto(EntityKind::AgentTaskSchedule))
                .collect())
        })
    }

    /// Revalidate owner, lifecycle, cursor and busy execution in one completed operation.
    pub async fn admit_agent_task_occurrence(
        &self,
        schedule_id: &str,
        continuously_observed_since_ms: i64,
    ) -> Result<Option<AgentTaskRunAdmission>, StoreError> {
        let schedule = EntityId::from_dto(EntityKind::AgentTaskSchedule, schedule_id)?;
        operation!(self, notify_after changes, |connection, dialect| {
            let Some(target) = diesel::sql_query(dialect.query(
                "SELECT a.id AS agent_id,a.owner_user_id FROM agent_task_schedules s
                 JOIN agent_tasks t ON t.id=s.task_id JOIN agents a ON a.id=t.agent_id WHERE s.id=?"
            ))
            .bind::<IdentitySql, _>(schedule)
            .get_result::<ScheduleOwner>(connection)
            .await
            .optional()? else {
                return Ok(None);
            };
            let authority = match async {
                let connection = &mut *connection;
                Ok::<_, StoreError>(owned_agent_user!(
                    connection,
                    dialect,
                    target.owner_user_id,
                    target.agent_id
                ))
            }
            .await
            {
                Ok(authority) => authority,
                Err(StoreError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            if authority.desired_state == "DELETING" {
                return Ok(None);
            }
            let Some(row) = diesel::sql_query(dialect.query(
                "SELECT s.id,s.task_id,s.definition,s.next_at,s.pending_at,t.schedule_cutoff,t.due_at AS task_due_at,
                     EXISTS(SELECT 1 FROM agent_task_runs r WHERE r.schedule_id=s.id AND r.finished_at IS NULL) AS busy
                 FROM agent_task_schedules s JOIN agent_tasks t ON t.id=s.task_id
                 WHERE s.id=? AND t.agent_id=? AND t.state='ACTIVE'"
            ))
            .bind::<IdentitySql, _>(schedule)
            .bind::<IdentitySql, _>(target.agent_id)
            .get_result::<ScheduleRow>(connection)
            .await
            .optional()? else {
                return Ok(None);
            };
            let now = crate::directory::database_now!(connection, dialect);
            let definition: AgentTaskScheduleDefinition =
                serde_json::from_str(&row.definition).map_err(|_| StoreError::Integrity)?;
            let mut next_at = row.next_at;
            let mut calendar_problem = None;
            let mut due_at = row
                .pending_at
                .filter(|due| row.schedule_cutoff.is_none_or(|cutoff| *due > cutoff));
            if let Some(cursor) = row.next_at.filter(|&at| at <= now) {
                let first_at = definition.first_at(row.task_due_at).map_err(|_| StoreError::Integrity)?;
                let time = definition.time_at(first_at).map_err(|_| StoreError::Integrity)?;
                let cursor = cursor.max(
                    row.schedule_cutoff
                        .map_or(cursor, |cutoff| cutoff.saturating_add(1)),
                );
                let window = time
                    .occurrence_window(cursor, now)
                    .map_err(|error| match error {
                        chapchoo_domain::InvalidTaskSchedule::Ambiguous => {
                            StoreError::InvalidTransition
                        }
                        chapchoo_domain::InvalidTaskSchedule::Invalid => StoreError::Integrity,
                    })?;
                next_at = window.next_at_ms;
                if window.unresolved_local_time {
                    calendar_problem = Some("LOCAL_TIME_REQUIRES_RESOLUTION");
                }
                let mut regular = window.latest_due_at_ms;
                while let Some(intended) = regular {
                    let moved = diesel::sql_query(dialect.query(
                        "SELECT EXISTS(SELECT 1 FROM agent_task_occurrence_moves WHERE schedule_id=? AND original_at=? AND is_current=TRUE) AS present"
                    )).bind::<IdentitySql,_>(schedule).bind::<BigInt,_>(intended)
                      .get_result::<super::task_recovery::Present>(connection).await?.present;
                    if !moved {
                        break;
                    }
                    regular = time
                        .occurrence_window(cursor, intended.saturating_sub(1))
                        .map_err(|_| StoreError::Integrity)?
                        .latest_due_at_ms;
                }
                due_at = due_at.max(regular);
            }
            #[derive(diesel::QueryableByName)]
            struct Effective {
                #[diesel(sql_type=Nullable<BigInt>)]
                due_at: Option<i64>,
            }
            let moved = diesel::sql_query(dialect.query(
                "SELECT max(moved_at) AS due_at FROM agent_task_occurrence_moves
                 WHERE schedule_id=? AND is_current=TRUE AND consumed=FALSE AND moved_at<=?
                   AND (? IS NULL OR moved_at>?)",
            ))
            .bind::<IdentitySql, _>(schedule)
            .bind::<BigInt, _>(now)
            .bind::<Nullable<BigInt>, _>(row.schedule_cutoff)
            .bind::<Nullable<BigInt>, _>(row.schedule_cutoff)
            .get_result::<Effective>(connection)
            .await?
            .due_at;
            let consumed_moves = diesel::sql_query(dialect.query(
                "UPDATE agent_task_occurrence_moves SET consumed=TRUE
                 WHERE schedule_id=? AND is_current=TRUE AND consumed=FALSE AND moved_at<=?",
            ))
            .bind::<IdentitySql, _>(schedule)
            .bind::<BigInt, _>(now)
            .execute(connection)
            .await?;
            due_at = due_at.max(moved);
            let pending_at = if row.busy { due_at } else { None };
            let changed = next_at != row.next_at || pending_at != row.pending_at || calendar_problem.is_some();
            if changed {
                diesel::sql_query(
                    dialect
                        .query("UPDATE agent_task_schedules SET next_at=?,pending_at=?,calendar_problem=COALESCE(?,calendar_problem) WHERE id=?"),
                )
                .bind::<Nullable<BigInt>, _>(next_at)
                .bind::<Nullable<BigInt>, _>(pending_at)
                .bind::<Nullable<Text>, _>(calendar_problem)
                .bind::<IdentitySql, _>(schedule)
                .execute(connection)
                .await?;
            }
            if changed || consumed_moves != 0 || (!row.busy && due_at.is_some()) {
                changes.push(chapchoo_changes::Change::Agent(
                    target.agent_id.to_dto(EntityKind::Agent)
                ));
            }
            if row.busy {
                return Ok(None);
            }
            let Some(due_at) = due_at else {
                return Ok(None);
            };
            let id = EntityId::generate(now)?;
            let fixed = matches!(
                definition.purpose,
                AgentTaskSchedulePurpose::FixedReminder { .. }
            );
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_task_runs (id,task_id,schedule_id,due_at,admitted_at,schedule_definition,fixed_reminder,server_publishable)
                 VALUES (?,?,?,?,?,?,?,?)"
            ))
            .bind::<IdentitySql, _>(id)
            .bind::<IdentitySql, _>(row.task_id)
            .bind::<IdentitySql, _>(schedule)
            .bind::<BigInt, _>(due_at)
            .bind::<BigInt, _>(now)
            .bind::<Text, _>(&row.definition)
            .bind::<Bool, _>(fixed)
            .bind::<Bool, _>(fixed && due_at >= continuously_observed_since_ms)
            .execute(connection)
            .await?;
            Ok(Some(AgentTaskRunAdmission {
                id: id.to_dto(EntityKind::AgentTaskRun),
                task_id: row.task_id.to_dto(EntityKind::AgentTask),
                schedule_id: schedule.to_dto(EntityKind::AgentTaskSchedule),
                due_at_ms: due_at,
                admitted_at_ms: now,
                definition,
            }))
        })
    }
}

#[derive(diesel::QueryableByName)]
struct ReminderRun {
    #[diesel(sql_type=BigInt)]
    due_at: i64,
    #[diesel(sql_type=Nullable<Text>)]
    schedule_definition: Option<String>,
    #[diesel(sql_type=Nullable<BigInt>)]
    finished_at: Option<i64>,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    chat_message_id: Option<EntityId>,
    #[diesel(sql_type=Nullable<BigInt>)]
    current_due_at: Option<i64>,
    #[diesel(sql_type=Text)]
    task_state: String,
    #[diesel(sql_type=Bool)]
    server_publishable: bool,
}

// Caller holds the current Agent authority for this private conversation.
macro_rules! task_conversation {
    ($connection:expr,$dialect:expr,$agent:expr,$now:expr) => {{
        use super::task_schedules::IdRow;
            let current_conversation = diesel::sql_query($dialect.query(
                "SELECT conversation_id AS id FROM agent_conversations WHERE agent_id=?"
            ))
            .bind::<IdentitySql, _>($agent)
            .get_result::<IdRow>($connection)
            .await
            .optional()?;
            if let Some(row) = current_conversation {
                row.id
            } else {
                let conversation = EntityId::generate($now)?;
                diesel::sql_query($dialect.query(
                    "INSERT INTO conversations (id,agent_id,source_state,created_at) VALUES (?,?,'NOT_STARTED',?)"
                ))
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>($agent)
                .bind::<BigInt, _>($now)
                .execute($connection)
                .await?;
                diesel::sql_query($dialect.query(
                    "INSERT INTO agent_conversations (agent_id,conversation_id) VALUES (?,?)"
                ))
                .bind::<IdentitySql, _>($agent)
                .bind::<IdentitySql, _>(conversation)
                .execute($connection)
                .await?;
                conversation
            }
    }};
}
pub(super) use task_conversation;

impl Store {
    /// Settle a fixed reminder and its Chat receipt in one completed operation.
    /// The caller must reconcile the relevance of delayed work before publication.
    pub async fn publish_agent_task_reminder(
        &self,
        run_id: &str,
    ) -> Result<Option<String>, StoreError> {
        let run = EntityId::from_dto(EntityKind::AgentTaskRun, run_id)?;
        operation!(self, notify_after changes, |connection, dialect| {
            let Some(target) = diesel::sql_query(dialect.query(
                "SELECT a.id AS agent_id,a.owner_user_id FROM agent_task_runs r
                 JOIN agent_tasks t ON t.id=r.task_id JOIN agents a ON a.id=t.agent_id WHERE r.id=?"
            ))
            .bind::<IdentitySql, _>(run)
            .get_result::<ScheduleOwner>(connection)
            .await
            .optional()? else {
                return Ok(None);
            };
            let authority = match async {
                let connection = &mut *connection;
                Ok::<_, StoreError>(owned_agent_user!(connection, dialect, target.owner_user_id, target.agent_id))
            }.await {
                Ok(authority) => authority,
                Err(StoreError::NotFound) => return Ok(None),
                Err(error) => return Err(error),
            };
            if authority.desired_state == "DELETING" {
                return Ok(None);
            }
            let Some(current) = diesel::sql_query(dialect.query(
                "SELECT r.due_at,r.schedule_definition,r.finished_at,r.chat_message_id,t.due_at AS current_due_at,t.state AS task_state,r.server_publishable FROM agent_task_runs r
                 JOIN agent_tasks t ON t.id=r.task_id WHERE r.id=? AND t.agent_id=?"
            ))
            .bind::<IdentitySql, _>(run)
            .bind::<IdentitySql, _>(target.agent_id)
            .get_result::<ReminderRun>(connection)
            .await
            .optional()? else {
                return Ok(None);
            };
            if current.finished_at.is_some() {
                return Ok(current.chat_message_id.map(|id| id.to_dto(EntityKind::ConversationMessage)));
            }
            if !current.server_publishable {
                return Err(StoreError::InvalidTransition);
            }
            let definition: AgentTaskScheduleDefinition =
                serde_json::from_str(current.schedule_definition.as_deref().ok_or(StoreError::Integrity)?)
                    .map_err(|_| StoreError::Integrity)?;
            let AgentTaskSchedulePurpose::FixedReminder { message } = definition.purpose else {
                return Err(StoreError::InvalidTransition);
            };
            let message = ConversationText::parse(message).map_err(|_| StoreError::Integrity)?;
            let now = crate::directory::database_now!(connection, dialect);
            if current.task_state == "COMPLETED" {
                return Ok(None);
            }
            if now.saturating_sub(current.due_at) > DIRECT_REMINDER_GRACE_MS
                || current.current_due_at.is_some_and(|deadline| current.due_at > deadline)
            {
                diesel::sql_query(dialect.query(
                    "UPDATE agent_task_runs SET server_publishable=FALSE WHERE id=? AND finished_at IS NULL"
                )).bind::<IdentitySql,_>(run).execute(connection).await?;
                return Ok(None);
            }
            let conversation = task_conversation!(connection,dialect,target.agent_id,now);
            let receipt = super::messages::append_message!(
                connection,
                dialect,
                conversation,
                super::messages::MessageOrigin::Agent,
                message,
                now
            );
            let id = EntityId::from_dto(EntityKind::ConversationMessage, &receipt.id)?;
            diesel::sql_query(dialect.query(
                "UPDATE agent_task_runs SET finished_at=CASE WHEN admitted_at>? THEN admitted_at ELSE ? END,
                    result='SUCCEEDED',result_evidence='Posted to Chat.',chat_message_id=? WHERE id=?"
            ))
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(now)
            .bind::<IdentitySql, _>(id)
            .bind::<IdentitySql, _>(run)
            .execute(connection)
            .await?;
            changes.push(chapchoo_changes::Change::Conversation(receipt.conversation_id));
            changes.push(chapchoo_changes::Change::Agent(target.agent_id.to_dto(EntityKind::Agent)));
            Ok(Some(receipt.id))
        })
    }
}
