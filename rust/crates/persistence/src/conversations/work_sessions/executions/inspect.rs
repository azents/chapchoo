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
    pub queue_reason: Option<String>,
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
    #[diesel(sql_type = Nullable<Text>)]
    queue_reason: Option<String>,
}

macro_rules! overview {
    ($connection:expr, $dialect:expr, $agent:expr, $task:expr, $before:expr, $only:expr, $limit:expr) => {{
            let now = crate::directory::database_now!($connection, $dialect);
            let rows = diesel::sql_query($dialect.query(
                "WITH pending AS (
                     SELECT w.session_id,MAX(CASE WHEN w.replacement_for IS NOT NULL THEN 1 ELSE 0 END) AS has_resend
                     FROM work_session_instructions w WHERE w.state='PENDING' GROUP BY w.session_id
                 )
                 SELECT s.id,s.title,CASE WHEN e.id IS NULL AND s.starts_stopped_at IS NOT NULL THEN 'STOPPED'
                                          WHEN e.stop_requested_at IS NOT NULL AND e.state IN ('STARTING','RUNNING','UNCERTAIN') THEN 'STOPPING'
                                          WHEN pending.session_id IS NOT NULL THEN 'QUEUED'
                                          ELSE COALESCE(e.state,'QUEUED') END AS state,
                     CASE WHEN pending.session_id IS NOT NULL THEN NULL ELSE e.id END AS generation,s.replaces_session_id,
                     EXISTS(SELECT 1 FROM work_session_requests r
                            WHERE r.generation_id=e.id AND r.request_kind='PERMISSION' AND NOT r.closed AND r.answer IS NULL
                              AND e.state='RUNNING' AND e.stop_requested_at IS NULL AND r.deadline_at>?)
                       AS awaiting_approval,
                     (e.id IS NOT NULL AND e.stop_requested_at IS NOT NULL AND e.state IN ('STARTING','RUNNING','UNCERTAIN')) AS stopping,
                     ((t.state='ACTIVE' OR COALESCE(e.state='RUNNING',FALSE)) AND (e.id IS NULL
                         OR (e.state IN ('RESERVED','STARTING','RUNNING') AND e.stop_requested_at IS NULL)
                         OR (e.state IN ('FINISHED','FAILED','STOPPED') AND resume.id IS NOT NULL))) AS can_instruct,
                     CASE
                        WHEN t.state='PAUSED' THEN 'TASK_PAUSED'
                        WHEN (SELECT COUNT(*) FROM work_session_executions ox
                              JOIN work_sessions ws ON ws.id=ox.session_id
                              JOIN work_session_assignments wa ON wa.id=ws.assignment_id
                              WHERE wa.agent_id=a.agent_id
                                AND ox.state IN ('RESERVED','STARTING','RUNNING','UNCERTAIN'))
                             >= COALESCE((SELECT l.maximum FROM agent_work_session_limits l
                                           WHERE l.agent_id=a.agent_id),?) THEN 'CAPACITY'
                        ELSE 'WAITING_TO_START'
                     END AS queue_reason
                 FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                 JOIN agent_tasks t ON t.id=a.task_id AND t.agent_id=a.agent_id
                 LEFT JOIN work_session_executions e ON e.id=(
                   SELECT w.id FROM work_session_executions w WHERE w.session_id=s.id
                   ORDER BY w.attempt DESC LIMIT 1
                 )
                 LEFT JOIN work_session_executions resume ON resume.id=(
                   SELECT w.id FROM work_session_executions w
                   WHERE w.session_id=s.id AND w.thread_id IS NOT NULL
                   ORDER BY w.attempt DESC LIMIT 1
                 )
                 LEFT JOIN pending ON pending.session_id=s.id AND resume.id IS NOT NULL AND s.starts_stopped_at IS NULL
                   AND (e.state IN ('FINISHED','FAILED','STOPPED') OR (e.state='INTERRUPTED' AND pending.has_resend=1))
                 WHERE a.agent_id=? AND a.task_id=? AND (? IS NULL OR s.id<?)
                   AND (? IS NULL OR s.id=?) ORDER BY s.id DESC LIMIT ?",
            ))
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(i64::from(DEFAULT_WORK_SESSION_LIMIT))
            .bind::<IdentitySql, _>($agent)
            .bind::<IdentitySql, _>($task)
            .bind::<Nullable<IdentitySql>, _>($before)
            .bind::<Nullable<IdentitySql>, _>($before)
            .bind::<Nullable<IdentitySql>, _>($only)
            .bind::<Nullable<IdentitySql>, _>($only)
            .bind::<BigInt, _>($limit)
            .load::<Overview>($connection)
            .await?;
            rows
                .into_iter()
                .map(|row| WorkSessionOverview {
                    id: row.id.to_dto(EntityKind::WorkSession),
                    title: row.title,
                    can_stop: !row.stopping && matches!(row.state.as_str(), "QUEUED" | "RESERVED" | "STARTING" | "RUNNING" | "UNCERTAIN"),
                    can_instruct: row.can_instruct,
                    queue_reason: row.queue_reason.filter(|_| row.state == "QUEUED"),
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
        before: Option<&str>,
        limit: i64,
    ) -> Result<Vec<WorkSessionOverview>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, task_id)?;
        let before = before
            .map(|id| EntityId::from_dto(EntityKind::WorkSession, id))
            .transpose()?;
        operation!(self, |connection, dialect| {
            let _ = checked_route!(self, connection, dialect, route, agent);
            check_task_scope!(connection, dialect, agent, task);
            Ok(overview!(
                connection,
                dialect,
                agent,
                task,
                before,
                None::<EntityId>,
                limit
            ))
        })
    }
    pub async fn list_owner_work_sessions<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &TaskOwnerScope<'_>,
        before: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<(Vec<WorkSessionOverview>, u32), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, scope.task_id)?;
        let before = before
            .map(|id| EntityId::from_dto(EntityKind::WorkSession, id))
            .transpose()?;
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            check_task_scope!(connection, dialect, agent, task);
            let count = diesel::sql_query(dialect.query(
                "SELECT COUNT(*) AS total FROM work_sessions s
                 JOIN work_session_assignments a ON a.id=s.assignment_id
                 WHERE a.agent_id=? AND a.task_id=?",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .get_result::<Count>(connection)
            .await?
            .total;
            Ok((
                overview!(
                    connection,
                    dialect,
                    agent,
                    task,
                    before,
                    None::<EntityId>,
                    limit
                ),
                u32::try_from(count).map_err(|_| StoreError::Integrity)?,
            ))
        })
    }

    pub async fn owner_work_session<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &TaskOwnerScope<'_>,
        session: &str,
        now: i64,
    ) -> Result<WorkSessionOverview, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, scope.task_id)?;
        let session = EntityId::from_dto(EntityKind::WorkSession, session)?;
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            let rows: Vec<WorkSessionOverview> = overview!(
                connection,
                dialect,
                agent,
                task,
                None::<EntityId>,
                Some(session),
                1
            );
            rows.into_iter().next().ok_or(StoreError::NotFound)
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
        before: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<Vec<WorkCoordinationEvent>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, scope.task_id)?;
        let before = before
            .map(|id| EntityId::from_dto(EntityKind::WorkSessionInbox, id))
            .transpose()?;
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
                 WHERE a.agent_id=? AND a.task_id=? AND (? IS NULL OR i.id<?)
                 ORDER BY i.id DESC LIMIT ?",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .bind::<Nullable<IdentitySql>, _>(before)
            .bind::<Nullable<IdentitySql>, _>(before)
            .bind::<BigInt, _>(limit)
            .load::<WorkCoordinationEvent>(connection)
            .await?)
        })
    }
}
