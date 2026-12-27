//! Durable connection-wait and same-account task recovery.

use super::{authority::owned_agent_user, *};
use diesel::sql_types::Bool;

pub(super) const MAX_WAIT_MS: i64 = 72 * 60 * 60 * 1000;
pub(super) const UNACKNOWLEDGED_GRANT_MS: i64 = 60 * 1000;

#[derive(diesel::QueryableByName)]
pub(super) struct Present {
    #[diesel(sql_type=Bool)]
    pub(super) present: bool,
}

#[derive(diesel::QueryableByName)]
struct WaitingRun {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    agent_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    owner_user_id: EntityId,
}

#[derive(diesel::QueryableByName)]
struct Wait {
    #[diesel(sql_type=Nullable<BigInt>)]
    since: Option<i64>,
    #[diesel(sql_type=BigInt)]
    elapsed: i64,
    #[diesel(sql_type=Bool)]
    blocked_on_connection: bool,
    #[diesel(sql_type=Bool)]
    waiting_on_approval: bool,
}

const ROUTABLE: &str = "
    SELECT 1 FROM current_connector_executions b
    JOIN computer_executions e ON e.id=b.execution_id AND e.retired_at IS NULL
    JOIN connector_connections r ON r.computer_id=b.computer_id AND r.expires_at>?
      AND (r.local_agent_id=b.local_agent_id OR (r.local_agent_id IS NULL AND b.local_agent_id IS NULL))
    JOIN connector_sessions s ON s.id=r.session_id AND s.execution_id=e.id AND s.revoked_at IS NULL AND s.expires_at>?
    JOIN control_instances l ON l.id=r.control_id AND l.draining=FALSE AND l.expires_at>?
    JOIN execution_authentication_applications a ON a.agent_id=t.agent_id AND a.execution_id=b.execution_id AND a.is_current=TRUE
    WHERE b.computer_id=g.computer_id AND (b.local_agent_id IS NULL OR b.local_agent_id=t.agent_id)";

impl Store {
    pub async fn agent_tasks_waiting_for_connection<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        agent_id: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let owner = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            if owner.desired_state == "DELETING" {
                return Err(StoreError::NotFound);
            }
            let current = crate::directory::database_now!(connection, dialect);
            let query = format!(
                "SELECT EXISTS(SELECT 1 FROM agent_task_runs r
                 JOIN agent_tasks t ON t.id=r.task_id JOIN agents g ON g.id=t.agent_id
                 WHERE g.id=? AND t.state='ACTIVE' AND r.finished_at IS NULL
                   AND r.connection_wait_started_at IS NOT NULL AND NOT EXISTS({ROUTABLE})) AS present"
            );
            Ok(diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(agent)
                .bind::<BigInt, _>(current)
                .bind::<BigInt, _>(current)
                .bind::<BigInt, _>(current)
                .get_result::<Present>(connection)
                .await?
                .present)
        })
    }

    pub async fn maintain_agent_task_connections(&self) -> Result<(), StoreError> {
        let rows = operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let sql=format!(
                "SELECT r.id,g.id AS agent_id,g.owner_user_id FROM agent_task_runs r
                 JOIN agent_tasks t ON t.id=r.task_id JOIN agents g ON g.id=t.agent_id
                 JOIN memberships m ON m.team_id=g.team_id AND m.user_id=g.owner_user_id
                 WHERE r.finished_at IS NULL AND r.server_publishable=FALSE AND (
                    (r.connection_wait_started_at IS NULL AND (NOT EXISTS({ROUTABLE}) OR EXISTS (
                       SELECT 1 FROM agent_task_dispatch_runs x JOIN agent_task_dispatches d ON d.id=x.dispatch_id
                       WHERE x.run_id=r.id AND x.current=TRUE AND d.ended_at IS NULL AND d.accepted_work IS NULL AND d.issued_at<=?)))
                    OR r.connection_wait_ms + CASE WHEN r.connection_wait_started_at IS NULL OR r.connection_wait_started_at>? THEN 0
                        ELSE ?-r.connection_wait_started_at END>=?
                 ) ORDER BY r.admitted_at,r.id LIMIT 64"
            );
            Ok(diesel::sql_query(dialect.query(&sql))
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now.saturating_sub(UNACKNOWLEDGED_GRANT_MS))
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(MAX_WAIT_MS)
                .load::<WaitingRun>(connection)
                .await?)
        })?;
        for run in rows {
            self.maintain_agent_task_wait(run).await?;
        }
        Ok(())
    }

    async fn maintain_agent_task_wait(&self, run: WaitingRun) -> Result<(), StoreError> {
        operation!(self, notify_after changes, |connection, dialect| {
            let owner = async {
                let connection = &mut *connection;
                Ok::<_, StoreError>(owned_agent_user!(
                    connection,
                    dialect,
                    run.owner_user_id,
                    run.agent_id
                ))
            }
            .await;
            match owner {
                Ok(owner) if owner.desired_state != "DELETING" => {}
                Ok(_) | Err(StoreError::NotFound) => return Ok(()),
                Err(error) => return Err(error),
            }
            let now = crate::directory::database_now!(connection, dialect);
            let sql=format!(
                "SELECT r.connection_wait_started_at AS since,r.connection_wait_ms AS elapsed,
                 (NOT EXISTS({ROUTABLE}) OR EXISTS(
                    SELECT 1 FROM agent_task_dispatch_runs x JOIN agent_task_dispatches d ON d.id=x.dispatch_id
                    WHERE x.run_id=r.id AND x.current=TRUE AND d.ended_at IS NULL AND d.accepted_work IS NULL AND d.issued_at<=?
                 )) AS blocked_on_connection,
                 EXISTS(SELECT 1 FROM agent_task_dispatch_runs x JOIN agent_task_dispatches d ON d.id=x.dispatch_id
                    JOIN conversation_requests p ON p.conversation_id=d.conversation_id AND p.execution_id=d.execution_id
                       AND p.source_snapshot=d.source_snapshot AND p.native_session_id=d.native_session_id
                       AND p.approval_work_id=d.accepted_work
                    WHERE x.run_id=r.id AND x.current=TRUE AND d.ended_at IS NULL
                      AND p.is_open=TRUE AND p.approval_expired_at IS NULL AND p.approval_deadline_at>?
                      AND NOT EXISTS (SELECT 1 FROM conversation_answers a WHERE a.conversation_id=p.conversation_id
                                       AND a.responder_token=p.responder_token)) AS waiting_on_approval
                 FROM agent_task_runs r JOIN agent_tasks t ON t.id=r.task_id JOIN agents g ON g.id=t.agent_id
                 WHERE r.id=? AND r.finished_at IS NULL AND r.server_publishable=FALSE"
            );
            let Some(wait) = diesel::sql_query(dialect.query(&sql))
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now.saturating_sub(UNACKNOWLEDGED_GRANT_MS))
                .bind::<BigInt, _>(now)
                .bind::<IdentitySql, _>(run.id)
                .get_result::<Wait>(connection)
                .await
                .optional()?
            else {
                return Ok(());
            };
            if wait.waiting_on_approval {
                if let Some(since) = wait.since {
                    diesel::sql_query(dialect.query(
                        "UPDATE agent_task_runs SET connection_wait_ms=?,connection_wait_started_at=NULL WHERE id=?"
                    )).bind::<BigInt,_>(wait.elapsed.saturating_add(now.saturating_sub(since).max(0)))
                      .bind::<IdentitySql,_>(run.id).execute(connection).await?;
                }
                return Ok(());
            }
            if wait.since.is_none() && wait.blocked_on_connection {
                changes.push(chapchoo_changes::Change::Agent(
                    run.agent_id.to_dto(EntityKind::Agent)
                ));
                diesel::sql_query(
                    dialect.query(
                        "UPDATE agent_task_runs SET connection_wait_started_at=? WHERE id=?",
                    ),
                )
                .bind::<BigInt, _>(now)
                .bind::<IdentitySql, _>(run.id)
                .execute(connection)
                .await?;
            }
            let elapsed = wait.elapsed.saturating_add(
                wait.since
                    .map_or(0, |since| now.saturating_sub(since).max(0)),
            );
            if elapsed >= MAX_WAIT_MS {
                changes.push(chapchoo_changes::Change::Agent(
                    run.agent_id.to_dto(EntityKind::Agent)
                ));
                diesel::sql_query(dialect.query(
                    "UPDATE agent_task_runs SET finished_at=CASE WHEN admitted_at>? THEN admitted_at ELSE ? END,
                       connection_wait_ms=?,connection_wait_started_at=NULL,result='FAILED',
                       result_evidence='No usable Computer connection was recovered within the task’s 72-hour wait limit.',
                       report_body='I could not finish this task because I could not recover its Computer connection within 72 hours. Check the target for any changes before repeating an external action.',
                       report_priority='PROMPT' WHERE id=? AND finished_at IS NULL"
                )).bind::<BigInt,_>(now).bind::<BigInt,_>(now).bind::<BigInt,_>(elapsed)
                  .bind::<IdentitySql,_>(run.id).execute(connection).await?;
                diesel::sql_query(dialect.query(
                    "UPDATE agent_task_dispatches SET ended_at=?,ending='BOUND_EXHAUSTED'
                     WHERE ended_at IS NULL AND id IN (SELECT x.dispatch_id FROM agent_task_dispatch_runs x WHERE x.run_id=?)
                       AND NOT EXISTS (SELECT 1 FROM agent_task_dispatch_runs y JOIN agent_task_runs r ON r.id=y.run_id
                                     WHERE y.dispatch_id=agent_task_dispatches.id AND r.finished_at IS NULL)"
                )).bind::<BigInt,_>(now).bind::<IdentitySql,_>(run.id).execute(connection).await?;
                diesel::sql_query(
                    dialect
                        .query("UPDATE agent_task_dispatch_runs SET current=FALSE WHERE run_id=?"),
                )
                .bind::<IdentitySql, _>(run.id)
                .execute(connection)
                .await?;
            }
            Ok(())
        })
    }
}

macro_rules! end_connection_wait {
    ($conn:expr,$dialect:expr,$dispatch:expr,$now:expr) => {{
        diesel::sql_query($dialect.query(
            "UPDATE agent_task_runs SET connection_wait_ms=connection_wait_ms+
                CASE WHEN connection_wait_started_at>? THEN 0 ELSE ?-connection_wait_started_at END,
                connection_wait_started_at=NULL
             WHERE finished_at IS NULL AND connection_wait_started_at IS NOT NULL AND id IN (
                 SELECT run_id FROM agent_task_dispatch_runs WHERE dispatch_id=? AND current=TRUE)",
        ))
        .bind::<BigInt, _>($now)
        .bind::<BigInt, _>($now)
        .bind::<IdentitySql, _>($dispatch)
        .execute($conn)
        .await?;
    }};
}
pub(super) use end_connection_wait;

// The newer actual working launch proves that prior accepted work no longer
// owns this lane. A missing prior insertion never proves non-publication.
macro_rules! reconcile_task_launch {
    ($conn:expr,$dialect:expr,$id:expr,$launch:expr,$snapshot:expr,$native:expr,$auth:expr,$selection:expr,$work:expr,$now:expr) => {{
        if let Some(work)=$work {
            diesel::sql_query($dialect.query(
                "UPDATE agent_task_runs SET connection_wait_ms=connection_wait_ms+
                    CASE WHEN connection_wait_started_at>? THEN 0 ELSE ?-connection_wait_started_at END,
                    connection_wait_started_at=NULL
                 WHERE finished_at IS NULL AND connection_wait_started_at IS NOT NULL AND id IN (
                    SELECT x.run_id FROM agent_task_dispatch_runs x JOIN agent_task_dispatches d ON d.id=x.dispatch_id
                    WHERE x.current=TRUE AND d.ended_at IS NULL AND d.conversation_id=? AND d.launch_operation_id=?
                      AND d.source_snapshot=? AND d.native_session_id=? AND d.accepted_work=?)"
            )).bind::<BigInt,_>($now).bind::<BigInt,_>($now).bind::<IdentitySql,_>($id).bind::<IdentitySql,_>($launch)
              .bind::<Text,_>($snapshot).bind::<Text,_>($native).bind::<Text,_>(work).execute($conn).await?;
        }
        diesel::sql_query($dialect.query(
            "UPDATE agent_task_runs SET finished_at=CASE WHEN admitted_at>? THEN admitted_at ELSE ? END,
                result='FAILED',result_evidence='The applied account changed before the original task could be reconciled.',
                report_body='I stopped this execution because the connected account changed. Check the original account for any effects before trying again.',
                report_priority='PROMPT'
             WHERE finished_at IS NULL AND id IN (
                SELECT x.run_id FROM agent_task_dispatch_runs x JOIN agent_task_dispatches d ON d.id=x.dispatch_id
                WHERE x.current=TRUE AND d.conversation_id=? AND d.ended_at IS NULL AND d.launch_operation_id<>?
                 AND (d.authentication_id<>? OR d.auth_selection<>?))"
        )).bind::<BigInt,_>($now).bind::<BigInt,_>($now).bind::<IdentitySql,_>($id).bind::<IdentitySql,_>($launch)
          .bind::<IdentitySql,_>($auth).bind::<Text,_>($selection).execute($conn).await?;
        diesel::sql_query($dialect.query(
            "UPDATE agent_task_dispatches SET ended_at=?,ending='REPLACED'
             WHERE conversation_id=? AND launch_operation_id<>? AND ended_at IS NULL AND (
                accepted_work IS NOT NULL OR NOT EXISTS (SELECT 1 FROM agent_task_dispatch_runs x
                JOIN agent_task_runs r ON r.id=x.run_id AND r.finished_at IS NULL WHERE x.dispatch_id=agent_task_dispatches.id))"
        )).bind::<BigInt,_>($now).bind::<IdentitySql,_>($id).bind::<IdentitySql,_>($launch).execute($conn).await?;
        diesel::sql_query($dialect.query(
            "UPDATE agent_task_dispatch_runs SET current=FALSE WHERE current=TRUE AND dispatch_id IN (
                SELECT id FROM agent_task_dispatches WHERE conversation_id=? AND ended_at IS NOT NULL)"
        )).bind::<IdentitySql,_>($id).execute($conn).await?;
    }};
}
pub(super) use reconcile_task_launch;
