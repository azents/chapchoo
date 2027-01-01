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
            let now = crate::directory::database_now!(connection, dialect);
            let rows = diesel::sql_query(dialect.query(
                "SELECT s.id,s.title,CASE WHEN e.id IS NULL AND s.starts_stopped_at IS NOT NULL THEN 'STOPPED'
                                          ELSE COALESCE(e.state,'QUEUED') END AS state,
                     e.id AS generation,s.replaces_session_id,
                     EXISTS(SELECT 1 FROM work_session_requests r
                            WHERE r.generation_id=e.id AND r.request_kind='PERMISSION' AND NOT r.closed
                              AND e.state='RUNNING' AND e.stop_requested_at IS NULL AND r.deadline_at>?)
                       AS awaiting_approval
                 FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                 LEFT JOIN work_session_executions e ON e.id=(
                   SELECT w.id FROM work_session_executions w WHERE w.session_id=s.id
                   ORDER BY w.lease_until DESC,w.id DESC LIMIT 1
                 )
                 WHERE a.agent_id=? AND a.task_id=? ORDER BY s.created_at DESC,s.id DESC LIMIT 40",
            ))
            .bind::<BigInt, _>(now)
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .load::<Overview>(connection)
            .await?;
            Ok(rows
                .into_iter()
                .map(|row| WorkSessionOverview {
                    id: row.id.to_dto(EntityKind::WorkSession),
                    title: row.title,
                    state: row.state,
                    generation: row
                        .generation
                        .map(|id| id.to_dto(EntityKind::WorkSessionExecution)),
                    replaces: row
                        .replaces_session_id
                        .map(|id| id.to_dto(EntityKind::WorkSession)),
                    awaiting_approval: row.awaiting_approval,
                })
                .collect())
        })
    }
}
