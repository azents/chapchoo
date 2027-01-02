//! Current session state for the main Agent and the private Task detail.

use super::*;
use diesel::sql_types::Bool;
use serde::Serialize;

#[derive(Serialize)]
pub struct WorkSessionOverview {
    pub id: String,
    pub title: String,
    pub state: String,
    pub generation: Option<String>,
    pub replaces: Option<String>,
    pub awaiting_approval: bool,
    pub can_stop: bool,
    pub can_instruct: bool,
}

impl fmt::Debug for WorkSessionOverview {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkSessionOverview([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
struct Overview {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = Text)]
    title: String,
    #[diesel(sql_type = Text)]
    state: String,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    generation: Option<EntityId>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    replaces_session_id: Option<EntityId>,
    #[diesel(sql_type = Bool)]
    awaiting_approval: bool,
    #[diesel(sql_type = Bool)]
    stopping: bool,
    #[diesel(sql_type = Bool)]
    can_instruct: bool,
}

macro_rules! overview {
    ($connection:expr, $dialect:expr, $agent:expr, $task:expr) => {{
            let now = crate::directory::database_now!($connection, $dialect);
            let rows = diesel::sql_query($dialect.query(
                "WITH pending AS (
                     SELECT DISTINCT w.session_id FROM work_session_instructions w WHERE w.state='PENDING'
                 )
                 SELECT s.id,s.title,CASE WHEN e.id IS NULL AND s.starts_stopped_at IS NOT NULL THEN 'STOPPED'
                                          WHEN e.stop_requested_at IS NOT NULL AND e.state IN ('STARTING','RUNNING','UNCERTAIN') THEN 'STOPPING'
                                          WHEN (e.state IN ('FINISHED','FAILED','STOPPED') AND resume.id IS NOT NULL AND pending.session_id IS NOT NULL AND s.starts_stopped_at IS NULL) THEN 'QUEUED'
                                          ELSE COALESCE(e.state,'QUEUED') END AS state,
                     CASE WHEN (e.state IN ('FINISHED','FAILED','STOPPED') AND resume.id IS NOT NULL AND pending.session_id IS NOT NULL AND s.starts_stopped_at IS NULL) THEN NULL ELSE e.id END AS generation,s.replaces_session_id,
                     EXISTS(SELECT 1 FROM work_session_requests r
                            WHERE r.generation_id=e.id AND r.request_kind='PERMISSION' AND NOT r.closed
                              AND e.state='RUNNING' AND e.stop_requested_at IS NULL AND r.deadline_at>?)
                       AS awaiting_approval,
                     (e.id IS NOT NULL AND e.stop_requested_at IS NOT NULL AND e.state IN ('STARTING','RUNNING','UNCERTAIN')) AS stopping,
                     ((t.state='ACTIVE' OR COALESCE(e.state='RUNNING',FALSE)) AND (e.id IS NULL
                         OR (e.state IN ('RESERVED','STARTING','RUNNING') AND e.stop_requested_at IS NULL)
                         OR (e.state IN ('FINISHED','FAILED','STOPPED') AND resume.id IS NOT NULL))) AS can_instruct
                 FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                 JOIN agent_tasks t ON t.id=a.task_id AND t.agent_id=a.agent_id
                 LEFT JOIN pending ON pending.session_id=s.id
                 LEFT JOIN work_session_executions e ON e.id=(
                   SELECT w.id FROM work_session_executions w WHERE w.session_id=s.id
                   ORDER BY w.attempt DESC LIMIT 1
                 )
                 LEFT JOIN work_session_executions resume ON resume.id=(
                   SELECT w.id FROM work_session_executions w
                   WHERE w.session_id=s.id AND w.thread_id IS NOT NULL
                   ORDER BY w.attempt DESC LIMIT 1
                 )
                 WHERE a.agent_id=? AND a.task_id=? ORDER BY s.created_at DESC,s.id DESC LIMIT 40",
            ))
            .bind::<BigInt, _>(now)
            .bind::<IdentitySql, _>($agent)
            .bind::<IdentitySql, _>($task)
            .load::<Overview>($connection)
            .await?;
            rows
                .into_iter()
                .map(|row| WorkSessionOverview {
                    id: row.id.to_dto(EntityKind::WorkSession),
                    title: row.title,
                    can_stop: !row.stopping && matches!(row.state.as_str(), "QUEUED" | "RESERVED" | "STARTING" | "RUNNING" | "UNCERTAIN"),
                    can_instruct: row.can_instruct,
                state: row.state,
                    generation: row
                        .generation
                        .map(|id| id.to_dto(EntityKind::WorkSessionExecution)),
                    replaces: row
                        .replaces_session_id
                        .map(|id| id.to_dto(EntityKind::WorkSession)),
                    awaiting_approval: row.awaiting_approval,
                })
                .collect()
    }};
}

impl Store {
    pub async fn inspect_agent_work_sessions(
        &self,
        route: WorkSessionRoute<'_>,
        task_id: &str,
    ) -> Result<Vec<WorkSessionOverview>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, task_id)?;
        operation!(self, |connection, dialect| {
            let _ = checked_route!(self, connection, dialect, route, agent);
            check_task_scope!(connection, dialect, agent, task);
            Ok(overview!(connection, dialect, agent, task))
        })
    }
    pub async fn list_owner_work_sessions<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &TaskOwnerScope<'_>,
        now: i64,
    ) -> Result<Vec<WorkSessionOverview>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, scope.task_id)?;
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            check_task_scope!(connection, dialect, agent, task);
            Ok(overview!(connection, dialect, agent, task))
        })
    }
}

#[derive(diesel::QueryableByName)]
pub struct WorkCoordinationEvent {
    #[diesel(sql_type = Text)]
    pub session_title: String,
    #[diesel(sql_type = Text)]
    pub kind: String,
    #[diesel(sql_type = BigInt)]
    pub occurred_at_ms: i64,
    #[diesel(sql_type = IdentitySql)]
    pub(crate) id: EntityId,
}

impl WorkCoordinationEvent {
    pub fn event_id(&self) -> String {
        self.id.to_dto(EntityKind::WorkSessionInbox)
    }
}

impl fmt::Debug for WorkCoordinationEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkCoordinationEvent([REDACTED])")
    }
}

impl Store {
    pub async fn owner_work_coordination<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &TaskOwnerScope<'_>,
        now: i64,
    ) -> Result<Vec<WorkCoordinationEvent>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, scope.task_id)?;
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            check_task_scope!(connection, dialect, agent, task);
            Ok(diesel::sql_query(dialect.query(
                "SELECT i.id,s.title AS session_title,i.kind,i.accepted_at AS occurred_at_ms
                 FROM work_session_inbox i JOIN work_sessions s ON s.id=i.session_id
                 JOIN work_session_assignments a ON a.id=s.assignment_id
                 WHERE a.agent_id=? AND a.task_id=?
                 ORDER BY i.accepted_at DESC,i.id DESC LIMIT 24",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .load::<WorkCoordinationEvent>(connection)
            .await?)
        })
    }
}
