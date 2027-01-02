//! Automatic recovery is a decision recorded against the original assignment.

use super::*;

pub struct WorkRecoveryDraft<'a> {
    pub task: TaskOwnerScope<'a>,
    pub failed_session: &'a str,
    pub request_id: &'a str,
    pub safe_repeat_reason: &'a str,
}

impl fmt::Debug for WorkRecoveryDraft<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkRecoveryDraft([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
struct Assignment {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = Bool)]
    active: bool,
    #[diesel(sql_type = Bool)]
    recovery_consumed: bool,
    #[diesel(sql_type = Nullable<Text>)]
    terminal: Option<String>,
}

#[derive(diesel::QueryableByName)]
struct Recovery {
    #[diesel(sql_type = IdentitySql)]
    replacement_session_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    failed_session_id: EntityId,
    #[diesel(sql_type = Text)]
    reason: String,
}

use diesel::sql_types::Bool;

impl Store {
    pub async fn queue_work_session_recovery(
        &self,
        route: WorkSessionRoute<'_>,
        draft: &WorkRecoveryDraft<'_>,
    ) -> Result<String, StoreError> {
        if route.agent_id != draft.task.agent_id {
            return Err(StoreError::NotFound);
        }
        if !(1..=128).contains(&draft.request_id.len())
            || !draft.request_id.bytes().all(|byte| byte.is_ascii_graphic())
            || draft.safe_repeat_reason.trim().is_empty()
            || draft.safe_repeat_reason.len() > 2048
            || draft.safe_repeat_reason.contains('\0')
        {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, draft.task.task_id)?;
        let broken = EntityId::from_dto(EntityKind::WorkSession, draft.failed_session)?;
        operation!(self, notify Agent(route.agent_id), |connection, dialect| {
            let _ = checked_route!(self, connection, dialect, route, agent);
            let assignment = diesel::sql_query(dialect.query(
                "SELECT a.id,a.recovery_consumed,(t.state='ACTIVE' AND s.starts_stopped_at IS NULL) AS active,
                     e.state AS terminal
                 FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                 JOIN agent_tasks t ON t.id=a.task_id AND t.agent_id=a.agent_id
                 LEFT JOIN work_session_executions e ON e.id=(
                   SELECT x.id FROM work_session_executions x WHERE x.session_id=s.id
                   ORDER BY x.lease_until DESC,x.id DESC LIMIT 1
                 )
                 WHERE s.id=? AND a.agent_id=? AND a.task_id=?",
            ))
            .bind::<IdentitySql, _>(broken)
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .get_result::<Assignment>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            let previous = diesel::sql_query(dialect.query(
                 "SELECT replacement_session_id,failed_session_id,reason FROM work_session_recoveries
                  WHERE assignment_id=? AND request_id=?",
            ))
            .bind::<IdentitySql, _>(assignment.id)
            .bind::<Text, _>(draft.request_id)
            .get_result::<Recovery>(connection)
            .await
            .optional()?;
            if let Some(previous) = previous {
                if previous.failed_session_id != broken || previous.reason != draft.safe_repeat_reason {
                    return Err(StoreError::Conflict);
                }
                return Ok(previous.replacement_session_id.to_dto(EntityKind::WorkSession));
            }
            if !assignment.active || assignment.recovery_consumed || assignment.terminal.as_deref() != Some("FAILED") {
                return Err(StoreError::InvalidTransition);
            }
            let now = crate::directory::database_now!(connection, dialect);
            let replacement = EntityId::generate(now)?;
            diesel::sql_query(dialect.query(
                "UPDATE work_session_assignments SET recovery_consumed=TRUE WHERE id=?",
            ))
            .bind::<IdentitySql, _>(assignment.id)
            .execute(connection)
            .await?;
            diesel::sql_query(dialect.query(
                "INSERT INTO work_sessions (id,assignment_id,initial_session,title,goal,handover,
                   requested_directory,created_at,replaces_session_id)
                 SELECT ?,assignment_id,FALSE,title,goal,handover,requested_directory,?,id
                 FROM work_sessions WHERE id=?",
            ))
            .bind::<IdentitySql, _>(replacement)
            .bind::<BigInt, _>(now)
            .bind::<IdentitySql, _>(broken)
            .execute(connection)
            .await?;
            diesel::sql_query(dialect.query(
                "INSERT INTO work_session_recoveries
                 (assignment_id,request_id,failed_session_id,replacement_session_id,reason) VALUES (?,?,?,?,?)",
            ))
            .bind::<IdentitySql, _>(assignment.id)
            .bind::<Text, _>(draft.request_id)
            .bind::<IdentitySql, _>(broken)
            .bind::<IdentitySql, _>(replacement)
            .bind::<Text, _>(draft.safe_repeat_reason)
            .execute(connection)
            .await?;
            timeline::project_assignment!(connection, dialect, replacement);
            Ok(replacement.to_dto(EntityKind::WorkSession))
        })
    }
}
