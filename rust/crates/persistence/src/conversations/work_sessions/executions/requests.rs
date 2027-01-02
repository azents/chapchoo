//! One answer for the original request, bound to its worker generation.

use super::*;
use crate::{ConversationAnswerQuestion, ConversationDeliveryTarget, ConversationRequestKind};
use chapchoo_domain::ACTION_PERMISSION_WINDOW_MS;
use diesel::sql_types::Bool;

pub struct WorkRequestObservation<'a> {
    pub responder: &'a str,
    pub occurrence: &'a SourcePosition,
    pub kind: ConversationRequestKind,
    pub question: &'a [u8],
    pub remaining_ms: Option<i64>,
}

pub struct WorkRequestOwnerScope<'a> {
    pub task: TaskOwnerScope<'a>,
    pub session: &'a str,
    pub generation: &'a str,
    pub responder: &'a str,
}

impl fmt::Debug for WorkRequestObservation<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkRequestObservation([REDACTED])")
    }
}

impl fmt::Debug for WorkRequestOwnerScope<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkRequestOwnerScope([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
struct RequestRow {
    #[diesel(sql_type = BigInt)]
    ordinal: i64,
    #[diesel(sql_type = Text)]
    occurrence: String,
    #[diesel(sql_type = Text)]
    request_kind: String,
    #[diesel(sql_type = Binary)]
    question: Vec<u8>,
    #[diesel(sql_type = Nullable<BigInt>)]
    deadline_at: Option<i64>,
    #[diesel(sql_type = Bool)]
    closed: bool,
    #[diesel(sql_type = Nullable<Binary>)]
    answer: Option<Vec<u8>>,
    #[diesel(sql_type = Bool)]
    claimed: bool,
}

macro_rules! original_request {
    ($connection:expr, $dialect:expr, $generation:expr, $responder:expr) => {
        diesel::sql_query($dialect.query(
            "SELECT ordinal,occurrence,request_kind,question,deadline_at,closed,answer,claimed
             FROM work_session_requests WHERE generation_id=? AND responder_token=?",
        ))
        .bind::<IdentitySql, _>($generation)
        .bind::<Text, _>($responder)
        .get_result::<RequestRow>($connection)
        .await
        .optional()?
    };
}

fn request_kind(kind: ConversationRequestKind) -> &'static str {
    match kind {
        ConversationRequestKind::Permission => "PERMISSION",
        ConversationRequestKind::Form => "FORM",
    }
}

impl Store {
    /// The exact live responder may recover its immutable answer after a lost reply.
    pub async fn poll_work_request(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        request: &WorkRequestObservation<'_>,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        if request.question.is_empty() || request.question.len() > 48 * 1024 {
            return Err(StoreError::InvalidInput);
        }
        if !matches!(
            (request.kind, request.remaining_ms),
            (
                ConversationRequestKind::Permission,
                Some(0..=ACTION_PERMISSION_WINDOW_MS)
            ) | (ConversationRequestKind::Form, None)
        ) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, notify_after events, |connection, dialect| {
            let worker = checked_generation!(self, connection, dialect, route, agent, generation);
            if worker.state != "RUNNING" || worker.stop_requested_at.is_some() {
                return Ok(None);
            }
            let now = crate::directory::database_now!(connection, dialect);
            let ordinal = request.occurrence.ordinal();
            let occurrence = request.occurrence.occurrence().as_str();
            let kind = request_kind(request.kind);
            let Some(current) = original_request!(connection, dialect, generation, request.responder) else {
                let snapshot = worker.snapshot_id.ok_or(StoreError::Integrity)?;
                diesel::sql_query(dialect.query(
                    "SELECT session_id AS id FROM work_session_capture_events
                     WHERE session_id=? AND snapshot_id=? AND ordinal=? AND occurrence=?",
                ))
                .bind::<IdentitySql, _>(worker.session_id)
                .bind::<Text, _>(snapshot)
                .bind::<BigInt, _>(ordinal)
                .bind::<Text, _>(occurrence)
                .get_result::<LockedTeam>(connection)
                .await
                .optional()?
                .ok_or(StoreError::InvalidTransition)?;
                let deadline = request.remaining_ms.map(|value| now.saturating_add(value));
                let notification_id = if deadline.is_some_and(|value| value > now) {
                    Some(format!("work-{}", EntityId::generate(now)?.to_dto(EntityKind::ConversationOperation)))
                } else {
                    None
                };
                diesel::sql_query(dialect.query(
                    "INSERT INTO work_session_requests
                     (generation_id,responder_token,ordinal,occurrence,request_kind,question,deadline_at,notification_id)
                     VALUES (?,?,?,?,?,?,?,?)",
                ))
                .bind::<IdentitySql, _>(generation)
                .bind::<Text, _>(request.responder)
                .bind::<BigInt, _>(ordinal)
                .bind::<Text, _>(occurrence)
                .bind::<Text, _>(kind)
                .bind::<Binary, _>(request.question)
                .bind::<Nullable<BigInt>, _>(deadline)
                .bind::<Nullable<Text>, _>(notification_id.as_deref())
                .execute(connection)
                .await?;
                if let (Some(deadline), Some(notification)) = (deadline, notification_id.as_deref()) {
                    let main = EntityId::from_dto(EntityKind::Conversation, route.main_conversation_id)?;
                    crate::conversations::notification_delivery::enroll!(
                        connection, dialect, main, None::<EntityId>, None::<&str>, Some(notification),
                        now, deadline, now
                    );
                }
                events.push(chapchoo_changes::Change::Agent(route.agent_id.to_owned()));
                return Ok(None);
            };
            if current.ordinal != ordinal || current.occurrence != occurrence
                || current.request_kind != kind || current.question != request.question
            {
                return Err(StoreError::Conflict);
            }
            if current.closed
                || current.deadline_at.is_some_and(|deadline| deadline <= now)
                || request.remaining_ms == Some(0)
            {
                return Ok(None);
            }
            let Some(answer) = current.answer else {
                return Ok(None);
            };
            if !current.claimed {
                diesel::sql_query(dialect.query(
                    "UPDATE work_session_requests SET claimed=TRUE WHERE generation_id=? AND responder_token=?",
                ))
                .bind::<IdentitySql, _>(generation)
                .bind::<Text, _>(request.responder)
                .execute(connection)
                .await?;
            }
            Ok(Some(answer))
        })
    }

    pub async fn close_work_request(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        responder: &str,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        operation!(self, notify_after events, |connection, dialect| {
            let _worker = checked_generation!(self, connection, dialect, route, agent, generation);
            let changed = diesel::sql_query(dialect.query(
                "UPDATE work_session_requests SET closed=TRUE
                 WHERE generation_id=? AND responder_token=? AND NOT closed",
            ))
            .bind::<IdentitySql, _>(generation)
            .bind::<Text, _>(responder)
            .execute(connection)
            .await?;
            if changed != 0 {
                events.push(chapchoo_changes::Change::Agent(route.agent_id.to_owned()));
            }
            Ok(())
        })
    }

    pub async fn work_request_question<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &WorkRequestOwnerScope<'_>,
        now: i64,
    ) -> Result<(ConversationDeliveryTarget, ConversationAnswerQuestion), StoreError> {
        self.admit_work_answer(actor.into(), scope, None, now).await
    }

    /// Recheck the original request after validation, in the same lock as publication and stop.
    pub async fn accept_work_answer<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &WorkRequestOwnerScope<'_>,
        answer: &[u8],
        now: i64,
    ) -> Result<(), StoreError> {
        if answer.is_empty() || answer.len() > 48 * 1024 {
            return Err(StoreError::InvalidInput);
        }
        self.admit_work_answer(actor.into(), scope, Some(answer), now)
            .await?;
        Ok(())
    }

    async fn admit_work_answer(
        &self,
        actor: OwnerAdmission<'_>,
        scope: &WorkRequestOwnerScope<'_>,
        answer: Option<&[u8]>,
        now: i64,
    ) -> Result<(ConversationDeliveryTarget, ConversationAnswerQuestion), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.task.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, scope.task.task_id)?;
        let session = EntityId::from_dto(EntityKind::WorkSession, scope.session)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, scope.generation)?;
        let authority = AgentTaskAuthority::Owner { actor, now };
        operation!(self, notify_after events, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            let worker = diesel::sql_query(dialect.query(
                "SELECT e.session_id,e.state,e.lease_until,e.thread_id,e.snapshot_id,e.stop_requested_at
                 FROM work_session_executions e
                 JOIN work_sessions s ON s.id=e.session_id
                 JOIN work_session_assignments a ON a.id=s.assignment_id
                 WHERE e.id=? AND s.id=? AND a.agent_id=? AND a.task_id=?",
            ))
            .bind::<IdentitySql, _>(generation)
            .bind::<IdentitySql, _>(session)
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .get_result::<GenerationRow>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            let original = original_request!(connection, dialect, generation, scope.responder)
                .ok_or(StoreError::NotFound)?;
            let database_now = crate::directory::database_now!(connection, dialect);
            let replay = answer.zip(original.answer.as_deref());
            if let Some((incoming, retained)) = replay {
                if incoming != retained {
                    return Err(StoreError::Conflict);
                }
            } else if original.answer.is_none() && (worker.state != "RUNNING"
                || worker.lease_until <= database_now
                || worker.stop_requested_at.is_some() || original.closed
                || original.deadline_at.is_some_and(|deadline| deadline <= database_now))
            {
                return Err(StoreError::InvalidTransition);
            } else if let Some(answer) = answer {
                diesel::sql_query(dialect.query(
                    "UPDATE work_session_requests SET answer=? WHERE generation_id=? AND responder_token=?",
                ))
                .bind::<Binary, _>(answer)
                .bind::<IdentitySql, _>(generation)
                .bind::<Text, _>(scope.responder)
                .execute(connection)
                .await?;
                events.push(chapchoo_changes::Change::Agent(scope.task.agent_id.to_owned()));
            }
            let target = ConversationDeliveryTarget {
                snapshot: SnapshotId::parse(worker.snapshot_id.ok_or(StoreError::Integrity)?)
                    .map_err(|_| StoreError::Integrity)?,
                native_session: NativeConversationId::parse(worker.thread_id.ok_or(StoreError::Integrity)?)
                    .map_err(|_| StoreError::Integrity)?,
            };
            let occurrence = EventOccurrenceId::parse(original.occurrence).map_err(|_| StoreError::Integrity)?;
            let question = ConversationAnswerQuestion {
                kind: match original.request_kind.as_str() {
                    "PERMISSION" => ConversationRequestKind::Permission,
                    "FORM" => ConversationRequestKind::Form,
                    _ => return Err(StoreError::Integrity),
                },
                occurrence: SourcePosition::new(original.ordinal, occurrence).map_err(|_| StoreError::Integrity)?,
                content: original.question,
            };
            Ok((target, question))
        })
    }
}

#[derive(diesel::QueryableByName)]
struct OwnerRequestRow {
    #[diesel(sql_type = IdentitySql)]
    task_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    session_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    generation_id: EntityId,
    #[diesel(sql_type = Text)]
    title: String,
    #[diesel(sql_type = Text)]
    responder_token: String,
    #[diesel(sql_type = Text)]
    request_kind: String,
    #[diesel(sql_type = Binary)]
    question: Vec<u8>,
    #[diesel(sql_type = Nullable<BigInt>)]
    deadline_at: Option<i64>,
    #[diesel(sql_type = Nullable<Text>)]
    notification_id: Option<String>,
}

pub struct WorkOwnerLiveRequest {
    pub task_id: String,
    pub session_id: String,
    pub generation: String,
    pub title: String,
    pub responder: String,
    pub kind: ConversationRequestKind,
    pub question: Vec<u8>,
    pub deadline_at: Option<i64>,
    pub notification_id: Option<String>,
}

impl fmt::Debug for WorkOwnerLiveRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkOwnerLiveRequest([REDACTED])")
    }
}

#[derive(Default)]
pub struct WorkApprovalQuery<'a> {
    pub session_id: Option<&'a str>,
    pub notification_id: Option<&'a str>,
    pub after: Option<(&'a str, &'a str)>,
}

impl fmt::Debug for WorkApprovalQuery<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkApprovalQuery([REDACTED])")
    }
}

#[derive(Debug)]
pub struct WorkApprovalPage {
    pub requests: Vec<WorkOwnerLiveRequest>,
    pub has_more: bool,
}

impl Store {
    pub async fn list_owner_work_requests<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        filter: WorkApprovalQuery<'_>,
        now: i64,
    ) -> Result<WorkApprovalPage, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let session = filter
            .session_id
            .map(|id| EntityId::from_dto(EntityKind::WorkSession, id))
            .transpose()?;
        let after_generation = filter
            .after
            .map(|(id, _)| EntityId::from_dto(EntityKind::WorkSessionExecution, id))
            .transpose()?;
        let after_responder = filter.after.map(|(_, responder)| responder);
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            let db_now = crate::directory::database_now!(connection, dialect);
            let rows = diesel::sql_query(dialect.query(
                "SELECT a.task_id,e.session_id,e.id AS generation_id,s.title,
                        r.responder_token,r.request_kind,r.question,r.deadline_at,r.notification_id
                 FROM work_session_requests r JOIN work_session_executions e ON e.id=r.generation_id
                 JOIN work_sessions s ON s.id=e.session_id
                 JOIN work_session_assignments a ON a.id=s.assignment_id
                 WHERE a.agent_id=? AND e.state='RUNNING' AND e.stop_requested_at IS NULL AND e.lease_until>?
                    AND NOT r.closed AND r.answer IS NULL AND (r.deadline_at IS NULL OR r.deadline_at>?)
                    AND (? IS NULL OR e.session_id=?)
                    AND (? IS NULL OR r.notification_id=?)
                    AND (? IS NULL OR e.id>? OR (e.id=? AND r.responder_token>?))
                 ORDER BY e.id,r.responder_token LIMIT 17",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<BigInt, _>(db_now)
            .bind::<BigInt, _>(db_now)
            .bind::<Nullable<IdentitySql>, _>(session)
            .bind::<Nullable<IdentitySql>, _>(session)
            .bind::<Nullable<Text>, _>(filter.notification_id)
            .bind::<Nullable<Text>, _>(filter.notification_id)
            .bind::<Nullable<IdentitySql>, _>(after_generation)
            .bind::<Nullable<IdentitySql>, _>(after_generation)
            .bind::<Nullable<IdentitySql>, _>(after_generation)
            .bind::<Nullable<Text>, _>(after_responder)
            .load::<OwnerRequestRow>(connection)
            .await?;
            let mut size = 0;
            let mut requests = Vec::new();
            let mut has_more = false;
            for row in rows {
                size += row.title.len() + row.question.len() + row.responder_token.len() + 256;
                if requests.len() == 16 || size > 56 * 1024 {
                    if requests.is_empty() {
                        return Err(StoreError::Integrity);
                    }
                    has_more = true;
                    break;
                }
                requests.push(WorkOwnerLiveRequest {
                    task_id: row.task_id.to_dto(EntityKind::AgentTask),
                    session_id: row.session_id.to_dto(EntityKind::WorkSession),
                    generation: row.generation_id.to_dto(EntityKind::WorkSessionExecution),
                    title: row.title,
                    responder: row.responder_token,
                    kind: match row.request_kind.as_str() {
                        "PERMISSION" => ConversationRequestKind::Permission,
                        "FORM" => ConversationRequestKind::Form,
                        _ => return Err(StoreError::Integrity),
                    },
                    question: row.question,
                    deadline_at: row.deadline_at,
                    notification_id: row.notification_id,
                });
            }
            Ok(WorkApprovalPage { requests, has_more })
        })
    }
}
