//! Fences native launch authorization and retains the outcome of each worker execution.

use super::*;
use crate::conversations::authority::connector;

const RESERVATION_MS: i64 = 15_000;

#[derive(Clone, Copy)]
pub struct WorkSessionRoute<'a> {
    pub source: &'a ConnectorSource<'a>,
    pub agent_id: &'a str,
    pub main_conversation_id: &'a str,
}

impl fmt::Debug for WorkSessionRoute<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkSessionRoute([REDACTED])")
    }
}

pub struct ReservedWorkSession {
    pub id: String,
    pub generation: String,
    pub task_id: String,
    pub title: String,
    pub goal: String,
    pub handover: Option<String>,
    pub requested_directory: Option<String>,
    pub resume: Option<(crate::ConversationDeliveryTarget, Option<SourcePosition>)>,
}

impl fmt::Debug for ReservedWorkSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ReservedWorkSession([REDACTED])")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkSessionLaunchAdmission {
    Granted,
    AlreadyAdmitted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkSessionTerminal {
    Finished,
    Failed,
    Uncertain,
    Stopped,
    Interrupted,
}

impl WorkSessionTerminal {
    fn stored(self) -> &'static str {
        match self {
            Self::Finished => "FINISHED",
            Self::Failed => "FAILED",
            Self::Uncertain => "UNCERTAIN",
            Self::Stopped => "STOPPED",
            Self::Interrupted => "INTERRUPTED",
        }
    }
}

#[derive(diesel::QueryableByName)]
struct PendingStart {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    task_id: EntityId,
    #[diesel(sql_type = Text)]
    title: String,
    #[diesel(sql_type = Text)]
    goal: String,
    #[diesel(sql_type = Nullable<Text>)]
    handover: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    requested_directory: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    previous_thread: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    previous_snapshot: Option<String>,
}

#[derive(diesel::QueryableByName)]
struct GenerationRow {
    #[diesel(sql_type = Text)]
    state: String,
    #[diesel(sql_type = BigInt)]
    lease_until: i64,
    #[diesel(sql_type = IdentitySql)]
    session_id: EntityId,
    #[diesel(sql_type = Nullable<Text>)]
    thread_id: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    snapshot_id: Option<String>,
    #[diesel(sql_type = Nullable<BigInt>)]
    stop_requested_at: Option<i64>,
}

#[derive(diesel::QueryableByName)]
struct Count {
    #[diesel(sql_type = BigInt)]
    total: i64,
}

#[derive(diesel::QueryableByName)]
struct InterruptedExecution {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    session_id: EntityId,
    #[diesel(sql_type = Nullable<BigInt>)]
    stop_requested_at: Option<i64>,
}

#[derive(diesel::QueryableByName)]
struct CaptureReceipt {
    #[diesel(sql_type = Text)]
    occurrence: String,
    #[diesel(sql_type = Binary)]
    fingerprint: Vec<u8>,
}

#[derive(diesel::QueryableByName)]
struct WorkCaptureCursor {
    #[diesel(sql_type = BigInt)]
    ordinal: i64,
    #[diesel(sql_type = Text)]
    occurrence: String,
}

macro_rules! checked_route {
    ($store:expr, $connection:expr, $dialect:expr, $route:expr, $agent:expr) => {{
        let route = $route;
        check_main_source!(
            $store,
            $connection,
            $dialect,
            route.source,
            route.main_conversation_id,
            $agent
        );
        let context = connector!($connection, $dialect, route.source);
        if !context.work_sessions {
            return Err(StoreError::InvalidTransition);
        }
        context
    }};
}

macro_rules! checked_generation {
    ($store:expr, $connection:expr, $dialect:expr, $route:expr, $agent:expr, $generation:expr) => {{
        let context = checked_route!($store, $connection, $dialect, $route, $agent);
        let connection_id =
            EntityId::from_dto(EntityKind::Connection, $route.source.connection_id)?;
        diesel::sql_query($dialect.query(
            "SELECT e.session_id,e.state,e.lease_until,e.thread_id,e.snapshot_id,e.stop_requested_at
             FROM work_session_executions e
             JOIN work_sessions s ON s.id=e.session_id
             JOIN work_session_assignments a ON a.id=s.assignment_id
             WHERE e.id=? AND a.agent_id=? AND e.execution_id=? AND e.connection_id=?",
        ))
        .bind::<IdentitySql, _>($generation)
        .bind::<IdentitySql, _>($agent)
        .bind::<IdentitySql, _>(context._execution_id)
        .bind::<IdentitySql, _>(connection_id)
        .get_result::<GenerationRow>($connection)
        .await
        .optional()?
        .ok_or(StoreError::NotFound)?
    }};
}

macro_rules! settle_unknown_instructions {
    ($connection:expr, $dialect:expr, $generation:expr) => {
        diesel::sql_query($dialect.query(
            "UPDATE work_session_instructions SET state='UNCERTAIN'
             WHERE generation_id=? AND state='POSSIBLE'",
        ))
        .bind::<IdentitySql, _>($generation)
        .execute($connection)
        .await?
    };
}

macro_rules! report_failure {
    ($connection:expr, $dialect:expr, $session:expr, $generation:expr, $now:expr, $outcome:expr) => {{
        let consumed = diesel::sql_query($dialect.query(
            "SELECT COUNT(*) AS total FROM work_session_assignments a
             JOIN work_sessions s ON s.assignment_id=a.id WHERE s.id=? AND a.recovery_consumed",
        ))
        .bind::<IdentitySql, _>($session)
        .get_result::<Count>($connection)
        .await?.total > 0;
        let (event, body) = match ($outcome, consumed) {
            (WorkSessionTerminal::Failed, true) => (
                "terminal-failed",
                "The work session failed again without verified progress. Automatic recovery is exhausted. In the main chat, explain what failed and give the owner a concrete next step.",
            ),
            (WorkSessionTerminal::Failed, false) => (
                "terminal-failed",
                "The work session ended abnormally. Review its retained activity before deciding how to continue.",
            ),
            (WorkSessionTerminal::Interrupted, _) => (
                "terminal-interrupted",
                "The work session process exited without a confirmed result. Review its retained activity before repeating any action.",
            ),
            _ => (
                "terminal-uncertain",
                "The work session outcome is unconfirmed. Check its last evidence before repeating any action.",
            ),
        };
        diesel::sql_query($dialect.query(
            "INSERT INTO work_session_inbox
             (id,session_id,report_generation_id,source_event_id,kind,body,state,accepted_at)
             VALUES (?,?,?,?,'FAILURE',?,'PENDING',?)
             ON CONFLICT(report_generation_id,source_event_id) DO NOTHING",
        ))
        .bind::<IdentitySql, _>(EntityId::generate($now)?)
        .bind::<IdentitySql, _>($session)
        .bind::<IdentitySql, _>($generation)
        .bind::<Text, _>(event)
        .bind::<Text, _>(body)
        .bind::<BigInt, _>($now)
        .execute($connection)
        .await?;
    }};
}

mod inspect;
pub use inspect::{WorkCoordinationEvent, WorkSessionOverview};
mod inbox;
pub use inbox::{WorkInboxNotice, WorkInboxOutcome, WorkReport, WorkReportKind};
mod instructions;
pub use instructions::{WorkInstruction, WorkInstructionDraft};
mod recovery;
pub use recovery::WorkRecoveryDraft;
mod requests;
pub(in crate::conversations) mod stop;
pub(super) mod timeline;
pub use requests::{
    WorkApprovalPage, WorkApprovalQuery, WorkOwnerLiveRequest, WorkRequestObservation,
    WorkRequestOwnerScope,
};
pub use timeline::{WorkTimelineField, WorkTimelineItem, WorkTimelinePage, WorkTimelineRead};

impl Store {
    /// Hold a capacity slot. This reservation alone grants no native action.
    pub async fn reserve_work_session(
        &self,
        route: WorkSessionRoute<'_>,
    ) -> Result<Option<ReservedWorkSession>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let connection_id = EntityId::from_dto(EntityKind::Connection, route.source.connection_id)?;
        operation!(self, notify_after events, |connection, dialect| {
            let context = checked_route!(self, connection, dialect, route, agent);
            let now = crate::directory::database_now!(connection, dialect);
            let expired = diesel::sql_query(dialect.query(
                "DELETE FROM work_session_executions
                 WHERE state='RESERVED' AND lease_until<=? AND session_id IN (
                   SELECT s.id FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                   WHERE a.agent_id=?
                 )",
            ))
            .bind::<BigInt, _>(now)
            .bind::<IdentitySql, _>(agent)
            .execute(connection)
            .await?;
            if expired != 0 {
                events.push(chapchoo_changes::Change::Agent(route.agent_id.to_owned()));
            }
            let interrupted = diesel::sql_query(dialect.query(
                "UPDATE work_session_executions SET state=CASE
                   WHEN stop_requested_at IS NOT NULL THEN 'STOPPED' ELSE 'INTERRUPTED' END
                 WHERE state IN ('STARTING','RUNNING','UNCERTAIN')
                   AND execution_id IN (SELECT id FROM computer_executions WHERE retired_at IS NOT NULL)
                   AND session_id IN (
                     SELECT s.id FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                     WHERE a.agent_id=?
                   )
                 RETURNING id,session_id,stop_requested_at",
            ))
            .bind::<IdentitySql, _>(agent)
            .load::<InterruptedExecution>(connection)
            .await?;
            if !interrupted.is_empty() {
                events.push(chapchoo_changes::Change::Agent(route.agent_id.to_owned()));
            }
            for retired in interrupted {
                settle_unknown_instructions!(connection, dialect, retired.id);
                if retired.stop_requested_at.is_none() {
                    report_failure!(connection, dialect, retired.session_id, retired.id, now, WorkSessionTerminal::Interrupted);
                }
            }
            let occupancy = diesel::sql_query(dialect.query(
                "SELECT CAST(count(*) AS BIGINT) AS total
                 FROM work_session_executions e
                 JOIN work_sessions s ON s.id=e.session_id
                 JOIN work_session_assignments a ON a.id=s.assignment_id
                 WHERE a.agent_id=? AND e.state IN ('RESERVED','STARTING','RUNNING','UNCERTAIN')",
            ))
            .bind::<IdentitySql, _>(agent)
            .get_result::<Count>(connection)
            .await?;
            let limit = diesel::sql_query(dialect.query(
                "SELECT maximum FROM agent_work_session_limits WHERE agent_id=?",
            ))
            .bind::<IdentitySql, _>(agent)
            .get_result::<SessionLimit>(connection)
            .await
            .optional()?
            .map_or(i64::from(DEFAULT_WORK_SESSION_LIMIT), |limit| limit.maximum);
            if occupancy.total >= limit {
                return Ok(None);
            }
            let eligible = diesel::sql_query(dialect.query(
                "SELECT s.id,a.task_id,s.title,s.goal,s.handover,s.requested_directory,
                   resume.thread_id AS previous_thread,resume.snapshot_id AS previous_snapshot
                 FROM work_sessions s
                 JOIN work_session_assignments a ON a.id=s.assignment_id
                 JOIN agent_tasks t ON t.id=a.task_id AND t.agent_id=a.agent_id
                 LEFT JOIN work_session_executions prior_execution ON prior_execution.id=(
                   SELECT e.id FROM work_session_executions e WHERE e.session_id=s.id
                   ORDER BY e.attempt DESC LIMIT 1
                 )
                 LEFT JOIN work_session_executions resume ON resume.id=(
                   SELECT e.id FROM work_session_executions e
                   WHERE e.session_id=s.id AND e.thread_id IS NOT NULL
                   ORDER BY e.attempt DESC LIMIT 1
                 )
                 WHERE a.agent_id=? AND t.state='ACTIVE' AND s.starts_stopped_at IS NULL
                   AND (prior_execution.id IS NULL OR (
                     resume.id IS NOT NULL
                     AND EXISTS (SELECT 1 FROM work_session_instructions w
                       WHERE w.session_id=s.id AND w.state='PENDING'
                         AND (prior_execution.state IN ('FINISHED','STOPPED','FAILED')
                           OR (prior_execution.state='INTERRUPTED' AND w.replacement_for IS NOT NULL)))
                   ))
                 ORDER BY a.arrival,s.id LIMIT 1",
            ))
            .bind::<IdentitySql, _>(agent)
            .get_result::<PendingStart>(connection)
            .await
            .optional()?;
            let Some(eligible) = eligible else { return Ok(None) };
            let resume = match (eligible.previous_thread, eligible.previous_snapshot) {
                (Some(thread), Some(snapshot)) => {
                    let cursor = diesel::sql_query(dialect.query(
                        "SELECT ordinal,occurrence FROM work_session_capture_events
                         WHERE session_id=? AND snapshot_id=? ORDER BY ordinal DESC LIMIT 1",
                    ))
                    .bind::<IdentitySql, _>(eligible.id)
                    .bind::<Text, _>(&snapshot)
                    .get_result::<WorkCaptureCursor>(connection)
                    .await
                    .optional()?
                    .map(|cursor| {
                        let occurrence = EventOccurrenceId::parse(cursor.occurrence).map_err(|_| StoreError::Integrity)?;
                        SourcePosition::new(cursor.ordinal, occurrence).map_err(|_| StoreError::Integrity)
                    })
                    .transpose()?;
                    let target = crate::ConversationDeliveryTarget {
                        snapshot: SnapshotId::parse(snapshot).map_err(|_| StoreError::Integrity)?,
                        native_session: NativeConversationId::parse(thread).map_err(|_| StoreError::Integrity)?,
                    };
                    Some((target, cursor))
                }
                (None, None) => None,
                _ => return Err(StoreError::Integrity),
            };
            let generation = EntityId::generate(now)?;
            let deadline = now.checked_add(RESERVATION_MS).ok_or(StoreError::Integrity)?;
            diesel::sql_query(dialect.query(
                "INSERT INTO work_session_executions (id,session_id,execution_id,connection_id,state,lease_until,attempt)
                 VALUES (?,?,?,?,'RESERVED',?,
                   (SELECT COALESCE(MAX(attempt),0)+1 FROM work_session_executions WHERE session_id=?))",
            ))
            .bind::<IdentitySql, _>(generation)
            .bind::<IdentitySql, _>(eligible.id)
            .bind::<IdentitySql, _>(context._execution_id)
            .bind::<IdentitySql, _>(connection_id)
            .bind::<BigInt, _>(deadline)
            .bind::<IdentitySql, _>(eligible.id)
            .execute(connection)
            .await?;
            events.push(chapchoo_changes::Change::Agent(route.agent_id.to_owned()));
            Ok(Some(ReservedWorkSession {
                id: eligible.id.to_dto(EntityKind::WorkSession),
                generation: generation.to_dto(EntityKind::WorkSessionExecution),
                task_id: eligible.task_id.to_dto(EntityKind::AgentTask),
                title: eligible.title,
                goal: eligible.goal,
                handover: eligible.handover,
                requested_directory: eligible.requested_directory,
                resume,
            }))
        })
    }

    /// Authorize one attempt. Replaying the receipt supplies no second launch grant.
    pub async fn begin_work_session(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
    ) -> Result<WorkSessionLaunchAdmission, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        operation!(self, notify_after events, |connection, dialect| {
            let stored = checked_generation!(self, connection, dialect, route, agent, generation);
            if stored.state != "RESERVED" {
                return Ok(WorkSessionLaunchAdmission::AlreadyAdmitted);
            }
            let now = crate::directory::database_now!(connection, dialect);
            if stored.lease_until <= now {
                return Err(StoreError::InvalidTransition);
            }
            diesel::sql_query(dialect.query(
                "SELECT t.id FROM agent_tasks t
                 JOIN work_session_assignments a ON a.task_id=t.id AND a.agent_id=t.agent_id
                 JOIN work_sessions s ON s.assignment_id=a.id
                 WHERE s.id=? AND t.state='ACTIVE'",
            ))
            .bind::<IdentitySql, _>(stored.session_id)
            .get_result::<LockedTeam>(connection)
            .await
            .optional()?
            .ok_or(StoreError::InvalidTransition)?;
            diesel::sql_query(dialect.query("UPDATE work_session_executions SET state='STARTING' WHERE id=?"))
                .bind::<IdentitySql, _>(generation)
                .execute(connection)
                .await?;
            events.push(chapchoo_changes::Change::Agent(route.agent_id.to_owned()));
            Ok(WorkSessionLaunchAdmission::Granted)
        })
    }

    /// Bind the exact native thread and capture before accepting worker output.
    pub async fn observe_work_session_start(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        thread: &NativeConversationId,
        snapshot: &SnapshotId,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        operation!(self, notify_after events, |connection, dialect| {
            let stored = checked_generation!(self, connection, dialect, route, agent, generation);
            if stored.thread_id.as_deref() == Some(thread.as_str())
                && stored.snapshot_id.as_deref() == Some(snapshot.as_str())
            {
                return Ok(());
            }
            if stored.state != "STARTING" {
                return Err(StoreError::InvalidTransition);
            }
            diesel::sql_query(dialect.query(
                "UPDATE work_session_executions SET state='RUNNING',thread_id=?,snapshot_id=? WHERE id=?",
            ))
            .bind::<Text, _>(thread.as_str())
            .bind::<Text, _>(snapshot.as_str())
            .bind::<IdentitySql, _>(generation)
            .execute(connection)
            .await?;
            events.push(chapchoo_changes::Change::Agent(route.agent_id.to_owned()));
            Ok(())
        })
    }

    /// Adopt an observed thread on a replacement stream for the same executor.
    pub async fn rebind_work_session(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        previous_connection: &str,
        thread: &NativeConversationId,
        snapshot: &SnapshotId,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        let previous = EntityId::from_dto(EntityKind::Connection, previous_connection)?;
        let current = EntityId::from_dto(EntityKind::Connection, route.source.connection_id)?;
        operation!(self, |connection, dialect| {
            let context = checked_route!(self, connection, dialect, route, agent);
            let adopted = diesel::sql_query(dialect.query(
                "UPDATE work_session_executions SET connection_id=?,thread_id=?,snapshot_id=?,
                   state=CASE WHEN state='STARTING' THEN 'RUNNING' ELSE state END
                 WHERE id=? AND execution_id=? AND connection_id IN (?,?)
                   AND ((thread_id=? AND snapshot_id=?) OR (state='STARTING' AND connection_id=?))
                   AND session_id IN (
                     SELECT s.id FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                     WHERE a.agent_id=?
                   )",
            ))
            .bind::<IdentitySql, _>(current)
            .bind::<Text, _>(thread.as_str())
            .bind::<Text, _>(snapshot.as_str())
            .bind::<IdentitySql, _>(generation)
            .bind::<IdentitySql, _>(context._execution_id)
            .bind::<IdentitySql, _>(previous)
            .bind::<IdentitySql, _>(current)
            .bind::<Text, _>(thread.as_str())
            .bind::<Text, _>(snapshot.as_str())
            .bind::<IdentitySql, _>(previous)
            .bind::<IdentitySql, _>(agent)
            .execute(connection)
            .await?;
            if adopted != 1 {
                return Err(StoreError::NotFound);
            }
            Ok(())
        })
    }

    /// Settle only the original generation. Unknown completion keeps its slot.
    pub async fn record_work_session_terminal(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        outcome: WorkSessionTerminal,
    ) -> Result<(), StoreError> {
        self.settle_work_session(route, generation, outcome, None)
            .await
    }

    /// The same Connector can close an admitted launch before it opened any native thread.
    pub async fn abandon_work_session_launch(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        unopened_connection: &str,
        outcome: WorkSessionTerminal,
    ) -> Result<(), StoreError> {
        if !matches!(
            outcome,
            WorkSessionTerminal::Failed | WorkSessionTerminal::Stopped
        ) {
            return Err(StoreError::InvalidInput);
        }
        self.settle_work_session(route, generation, outcome, Some(unopened_connection))
            .await
    }

    async fn settle_work_session(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        outcome: WorkSessionTerminal,
        unopened_connection: Option<&str>,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        let unopened = unopened_connection
            .map(|id| EntityId::from_dto(EntityKind::Connection, id))
            .transpose()?;
        operation!(self, notify_after events, |connection, dialect| {
            if let Some(previous) = unopened {
                let context = checked_route!(self, connection, dialect, route, agent);
                let current = EntityId::from_dto(EntityKind::Connection, route.source.connection_id)?;
                let affected = diesel::sql_query(dialect.query(
                    "UPDATE work_session_executions SET connection_id=?
                     WHERE id=? AND execution_id=? AND connection_id IN (?,?) AND thread_id IS NULL
                       AND session_id IN (
                         SELECT s.id FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                         WHERE a.agent_id=?
                       )",
                ))
                .bind::<IdentitySql, _>(current)
                .bind::<IdentitySql, _>(generation)
                .bind::<IdentitySql, _>(context._execution_id)
                .bind::<IdentitySql, _>(previous)
                .bind::<IdentitySql, _>(current)
                .bind::<IdentitySql, _>(agent)
                .execute(connection)
                .await?;
                if affected != 1 { return Err(StoreError::NotFound); }
            }
            let stored = checked_generation!(self, connection, dialect, route, agent, generation);
            if stored.state == outcome.stored() || (unopened.is_some() && stored.state == "STOPPED") {
                return Ok(());
            }
            let valid = match outcome {
                WorkSessionTerminal::Finished => stored.thread_id.is_some() && matches!(stored.state.as_str(), "RUNNING" | "UNCERTAIN"),
                WorkSessionTerminal::Failed => matches!(stored.state.as_str(), "STARTING" | "RUNNING" | "UNCERTAIN")
                    || (unopened.is_some() && stored.state == "RESERVED"),
                WorkSessionTerminal::Uncertain => matches!(stored.state.as_str(), "STARTING" | "RUNNING"),
                WorkSessionTerminal::Stopped => stored.stop_requested_at.is_some()
                    && matches!(stored.state.as_str(), "STARTING" | "RUNNING" | "UNCERTAIN"),
                WorkSessionTerminal::Interrupted => matches!(stored.state.as_str(), "STARTING" | "RUNNING" | "UNCERTAIN"),
            };
            if !valid {
                return Err(StoreError::InvalidTransition);
            }
            diesel::sql_query(dialect.query("UPDATE work_session_executions SET state=? WHERE id=?"))
                .bind::<Text, _>(outcome.stored())
                .bind::<IdentitySql, _>(generation)
                .execute(connection)
                .await?;
            settle_unknown_instructions!(connection, dialect, generation);
            if outcome == WorkSessionTerminal::Finished && stored.stop_requested_at.is_none() {
                diesel::sql_query(dialect.query(
                    "UPDATE work_session_assignments SET recovery_consumed=FALSE
                     WHERE id=(SELECT s.assignment_id FROM work_sessions s WHERE s.id=?)
                       AND EXISTS (SELECT 1 FROM work_session_inbox i
                         WHERE i.report_generation_id=? AND i.kind='RESULT' AND i.source_event_id LIKE 'report:%')",
                ))
                .bind::<IdentitySql, _>(stored.session_id)
                .bind::<IdentitySql, _>(generation)
                .execute(connection)
                .await?;
            }
            if matches!(outcome, WorkSessionTerminal::Failed | WorkSessionTerminal::Uncertain | WorkSessionTerminal::Interrupted)
                && stored.stop_requested_at.is_none()
            {
                let now = crate::directory::database_now!(connection, dialect);
                report_failure!(connection, dialect, stored.session_id, generation, now, outcome);
            }
            events.push(chapchoo_changes::Change::Agent(route.agent_id.to_owned()));
            Ok(())
        })
    }

    /// A stop is scoped to the generation the owner observed.
    pub async fn request_work_session_stop<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: TaskOwnerScope<'_>,
        session: &str,
        generation: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, scope.task_id)?;
        let session = EntityId::from_dto(EntityKind::WorkSession, session)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, notify_after events, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            let stored = diesel::sql_query(dialect.query(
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
            if stored.stop_requested_at.is_some() {
                return Ok(());
            }
            if !matches!(stored.state.as_str(), "RESERVED" | "STARTING" | "RUNNING" | "UNCERTAIN") {
                return Err(StoreError::InvalidTransition);
            }
            let accepted_at = crate::directory::database_now!(connection, dialect);
            diesel::sql_query(dialect.query(
                "UPDATE work_session_executions
                 SET stop_requested_at=?,state=CASE WHEN state='RESERVED' THEN 'STOPPED' ELSE state END
                 WHERE id=?",
            ))
            .bind::<BigInt, _>(accepted_at)
            .bind::<IdentitySql, _>(generation)
            .execute(connection)
            .await?;
            diesel::sql_query(dialect.query(
                "UPDATE work_sessions SET starts_stopped_at=COALESCE(starts_stopped_at,?) WHERE id=?",
            ))
            .bind::<BigInt, _>(accepted_at)
            .bind::<IdentitySql, _>(session)
            .execute(connection)
            .await?;
            diesel::sql_query(dialect.query(
                "UPDATE work_session_instructions SET state=CASE WHEN state='POSSIBLE' THEN 'UNCERTAIN' ELSE 'STOPPED' END
                 WHERE session_id=? AND state IN ('PENDING','POSSIBLE')",
            ))
            .bind::<IdentitySql, _>(session)
            .execute(connection)
            .await?;
            diesel::sql_query(dialect.query(
                "UPDATE work_session_inbox SET reservation_until=NULL,
                 state=CASE WHEN state='POSSIBLE' THEN 'UNCERTAIN' ELSE 'STOPPED' END
                 WHERE session_id=? AND state IN ('PENDING','RESERVED','POSSIBLE')",
            ))
            .bind::<IdentitySql, _>(session)
            .execute(connection)
            .await?;
            events.push(chapchoo_changes::Change::Agent(scope.agent_id.to_owned()));
            Ok(())
        })
    }

    pub async fn work_session_stop_requested(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
    ) -> Result<bool, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        operation!(self, |connection, dialect| {
            let stored = checked_generation!(self, connection, dialect, route, agent, generation);
            Ok(stored.stop_requested_at.is_some())
        })
    }

    pub async fn work_session_source(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        snapshot: &SnapshotId,
    ) -> Result<NativeConversationId, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        operation!(self, |connection, dialect| {
            let stored = checked_generation!(self, connection, dialect, route, agent, generation);
            if stored.snapshot_id.as_deref() != Some(snapshot.as_str()) {
                return Err(StoreError::Conflict);
            }
            let native = stored.thread_id.ok_or(StoreError::Integrity)?;
            NativeConversationId::parse(native).map_err(|_| StoreError::Integrity)
        })
    }

    /// Store ordered display records and a receipt for every captured event.
    /// Private tool traffic contributes only its receipt.
    pub async fn append_work_session_capture(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        native: &NativeConversationId,
        pair: &CapturedEventPair,
        display: &[ConversationRecordUpdate],
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        let records = super::super::projection::validate(display)?;
        let fingerprint = payload_fingerprint("work-session-event-v1", &[&pair.raw]);
        operation!(self, notify_after events, |connection, dialect| {
            let stored = checked_generation!(self, connection, dialect, route, agent, generation);
            if stored.snapshot_id.as_deref() != Some(pair.snapshot.as_str())
                || stored.thread_id.as_deref() != Some(native.as_str())
            {
                return Err(StoreError::Conflict);
            }
            let ordinal = pair.position.ordinal();
            let occurrence = pair.position.occurrence().as_str();
            let retained = diesel::sql_query(dialect.query(
                "SELECT occurrence,fingerprint FROM work_session_capture_events
                 WHERE session_id=? AND snapshot_id=? AND ordinal=?",
            ))
            .bind::<IdentitySql, _>(stored.session_id)
            .bind::<Text, _>(pair.snapshot.as_str())
            .bind::<BigInt, _>(ordinal)
            .get_result::<CaptureReceipt>(connection)
            .await
            .optional()?;
            if let Some(retained) = retained {
                return if retained.occurrence == occurrence && retained.fingerprint == fingerprint {
                    Ok(())
                } else {
                    Err(StoreError::Conflict)
                };
            }
            let previous = diesel::sql_query(dialect.query(
                "SELECT COALESCE(MAX(ordinal),0) AS total FROM work_session_capture_events
                 WHERE session_id=? AND snapshot_id=?",
            ))
            .bind::<IdentitySql, _>(stored.session_id)
            .bind::<Text, _>(pair.snapshot.as_str())
            .get_result::<Count>(connection)
            .await?;
            if previous.total.checked_add(1) != Some(ordinal) {
                return Err(StoreError::InvalidTransition);
            }
            diesel::sql_query(dialect.query(
                "INSERT INTO work_session_capture_events
                   (session_id,snapshot_id,ordinal,occurrence,fingerprint,display_records) VALUES (?,?,?,?,?,?)",
            ))
            .bind::<IdentitySql, _>(stored.session_id)
            .bind::<Text, _>(pair.snapshot.as_str())
            .bind::<BigInt, _>(ordinal)
            .bind::<Text, _>(occurrence)
            .bind::<Binary, _>(fingerprint.as_slice())
            .bind::<Binary, _>(&records)
            .execute(connection)
            .await?;
            timeline::project_work_session_records!(connection, dialect, stored.session_id, display);
            if let Some(super::super::task_dispatch::CapturedInsertion::WorkInstruction { instruction, native: thread }) =
                super::super::task_dispatch::CapturedInsertion::from_captured(&pair.raw)
                && thread == native.as_str()
            {
                diesel::sql_query(dialect.query(
                    "UPDATE work_session_instructions SET state='DELIVERED'
                     WHERE id=? AND session_id=? AND generation_id=? AND state IN ('POSSIBLE','UNCERTAIN')",
                ))
                .bind::<IdentitySql, _>(instruction)
                .bind::<IdentitySql, _>(stored.session_id)
                .bind::<IdentitySql, _>(generation)
                .execute(connection)
                .await?;
            }
            if !display.is_empty() {
                events.push(chapchoo_changes::Change::Agent(route.agent_id.to_owned()));
            }
            Ok(())
        })
    }
}
