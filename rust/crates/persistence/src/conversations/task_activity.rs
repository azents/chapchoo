//! Owner-visible timing and controls for admitted task runs.

use super::{authority::product_owned_agent, task_schedules::AgentTaskScheduleDefinition, *};
use crate::OwnerAdmission;
use diesel::sql_types::Bool;
use std::collections::BTreeMap;

pub struct TaskOwnerScope<'a> {
    pub agent_id: &'a str,
    pub task_id: &'a str,
}

pub struct TaskActivity {
    pub schedules: Vec<TaskScheduleSummary>,
    pub executions: Vec<TaskExecutionSummary>,
    pub next_cursor: Option<String>,
    pub can_run_once: bool,
    pub conversation_id: Option<String>,
    pub last_checked_at: Option<i64>,
    pub review: Option<TaskReviewSummary>,
}

#[derive(Debug, Clone, Copy)]
pub struct TaskReviewSummary {
    pub at: i64,
    pub outcome: TaskReviewOutcome,
}

#[derive(Debug, Clone, Copy)]
pub enum TaskReviewOutcome {
    Selected,
    Wait,
    Failed,
}

pub struct TaskScheduleSummary {
    pub id: String,
    pub definition: AgentTaskScheduleDefinition,
    pub next_at: Option<i64>,
    pub pending_at: Option<i64>,
    pub calendar_needs_resolution: bool,
}

pub struct TaskExecutionSummary {
    pub id: String,
    pub cause: TaskExecutionCause,
    pub state: TaskExecutionState,
    pub due_at: i64,
    pub admitted_at: i64,
    pub finished_at: Option<i64>,
    pub evidence: Option<String>,
    pub report_message_id: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub enum TaskExecutionCause {
    Schedule,
    Manual,
    Review,
    Event,
}
#[derive(Debug, Clone, Copy)]
pub enum TaskExecutionState {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    Skipped,
}
pub enum TaskExecutionAction<'a> {
    RunOnce { revision: i64 },
    Stop { run_id: &'a str },
}

macro_rules! redacted {
    ($($kind:ty),+ $(,)?) => { $(impl fmt::Debug for $kind {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(concat!(stringify!($kind), "([REDACTED])"))
        }
    })+ };
}
redacted!(
    TaskOwnerScope<'_>,
    TaskActivity,
    TaskScheduleSummary,
    TaskExecutionSummary,
    TaskExecutionAction<'_>
);

#[derive(diesel::QueryableByName)]
struct TaskRow {
    #[diesel(sql_type=BigInt)]
    revision: i64,
    #[diesel(sql_type=Text)]
    state: String,
    #[diesel(sql_type=Bool)]
    can_run_once: bool,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    conversation_id: Option<EntityId>,
    #[diesel(sql_type=Nullable<BigInt>)]
    last_checked_at: Option<i64>,
}

#[derive(diesel::QueryableByName)]
struct LatestReview {
    #[diesel(sql_type=BigInt)]
    finished_at: i64,
    #[diesel(sql_type=Text)]
    outcome: String,
}

const TASK_QUERY: &str = "
    SELECT t.revision,t.state,c.conversation_id,t.last_checked_at,
        (t.review_enabled=TRUE OR EXISTS (SELECT 1 FROM agent_task_schedules s WHERE s.task_id=t.id
          AND s.agent_action=TRUE)) AS can_run_once
    FROM agent_tasks t LEFT JOIN agent_conversations c ON c.agent_id=t.agent_id
    WHERE t.id=? AND t.agent_id=?";

#[derive(diesel::QueryableByName)]
pub(super) struct Schedule {
    #[diesel(sql_type=IdentitySql)]
    pub(super) id: EntityId,
    #[diesel(sql_type=Text)]
    pub(super) definition: String,
    #[diesel(sql_type=Nullable<BigInt>)]
    pub(super) next_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    pub(super) pending_at: Option<i64>,
    #[diesel(sql_type=Nullable<Text>)]
    pub(super) calendar_problem: Option<String>,
}

#[derive(diesel::QueryableByName)]
pub(super) struct Move {
    #[diesel(sql_type=IdentitySql)]
    pub(super) schedule_id: EntityId,
    #[diesel(sql_type=BigInt)]
    pub(super) original_at: i64,
    #[diesel(sql_type=BigInt)]
    pub(super) moved_at: i64,
    #[diesel(sql_type=Bool)]
    pub(super) consumed: bool,
}

impl Schedule {
    pub(super) fn presentation(self, moves: &[Move]) -> Result<TaskScheduleSummary, StoreError> {
        let definition: AgentTaskScheduleDefinition =
            serde_json::from_str(&self.definition).map_err(|_| StoreError::Integrity)?;
        let time = definition
            .time_at(definition.first_at_ms)
            .map_err(|_| StoreError::Integrity)?;
        let mut next = self.next_at;
        let mut ambiguous = self.calendar_problem.is_some();
        while let Some(at) = next {
            if moves
                .binary_search_by_key(&at, |moved| moved.original_at)
                .is_err()
            {
                break;
            }
            let window = time
                .occurrence_window(at.saturating_add(1), at)
                .map_err(|_| StoreError::Integrity)?;
            next = window.next_at_ms;
            ambiguous |= window.unresolved_local_time;
        }
        Ok(TaskScheduleSummary {
            id: self.id.to_dto(EntityKind::AgentTaskSchedule),
            definition,
            next_at: next
                .into_iter()
                .chain(
                    moves
                        .iter()
                        .filter(|moved| !moved.consumed)
                        .map(|moved| moved.moved_at),
                )
                .min(),
            pending_at: self.pending_at,
            calendar_needs_resolution: ambiguous,
        })
    }
}

#[derive(diesel::QueryableByName)]
struct Run {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=Text)]
    cause_kind: String,
    #[diesel(sql_type=BigInt)]
    due_at: i64,
    #[diesel(sql_type=BigInt)]
    admitted_at: i64,
    #[diesel(sql_type=Nullable<BigInt>)]
    finished_at: Option<i64>,
    #[diesel(sql_type=Nullable<Text>)]
    result: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    result_evidence: Option<String>,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    chat_message_id: Option<EntityId>,
    #[diesel(sql_type=Bool)]
    running: bool,
    #[diesel(sql_type=Nullable<Text>)]
    stop_request_id: Option<String>,
}

impl Run {
    fn presentation(self) -> Result<TaskExecutionSummary, StoreError> {
        let cause = match self.cause_kind.as_str() {
            "SCHEDULE" => TaskExecutionCause::Schedule,
            "MANUAL" => TaskExecutionCause::Manual,
            "REVIEW" => TaskExecutionCause::Review,
            "EVENT" => TaskExecutionCause::Event,
            _ => return Err(StoreError::Integrity),
        };
        let state = match self.result.as_deref() {
            None if self.running => TaskExecutionState::Running,
            None => TaskExecutionState::Queued,
            Some("SUCCEEDED") => TaskExecutionState::Succeeded,
            Some("FAILED") => TaskExecutionState::Failed,
            Some("CANCELLED") => TaskExecutionState::Cancelled,
            Some("SKIPPED") => TaskExecutionState::Skipped,
            Some(_) => return Err(StoreError::Integrity),
        };
        Ok(TaskExecutionSummary {
            id: self.id.to_dto(EntityKind::AgentTaskRun),
            cause,
            state,
            due_at: self.due_at,
            admitted_at: self.admitted_at,
            finished_at: self.finished_at,
            evidence: self.result_evidence,
            report_message_id: self
                .chat_message_id
                .map(|id| id.to_dto(EntityKind::ConversationMessage)),
        })
    }
}

#[derive(diesel::QueryableByName)]
struct Id {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
}

impl Store {
    pub async fn agent_task_activity<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &TaskOwnerScope<'_>,
        before: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<TaskActivity, StoreError> {
        if !(1..=20).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        let page_size = usize::try_from(limit).map_err(|_| StoreError::InvalidInput)?;
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, scope.task_id)?;
        let cursor = before
            .map(|id| EntityId::from_dto(EntityKind::AgentTaskRun, id))
            .transpose()?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let context = product_owned_agent!(self, connection, dialect, actor, agent, now);
            if context.desired_state == "DELETING" {
                return Err(StoreError::NotFound);
            }
            let current = diesel::sql_query(dialect.query(TASK_QUERY))
                .bind::<IdentitySql, _>(task)
                .bind::<IdentitySql, _>(agent)
                .get_result::<TaskRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let mut moves = BTreeMap::<EntityId, Vec<Move>>::new();
            for moved in diesel::sql_query(dialect.query(
                "SELECT m.schedule_id,m.original_at,m.moved_at,m.consumed FROM agent_task_occurrence_moves m
                 JOIN agent_task_schedules s ON s.id=m.schedule_id WHERE s.task_id=? AND m.is_current=TRUE
                 ORDER BY m.original_at"
            )).bind::<IdentitySql,_>(task).load::<Move>(connection).await? {
                moves.entry(moved.schedule_id).or_default().push(moved);
            }
            let mut schedules = diesel::sql_query(dialect.query(
                "SELECT id,definition,next_at,pending_at,calendar_problem FROM agent_task_schedules
                 WHERE task_id=? ORDER BY id",
            ))
            .bind::<IdentitySql, _>(task)
            .load::<Schedule>(connection)
            .await?
            .into_iter()
            .map(|schedule| {
                let overrides = moves.get(&schedule.id).map_or(&[][..], Vec::as_slice);
                schedule.presentation(overrides)
            })
            .collect::<Result<Vec<_>, _>>()?;
            schedules.sort_by_key(|schedule| (schedule.next_at.is_none(), schedule.next_at));
            let history = diesel::sql_query(dialect.query(
                "SELECT r.*,(r.connection_wait_started_at IS NULL AND EXISTS(SELECT 1 FROM agent_task_dispatch_runs x
                   JOIN agent_task_dispatches d ON d.id=x.dispatch_id AND d.accepted_work IS NOT NULL AND d.ended_at IS NULL
                   WHERE x.run_id=r.id AND x.current=TRUE)) AS running FROM agent_task_runs r
                 WHERE r.task_id=? AND (? IS NULL OR r.id<?) ORDER BY r.id DESC LIMIT ?"
            )).bind::<IdentitySql,_>(task).bind::<Nullable<IdentitySql>,_>(cursor)
              .bind::<Nullable<IdentitySql>,_>(cursor).bind::<BigInt,_>(limit+1).load::<Run>(connection).await?;
            let has_next = history.len() > page_size;
            let executions = history
                .into_iter()
                .take(page_size)
                .map(Run::presentation)
                .collect::<Result<Vec<_>, _>>()?;
            let next_cursor = executions
                .last()
                .filter(|_| has_next)
                .map(|run| run.id.clone());
            let review = diesel::sql_query(dialect.query(
                "SELECT r.finished_at,CASE WHEN r.failure IS NOT NULL THEN 'FAILED' ELSE m.outcome END AS outcome
                 FROM agent_task_review_members m JOIN agent_task_reviews r ON r.id=m.review_id
                 WHERE m.task_id=? AND r.finished_at IS NOT NULL
                   AND (r.failure IS NOT NULL OR m.outcome IN ('SELECTED','WAIT'))
                 ORDER BY r.finished_at DESC,r.id DESC LIMIT 1"
            )).bind::<IdentitySql,_>(task).get_result::<LatestReview>(connection).await.optional()?
              .map(|row| Ok::<TaskReviewSummary,StoreError>(TaskReviewSummary {
                 at: row.finished_at,
                 outcome: match row.outcome.as_str() {
                     "FAILED" => TaskReviewOutcome::Failed,
                     "SELECTED" => TaskReviewOutcome::Selected,
                     "WAIT" => TaskReviewOutcome::Wait,
                     _ => return Err(StoreError::Integrity),
                 },
              })).transpose()?;
            Ok(TaskActivity {
                schedules,
                executions,
                next_cursor,
                can_run_once: current.state != "COMPLETED" && current.can_run_once,
                last_checked_at: current.last_checked_at,
                review,
                conversation_id: current
                    .conversation_id
                    .map(|id| id.to_dto(EntityKind::Conversation)),
            })
        })
    }

    pub async fn control_agent_task_execution<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &TaskOwnerScope<'_>,
        request_id: &str,
        action: TaskExecutionAction<'_>,
        now: i64,
    ) -> Result<String, StoreError> {
        if !(1..=128).contains(&request_id.len())
            || !request_id.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, scope.task_id)?;
        let actor = actor.into();
        operation!(self, notify Agent(scope.agent_id), |connection,dialect| {
            let context=product_owned_agent!(self,connection,dialect,actor,agent,now);
            if context.desired_state=="DELETING" { return Err(StoreError::NotFound); }
            let current=diesel::sql_query(dialect.query(TASK_QUERY))
                .bind::<IdentitySql,_>(task).bind::<IdentitySql,_>(agent)
                .get_result::<TaskRow>(connection).await.optional()?.ok_or(StoreError::NotFound)?;
            let now=crate::directory::database_now!(connection,dialect);
            let run=match action {
                TaskExecutionAction::RunOnce { revision } => {
                    if let Some(existing)=diesel::sql_query(dialect.query(
                        "SELECT id FROM agent_task_runs WHERE task_id=? AND cause_kind='MANUAL' AND cause_key=?"
                    )).bind::<IdentitySql,_>(task).bind::<Text,_>(request_id)
                      .get_result::<Id>(connection).await.optional()? {
                        return Ok(existing.id.to_dto(EntityKind::AgentTaskRun));
                    }
                    if current.revision!=revision { return Err(StoreError::Conflict); }
                    if current.state=="COMPLETED" || !current.can_run_once { return Err(StoreError::InvalidTransition); }
                    let run=EntityId::generate(now)?;
                    diesel::sql_query(dialect.query(
                        "INSERT INTO agent_task_runs(id,task_id,due_at,admitted_at,fixed_reminder,server_publishable,cause_kind,cause_key)
                         VALUES(?,?,?,?,FALSE,FALSE,'MANUAL',?)"
                    )).bind::<IdentitySql,_>(run).bind::<IdentitySql,_>(task).bind::<BigInt,_>(now)
                      .bind::<BigInt,_>(now).bind::<Text,_>(request_id).execute(connection).await?;
                    run
                }
                TaskExecutionAction::Stop { run_id } => {
                    let run=EntityId::from_dto(EntityKind::AgentTaskRun,run_id)?;
                    let current=diesel::sql_query(dialect.query(
                        "SELECT r.*,FALSE AS running FROM agent_task_runs r WHERE r.id=? AND r.task_id=?"
                    )).bind::<IdentitySql,_>(run).bind::<IdentitySql,_>(task)
                      .get_result::<Run>(connection).await.optional()?.ok_or(StoreError::NotFound)?;
                    if current.stop_request_id.as_deref()==Some(request_id) { return Ok(run_id.to_owned()); }
                    if current.finished_at.is_some() { return Err(StoreError::InvalidTransition); }
                    diesel::sql_query(dialect.query(
                        "UPDATE agent_task_runs SET stop_request_id=?,finished_at=CASE WHEN admitted_at>? THEN admitted_at ELSE ? END,
                           result='CANCELLED',result_evidence='The owner stopped this execution.' WHERE id=? AND finished_at IS NULL"
                    )).bind::<Text,_>(request_id).bind::<BigInt,_>(now).bind::<BigInt,_>(now)
                      .bind::<IdentitySql,_>(run).execute(connection).await?;
                    run
                }
            };
            Ok(run.to_dto(EntityKind::AgentTaskRun))
        })
    }
}
