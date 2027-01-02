//! Scoped assignment identity and owner preferences for delegated work.

use super::{authority::LockedTeam, tasks::admit_agent_task, *};
use crate::{ConnectorSource, OwnerAdmission};
use chapchoo_crypto::payload_fingerprint;
use diesel::QueryableByName;

pub const DEFAULT_WORK_SESSION_LIMIT: u32 = 5;

#[derive(serde::Serialize)]
pub struct WorkSessionAssignment<'a> {
    pub title: &'a str,
    pub goal: &'a str,
    pub handover: Option<&'a str>,
    pub requested_directory: Option<&'a str>,
}

impl fmt::Debug for WorkSessionAssignment<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkSessionAssignment([REDACTED])")
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct WorkSessionSummary {
    pub id: String,
    pub title: String,
    pub created_at_ms: i64,
}

impl fmt::Debug for WorkSessionSummary {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkSessionSummary([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
struct SessionRow {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = Text)]
    title: String,
    #[diesel(sql_type = BigInt)]
    created_at: i64,
}

impl From<SessionRow> for WorkSessionSummary {
    fn from(row: SessionRow) -> Self {
        Self {
            id: row.id.to_dto(EntityKind::WorkSession),
            title: row.title,
            created_at_ms: row.created_at,
        }
    }
}

#[derive(diesel::QueryableByName)]
struct OriginalAssignment {
    #[diesel(embed)]
    session: SessionRow,
    #[diesel(sql_type = Binary)]
    request_fingerprint: Vec<u8>,
}

#[derive(diesel::QueryableByName)]
struct SessionLimit {
    #[diesel(sql_type = BigInt)]
    maximum: i64,
}

macro_rules! check_task_scope {
    ($connection:expr, $dialect:expr, $agent:expr, $task:expr) => {
        diesel::sql_query($dialect.query("SELECT id FROM agent_tasks WHERE agent_id=? AND id=?"))
            .bind::<IdentitySql, _>($agent)
            .bind::<IdentitySql, _>($task)
            .get_result::<LockedTeam>($connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
    };
}

macro_rules! check_main_source {
    ($store:expr, $connection:expr, $dialect:expr, $source:expr, $conversation:expr, $agent:expr) => {{
        let conversation = EntityId::from_dto(EntityKind::Conversation, $conversation)?;
        admit_agent_task!(
            $store, $connection, $dialect,
            AgentTaskAuthority::WorkingAgent { source: $source, conversation_id: $conversation },
            $agent
        );
        diesel::sql_query($dialect.query(
            "SELECT conversation_id AS id FROM agent_conversations WHERE agent_id=? AND conversation_id=?",
        ))
        .bind::<IdentitySql, _>($agent)
        .bind::<IdentitySql, _>(conversation)
        .get_result::<LockedTeam>($connection)
        .await
        .optional()?
        .ok_or(StoreError::NotFound)?;
    }};
}

macro_rules! allow_main_delegation {
    ($connection:expr, $dialect:expr, $agent:expr, $conversation:expr) => {{
        let conversation = EntityId::from_dto(EntityKind::Conversation, $conversation)?;
        let stopped = diesel::sql_query($dialect.query(
            "SELECT stop.id FROM agent_all_work_stops request
             JOIN conversation_stops stop ON stop.id=request.stop_id
             JOIN conversation_native_state n ON n.conversation_id=stop.conversation_id
               AND n.work_id=stop.work_id AND n.execution_id=stop.execution_id
               AND n.source_snapshot=stop.source_snapshot AND n.native_session_id=stop.native_session_id
             WHERE request.agent_id=? AND n.conversation_id=? LIMIT 1",
        ))
        .bind::<IdentitySql, _>($agent)
        .bind::<IdentitySql, _>(conversation)
        .get_result::<LockedTeam>($connection)
        .await
        .optional()?;
        if stopped.is_some() { return Err(StoreError::InvalidTransition); }
    }};
}

pub(super) mod executions;
pub use executions::{
    ReservedWorkSession, WorkApprovalPage, WorkApprovalQuery, WorkCoordinationEvent,
    WorkInboxNotice, WorkInboxOutcome, WorkInstruction, WorkInstructionDraft, WorkOwnerLiveRequest,
    WorkRecoveryDraft, WorkReport, WorkReportKind, WorkRequestObservation, WorkRequestOwnerScope,
    WorkSessionLaunchAdmission, WorkSessionOverview, WorkSessionRoute, WorkSessionTerminal,
    WorkTimelineField, WorkTimelineItem, WorkTimelinePage, WorkTimelineRead,
};

// Preserve room for the scoped identifiers and metadata in the 64 KiB RPC envelope.
const WORK_SESSION_WIRE_CONTENT_BYTES: usize = 56 * 1024;

fn validate_assignment(
    request_id: &str,
    assignment: &WorkSessionAssignment<'_>,
) -> Result<(), StoreError> {
    let content = [
        Some(assignment.goal),
        assignment.handover,
        assignment.requested_directory,
    ];
    if !(1..=128).contains(&request_id.len())
        || !request_id.bytes().all(|byte| byte.is_ascii_graphic())
        || !super::tasks::valid_display_line(assignment.title)
        || assignment.goal.trim().is_empty()
        || content
            .into_iter()
            .flatten()
            .any(|value| value.contains('\0'))
        || content.into_iter().flatten().map(str::len).sum::<usize>()
            > WORK_SESSION_WIRE_CONTENT_BYTES
        || assignment
            .requested_directory
            .is_some_and(|value| value.trim().is_empty())
    {
        return Err(StoreError::InvalidInput);
    }
    Ok(())
}

impl Store {
    pub async fn work_sessions_available(
        &self,
        route: WorkSessionRoute<'_>,
    ) -> Result<bool, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        operation!(self, |connection, dialect| {
            // Take the team lock before the connector lock, as other conversation operations do.
            check_main_source!(
                self,
                connection,
                dialect,
                route.source,
                route.main_conversation_id,
                agent
            );
            let connector = super::authority::connector!(connection, dialect, route.source);
            Ok(connector.work_sessions)
        })
    }

    /// Record the main runtime's intent. Launch authority is rechecked by the dispatcher.
    pub async fn accept_work_session_assignment(
        &self,
        source: &ConnectorSource<'_>,
        main_conversation_id: &str,
        scope: TaskOwnerScope<'_>,
        request_id: &str,
        assignment: WorkSessionAssignment<'_>,
    ) -> Result<WorkSessionSummary, StoreError> {
        validate_assignment(request_id, &assignment)?;
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, scope.task_id)?;
        let payload = serde_json::to_vec(&assignment).map_err(|_| StoreError::InvalidInput)?;
        let fingerprint = payload_fingerprint(
            "work-session-assignment-v1",
            &[scope.task_id.as_bytes(), &payload],
        );
        operation!(self, notify Agent(scope.agent_id), |connection, dialect| {
            check_main_source!(self, connection, dialect, source, main_conversation_id, agent);
            check_task_scope!(connection, dialect, agent, task);

            let original = diesel::sql_query(dialect.query(
                "SELECT s.id,s.title,s.created_at,a.request_fingerprint
                 FROM work_session_assignments a
                 JOIN work_sessions s ON s.assignment_id=a.id AND s.initial_session
                 WHERE a.agent_id=? AND a.request_id=?",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<Text, _>(request_id)
            .get_result::<OriginalAssignment>(connection)
            .await
            .optional()?;
            if let Some(original) = original {
                if original.request_fingerprint.as_slice() != fingerprint.as_slice() {
                    return Err(StoreError::Conflict);
                }
                return Ok(original.session.into());
            }

            allow_main_delegation!(connection, dialect, agent, main_conversation_id);
            diesel::sql_query(dialect.query(
                "SELECT id FROM agent_tasks WHERE agent_id=? AND id=? AND state='ACTIVE'",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .get_result::<LockedTeam>(connection)
            .await
            .optional()?
            .ok_or(StoreError::InvalidTransition)?;
            let created_at = crate::directory::database_now!(connection, dialect);
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_task_review_clocks(agent_id,anchor_at) VALUES(?,?) ON CONFLICT(agent_id) DO NOTHING",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<BigInt, _>(created_at)
            .execute(connection)
            .await?;
            let assignment_id = EntityId::generate(created_at)?;
            let session_id = EntityId::generate(created_at)?;
            diesel::sql_query(dialect.query(
                "INSERT INTO work_session_assignments
                    (id,agent_id,task_id,request_id,request_fingerprint,created_at,arrival)
                 SELECT ?,?,?,?,?,?,COALESCE(MAX(arrival),0)+1
                 FROM work_session_assignments WHERE agent_id=?",
            ))
            .bind::<IdentitySql, _>(assignment_id)
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .bind::<Text, _>(request_id)
            .bind::<Binary, _>(fingerprint.as_slice())
            .bind::<BigInt, _>(created_at)
            .bind::<IdentitySql, _>(agent)
            .execute(connection)
            .await?;
            let row = diesel::sql_query(dialect.query(
                "INSERT INTO work_sessions
                    (id,assignment_id,initial_session,title,goal,handover,requested_directory,created_at)
                 VALUES (?,?,TRUE,?,?,?,?,?) RETURNING id,title,created_at",
            ))
            .bind::<IdentitySql, _>(session_id)
            .bind::<IdentitySql, _>(assignment_id)
            .bind::<Text, _>(assignment.title)
            .bind::<Text, _>(assignment.goal)
            .bind::<Nullable<Text>, _>(assignment.handover)
            .bind::<Nullable<Text>, _>(assignment.requested_directory)
            .bind::<BigInt, _>(created_at)
            .get_result::<SessionRow>(connection)
            .await?;
            executions::timeline::project_assignment!(connection, dialect, session_id);
            Ok(row.into())
        })
    }

    pub async fn work_sessions<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: TaskOwnerScope<'_>,
        before: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<Vec<WorkSessionSummary>, StoreError> {
        if !(1..=super::tasks::MAX_PAGE_SIZE).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, scope.task_id)?;
        let cursor = before
            .map(|id| EntityId::from_dto(EntityKind::WorkSession, id))
            .transpose()?;
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            check_task_scope!(connection, dialect, agent, task);
            let rows = diesel::sql_query(dialect.query(
                "SELECT s.id,s.title,s.created_at FROM work_sessions s
                 JOIN work_session_assignments a ON a.id=s.assignment_id
                 WHERE a.agent_id=? AND a.task_id=? AND (? IS NULL OR s.id<?)
                 ORDER BY s.id DESC LIMIT ?",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .bind::<Nullable<IdentitySql>, _>(cursor)
            .bind::<Nullable<IdentitySql>, _>(cursor)
            .bind::<BigInt, _>(limit)
            .load::<SessionRow>(connection)
            .await?;
            Ok(rows.into_iter().map(WorkSessionSummary::from).collect())
        })
    }

    pub async fn work_session_limit<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        now: i64,
    ) -> Result<u32, StoreError> {
        Ok(self
            .work_session_limit_override(actor, agent_id, now)
            .await?
            .unwrap_or(DEFAULT_WORK_SESSION_LIMIT))
    }

    pub async fn work_session_limit_override<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        now: i64,
    ) -> Result<Option<u32>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            let setting = diesel::sql_query(
                dialect.query("SELECT maximum FROM agent_work_session_limits WHERE agent_id=?"),
            )
            .bind::<IdentitySql, _>(agent)
            .get_result::<SessionLimit>(connection)
            .await
            .optional()?;
            setting
                .map(|row| u32::try_from(row.maximum).map_err(|_| StoreError::Integrity))
                .transpose()
        })
    }

    pub async fn set_work_session_limit<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        maximum: Option<u32>,
        now: i64,
    ) -> Result<u32, StoreError> {
        if maximum == Some(0) {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, notify Agent(agent_id), |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            if let Some(maximum) = maximum {
                diesel::sql_query(dialect.query(
                    "INSERT INTO agent_work_session_limits (agent_id, maximum) VALUES (?,?)
                     ON CONFLICT (agent_id) DO UPDATE SET maximum=excluded.maximum",
                ))
                .bind::<IdentitySql, _>(agent)
                .bind::<BigInt, _>(i64::from(maximum))
                .execute(connection)
                .await?;
            } else {
                diesel::sql_query(dialect.query("DELETE FROM agent_work_session_limits WHERE agent_id=?"))
                    .bind::<IdentitySql, _>(agent)
                    .execute(connection)
                    .await?;
            }
            Ok(maximum.unwrap_or(DEFAULT_WORK_SESSION_LIMIT))
        })
    }
}
