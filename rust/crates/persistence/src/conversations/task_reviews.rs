//! Durable selection opportunities. The Judge sees the scoped task projection.

use super::{records::source_conversation, task_dispatch::TaskDispatchScope, *};
use crate::ConnectorSource;
use diesel::sql_types::Bool;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const SIX_HOURS: i64 = 6 * 60 * 60 * 1000;
const REVIEW_TIMEOUT: i64 = 2 * 60 * 1000;
const REVISIT_MINIMUM: i64 = 5 * 60 * 1000;
const MAX_ITEMS: u8 = 8;
const MAX_PROJECTION_BYTES: usize = 43 * 1024;
const REVIEWABLE_SESSIONS: &str = "EXISTS (
  SELECT 1 FROM work_session_assignments a JOIN work_sessions s ON s.assignment_id=a.id
  WHERE a.task_id=t.id AND s.starts_stopped_at IS NULL
    AND (NOT EXISTS (SELECT 1 FROM work_session_executions e WHERE e.session_id=s.id) OR EXISTS (
      SELECT 1 FROM work_session_executions e WHERE e.session_id=s.id
        AND (e.state IN ('RESERVED','STARTING','RUNNING','UNCERTAIN') OR (
          e.state='FINISHED' AND NOT EXISTS (
            SELECT 1 FROM work_session_inbox i WHERE i.report_generation_id=e.id AND i.kind='RESULT'
          )
        ))
    ))
)";

pub struct TaskReview {
    pub id: String,
    pub now_ms: i64,
    pub tasks: Vec<TaskReviewCandidate>,
}

#[derive(Serialize)]
pub struct TaskReviewCandidate {
    pub task_id: String,
    pub revision: i64,
    pub due_at_ms: Option<i64>,
    pub observation_until_ms: Option<i64>,
    pub instruction: String,
    pub handover: Option<String>,
    pub recent_changes: Option<String>,
    pub work_sessions: Vec<ReviewWorkSession>,
}

#[derive(Serialize)]
pub struct ReviewWorkSession {
    pub id: String,
    pub title: String,
    pub state: String,
    pub handover: Option<String>,
    pub awaiting_approval: bool,
    pub missing_result: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskReviewDecision {
    pub task_id: String,
    pub select: bool,
    pub reason: String,
    pub revisit_at_ms: Option<i64>,
}

macro_rules! redacted {
    ($($kind:ty),+ $(,)?) => { $(impl fmt::Debug for $kind {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(concat!(stringify!($kind), "([REDACTED])"))
        }
    })+ };
}
redacted!(
    TaskReview,
    TaskReviewCandidate,
    TaskReviewDecision,
    ReviewWorkSession
);

#[derive(diesel::QueryableByName)]
struct Row {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=BigInt)]
    revision: i64,
    #[diesel(sql_type=Text)]
    instruction: String,
    #[diesel(sql_type=Nullable<Text>)]
    handover: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    change_summary: Option<String>,
    #[diesel(sql_type=Nullable<BigInt>)]
    due_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    observation_until: Option<i64>,
    #[diesel(sql_type=Bool)]
    regular: bool,
}

impl Row {
    fn size(&self) -> usize {
        self.instruction.len()
            + self.handover.as_ref().map_or(0, String::len)
            + self.change_summary.as_ref().map_or(0, String::len)
            + 256
    }
    fn scoped(self) -> TaskReviewCandidate {
        TaskReviewCandidate {
            task_id: self.id.to_dto(EntityKind::AgentTask),
            revision: self.revision,
            due_at_ms: self.due_at,
            observation_until_ms: self.observation_until,
            instruction: self.instruction,
            handover: self.handover,
            recent_changes: self.change_summary,
            work_sessions: Vec::new(),
        }
    }
}

#[derive(diesel::QueryableByName)]
struct SessionRow {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=Text)]
    title: String,
    #[diesel(sql_type=Text)]
    state: String,
    #[diesel(sql_type=Nullable<Text>)]
    handover: Option<String>,
    #[diesel(sql_type=Bool)]
    awaiting_approval: bool,
    #[diesel(sql_type=Bool)]
    missing_result: bool,
}

#[derive(diesel::QueryableByName)]
struct Clock {
    #[diesel(sql_type=BigInt)]
    anchor_at: i64,
}

#[derive(diesel::QueryableByName)]
struct Lifecycle {
    #[diesel(sql_type=Bool)]
    present: bool,
}

#[derive(diesel::QueryableByName)]
struct ReviewMember {
    #[diesel(sql_type=IdentitySql)]
    task_id: EntityId,
    #[diesel(sql_type=BigInt)]
    revision: i64,
    #[diesel(sql_type=BigInt)]
    current_revision: i64,
    #[diesel(sql_type=Bool)]
    eligible: bool,
}

fn regular_boundary(anchor: i64, now: i64) -> Option<i64> {
    let periods = now.saturating_sub(anchor) / SIX_HOURS;
    (periods > 0).then(|| anchor.saturating_add(periods.saturating_mul(SIX_HOURS)))
}

impl Store {
    /// Claim up to one bounded batch at a time. Per-task regular anchors allow
    /// pagination across all eligible work without replaying old boundaries.
    pub async fn begin_agent_task_review(
        &self,
        source: &ConnectorSource<'_>,
        scope: &TaskDispatchScope<'_>,
    ) -> Result<Option<TaskReview>, StoreError> {
        let conversation = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        let launch =
            EntityId::from_dto(EntityKind::ConversationOperation, scope.launch_operation_id)?;
        let connection_id = EntityId::from_dto(EntityKind::Connection, source.connection_id)?;
        operation!(self, |connection, dialect| {
            let row = source_conversation!(connection, dialect, source, conversation);
            super::delivery::current(&row, row.agent_id, scope.target)?;
            if row.source_state != "READY" {
                return Ok(None);
            }
            let route = connector!(connection, dialect, source);
            let now = crate::directory::database_now!(connection, dialect);
            let allowed=diesel::sql_query(dialect.query(
                "SELECT EXISTS(SELECT 1 FROM execution_authentication_applications a JOIN conversation_launch_captures c ON c.operation_id=a.operation_id
                 WHERE a.operation_id=? AND a.conversation_id=? AND a.execution_id=? AND a.is_current=TRUE AND c.source_snapshot=?) AS present"
            )).bind::<IdentitySql,_>(launch).bind::<IdentitySql,_>(conversation).bind::<IdentitySql,_>(route._execution_id)
              .bind::<Text,_>(scope.target.snapshot.as_str()).get_result::<Lifecycle>(connection).await?.present;
            if !allowed {
                return Ok(None);
            }
            let agent = row.agent_id;
            let Some(clock) = diesel::sql_query(
                dialect.query("SELECT anchor_at FROM agent_task_review_clocks WHERE agent_id=?"),
            )
            .bind::<IdentitySql, _>(agent)
            .get_result::<Clock>(connection)
            .await
            .optional()?
            else {
                return Ok(None);
            };
            diesel::sql_query(dialect.query(
                "UPDATE agent_task_reviews SET finished_at=?,failure='REVIEW_TIMED_OUT'
                 WHERE agent_id=? AND finished_at IS NULL AND created_at<=?",
            ))
            .bind::<BigInt, _>(now)
            .bind::<IdentitySql, _>(agent)
            .bind::<BigInt, _>(now.saturating_sub(REVIEW_TIMEOUT))
            .execute(connection)
            .await?;
            let boundary = regular_boundary(clock.anchor_at, now);
            let selection = format!(
                "SELECT t.id,t.revision,t.instruction,t.handover,t.change_summary,t.due_at,t.observation_until,
                        (? IS NOT NULL AND (t.review_regular_at IS NULL OR t.review_regular_at<?)) AS regular
                 FROM agent_tasks t WHERE t.agent_id=? AND t.state='ACTIVE'
                   AND (t.review_enabled=TRUE OR (? AND {REVIEWABLE_SESSIONS}))
                   AND (t.observation_until IS NULL OR t.observation_until>=?)
                   AND ((? IS NOT NULL AND (t.review_regular_at IS NULL OR t.review_regular_at<?)) OR t.review_early_at<=?)
                   AND NOT EXISTS (SELECT 1 FROM agent_task_reviews r WHERE r.agent_id=t.agent_id AND r.finished_at IS NULL)
                 ORDER BY t.id LIMIT ?"
            );
            let rows = diesel::sql_query(dialect.query(&selection))
                .bind::<Nullable<BigInt>, _>(boundary)
                .bind::<Nullable<BigInt>, _>(boundary)
                .bind::<IdentitySql, _>(agent)
                .bind::<Bool, _>(route.work_sessions)
                .bind::<BigInt, _>(now)
                .bind::<Nullable<BigInt>, _>(boundary)
                .bind::<Nullable<BigInt>, _>(boundary)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(i64::from(MAX_ITEMS))
                .load::<Row>(connection)
                .await?;
            if rows.is_empty() {
                return Ok(None);
            }
            let review = EntityId::generate(now)?;
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_task_reviews(id,agent_id,conversation_id,execution_id,launch_operation_id,connection_id,created_at)
                 VALUES(?,?,?,?,?,?,?)"
            )).bind::<IdentitySql,_>(review).bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(conversation)
              .bind::<IdentitySql,_>(route._execution_id).bind::<IdentitySql,_>(launch).bind::<IdentitySql,_>(connection_id)
              .bind::<BigInt,_>(now).execute(connection).await?;
            let mut size = 0;
            let mut tasks = Vec::new();
            for row in rows {
                let work_sessions = if route.work_sessions {
                    diesel::sql_query(dialect.query(
                        "SELECT s.id,s.title,COALESCE(e.state,'QUEUED') AS state,substr(s.handover,1,512) AS handover,
                          EXISTS(SELECT 1 FROM work_session_requests r WHERE r.generation_id=e.id AND NOT r.closed
                            AND r.request_kind='PERMISSION' AND r.deadline_at>?) AS awaiting_approval,
                          (e.id IS NOT NULL AND e.state='FINISHED' AND NOT EXISTS (
                            SELECT 1 FROM work_session_inbox i WHERE i.report_generation_id=e.id AND i.kind='RESULT'
                          )) AS missing_result
                         FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                         LEFT JOIN work_session_executions e ON e.id=(SELECT w.id FROM work_session_executions w
                           WHERE w.session_id=s.id ORDER BY w.lease_until DESC,w.id DESC LIMIT 1)
                         WHERE a.task_id=? AND s.starts_stopped_at IS NULL ORDER BY s.created_at DESC,s.id DESC LIMIT 8",
                    ))
                    .bind::<BigInt, _>(now)
                    .bind::<IdentitySql, _>(row.id)
                    .load::<SessionRow>(connection)
                    .await?
                } else {
                    Vec::new()
                };
                let weight = row.size()
                    + work_sessions
                        .iter()
                        .map(|work| {
                            work.title.len() + work.handover.as_ref().map_or(0, String::len) + 160
                        })
                        .sum::<usize>();
                if size + weight > MAX_PROJECTION_BYTES && !tasks.is_empty() {
                    break;
                }
                size += weight;
                diesel::sql_query(dialect.query(
                    "INSERT INTO agent_task_review_members(review_id,task_id,revision) VALUES(?,?,?)"
                )).bind::<IdentitySql,_>(review).bind::<IdentitySql,_>(row.id).bind::<BigInt,_>(row.revision).execute(connection).await?;
                diesel::sql_query(dialect.query(
                    "UPDATE agent_tasks SET review_regular_at=CASE WHEN ? THEN ? ELSE review_regular_at END,
                       review_early_at=CASE WHEN review_early_at<=? THEN NULL ELSE review_early_at END WHERE id=?"
                )).bind::<Bool,_>(row.regular).bind::<Nullable<BigInt>,_>(boundary).bind::<BigInt,_>(now)
                  .bind::<IdentitySql,_>(row.id).execute(connection).await?;
                let mut task = row.scoped();
                task.work_sessions = work_sessions
                    .into_iter()
                    .map(|work| ReviewWorkSession {
                        id: work.id.to_dto(EntityKind::WorkSession),
                        title: work.title,
                        state: work.state,
                        handover: work.handover,
                        awaiting_approval: work.awaiting_approval,
                        missing_result: work.missing_result,
                    })
                    .collect();
                tasks.push(task);
            }
            Ok(Some(TaskReview {
                id: review.to_dto(EntityKind::ConversationOperation),
                now_ms: now,
                tasks,
            }))
        })
    }

    /// Current result authority cannot act on a changed responsibility. Selection
    /// and its unique run identities are committed together.
    pub async fn settle_agent_task_review(
        &self,
        source: &ConnectorSource<'_>,
        scope: &TaskDispatchScope<'_>,
        review_id: &str,
        decisions: Option<&[TaskReviewDecision]>,
    ) -> Result<(), StoreError> {
        let review = EntityId::from_dto(EntityKind::ConversationOperation, review_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        let launch =
            EntityId::from_dto(EntityKind::ConversationOperation, scope.launch_operation_id)?;
        let origin = EntityId::from_dto(EntityKind::Connection, source.connection_id)?;
        let mut selected = BTreeMap::new();
        if let Some(decisions) = decisions {
            if decisions.is_empty() || decisions.len() > usize::from(MAX_ITEMS) {
                return Err(StoreError::InvalidInput);
            }
            for decision in decisions {
                let id = EntityId::from_dto(EntityKind::AgentTask, &decision.task_id)?;
                if decision.reason.trim().is_empty()
                    || decision.reason.len() > 1024
                    || decision.reason.contains('\0')
                    || selected.insert(id, decision).is_some()
                {
                    return Err(StoreError::InvalidInput);
                }
            }
        }
        operation!(self, notify_after events, |connection,dialect| {
            let row=source_conversation!(connection,dialect,source,conversation);
            super::delivery::current(&row,row.agent_id,scope.target)?;
            let route=connector!(connection,dialect,source);
            let now=crate::directory::database_now!(connection,dialect);
            let pending=diesel::sql_query(dialect.query(
                "SELECT EXISTS(SELECT 1 FROM agent_task_reviews r JOIN execution_authentication_applications a
                   ON a.operation_id=r.launch_operation_id AND a.is_current=TRUE
                 WHERE r.id=? AND r.agent_id=? AND r.conversation_id=? AND r.execution_id=? AND r.launch_operation_id=?
                   AND r.connection_id=? AND r.finished_at IS NULL) AS present"
            )).bind::<IdentitySql,_>(review).bind::<IdentitySql,_>(row.agent_id)
              .bind::<IdentitySql,_>(conversation).bind::<IdentitySql,_>(route._execution_id)
              .bind::<IdentitySql,_>(launch).bind::<IdentitySql,_>(origin)
              .get_result::<Lifecycle>(connection).await?.present;
            if !pending { return Ok(()); }
            if decisions.is_some() {
                let eligibility = format!(
                    "SELECT m.task_id,m.revision,t.revision AS current_revision,
                       (t.state='ACTIVE' AND (t.review_enabled=TRUE OR (? AND {REVIEWABLE_SESSIONS}))
                          AND (t.observation_until IS NULL OR t.observation_until>=?)) AS eligible
                     FROM agent_task_review_members m JOIN agent_tasks t ON t.id=m.task_id WHERE m.review_id=? ORDER BY m.task_id"
                );
                let capable = connector!(connection, dialect, source).work_sessions;
                let members=diesel::sql_query(dialect.query(&eligibility))
                  .bind::<Bool,_>(capable).bind::<BigInt,_>(now).bind::<IdentitySql,_>(review)
                  .load::<ReviewMember>(connection).await?;
                // Deletion removes membership. Only surviving members can
                // produce a run, even if the completed review mentions others.
                if members.iter().any(|member| !selected.contains_key(&member.task_id)) {
                    return Err(StoreError::InvalidInput);
                }
                for member in members {
                    let decision=selected[&member.task_id];
                    let fresh=member.eligible && member.revision==member.current_revision;
                    let (outcome,reason)=if !fresh { ("SUPERSEDED",None) }
                        else if decision.select { ("SELECTED",Some(decision.reason.as_str())) }
                        else { ("WAIT",Some(decision.reason.as_str())) };
                    diesel::sql_query(dialect.query("UPDATE agent_task_review_members SET outcome=?,reason=? WHERE review_id=? AND task_id=?"))
                      .bind::<Text,_>(outcome).bind::<Nullable<Text>,_>(reason)
                      .bind::<IdentitySql,_>(review).bind::<IdentitySql,_>(member.task_id).execute(connection).await?;
                    if fresh && decision.select {
                        let run=EntityId::generate(now)?;
                        diesel::sql_query(dialect.query(
                            "INSERT INTO agent_task_runs(id,task_id,due_at,admitted_at,fixed_reminder,server_publishable,cause_kind,cause_key)
                             VALUES(?,?,?,?,FALSE,FALSE,'REVIEW',?) ON CONFLICT (task_id,cause_kind,cause_key) DO NOTHING"
                        )).bind::<IdentitySql,_>(run).bind::<IdentitySql,_>(member.task_id)
                          .bind::<BigInt,_>(now).bind::<BigInt,_>(now).bind::<Text,_>(review_id).execute(connection).await?;
                    }
                    let revisit=if member.eligible && !fresh {
                        Some(now)
                    } else {
                        decision.revisit_at_ms.filter(|at|fresh && *at<now.saturating_add(SIX_HOURS))
                            .map(|at|at.max(now.saturating_add(REVISIT_MINIMUM)))
                    };
                    if let Some(revisit)=revisit {
                        diesel::sql_query(dialect.query(
                            "UPDATE agent_tasks SET review_early_at=? WHERE id=? AND (review_early_at IS NULL OR review_early_at>?)"
                        )).bind::<BigInt,_>(revisit).bind::<IdentitySql,_>(member.task_id)
                          .bind::<BigInt,_>(revisit).execute(connection).await?;
                    }
                }
            }
            diesel::sql_query(dialect.query(
                "UPDATE agent_task_reviews SET finished_at=?,failure=? WHERE id=? AND finished_at IS NULL"
            )).bind::<BigInt,_>(now).bind::<Nullable<Text>,_>(decisions.is_none().then_some("REVIEW_FAILED"))
              .bind::<IdentitySql,_>(review).execute(connection).await?;
            events.push(chapchoo_changes::Change::Agent(row.agent_id.to_dto(EntityKind::Agent)));
            events.push(chapchoo_changes::Change::Conversation(scope.conversation_id.to_owned()));
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_collapses_to_the_most_recent_regular_boundary() {
        assert_eq!(regular_boundary(100, 100 + SIX_HOURS - 1), None);
        assert_eq!(
            regular_boundary(100, 100 + SIX_HOURS),
            Some(100 + SIX_HOURS)
        );
        assert_eq!(
            regular_boundary(100, 100 + 3 * SIX_HOURS + 99),
            Some(100 + 3 * SIX_HOURS)
        );
    }
}
