//! Owner and Agent instructions share delivery, while retaining authenticated authorship.

use super::*;

pub struct WorkInstructionDraft<'a> {
    pub task: TaskOwnerScope<'a>,
    pub session: &'a str,
    pub request_id: &'a str,
    pub text: &'a ConversationText,
    pub replaces: Option<&'a str>,
}

pub struct WorkInstruction {
    pub id: String,
    pub text: ConversationText,
    pub author_is_owner: bool,
}

impl fmt::Debug for WorkInstructionDraft<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkInstructionDraft([REDACTED])")
    }
}

impl fmt::Debug for WorkInstruction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WorkInstruction([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
struct InstructionRow {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = Text)]
    text: String,
    #[diesel(sql_type = Text)]
    author: String,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    replacement_for: Option<EntityId>,
}

enum Author<'a> {
    Owner { actor: OwnerAdmission<'a>, now: i64 },
    Agent(WorkSessionRoute<'a>),
}

impl Store {
    pub async fn accept_owner_work_instruction<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        draft: &WorkInstructionDraft<'_>,
        now: i64,
    ) -> Result<String, StoreError> {
        self.accept_work_instruction(
            Author::Owner {
                actor: actor.into(),
                now,
            },
            draft,
        )
        .await
    }

    pub async fn accept_agent_work_instruction(
        &self,
        route: WorkSessionRoute<'_>,
        draft: &WorkInstructionDraft<'_>,
    ) -> Result<String, StoreError> {
        self.accept_work_instruction(Author::Agent(route), draft)
            .await
    }

    async fn accept_work_instruction(
        &self,
        writer: Author<'_>,
        draft: &WorkInstructionDraft<'_>,
    ) -> Result<String, StoreError> {
        if !(1..=128).contains(&draft.request_id.len())
            || !draft.request_id.bytes().all(|byte| byte.is_ascii_graphic())
            || draft.text.as_str().len() > WORK_SESSION_WIRE_CONTENT_BYTES
        {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, draft.task.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, draft.task.task_id)?;
        let session = EntityId::from_dto(EntityKind::WorkSession, draft.session)?;
        let replaces = draft
            .replaces
            .map(|id| EntityId::from_dto(EntityKind::WorkSessionInstruction, id))
            .transpose()?;
        if replaces.is_some() && !matches!(writer, Author::Owner { .. }) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, notify Agent(draft.task.agent_id), |connection, dialect| {
            let author = match writer {
                Author::Owner { actor, now } => {
                    let authority = AgentTaskAuthority::Owner { actor, now };
                    admit_agent_task!(self, connection, dialect, authority, agent);
                    "OWNER"
                }
                Author::Agent(route) => {
                    if route.agent_id != draft.task.agent_id {
                        return Err(StoreError::NotFound);
                    }
                    let _ = checked_route!(self, connection, dialect, route, agent);
                    "AGENT"
                }
            };
            diesel::sql_query(dialect.query(
                "SELECT s.id FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                 WHERE s.id=? AND a.agent_id=? AND a.task_id=?",
            ))
            .bind::<IdentitySql, _>(session)
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .get_result::<LockedTeam>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;

            let existing = diesel::sql_query(dialect.query(
                "SELECT id,text,author,replacement_for FROM work_session_instructions
                 WHERE session_id=? AND author=? AND request_id=?",
            ))
            .bind::<IdentitySql, _>(session)
            .bind::<Text, _>(author)
            .bind::<Text, _>(draft.request_id)
            .get_result::<InstructionRow>(connection)
            .await
            .optional()?;
            if let Some(existing) = existing {
                if existing.text != draft.text.as_str() || existing.replacement_for != replaces {
                    return Err(StoreError::Conflict);
                }
                return Ok(existing.id.to_dto(EntityKind::WorkSessionInstruction));
            }
            if let Some(original) = replaces {
                let original = diesel::sql_query(dialect.query(
                    "SELECT i.id,i.text,i.author,i.replacement_for
                     FROM work_session_instructions i
                     WHERE i.id=? AND i.session_id=? AND i.author='OWNER' AND i.state='UNCERTAIN'
                       AND NOT EXISTS (SELECT 1 FROM work_session_instructions replacement
                                       WHERE replacement.replacement_for=i.id)",
                ))
                .bind::<IdentitySql, _>(original)
                .bind::<IdentitySql, _>(session)
                .get_result::<InstructionRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::InvalidTransition)?;
                if original.text != draft.text.as_str() { return Err(StoreError::Conflict); }
            }

            if let Author::Agent(route) = writer {
                allow_main_delegation!(connection, dialect, agent, route.main_conversation_id);
            }
            let writable = diesel::sql_query(dialect.query(
                "SELECT ((t.state='ACTIVE' OR COALESCE(e.state='RUNNING',FALSE)) AND (e.id IS NULL
                         OR (e.state IN ('RESERVED','STARTING','RUNNING') AND e.stop_requested_at IS NULL)
                         OR (e.state IN ('FINISHED','FAILED','STOPPED') AND resume.id IS NOT NULL)
                         OR (? AND e.state IN ('UNCERTAIN','INTERRUPTED') AND resume.id IS NOT NULL))) AS ready
                 FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                 JOIN agent_tasks t ON t.id=a.task_id AND t.agent_id=a.agent_id
                 LEFT JOIN work_session_executions e ON e.id=(
                   SELECT w.id FROM work_session_executions w WHERE w.session_id=s.id
                   ORDER BY w.attempt DESC LIMIT 1
                 )
                 LEFT JOIN work_session_executions resume ON resume.id=(
                   SELECT w.id FROM work_session_executions w
                   WHERE w.session_id=s.id AND w.thread_id IS NOT NULL
                   ORDER BY w.attempt DESC LIMIT 1
                 )
                 WHERE s.id=?",
            ))
            .bind::<diesel::sql_types::Bool, _>(replaces.is_some())
            .bind::<IdentitySql, _>(session)
            .get_result::<crate::conversations::authority::InputReadiness>(connection)
            .await?;
            if !writable.ready { return Err(StoreError::InvalidTransition); }

            let now = crate::directory::database_now!(connection, dialect);
            let instruction = EntityId::generate(now)?;
            diesel::sql_query(dialect.query(
                "INSERT INTO work_session_instructions
                 (id,session_id,author,request_id,text,state,accepted_at,replacement_for)
                 VALUES (?,?,?,?,?,'PENDING',?,?)",
            ))
            .bind::<IdentitySql, _>(instruction)
            .bind::<IdentitySql, _>(session)
            .bind::<Text, _>(author)
            .bind::<Text, _>(draft.request_id)
            .bind::<Text, _>(draft.text.as_str())
            .bind::<BigInt, _>(now)
            .bind::<Nullable<IdentitySql>, _>(replaces)
            .execute(connection)
            .await?;
            super::timeline::append_timeline_entry!(connection, dialect, session, author,
                instruction.to_dto(EntityKind::WorkSessionInstruction), Some(instruction));
            diesel::sql_query(dialect.query("UPDATE work_sessions SET starts_stopped_at=NULL WHERE id=?"))
                .bind::<IdentitySql, _>(session)
                .execute(connection)
                .await?;
            if author == "OWNER" {
                let inbox = EntityId::generate(now)?;
                diesel::sql_query(dialect.query(
                    "INSERT INTO work_session_inbox
                     (id,session_id,instruction_id,source_event_id,kind,body,state,accepted_at)
                     VALUES (?,?,?,?,'OWNER_INSTRUCTION',?,'PENDING',?)",
                ))
                .bind::<IdentitySql, _>(inbox)
                .bind::<IdentitySql, _>(session)
                .bind::<IdentitySql, _>(instruction)
                .bind::<Text, _>(draft.request_id)
                .bind::<Text, _>(draft.text.as_str())
                .bind::<BigInt, _>(now)
                .execute(connection)
                .await?;
            }
            Ok(instruction.to_dto(EntityKind::WorkSessionInstruction))
        })
    }

    /// Select an instruction without admitting native insertion. A lost read can be repeated.
    pub async fn claim_work_instruction(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
    ) -> Result<Option<WorkInstruction>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        operation!(self, |connection, dialect| {
            let worker = checked_generation!(self, connection, dialect, route, agent, generation);
            if worker.state != "RUNNING" || worker.stop_requested_at.is_some() {
                return Ok(None);
            }
            let Some(input) = diesel::sql_query(dialect.query(
                "SELECT id,text,author,replacement_for FROM work_session_instructions WHERE session_id=? AND state='PENDING'
                 ORDER BY CASE WHEN author='OWNER' THEN 0 ELSE 1 END,accepted_at,id LIMIT 1",
            ))
            .bind::<IdentitySql, _>(worker.session_id)
            .get_result::<InstructionRow>(connection)
            .await
            .optional()? else {
                return Ok(None);
            };
            Ok(Some(WorkInstruction {
                id: input.id.to_dto(EntityKind::WorkSessionInstruction),
                text: ConversationText::parse(input.text).map_err(|_| StoreError::Integrity)?,
                author_is_owner: input.author == "OWNER",
            }))
        })
    }

    /// Record possible insertion for an exact instruction before sending it to the worker.
    pub async fn begin_work_instruction(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        instruction: &str,
    ) -> Result<bool, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        let instruction = EntityId::from_dto(EntityKind::WorkSessionInstruction, instruction)?;
        operation!(self, |connection, dialect| {
            let worker = checked_generation!(self, connection, dialect, route, agent, generation);
            if worker.state != "RUNNING" || worker.stop_requested_at.is_some() {
                return Ok(false);
            }
            let granted = diesel::sql_query(dialect.query(
                "UPDATE work_session_instructions SET state='POSSIBLE', generation_id=?
                 WHERE id=? AND session_id=?
                   AND (state='PENDING' OR (state='POSSIBLE' AND generation_id=?))",
            ))
            .bind::<IdentitySql, _>(generation)
            .bind::<IdentitySql, _>(instruction)
            .bind::<IdentitySql, _>(worker.session_id)
            .bind::<IdentitySql, _>(generation)
            .execute(connection)
            .await?;
            Ok(granted == 1)
        })
    }
    pub async fn settle_work_instruction(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        instruction: &str,
        outcome: WorkInboxOutcome,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, route.agent_id)?;
        let generation = EntityId::from_dto(EntityKind::WorkSessionExecution, generation)?;
        let instruction = EntityId::from_dto(EntityKind::WorkSessionInstruction, instruction)?;
        operation!(self, notify Agent(route.agent_id), |connection, dialect| {
            let worker = checked_generation!(self, connection, dialect, route, agent, generation);
            let state = match outcome {
                WorkInboxOutcome::Inserted => "DELIVERED",
                WorkInboxOutcome::HeldBeforeInsertion if worker.stop_requested_at.is_some() => "STOPPED",
                WorkInboxOutcome::HeldBeforeInsertion => "PENDING",
                WorkInboxOutcome::Uncertain => "UNCERTAIN",
            };
            let settled = diesel::sql_query(dialect.query(
                "UPDATE work_session_instructions
                 SET state=CASE WHEN state='DELIVERED' THEN state ELSE ? END
                 WHERE id=? AND generation_id=? AND session_id=?
                 AND (state=? OR state IN ('POSSIBLE','DELIVERED') OR (state='UNCERTAIN' AND ?='DELIVERED'))",
            ))
            .bind::<Text, _>(state)
            .bind::<IdentitySql, _>(instruction)
            .bind::<IdentitySql, _>(generation)
            .bind::<IdentitySql, _>(worker.session_id)
            .bind::<Text, _>(state)
            .bind::<Text, _>(state)
            .execute(connection)
            .await?;
            if settled != 1 {
                return Err(StoreError::InvalidTransition);
            }
            Ok(())
        })
    }
}
