//! Result receipts and report publication for accepted Agent task assignments.

use super::{
    authority::owned_agent_user,
    records::source_conversation,
    task_schedules::{AgentTaskScheduleDefinition, AgentTaskSchedulePurpose, TaskReportPolicy},
    *,
};
use crate::ConnectorSource;
use chapchoo_crypto::payload_fingerprint;
use diesel::sql_types::Bool;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_BATCH: usize = 8;
const MAX_EVIDENCE: usize = 8 * 1024;
const MAX_REPORT: usize = 8 * 1024;
const MAX_DOCUMENT: usize = 64 * 1024;
const MAX_HANDOVER: usize = 16 * 1024;
const MAX_REPORT_AGE: i64 = 30_000;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskResultOutcome {
    Succeeded,
    Failed,
    Skipped,
}
impl TaskResultOutcome {
    fn database(self) -> &'static str {
        match self {
            Self::Succeeded => "SUCCEEDED",
            Self::Failed => "FAILED",
            Self::Skipped => "SKIPPED",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum TaskResultReport {
    Prompt { message: String },
    Routine { message: String },
    Silent { reason: String },
}
impl TaskResultReport {
    fn publication(&self) -> (Option<&str>, Option<&'static str>) {
        match self {
            Self::Prompt { message } => (Some(message), Some("PROMPT")),
            Self::Routine { message } => (Some(message), Some("ROUTINE")),
            Self::Silent { .. } => (None, None),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum TaskDocumentWrite {
    Replace { text: String },
    Clear,
}
impl TaskDocumentWrite {
    fn replacement(&self) -> Option<&str> {
        match self {
            Self::Replace { text } => Some(text),
            Self::Clear => None,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskResultEdit {
    pub expected_revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub working_document: Option<TaskDocumentWrite>,
    pub handover: Option<TaskDocumentWrite>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskResultInput {
    pub run_id: String,
    pub outcome: TaskResultOutcome,
    pub evidence: String,
    #[serde(default)]
    pub checked: bool,
    pub edit: Option<TaskResultEdit>,
    pub report: TaskResultReport,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskResultDisposition {
    Recorded,
    RecordedWithNewerDocument,
    Conflict,
    NoCurrentAssignment,
    ReportRequired,
}

#[derive(Serialize)]
pub struct TaskResultReceipt {
    pub run_id: String,
    pub disposition: TaskResultDisposition,
    pub message_id: Option<String>,
}

pub enum TaskResultBatch {
    PendingInsertion,
    Recorded(Vec<TaskResultReceipt>),
}

macro_rules! redacted {
    ($($kind:ty),+ $(,)?) => { $(impl fmt::Debug for $kind {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(concat!(stringify!($kind), "([REDACTED])"))
        }
    })+ };
}
redacted!(
    TaskResultOutcome,
    TaskResultReport,
    TaskDocumentWrite,
    TaskResultEdit,
    TaskResultInput,
    TaskResultDisposition,
    TaskResultReceipt,
    TaskResultBatch
);

fn valid_text(text: &str, limit: usize) -> bool {
    text.len() <= limit && !text.contains('\0') && !text.trim().is_empty()
}

impl TaskResultInput {
    fn validate(&self) -> Result<EntityId, StoreError> {
        let report_valid = match &self.report {
            TaskResultReport::Prompt { message } | TaskResultReport::Routine { message } => {
                valid_text(message, MAX_REPORT)
            }
            TaskResultReport::Silent { reason } => valid_text(reason, MAX_EVIDENCE),
        };
        let edit_valid = self.edit.as_ref().is_none_or(|edit| {
            edit.expected_revision > 0
                && (edit.working_document.is_some()
                    || edit.handover.is_some()
                    || edit.summary.is_some())
                && edit
                    .summary
                    .as_deref()
                    .is_none_or(super::tasks::valid_display_line)
                && edit
                    .working_document
                    .as_ref()
                    .and_then(TaskDocumentWrite::replacement)
                    .is_none_or(|text| text.len() <= MAX_DOCUMENT && !text.contains('\0'))
                && edit
                    .handover
                    .as_ref()
                    .and_then(TaskDocumentWrite::replacement)
                    .is_none_or(|text| text.len() <= MAX_HANDOVER && !text.contains('\0'))
        });
        if !report_valid || !edit_valid || !valid_text(&self.evidence, MAX_EVIDENCE) {
            return Err(StoreError::InvalidInput);
        }
        EntityId::from_dto(EntityKind::AgentTaskRun, &self.run_id)
    }
}

#[derive(diesel::QueryableByName)]
struct Assigned {
    #[diesel(sql_type=IdentitySql)]
    task_id: EntityId,
    #[diesel(sql_type=BigInt)]
    revision: i64,
    #[diesel(sql_type=BigInt)]
    assigned_revision: i64,
    #[diesel(sql_type=Nullable<Text>)]
    schedule_definition: Option<String>,
    #[diesel(sql_type=Nullable<BigInt>)]
    finished_at: Option<i64>,
    #[diesel(sql_type=Nullable<Binary>)]
    result_fingerprint: Option<Vec<u8>>,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    chat_message_id: Option<EntityId>,
    #[diesel(sql_type=Bool)]
    document_preserved: bool,
    #[diesel(sql_type=Bool)]
    active: bool,
}

fn requires_report(result: &TaskResultInput, assignment: &Assigned) -> Result<bool, StoreError> {
    if matches!(result.outcome, TaskResultOutcome::Failed) {
        return Ok(true);
    }
    let Some(attachment) = assignment.schedule_definition.as_deref() else {
        return Ok(false);
    };
    let definition: AgentTaskScheduleDefinition =
        serde_json::from_str(attachment).map_err(|_| StoreError::Integrity)?;
    Ok(matches!(
        definition.purpose,
        AgentTaskSchedulePurpose::FixedReminder { .. }
            | AgentTaskSchedulePurpose::AgentAction {
                report: TaskReportPolicy::EveryOccurrence,
                ..
            }
    ))
}

#[derive(diesel::QueryableByName)]
struct Pending {
    #[diesel(sql_type=Bool)]
    present: bool,
}

impl Store {
    /// The exact dispatch and captured insertion bind the submitting tool to
    /// owned runs. Each result leaves a receipt; omitted runs remain active.
    pub async fn submit_agent_task_results(
        &self,
        source: &ConnectorSource<'_>,
        scope: &ConversationMessageScope<'_>,
        dispatch_id: &str,
        results: &[TaskResultInput],
    ) -> Result<TaskResultBatch, StoreError> {
        if results.is_empty() || results.len() > MAX_BATCH {
            return Err(StoreError::InvalidInput);
        }
        let id = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let dispatch = EntityId::from_dto(EntityKind::ConversationOperation, dispatch_id)?;
        let mut distinct = BTreeSet::new();
        let mut records = Vec::with_capacity(results.len());
        for result in results {
            let run = result.validate()?;
            if !distinct.insert(run) {
                return Err(StoreError::InvalidInput);
            }
            let bytes = serde_json::to_vec(result).map_err(|_| StoreError::InvalidInput)?;
            records.push((
                run,
                payload_fingerprint("agent-task-result-v1", &[&bytes]),
                result,
            ));
        }
        records.sort_unstable_by_key(|item| item.0);
        operation!(self, notify Agent(scope.agent_id), |connection, dialect| {
            let row = source_conversation!(connection, dialect, source, id);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let route = connector!(connection, dialect, source);
            let pending = diesel::sql_query(dialect.query(
                "SELECT EXISTS(SELECT 1 FROM agent_task_dispatches d
                 JOIN execution_authentication_applications a ON a.operation_id=d.launch_operation_id AND a.is_current=TRUE
                 WHERE d.id=? AND d.conversation_id=? AND d.execution_id=? AND d.accepted_work IS NULL
                   AND d.ended_at IS NULL) AS present"
            )).bind::<IdentitySql,_>(dispatch).bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(route._execution_id)
              .get_result::<Pending>(connection).await?.present;
            if pending {
                return Ok(TaskResultBatch::PendingInsertion);
            }
            let now = crate::directory::database_now!(connection, dialect);
            let mut receipts = Vec::with_capacity(results.len());
            for (run, hash, result) in &records {
                let assignment = diesel::sql_query(dialect.query(
                    "SELECT r.task_id,t.revision,x.task_revision AS assigned_revision,r.schedule_definition,r.finished_at,
                            r.result_fingerprint,r.chat_message_id,r.document_preserved,
                            (x.current=TRUE AND d.ended_at IS NULL AND d.accepted_work IS NOT NULL AND d.abnormal_ordinal IS NULL
                              AND r.connection_wait_ms + CASE WHEN r.connection_wait_started_at IS NULL OR r.connection_wait_started_at>?
                                  THEN 0 ELSE ?-r.connection_wait_started_at END < ?
                              AND a.is_current=TRUE AND c.source_snapshot=d.source_snapshot AND c.native_session_id=d.native_session_id
                              AND NOT EXISTS(SELECT 1 FROM conversation_stops s WHERE s.conversation_id=d.conversation_id
                               AND s.execution_id=d.execution_id AND s.source_snapshot=d.source_snapshot
                               AND s.native_session_id=d.native_session_id AND s.work_id=d.accepted_work
                               AND s.stop_state<>'REJECTED')) AS active
                     FROM agent_task_runs r JOIN agent_tasks t ON t.id=r.task_id
                     JOIN agent_task_dispatch_runs x ON x.run_id=r.id
                     JOIN agent_task_dispatches d ON d.id=x.dispatch_id
                     JOIN execution_authentication_applications a ON a.operation_id=d.launch_operation_id
                     JOIN conversations c ON c.id=d.conversation_id
                     WHERE r.id=? AND t.agent_id=? AND d.id=? AND d.conversation_id=? AND d.execution_id=?"
                )).bind::<BigInt,_>(now).bind::<BigInt,_>(now)
                  .bind::<BigInt,_>(super::task_recovery::MAX_WAIT_MS)
                  .bind::<IdentitySql,_>(*run).bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(dispatch)
                  .bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(route._execution_id)
                  .get_result::<Assigned>(connection).await.optional()?;
                let mut receipt = TaskResultReceipt { run_id: result.run_id.clone(),
                    disposition: TaskResultDisposition::NoCurrentAssignment, message_id: None };
                if let Some(assignment) = assignment {
                    if let Some(previous) = assignment.result_fingerprint.as_deref() {
                        receipt.disposition = if previous == hash.as_slice() {
                            receipt.message_id = assignment.chat_message_id.map(|id| id.to_dto(EntityKind::ConversationMessage));
                            if assignment.document_preserved { TaskResultDisposition::RecordedWithNewerDocument }
                            else { TaskResultDisposition::Recorded }
                        } else { TaskResultDisposition::Conflict };
                    } else if assignment.finished_at.is_none() && assignment.active {
                        let (mut report, mut priority) = result.report.publication();
                        let required = requires_report(result, &assignment)?;
                        if report.is_none() && required {
                            receipt.disposition = TaskResultDisposition::ReportRequired;
                        } else {
                            let mut preserved = result.edit.as_ref().is_some_and(|edit| {
                                edit.expected_revision != assignment.revision || edit.expected_revision < assignment.assigned_revision
                            });
                            if let Some(edit) = result.edit.as_ref().filter(|_| !preserved) {
                                let changed = diesel::sql_query(dialect.query(
                                    "UPDATE agent_tasks SET
                                        working_document=CASE WHEN ? THEN ? ELSE working_document END,
                                        handover=CASE WHEN ? THEN ? ELSE handover END,
                                        summary=COALESCE(?,summary),
                                        revision=revision+1,changed_at=CASE WHEN changed_at>? THEN changed_at ELSE ? END
                                     WHERE id=? AND revision=?"
                                ))
                                .bind::<Bool,_>(edit.working_document.is_some())
                                .bind::<Nullable<Text>,_>(edit.working_document.as_ref().and_then(TaskDocumentWrite::replacement))
                                .bind::<Bool,_>(edit.handover.is_some())
                                .bind::<Nullable<Text>,_>(edit.handover.as_ref().and_then(TaskDocumentWrite::replacement))
                                .bind::<Nullable<Text>,_>(edit.summary.as_deref())
                                .bind::<BigInt,_>(now).bind::<BigInt,_>(now)
                                .bind::<IdentitySql,_>(assignment.task_id).bind::<BigInt,_>(edit.expected_revision)
                                .execute(connection).await?;
                                preserved = changed == 0;
                            }
                            if result.checked && matches!(result.outcome, TaskResultOutcome::Succeeded) {
                                diesel::sql_query(dialect.query(
                                    "UPDATE agent_tasks SET last_checked_at=?
                                     WHERE id=? AND (last_checked_at IS NULL OR last_checked_at<?)
                                       AND EXISTS (SELECT 1 FROM agent_task_runs WHERE id=? AND fixed_reminder=FALSE)"
                                )).bind::<BigInt,_>(now).bind::<IdentitySql,_>(assignment.task_id)
                                  .bind::<BigInt,_>(now).bind::<IdentitySql,_>(*run).execute(connection).await?;
                            }
                            let mut silence = match &result.report {
                                TaskResultReport::Silent { reason } => Some(reason.as_str()),
                                _ => None,
                            };
                            if !required && matches!(result.outcome, TaskResultOutcome::Succeeded)
                                && let TaskResultReport::Routine { message } = &result.report
                            {
                                let repeated = diesel::sql_query(dialect.query(
                                    "SELECT COALESCE((SELECT previous.report_body=? FROM agent_task_runs previous
                                       JOIN agent_task_runs next ON next.id=?
                                       WHERE previous.task_id=next.task_id AND previous.id<>next.id
                                         AND previous.result='SUCCEEDED' AND previous.report_priority='ROUTINE'
                                         AND (previous.schedule_id=next.schedule_id OR
                                              (previous.schedule_id IS NULL AND next.schedule_id IS NULL))
                                       ORDER BY previous.finished_at DESC,previous.id DESC LIMIT 1),FALSE) AS present"
                                )).bind::<Text,_>(message).bind::<IdentitySql,_>(*run)
                                  .get_result::<Pending>(connection).await?.present;
                                if repeated {
                                    report = None;
                                    priority = None;
                                    silence = Some("The latest routine report already contains these facts.");
                                }
                            }
                            diesel::sql_query(dialect.query(
                                "UPDATE agent_task_runs SET finished_at=CASE WHEN admitted_at>? THEN admitted_at ELSE ? END,
                                    result=?,result_evidence=?,result_fingerprint=?,report_body=?,report_priority=?,
                                    silence_reason=?,document_preserved=? WHERE id=? AND finished_at IS NULL"
                            )).bind::<BigInt,_>(now).bind::<BigInt,_>(now).bind::<Text,_>(result.outcome.database())
                              .bind::<Text,_>(&result.evidence).bind::<Binary,_>(hash.as_slice())
                              .bind::<Nullable<Text>,_>(report).bind::<Nullable<Text>,_>(priority)
                              .bind::<Nullable<Text>,_>(silence).bind::<Bool,_>(preserved).bind::<IdentitySql,_>(*run)
                              .execute(connection).await?;
                            receipt.disposition = if preserved { TaskResultDisposition::RecordedWithNewerDocument }
                                else { TaskResultDisposition::Recorded };
                        }
                    }
                }
                receipts.push(receipt);
            }
            Ok(TaskResultBatch::Recorded(receipts))
        })
    }
}

#[derive(diesel::QueryableByName)]
struct Report {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=Text)]
    report_body: String,
}

#[derive(diesel::QueryableByName)]
struct ReportAgent {
    #[diesel(sql_type=IdentitySql)]
    agent_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    owner_user_id: EntityId,
}

impl Store {
    /// Pick current owners only. Each owner publication commits a Chat receipt
    /// atomically with the represented result obligations.
    pub async fn publish_due_agent_task_reports(&self) -> Result<(), StoreError> {
        let owners = operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            Ok(diesel::sql_query(dialect.query(
                "SELECT a.id AS agent_id,a.owner_user_id FROM agent_tasks t JOIN agents a ON a.id=t.agent_id
                 JOIN agent_task_runs r ON r.task_id=t.id JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
                 LEFT JOIN agent_conversations c ON c.agent_id=a.id LEFT JOIN conversation_native_state s ON s.conversation_id=c.conversation_id
                 WHERE r.report_body IS NOT NULL AND r.chat_message_id IS NULL AND (r.report_priority='PROMPT'
                    OR s.foreground='IDLE' OR r.finished_at<=?)
                 GROUP BY a.id,a.owner_user_id ORDER BY min(r.finished_at),a.id LIMIT 20"
            )).bind::<BigInt,_>(now.saturating_sub(MAX_REPORT_AGE))
               .load::<ReportAgent>(connection).await?)
        })?;
        let mut first_failure = None;
        for owner in owners {
            if let Err(error) = self.publish_agent_task_reports(owner).await {
                first_failure.get_or_insert(error);
            }
        }
        first_failure.map_or(Ok(()), Err)
    }

    async fn publish_agent_task_reports(&self, owner: ReportAgent) -> Result<(), StoreError> {
        operation!(self, notify_after changes, |connection, dialect| {
            let owned = async {
                let connection = &mut *connection;
                Ok::<_,StoreError>(owned_agent_user!(connection, dialect, owner.owner_user_id, owner.agent_id))
            }.await;
            match owned {
                Ok(owner) if owner.desired_state != "DELETING" => {},
                Ok(_) | Err(StoreError::NotFound) => return Ok(()),
                Err(error) => return Err(error),
            }
            let now = crate::directory::database_now!(connection, dialect);
            let reports = diesel::sql_query(dialect.query(
                "SELECT r.id,r.report_body FROM agent_task_runs r JOIN agent_tasks t ON t.id=r.task_id
                 WHERE t.agent_id=? AND r.chat_message_id IS NULL AND r.report_body IS NOT NULL
                  AND (r.report_priority='PROMPT' OR r.finished_at<=? OR EXISTS (
                     SELECT 1 FROM agent_conversations c JOIN conversation_native_state s ON s.conversation_id=c.conversation_id
                     WHERE c.agent_id=t.agent_id AND s.foreground='IDLE'))
                 ORDER BY r.finished_at,r.id LIMIT 5"
            )).bind::<IdentitySql,_>(owner.agent_id).bind::<BigInt,_>(now.saturating_sub(MAX_REPORT_AGE))
              .load::<Report>(connection).await?;
            if reports.is_empty() { return Ok(()); }
            let conversation = super::task_schedules::task_conversation!(connection,dialect,owner.agent_id,now);
            let body = reports.iter().map(|report| report.report_body.as_str()).collect::<Vec<_>>().join("\n\n");
            let text = ConversationText::parse(body).map_err(|_| StoreError::Integrity)?;
            let receipt = super::messages::append_message!(
                connection, dialect, conversation, super::messages::MessageOrigin::Agent, text, now
            );
            let message = EntityId::from_dto(EntityKind::ConversationMessage, &receipt.id)?;
            for report in reports {
                diesel::sql_query(dialect.query("UPDATE agent_task_runs SET chat_message_id=? WHERE id=? AND chat_message_id IS NULL"))
                    .bind::<IdentitySql,_>(message).bind::<IdentitySql,_>(report.id).execute(connection).await?;
            }
            changes.push(chapchoo_changes::Change::Conversation(receipt.conversation_id));
            changes.push(chapchoo_changes::Change::Agent(owner.agent_id.to_dto(EntityKind::Agent)));
            Ok(())
        })
    }
}
