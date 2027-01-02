//! Private reports retain their original worker scope through main delivery.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkReportKind {
    Progress,
    Question,
    Result,
    Failure,
}

impl WorkReportKind {
    fn database(self) -> &'static str {
        match self {
            Self::Progress => "PROGRESS",
            Self::Question => "QUESTION",
            Self::Result => "RESULT",
            Self::Failure => "FAILURE",
        }
    }
}

pub struct WorkReport<'a> {
    pub event: &'a EventOccurrenceId,
    pub kind: WorkReportKind,
    pub body: &'a ConversationText,
}

impl fmt::Debug for WorkReport<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkReport([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
struct ReportReceipt {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = Text)]
    kind: String,
    #[diesel(sql_type = Text)]
    body: String,
}

impl Store {
    /// Acknowledge only after the report has been retained under the originating generation.
    pub async fn accept_work_report(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        report: &WorkReport<'_>,
    ) -> Result<String, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        if report.body.as_str().len() > WORK_SESSION_WIRE_CONTENT_BYTES {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, notify_after events, |connection, dialect| {
            let worker = checked_generation!(self, connection, dialect, route, agent, generation);
            if worker.thread_id.is_none() {
                return Err(StoreError::InvalidTransition);
            }
            let kind = report.kind.database();
            let event = format!("report:{}", report.event.as_str());
            let previous = diesel::sql_query(dialect.query(
                "SELECT id,kind,body FROM work_session_inbox
                 WHERE report_generation_id=? AND source_event_id=?",
            ))
            .bind::<IdentitySql, _>(generation)
            .bind::<Text, _>(&event)
            .get_result::<ReportReceipt>(connection)
            .await
            .optional()?;
            if let Some(previous) = previous {
                if previous.kind != kind || previous.body != report.body.as_str() {
                    return Err(StoreError::Conflict);
                }
                return Ok(previous.id.to_dto(EntityKind::WorkSessionInbox));
            }

            let now = crate::directory::database_now!(connection, dialect);
            let id = EntityId::generate(now)?;
            let session_stopped = diesel::sql_query(dialect.query(
                "SELECT id FROM work_sessions WHERE id=? AND starts_stopped_at IS NOT NULL",
            ))
            .bind::<IdentitySql, _>(worker.session_id)
            .get_result::<LockedTeam>(connection)
            .await
            .optional()?
            .is_some();
            let state = if worker.stop_requested_at.is_some() || session_stopped || worker.state == "STOPPED" {
                "STOPPED"
            } else {
                "PENDING"
            };
            diesel::sql_query(dialect.query(
                "INSERT INTO work_session_inbox
                 (id,session_id,report_generation_id,source_event_id,kind,body,state,accepted_at)
                 VALUES (?,?,?,?,?,?,?,?)",
            ))
            .bind::<IdentitySql, _>(id)
            .bind::<IdentitySql, _>(worker.session_id)
            .bind::<IdentitySql, _>(generation)
            .bind::<Text, _>(&event)
            .bind::<Text, _>(kind)
            .bind::<Text, _>(report.body.as_str())
            .bind::<Text, _>(state)
            .bind::<BigInt, _>(now)
            .execute(connection)
            .await?;
            events.push(chapchoo_changes::Change::Agent(route.agent_id.to_owned()));
            Ok(id.to_dto(EntityKind::WorkSessionInbox))
        })
    }
}

pub struct WorkInboxNotice {
    pub id: String,
    pub attempt: String,
    pub session_id: String,
    pub task_id: String,
    pub title: String,
    pub kind: String,
    pub body: ConversationText,
}

impl fmt::Debug for WorkInboxNotice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkInboxNotice([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
struct InboxRow {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    session_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    task_id: EntityId,
    #[diesel(sql_type = Text)]
    title: String,
    #[diesel(sql_type = Text)]
    kind: String,
    #[diesel(sql_type = Text)]
    body: String,
    #[diesel(sql_type = Nullable<Text>)]
    instruction_state: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkInboxOutcome {
    Inserted,
    HeldBeforeInsertion,
    Uncertain,
}

impl WorkInboxOutcome {
    fn database(self) -> &'static str {
        match self {
            Self::Inserted => "DELIVERED",
            Self::HeldBeforeInsertion => "PENDING",
            Self::Uncertain => "UNCERTAIN",
        }
    }
}

impl Store {
    /// Give the idle main runtime the oldest private notice after checking owner input.
    pub async fn reserve_work_inbox(
        &self,
        route: WorkSessionRoute<'_>,
        target: &crate::ConversationDeliveryTarget,
    ) -> Result<Option<WorkInboxNotice>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let conversation =
            EntityId::from_dto(EntityKind::Conversation, route.main_conversation_id)?;
        operation!(self, |connection, dialect| {
            let receiver = checked_route!(self, connection, dialect, route, agent);
            let now = crate::directory::database_now!(connection, dialect);
            let Some(row) = diesel::sql_query(dialect.query(
                "SELECT i.id,i.session_id,a.task_id,s.title,i.kind,i.body,w.state AS instruction_state
                 FROM work_session_inbox i JOIN work_sessions s ON s.id=i.session_id
                 JOIN work_session_assignments a ON a.id=s.assignment_id
                 LEFT JOIN work_session_instructions w ON w.id=i.instruction_id
                 WHERE a.agent_id=? AND (i.state='PENDING' OR (i.state='RESERVED' AND i.reservation_until<=?))
                   AND EXISTS (
                       SELECT 1 FROM conversation_native_state n
                       JOIN execution_authentication_applications x
                         ON x.conversation_id=n.conversation_id AND x.execution_id=n.execution_id
                         AND x.is_current=TRUE
                       JOIN conversation_launch_captures c
                         ON c.operation_id=x.operation_id AND c.source_snapshot=n.source_snapshot
                       WHERE n.conversation_id=? AND n.execution_id=? AND n.source_snapshot=?
                         AND n.native_session_id=? AND n.foreground='IDLE' AND n.ordinal>c.retained_ordinal
                   )
                   AND NOT EXISTS (
                       SELECT 1 FROM conversation_inputs u WHERE u.conversation_id=?
                         AND u.queue_state='PENDING' AND u.deleted_at IS NULL
                   )
                 ORDER BY i.accepted_at,i.id LIMIT 1",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<BigInt, _>(now)
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(receiver._execution_id)
            .bind::<Text, _>(target.snapshot.as_str())
            .bind::<Text, _>(target.native_session.as_str())
            .bind::<IdentitySql, _>(conversation)
            .get_result::<InboxRow>(connection)
            .await
            .optional()? else {
                return Ok(None);
            };
            let attempt = EntityId::generate(now)?;
            diesel::sql_query(dialect.query(
                "UPDATE work_session_inbox
                 SET state='RESERVED',receiver_attempt_id=?,receiver_execution_id=?,receiver_snapshot_id=?,reservation_until=? WHERE id=?",
            ))
            .bind::<IdentitySql, _>(attempt)
            .bind::<IdentitySql, _>(receiver._execution_id)
            .bind::<Text, _>(target.snapshot.as_str())
            .bind::<BigInt, _>(now.saturating_add(RESERVATION_MS))
            .bind::<IdentitySql, _>(row.id)
            .execute(connection)
            .await?;
            Ok(Some(WorkInboxNotice {
                id: row.id.to_dto(EntityKind::WorkSessionInbox),
                attempt: attempt.to_dto(EntityKind::WorkSessionInbox),
                session_id: row.session_id.to_dto(EntityKind::WorkSession),
                task_id: row.task_id.to_dto(EntityKind::AgentTask),
                title: row.title,
                kind: row.kind,
                body: ConversationText::parse(match row.instruction_state {
                    Some(state) => format!("Owner instruction delivery: {state}\n\n{}", row.body),
                    None => row.body,
                })
                .map_err(|_| StoreError::Integrity)?,
            }))
        })
    }

    pub async fn check_work_inbox(
        &self,
        route: WorkSessionRoute<'_>,
        target: &crate::ConversationDeliveryTarget,
        notice: &str,
        attempt: &str,
    ) -> Result<bool, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let conversation =
            EntityId::from_dto(EntityKind::Conversation, route.main_conversation_id)?;
        let notice = EntityId::from_dto(EntityKind::WorkSessionInbox, notice)?;
        let attempt = EntityId::from_dto(EntityKind::WorkSessionInbox, attempt)?;
        operation!(self, |connection, dialect| {
            let receiver = checked_route!(self, connection, dialect, route, agent);
            let now = crate::directory::database_now!(connection, dialect);
            let eligible = diesel::sql_query(dialect.query(
                "UPDATE work_session_inbox SET state='POSSIBLE',reservation_until=NULL
                 WHERE id=? AND state='RESERVED' AND reservation_until>?
                   AND receiver_attempt_id=? AND receiver_execution_id=? AND receiver_snapshot_id=?
                   AND session_id IN (
                     SELECT s.id FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                     WHERE a.agent_id=?
                   )
                   AND NOT EXISTS (
                       SELECT 1 FROM conversation_inputs u WHERE u.conversation_id=?
                       AND u.queue_state='PENDING' AND u.deleted_at IS NULL
                   )",
            ))
            .bind::<IdentitySql, _>(notice)
            .bind::<BigInt, _>(now)
            .bind::<IdentitySql, _>(attempt)
            .bind::<IdentitySql, _>(receiver._execution_id)
            .bind::<Text, _>(target.snapshot.as_str())
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(conversation)
            .execute(connection)
            .await?;
            Ok(eligible == 1)
        })
    }

    /// Settle the admitted notice without reissuing an uncertain insertion.
    pub async fn settle_work_inbox(
        &self,
        route: WorkSessionRoute<'_>,
        target: &crate::ConversationDeliveryTarget,
        notice: &str,
        attempt: &str,
        outcome: WorkInboxOutcome,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let notice = EntityId::from_dto(EntityKind::WorkSessionInbox, notice)?;
        let attempt = EntityId::from_dto(EntityKind::WorkSessionInbox, attempt)?;
        operation!(self, |connection, dialect| {
            let receiver = checked_route!(self, connection, dialect, route, agent);
            let settled = diesel::sql_query(dialect.query(
                "UPDATE work_session_inbox SET state=?,reservation_until=NULL
                 WHERE id=? AND receiver_attempt_id=? AND receiver_execution_id=? AND receiver_snapshot_id=?
                   AND session_id IN (
                       SELECT s.id FROM work_sessions s
                       JOIN work_session_assignments a ON a.id=s.assignment_id WHERE a.agent_id=?
                   )
                   AND (state=? OR state='POSSIBLE' OR (state='UNCERTAIN' AND ?='DELIVERED')
                     OR (state='RESERVED' AND ?='PENDING'))",
            ))
            .bind::<Text, _>(outcome.database())
            .bind::<IdentitySql, _>(notice)
            .bind::<IdentitySql, _>(attempt)
            .bind::<IdentitySql, _>(receiver._execution_id)
            .bind::<Text, _>(target.snapshot.as_str())
            .bind::<IdentitySql, _>(agent)
            .bind::<Text, _>(outcome.database())
            .bind::<Text, _>(outcome.database())
            .bind::<Text, _>(outcome.database())
            .execute(connection)
            .await?;
            if settled != 1 {
                return Err(StoreError::InvalidTransition);
            }
            Ok(())
        })
    }
}
