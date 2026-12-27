//! Individually moved occurrences preserve the underlying calendar.

use super::*;
use serde::Serialize;

pub struct OccurrenceMove<'a> {
    pub task_id: &'a str,
    pub schedule_id: &'a str,
    pub request_id: &'a str,
    pub task_revision: i64,
    pub original_at_ms: i64,
    pub moved_at_ms: i64,
}

impl fmt::Debug for OccurrenceMove<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("OccurrenceMove([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
struct MoveRow {
    #[diesel(sql_type=BigInt)]
    original_at: i64,
    #[diesel(sql_type=BigInt)]
    moved_at: i64,
    #[diesel(sql_type=Bool)]
    consumed: bool,
}

#[derive(diesel::QueryableByName)]
struct MoveAuthority {
    #[diesel(sql_type=BigInt)]
    revision: i64,
    #[diesel(sql_type=Text)]
    definition: String,
    #[diesel(sql_type=Nullable<BigInt>)]
    next_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    pending_at: Option<i64>,
    #[diesel(sql_type=Bool)]
    completed: bool,
}

#[derive(diesel::QueryableByName, Serialize)]
pub struct TaskScheduleTiming {
    #[serde(skip)]
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=Nullable<BigInt>)]
    pub next_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    pub pending_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    pub original_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    pub moved_at: Option<i64>,
    #[diesel(sql_type=Text)]
    pub definition: String,
}

impl TaskScheduleTiming {
    pub fn id(&self) -> String {
        self.id.to_dto(EntityKind::AgentTaskSchedule)
    }
}

impl fmt::Debug for TaskScheduleTiming {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("TaskScheduleTiming([REDACTED])")
    }
}

impl Store {
    pub async fn agent_task_schedule_timings(
        &self,
        authority: AgentTaskAuthority<'_>,
        agent_id: &str,
        task_id: &str,
    ) -> Result<Vec<TaskScheduleTiming>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, task_id)?;
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            Ok(diesel::sql_query(dialect.query(
                "SELECT s.id,s.definition,s.next_at,s.pending_at,m.original_at,m.moved_at
                 FROM agent_task_schedules s JOIN agent_tasks t ON t.id=s.task_id
                 LEFT JOIN agent_task_occurrence_moves m
                   ON m.schedule_id=s.id AND m.is_current=TRUE AND m.consumed=FALSE
                  AND m.moved_at=(SELECT min(moved_at) FROM agent_task_occurrence_moves WHERE schedule_id=s.id AND is_current=TRUE AND consumed=FALSE)
                 WHERE t.id=? AND t.agent_id=? ORDER BY COALESCE(s.next_at,m.moved_at),s.id LIMIT 50"
            )).bind::<IdentitySql,_>(task).bind::<IdentitySql,_>(agent)
              .load::<TaskScheduleTiming>(connection).await?)
        })
    }

    pub async fn move_agent_task_occurrence(
        &self,
        authority: AgentTaskAuthority<'_>,
        agent_id: &str,
        change: &OccurrenceMove<'_>,
    ) -> Result<(), StoreError> {
        request_id(change.request_id)?;
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, change.task_id)?;
        let schedule = EntityId::from_dto(EntityKind::AgentTaskSchedule, change.schedule_id)?;
        let original = change.original_at_ms;
        let moved = change.moved_at_ms;
        operation!(self, notify Agent(agent_id), |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            let current=diesel::sql_query(dialect.query(
                "SELECT t.revision,s.definition,s.next_at,s.pending_at,(t.state='COMPLETED') AS completed
                 FROM agent_task_schedules s JOIN agent_tasks t ON t.id=s.task_id WHERE s.id=? AND t.id=? AND t.agent_id=?"
            )).bind::<IdentitySql,_>(schedule).bind::<IdentitySql,_>(task).bind::<IdentitySql,_>(agent)
              .get_result::<MoveAuthority>(connection).await.optional()?.ok_or(StoreError::NotFound)?;
            let replay=diesel::sql_query(dialect.query(
                "SELECT original_at,moved_at,consumed FROM agent_task_occurrence_moves WHERE schedule_id=? AND request_id=?"
            )).bind::<IdentitySql,_>(schedule).bind::<Text,_>(change.request_id)
              .get_result::<MoveRow>(connection).await.optional()?;
            if let Some(replay)=replay {
                if replay.original_at==original && replay.moved_at==moved {
                    return Ok(());
                }
                return Err(StoreError::Conflict);
            }
            if current.revision!=change.task_revision {
                return Err(StoreError::Conflict);
            }
            let now = crate::directory::database_now!(connection,dialect);
            let previous=diesel::sql_query(dialect.query(
                "SELECT original_at,moved_at,consumed FROM agent_task_occurrence_moves WHERE schedule_id=? AND original_at=? AND is_current=TRUE"
            )).bind::<IdentitySql,_>(schedule).bind::<BigInt,_>(original)
              .get_result::<MoveRow>(connection).await.optional()?;
            if current.completed || moved <= now || previous.as_ref().is_some_and(|m| m.consumed)
                || (previous.is_none() && current.pending_at!=Some(original)
                    && current.next_at.is_none_or(|next| original<next))
            {
                return Err(StoreError::InvalidTransition);
            }
            let definition: AgentTaskScheduleDefinition =
                serde_json::from_str(&current.definition).map_err(|_| StoreError::Integrity)?;
            if definition.before_task_due_ms.is_some() {
                return Err(StoreError::InvalidTransition);
            }
            let time=definition.time_at(definition.first_at_ms).map_err(|_| StoreError::Integrity)?;
            let occurrence=|at| {
                time.occurrence_window(at,at).map(|window|window.latest_due_at_ms==Some(at))
                    .map_err(|_|StoreError::InvalidInput)
            };
            if !occurrence(original)? || (moved!=original && occurrence(moved)?) {
                return Err(StoreError::InvalidInput);
            }
            let occupied=diesel::sql_query(dialect.query(
                "SELECT (EXISTS(SELECT 1 FROM agent_task_runs WHERE schedule_id=? AND due_at IN (?,?)) OR
                  EXISTS(SELECT 1 FROM agent_task_occurrence_moves WHERE schedule_id=? AND is_current=TRUE AND original_at<>? AND moved_at=?)) AS present"
            )).bind::<IdentitySql,_>(schedule).bind::<BigInt,_>(original).bind::<BigInt,_>(moved)
              .bind::<IdentitySql,_>(schedule).bind::<BigInt,_>(original).bind::<BigInt,_>(moved)
              .get_result::<super::super::task_recovery::Present>(connection).await?.present;
            if occupied {
                return Err(StoreError::InvalidTransition);
            }
            diesel::sql_query(dialect.query(
                "UPDATE agent_task_occurrence_moves SET is_current=FALSE WHERE schedule_id=? AND original_at=? AND is_current=TRUE"
            )).bind::<IdentitySql,_>(schedule).bind::<BigInt,_>(original).execute(connection).await?;
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_task_occurrence_moves(schedule_id,request_id,original_at,moved_at) VALUES(?,?,?,?)"
            )).bind::<IdentitySql,_>(schedule).bind::<Text,_>(change.request_id).bind::<BigInt,_>(original)
              .bind::<BigInt,_>(moved).execute(connection).await?;
            diesel::sql_query(dialect.query(
                "UPDATE agent_task_schedules SET pending_at=NULL WHERE id=? AND pending_at=?"
            )).bind::<IdentitySql,_>(schedule).bind::<BigInt,_>(original).execute(connection).await?;
            diesel::sql_query(dialect.query(
                "UPDATE agent_tasks SET revision=revision+1,changed_at=? WHERE id=?"
            )).bind::<BigInt,_>(now).bind::<IdentitySql,_>(task).execute(connection).await?;
            Ok(())
        })
    }
}
