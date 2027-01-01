//! Bounded delivery and exact native insertion evidence for Agent task runs.

use super::{
    records::source_conversation,
    task_schedules::{AgentTaskScheduleDefinition, AgentTaskSchedulePurpose, TaskReportPolicy},
    *,
};
use crate::ConnectorSource;
use chapchoo_domain::AGENT_TASK_INSERTION_PREFIX;
use diesel::sql_types::Bool;
use serde::{Deserialize, Serialize};

const MAX_BATCH: i64 = 8;
const MAX_DISPATCH_TEXT_BYTES: usize = 32 * 1024;

pub struct TaskDispatchScope<'a> {
    pub conversation_id: &'a str,
    pub launch_operation_id: &'a str,
    pub target: &'a ConversationDeliveryTarget,
}

#[derive(Serialize)]
pub struct TaskDispatch {
    pub operation_id: String,
    pub expected_work: Option<String>,
    pub runs: Vec<AssignedTaskRun>,
}

#[derive(Serialize)]
pub struct AssignedTaskRun {
    pub run_id: String,
    pub task_id: String,
    pub task_revision: i64,
    pub due_at_ms: i64,
    pub purpose: AssignedTaskPurpose,
    pub attempt: u32,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AssignedTaskPurpose {
    ReviewDelayedReminder {
        message: String,
    },
    Action {
        instruction: String,
        report: TaskReportPolicy,
    },
    ReviewSelection,
    Manual,
    Stopped,
}

macro_rules! redacted {
    ($($kind:ty),+ $(,)?) => { $(impl fmt::Debug for $kind {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(concat!(stringify!($kind), "([REDACTED])"))
        }
    })+ };
}
redacted!(
    TaskDispatchScope<'_>,
    TaskDispatch,
    AssignedTaskRun,
    AssignedTaskPurpose
);

#[derive(diesel::QueryableByName)]
struct Foreground {
    #[diesel(sql_type=BigInt)]
    ordinal: i64,
    #[diesel(sql_type=Text)]
    foreground: String,
    #[diesel(sql_type=Nullable<Text>)]
    work_id: Option<String>,
    #[diesel(sql_type=Bool)]
    user_input_pending: bool,
    #[diesel(sql_type=IdentitySql)]
    authentication_id: EntityId,
    #[diesel(sql_type=Text)]
    selection_request_id: String,
}

#[derive(diesel::QueryableByName)]
struct DispatchCandidate {
    #[diesel(sql_type=IdentitySql)]
    run_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    task_id: EntityId,
    #[diesel(sql_type=BigInt)]
    revision: i64,
    #[diesel(sql_type=BigInt)]
    due_at: i64,
    #[diesel(sql_type=Nullable<Text>)]
    schedule_definition: Option<String>,
    #[diesel(sql_type=Text)]
    cause_kind: String,
    #[diesel(sql_type=diesel::sql_types::Integer)]
    continuation_count: i32,
}

impl DispatchCandidate {
    fn assignment(&self) -> Result<AssignedTaskRun, StoreError> {
        let purpose = match (
            self.cause_kind.as_str(),
            self.schedule_definition.as_deref(),
        ) {
            ("SCHEDULE", Some(definition)) => {
                let definition: AgentTaskScheduleDefinition =
                    serde_json::from_str(definition).map_err(|_| StoreError::Integrity)?;
                match definition.purpose {
                    AgentTaskSchedulePurpose::FixedReminder { message } => {
                        AssignedTaskPurpose::ReviewDelayedReminder { message }
                    }
                    AgentTaskSchedulePurpose::AgentAction {
                        instruction,
                        report,
                    } => AssignedTaskPurpose::Action {
                        instruction,
                        report,
                    },
                }
            }
            ("REVIEW" | "EVENT", None) => AssignedTaskPurpose::ReviewSelection,
            ("MANUAL", None) => AssignedTaskPurpose::Manual,
            _ => return Err(StoreError::Integrity),
        };
        Ok(AssignedTaskRun {
            run_id: self.run_id.to_dto(EntityKind::AgentTaskRun),
            task_id: self.task_id.to_dto(EntityKind::AgentTask),
            task_revision: self.revision,
            due_at_ms: self.due_at,
            purpose,
            attempt: u32::try_from(self.continuation_count + 1)
                .map_err(|_| StoreError::Integrity)?,
        })
    }
}

macro_rules! settle_task_failure {
    ($conn:expr,$dialect:expr,$conversation:expr,$launch:expr,$ordinal:expr,$now:expr) => {{
        diesel::sql_query($dialect.query(
            "UPDATE agent_task_dispatches SET ended_at=?,ending='NATIVE_FAILED'
             WHERE ended_at IS NULL AND conversation_id=? AND launch_operation_id=? AND abnormal_ordinal<=?"
        )).bind::<BigInt,_>($now).bind::<IdentitySql,_>($conversation)
          .bind::<IdentitySql,_>($launch).bind::<BigInt,_>($ordinal).execute($conn).await?;
        diesel::sql_query($dialect.query(
            "UPDATE agent_task_runs SET finished_at=CASE WHEN admitted_at>? THEN admitted_at ELSE ? END,
                 result='FAILED',result_evidence='The Codex turn ended abnormally before recording a task result.',
                 report_body='The Codex turn ended before I could finish this task. Check the target for any changes before retrying an external action.',
                 report_priority='PROMPT'
             WHERE finished_at IS NULL AND id IN (
               SELECT x.run_id FROM agent_task_dispatch_runs x JOIN agent_task_dispatches d ON d.id=x.dispatch_id
               WHERE x.current=TRUE AND d.conversation_id=? AND d.launch_operation_id=? AND d.ending='NATIVE_FAILED')"
        )).bind::<BigInt,_>($now).bind::<BigInt,_>($now).bind::<IdentitySql,_>($conversation)
          .bind::<IdentitySql,_>($launch).execute($conn).await?;
        diesel::sql_query($dialect.query(
            "UPDATE agent_task_dispatch_runs SET current=FALSE WHERE current=TRUE AND dispatch_id IN (
                 SELECT id FROM agent_task_dispatches WHERE conversation_id=? AND launch_operation_id=? AND ending='NATIVE_FAILED')"
        )).bind::<IdentitySql,_>($conversation).bind::<IdentitySql,_>($launch).execute($conn).await?;
    }};
}

impl Store {
    /// Only a newly inserted dispatch can publish. A lost grant does not issue
    /// a second native effect, even if a successor connector asks for work.
    pub async fn begin_agent_task_dispatch(
        &self,
        source: &ConnectorSource<'_>,
        scope: &TaskDispatchScope<'_>,
    ) -> Result<Option<TaskDispatch>, StoreError> {
        let id = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        let launch =
            EntityId::from_dto(EntityKind::ConversationOperation, scope.launch_operation_id)?;
        let connection_id = EntityId::from_dto(EntityKind::Connection, source.connection_id)?;
        let snapshot = scope.target.snapshot.as_str();
        let native = scope.target.native_session.as_str();
        operation!(self, |connection, dialect| {
            let row = source_conversation!(connection, dialect, source, id);
            super::delivery::current(&row, row.agent_id, scope.target)?;
            if row.source_state != "READY" {
                return Ok(None);
            }
            let route = connector!(connection, dialect, source);
            let Some(live) = diesel::sql_query(dialect.query(
                "SELECT s.ordinal,s.foreground,s.work_id,a.authentication_id,a.selection_request_id,
                    EXISTS(SELECT 1 FROM conversation_inputs i WHERE i.conversation_id=s.conversation_id
                           AND i.queue_state='PENDING' AND i.deleted_at IS NULL) AS user_input_pending
                 FROM conversation_native_state s
                 JOIN execution_authentication_applications a
                   ON a.conversation_id=s.conversation_id AND a.execution_id=s.execution_id AND a.is_current=TRUE
                 JOIN conversation_launch_captures c ON c.operation_id=a.operation_id AND c.source_snapshot=s.source_snapshot
                 WHERE s.conversation_id=? AND s.execution_id=? AND a.operation_id=?
                   AND s.source_snapshot=? AND s.native_session_id=? AND s.ordinal>c.retained_ordinal
                   AND NOT EXISTS (SELECT 1 FROM conversation_stops x WHERE x.conversation_id=s.conversation_id
                       AND x.execution_id=s.execution_id AND x.source_snapshot=s.source_snapshot
                       AND x.native_session_id=s.native_session_id AND x.work_id=s.work_id AND x.stop_state<>'REJECTED')"
            ))
            .bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(route._execution_id).bind::<IdentitySql,_>(launch)
            .bind::<Text,_>(snapshot).bind::<Text,_>(native)
            .get_result::<Foreground>(connection).await.optional()? else { return Ok(None); };
            let now = crate::directory::database_now!(connection, dialect);
            // The connector settles a qualified approval interruption before
            // publishing this foreground watermark.
            settle_task_failure!(connection, dialect, id, launch, live.ordinal, now);
            super::task_recovery::reconcile_task_launch!(
                connection,
                dialect,
                id,
                launch,
                snapshot,
                native,
                live.authentication_id,
                &live.selection_request_id,
                live.work_id.as_deref(),
                now
            );
            let expected_work = match (live.foreground.as_str(), live.work_id) {
                ("RUNNING", Some(work)) => Some(work),
                ("IDLE", None) if !live.user_input_pending => None,
                _ => return Ok(None),
            };
            // A stop notice carries no work grant. An unacknowledged notice
            // may be replaced for the same stopped execution after grace.
            diesel::sql_query(dialect.query(
                "UPDATE agent_task_dispatches SET ended_at=?,ending='REPLACED'
                 WHERE conversation_id=? AND stop_notice=TRUE AND accepted_work IS NULL AND ended_at IS NULL
                    AND issued_at<=?"
            )).bind::<BigInt,_>(now).bind::<IdentitySql,_>(id)
              .bind::<BigInt,_>(now.saturating_sub(super::task_recovery::UNACKNOWLEDGED_GRANT_MS))
              .execute(connection).await?;
            let stopped = if let Some(work) = expected_work.as_deref() {
                diesel::sql_query(dialect.query(
                    "SELECT r.id AS run_id,t.id AS task_id,t.revision,r.due_at,r.schedule_definition,r.cause_kind,r.continuation_count
                     FROM agent_task_runs r JOIN agent_tasks t ON t.id=r.task_id
                     JOIN agent_task_dispatch_runs x ON x.run_id=r.id AND x.current=TRUE
                     JOIN agent_task_dispatches d ON d.id=x.dispatch_id
                     WHERE d.conversation_id=? AND d.launch_operation_id=? AND d.accepted_work=? AND d.ended_at IS NULL
                       AND r.stop_request_id IS NOT NULL AND r.stop_notice_at IS NULL
                       AND NOT EXISTS (SELECT 1 FROM agent_task_dispatch_runs notice
                           JOIN agent_task_dispatches offer ON offer.id=notice.dispatch_id
                           WHERE notice.run_id=r.id AND offer.stop_notice=TRUE AND offer.ended_at IS NULL)
                     ORDER BY r.id LIMIT ?"
                )).bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(launch).bind::<Text,_>(work)
                  .bind::<BigInt,_>(MAX_BATCH).load::<DispatchCandidate>(connection).await?
            } else {
                Vec::new()
            };
            let stop_notice = !stopped.is_empty();
            let candidates = if stop_notice {
                stopped
            } else {
                diesel::sql_query(dialect.query(
                "SELECT r.id AS run_id,t.id AS task_id,t.revision,r.due_at,r.schedule_definition,r.cause_kind,
                        CASE WHEN r.follow_up_pending=TRUE
                             THEN r.continuation_count + 1 ELSE r.continuation_count END AS continuation_count
                 FROM agent_task_runs r JOIN agent_tasks t ON t.id=r.task_id
                 WHERE t.agent_id=? AND t.state<>'COMPLETED' AND r.finished_at IS NULL
                   AND r.server_publishable=FALSE AND (r.follow_up_pending=FALSE OR r.continuation_count<3)
                   AND r.connection_wait_ms + CASE WHEN r.connection_wait_started_at IS NULL OR r.connection_wait_started_at>? THEN 0
                       ELSE ?-r.connection_wait_started_at END < ?
                   AND NOT EXISTS (SELECT 1 FROM agent_task_dispatch_runs x WHERE x.run_id=r.id AND x.current=TRUE)
                 ORDER BY r.admitted_at,r.id LIMIT ?"
            ))
            .bind::<IdentitySql,_>(row.agent_id)
            .bind::<BigInt,_>(now).bind::<BigInt,_>(now).bind::<BigInt,_>(super::task_recovery::MAX_WAIT_MS)
            .bind::<BigInt,_>(MAX_BATCH)
            .load::<DispatchCandidate>(connection).await?
            };
            if candidates.is_empty() {
                return Ok(None);
            }
            let operation = EntityId::generate(now)?;
            let mut dispatch = TaskDispatch {
                operation_id: operation.to_dto(EntityKind::ConversationOperation),
                expected_work: expected_work.clone(),
                runs: Vec::new(),
            };
            let mut assigned = Vec::new();
            let mut size = 0;
            for candidate in candidates {
                let mut run = candidate.assignment()?;
                if stop_notice {
                    run.purpose = AssignedTaskPurpose::Stopped;
                }
                let bytes = serde_json::to_vec(&run)
                    .map_err(|_| StoreError::Integrity)?
                    .len();
                if size + bytes > MAX_DISPATCH_TEXT_BYTES && !assigned.is_empty() {
                    break;
                }
                dispatch.runs.push(run);
                size += bytes;
                assigned.push(candidate);
            }
            let run_count = i64::try_from(assigned.len()).map_err(|_| StoreError::Integrity)?;
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_task_dispatches(id,conversation_id,execution_id,launch_operation_id,connection_id,authentication_id,auth_selection,stop_notice,source_snapshot,native_session_id,expected_work,issued_at,run_count)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)"
            ))
            .bind::<IdentitySql,_>(operation).bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(route._execution_id)
            .bind::<IdentitySql,_>(launch).bind::<IdentitySql,_>(connection_id)
            .bind::<IdentitySql,_>(live.authentication_id).bind::<Text,_>(&live.selection_request_id).bind::<Bool,_>(stop_notice)
            .bind::<Text,_>(snapshot).bind::<Text,_>(native).bind::<Nullable<Text>,_>(expected_work.as_deref())
            .bind::<BigInt,_>(now).bind::<BigInt,_>(run_count).execute(connection).await?;
            for candidate in assigned {
                diesel::sql_query(dialect.query(
                    "INSERT INTO agent_task_dispatch_runs(dispatch_id,run_id,task_revision,current) VALUES(?,?,?,?)"
                ))
                .bind::<IdentitySql,_>(operation).bind::<IdentitySql,_>(candidate.run_id)
                .bind::<BigInt,_>(candidate.revision).bind::<Bool,_>(!stop_notice).execute(connection).await?;
            }
            Ok(Some(dispatch))
        })
    }

    pub async fn check_agent_task_dispatch(
        &self,
        source: &ConnectorSource<'_>,
        scope: &TaskDispatchScope<'_>,
        operation_id: &str,
    ) -> Result<(), StoreError> {
        let id = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        let operation = EntityId::from_dto(EntityKind::ConversationOperation, operation_id)?;
        let launch =
            EntityId::from_dto(EntityKind::ConversationOperation, scope.launch_operation_id)?;
        let origin = EntityId::from_dto(EntityKind::Connection, source.connection_id)?;
        operation!(self, |connection, dialect| {
            let row = source_conversation!(connection, dialect, source, id);
            super::delivery::current(&row, row.agent_id, scope.target)?;
            let route = connector!(connection, dialect, source);
            let now = crate::directory::database_now!(connection, dialect);
            let active=diesel::sql_query(dialect.query(
                "SELECT EXISTS(SELECT 1 FROM agent_task_dispatches d JOIN execution_authentication_applications a
                   ON a.operation_id=d.launch_operation_id AND a.is_current=TRUE
                 WHERE d.id=? AND d.conversation_id=? AND d.execution_id=? AND d.launch_operation_id=? AND d.connection_id=?
                   AND d.accepted_work IS NULL AND d.ended_at IS NULL AND
                   (SELECT count(*) FROM agent_task_dispatch_runs x WHERE x.dispatch_id=d.id)=d.run_count
                   AND NOT EXISTS(SELECT 1 FROM agent_task_dispatch_runs x
                      JOIN agent_task_runs r ON r.id=x.run_id JOIN agent_tasks t ON t.id=r.task_id
                      WHERE x.dispatch_id=d.id AND ((d.stop_notice=TRUE AND (r.stop_request_id IS NULL OR r.stop_notice_at IS NOT NULL))
                         OR (d.stop_notice=FALSE AND (r.finished_at IS NOT NULL OR t.state='COMPLETED' OR t.revision<>x.task_revision
                            OR r.connection_wait_ms + CASE WHEN r.connection_wait_started_at IS NULL OR r.connection_wait_started_at>?
                                 THEN 0 ELSE ?-r.connection_wait_started_at END >= ?)))) ) AS present"
            )).bind::<IdentitySql,_>(operation).bind::<IdentitySql,_>(id)
              .bind::<IdentitySql,_>(route._execution_id).bind::<IdentitySql,_>(launch).bind::<IdentitySql,_>(origin)
              .bind::<BigInt,_>(now).bind::<BigInt,_>(now).bind::<BigInt,_>(super::task_recovery::MAX_WAIT_MS)
              .get_result::<super::task_recovery::Present>(connection).await?.present;
            if active {
                Ok(())
            } else {
                Err(StoreError::InvalidTransition)
            }
        })
    }

    /// This operation accepts only a producer-confirmed failure before publication.
    pub async fn decline_agent_task_dispatch(
        &self,
        source: &ConnectorSource<'_>,
        scope: &TaskDispatchScope<'_>,
        operation_id: &str,
        skill_unavailable: bool,
    ) -> Result<(), StoreError> {
        let id = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        let operation = EntityId::from_dto(EntityKind::ConversationOperation, operation_id)?;
        let launch =
            EntityId::from_dto(EntityKind::ConversationOperation, scope.launch_operation_id)?;
        let origin = EntityId::from_dto(EntityKind::Connection, source.connection_id)?;
        operation!(self, notify Conversation(scope.conversation_id), |connection, dialect| {
            let row = source_conversation!(connection, dialect, source, id);
            super::delivery::current(&row, row.agent_id, scope.target)?;
            let route = connector!(connection, dialect, source);
            let now = crate::directory::database_now!(connection, dialect);
            let changed = diesel::sql_query(dialect.query(
                "UPDATE agent_task_dispatches SET ended_at=?,ending='DECLINED' WHERE id=? AND conversation_id=?
                 AND execution_id=? AND launch_operation_id=? AND connection_id=?
                 AND ended_at IS NULL AND accepted_work IS NULL"
            ))
            .bind::<BigInt,_>(now).bind::<IdentitySql,_>(operation).bind::<IdentitySql,_>(id)
            .bind::<IdentitySql,_>(route._execution_id).bind::<IdentitySql,_>(launch).bind::<IdentitySql,_>(origin)
            .execute(connection).await?;
            if changed == 0 {
                return Ok(());
            }
            if skill_unavailable {
                diesel::sql_query(dialect.query(
                    "UPDATE agent_task_runs SET finished_at=CASE WHEN admitted_at>? THEN admitted_at ELSE ? END,
                     result='FAILED',result_evidence='The managed task skill could not be verified on the selected Computer.',
                     report_body='I could not run this task because the managed task skill could not be verified on the selected Computer.',
                     report_priority='PROMPT'
                     WHERE finished_at IS NULL AND id IN (SELECT run_id FROM agent_task_dispatch_runs WHERE dispatch_id=? AND current=TRUE)"
                )).bind::<BigInt,_>(now).bind::<BigInt,_>(now).bind::<IdentitySql,_>(operation)
                    .execute(connection).await?;
            }
            diesel::sql_query(dialect.query("UPDATE agent_task_dispatch_runs SET current=FALSE WHERE dispatch_id=?"))
                .bind::<IdentitySql,_>(operation).execute(connection).await?;
            Ok(())
        })
    }
}

pub(super) struct TaskInsertion {
    pub operation: EntityId,
    pub native: String,
    pub work: String,
    pub item: String,
}

pub(super) enum CapturedInsertion {
    Task(TaskInsertion),
    WorkInstruction {
        instruction: EntityId,
        native: String,
    },
    WorkInbox {
        notice: EntityId,
        attempt: EntityId,
        native: String,
    },
}

impl CapturedInsertion {
    pub(super) fn from_captured(raw: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        struct Event {
            method: String,
            params: Params,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Params {
            thread_id: String,
            turn_id: String,
            item: Item,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Item {
            id: String,
            client_id: String,
            #[serde(rename = "type")]
            kind: String,
        }
        let value: serde_json::Value = serde_json::from_slice(raw).ok()?;
        if value.get("id").is_some() {
            return None;
        }
        let event: Event = serde_json::from_value(value).ok()?;
        if event.method != "item/started" || event.params.item.kind != "userMessage" {
            return None;
        }
        let params = event.params;
        if [&params.turn_id, &params.item.id].into_iter().any(|value| {
            value.is_empty()
                || value.len() > 128
                || !value.bytes().all(|byte| byte.is_ascii_graphic())
        }) {
            return None;
        }
        let native = params.thread_id;
        let marker = params.item.client_id;
        if let Some(operation) = marker.strip_prefix(AGENT_TASK_INSERTION_PREFIX) {
            return Some(Self::Task(TaskInsertion {
                operation: EntityId::from_dto(EntityKind::ConversationOperation, operation).ok()?,
                native,
                work: params.turn_id,
                item: params.item.id,
            }));
        }
        if let Some(instruction) =
            marker.strip_prefix(chapchoo_domain::WORK_INSTRUCTION_INSERTION_PREFIX)
        {
            return Some(Self::WorkInstruction {
                instruction: EntityId::from_dto(EntityKind::WorkSessionInstruction, instruction)
                    .ok()?,
                native,
            });
        }
        let (notice, attempt) = marker
            .strip_prefix(chapchoo_domain::WORK_INBOX_INSERTION_PREFIX)?
            .split_once('.')?;
        Some(Self::WorkInbox {
            notice: EntityId::from_dto(EntityKind::WorkSessionInbox, notice).ok()?,
            attempt: EntityId::from_dto(EntityKind::WorkSessionInbox, attempt).ok()?,
            native,
        })
    }
}

pub(super) struct TaskTurnFailure {
    pub native: String,
    pub work: String,
}

impl TaskTurnFailure {
    pub(super) fn from_captured(raw: &[u8]) -> Option<Self> {
        let event: serde_json::Value = serde_json::from_slice(raw).ok()?;
        if event.get("id").is_some() || event.get("method")?.as_str()? != "turn/completed" {
            return None;
        }
        let params = event.get("params")?;
        let turn = params.get("turn")?;
        if !matches!(turn.get("status")?.as_str()?, "failed" | "interrupted") {
            return None;
        }
        Some(Self {
            native: params.get("threadId")?.as_str()?.to_owned(),
            work: turn.get("id")?.as_str()?.to_owned(),
        })
    }
}

macro_rules! attribute_task_failure {
    ($conn:expr,$dialect:expr,$conversation:expr,$pair:expr,$failure:expr) => {{
        diesel::sql_query($dialect.query(
            "UPDATE agent_task_dispatches SET abnormal_ordinal=?
             WHERE ended_at IS NULL AND conversation_id=? AND source_snapshot=? AND native_session_id=?
               AND accepted_work=? AND insertion_ordinal<? AND abnormal_ordinal IS NULL"
        )).bind::<BigInt,_>($pair.position.ordinal()).bind::<IdentitySql,_>($conversation)
          .bind::<Text,_>($pair.snapshot.as_str()).bind::<Text,_>(&$failure.native)
          .bind::<Text,_>(&$failure.work).bind::<BigInt,_>($pair.position.ordinal())
          .execute($conn).await?;
    }};
}
pub(super) use attribute_task_failure;

// Attribution, charge and the captured cursor share the same transaction.
macro_rules! attribute_task_input {
    ($conn:expr,$dialect:expr,$conversation:expr,$pair:expr,$input:expr) => {{
        let inserted = diesel::sql_query($dialect.query(
            "UPDATE agent_task_dispatches SET accepted_work=?,item_id=?,insertion_ordinal=?
             WHERE id=? AND conversation_id=? AND source_snapshot=? AND native_session_id=?
               AND ended_at IS NULL AND accepted_work IS NULL AND (expected_work IS NULL OR expected_work=?)
               AND EXISTS(SELECT 1 FROM conversation_launch_captures c
                    WHERE c.operation_id=agent_task_dispatches.launch_operation_id
                      AND c.source_snapshot=agent_task_dispatches.source_snapshot AND c.retained_ordinal<?)"
        ))
        .bind::<Text,_>(&$input.work).bind::<Text,_>(&$input.item).bind::<BigInt,_>($pair.position.ordinal())
        .bind::<IdentitySql,_>($input.operation).bind::<IdentitySql,_>($conversation)
        .bind::<Text,_>($pair.snapshot.as_str()).bind::<Text,_>(&$input.native)
        .bind::<Text,_>(&$input.work).bind::<BigInt,_>($pair.position.ordinal())
        .execute($conn).await?;
        if inserted == 1 {
            let now = $crate::directory::database_now!($conn,$dialect);
            diesel::sql_query($dialect.query(
                "UPDATE agent_task_runs SET stop_notice_at=? WHERE stop_request_id IS NOT NULL AND id IN (
                  SELECT x.run_id FROM agent_task_dispatch_runs x JOIN agent_task_dispatches d ON d.id=x.dispatch_id
                  WHERE d.id=? AND d.stop_notice=TRUE)"
            )).bind::<BigInt,_>(now).bind::<IdentitySql,_>($input.operation).execute($conn).await?;
            super::task_recovery::end_connection_wait!($conn,$dialect,$input.operation,now);
            diesel::sql_query($dialect.query(
                "UPDATE agent_task_runs SET continuation_count=continuation_count+1,follow_up_pending=FALSE
                 WHERE finished_at IS NULL AND follow_up_pending=TRUE
                   AND id IN (SELECT run_id FROM agent_task_dispatch_runs WHERE dispatch_id=? AND current=TRUE)"
            ))
            .bind::<IdentitySql,_>($input.operation)
            .execute($conn).await?;
        }
    }};
}
pub(super) use attribute_task_input;

macro_rules! settle_task_ending {
    ($conn:expr,$dialect:expr,$id:expr,$launch:expr,$work:expr,$now:expr,$normal:expr) => {{
        if $normal {
            diesel::sql_query($dialect.query(
            "UPDATE agent_task_runs SET finished_at=CASE WHEN admitted_at>? THEN admitted_at ELSE ? END,
                result='FAILED',result_evidence='The working turn ended three times after follow-up without a task result.',
                report_body='This task still had no recorded result after three follow-up turns.',
                report_priority='PROMPT'
             WHERE finished_at IS NULL AND continuation_count>=3 AND id IN (
                SELECT x.run_id FROM agent_task_dispatch_runs x JOIN agent_task_dispatches d ON d.id=x.dispatch_id
                WHERE d.conversation_id=? AND d.launch_operation_id=? AND d.accepted_work=? AND d.ended_at IS NULL AND x.current=TRUE)"
        )).bind::<BigInt,_>($now).bind::<BigInt,_>($now).bind::<IdentitySql,_>($id)
              .bind::<IdentitySql,_>($launch).bind::<Text,_>($work).execute($conn).await?;
            diesel::sql_query($dialect.query(
                "UPDATE agent_task_runs SET follow_up_pending=TRUE
                 WHERE finished_at IS NULL AND id IN (
                    SELECT x.run_id FROM agent_task_dispatch_runs x JOIN agent_task_dispatches d ON d.id=x.dispatch_id
                    WHERE d.conversation_id=? AND d.launch_operation_id=? AND d.accepted_work=?
                      AND d.ended_at IS NULL AND x.current=TRUE)"
            )).bind::<IdentitySql,_>($id).bind::<IdentitySql,_>($launch).bind::<Text,_>($work)
              .execute($conn).await?;
        }
        diesel::sql_query($dialect.query(
            "UPDATE agent_task_dispatch_runs SET current=FALSE WHERE current=TRUE AND dispatch_id IN (
                SELECT d.id FROM agent_task_dispatches d WHERE d.conversation_id=? AND d.launch_operation_id=?
                  AND d.accepted_work=? AND d.ended_at IS NULL)"
        )).bind::<IdentitySql,_>($id).bind::<IdentitySql,_>($launch).bind::<Text,_>($work)
          .execute($conn).await?;
        diesel::sql_query($dialect.query(
            "UPDATE agent_task_dispatches SET ended_at=?,ending=? WHERE conversation_id=? AND launch_operation_id=?
              AND accepted_work=? AND ended_at IS NULL"
        )).bind::<BigInt,_>($now).bind::<Text,_>(if $normal {"NORMAL"} else {"APPROVAL_INTERRUPTED"})
          .bind::<IdentitySql,_>($id).bind::<IdentitySql,_>($launch)
          .bind::<Text,_>($work).execute($conn).await?;
    }};
}
pub(super) use settle_task_ending;
