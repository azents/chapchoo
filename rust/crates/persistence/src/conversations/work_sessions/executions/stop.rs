//! Freeze existing worker work before any native interrupt is issued.

use super::*;

impl Store {
    pub async fn stop_all_work_sessions<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, notify Agent(agent_id), |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            let stopped_at = crate::directory::database_now!(connection, dialect);
            diesel::sql_query(dialect.query(
                "UPDATE work_sessions SET starts_stopped_at=COALESCE(starts_stopped_at,?)
                 WHERE assignment_id IN (SELECT id FROM work_session_assignments WHERE agent_id=?)",
            ))
            .bind::<BigInt, _>(stopped_at)
            .bind::<IdentitySql, _>(agent)
            .execute(connection)
            .await?;
            diesel::sql_query(dialect.query(
                "UPDATE work_session_executions SET stop_requested_at=COALESCE(stop_requested_at,?),
                   state=CASE WHEN state='RESERVED' THEN 'STOPPED' ELSE state END
                 WHERE state IN ('RESERVED','STARTING','RUNNING','UNCERTAIN') AND session_id IN (
                   SELECT s.id FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                   WHERE a.agent_id=?
                 )",
            ))
            .bind::<BigInt, _>(stopped_at)
            .bind::<IdentitySql, _>(agent)
            .execute(connection)
            .await?;
            diesel::sql_query(dialect.query(
                "UPDATE work_session_instructions SET state=CASE WHEN state='POSSIBLE' THEN 'UNCERTAIN' ELSE 'STOPPED' END
                 WHERE state IN ('PENDING','POSSIBLE') AND session_id IN (
                   SELECT s.id FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                   WHERE a.agent_id=?
                 )",
            ))
            .bind::<IdentitySql, _>(agent)
            .execute(connection)
            .await?;
            diesel::sql_query(dialect.query(
                "UPDATE work_session_inbox SET reservation_until=NULL,
                 state=CASE WHEN state='POSSIBLE' THEN 'UNCERTAIN' ELSE 'STOPPED' END
                 WHERE state IN ('PENDING','RESERVED','POSSIBLE') AND session_id IN (
                   SELECT s.id FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                   WHERE a.agent_id=?
                 )",
            ))
            .bind::<IdentitySql, _>(agent)
            .execute(connection)
            .await?;
            Ok(())
        })
    }
}
