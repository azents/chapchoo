//! Execution-only delegation boundaries for the authenticated Connector.

use super::*;
use chapchoo_domain::NativeConversationId;
use chapchoo_persistence::{
    CapturedEventPair, ConversationAnswer, ConversationRecordField, ConversationRecordKind,
    ReservedWorkSession, WorkRequestObservation, WorkRequestOwnerScope, WorkSessionLaunchAdmission,
    WorkSessionRoute, WorkSessionTerminal,
};
use serde::Deserialize;

impl ConversationService {
    pub async fn inspect_work_sessions(
        &self,
        route: WorkSessionRoute<'_>,
        task: &str,
        before: Option<&str>,
        limit: i64,
    ) -> Result<Vec<chapchoo_persistence::WorkSessionOverview>, ServiceError> {
        Ok(self
            .store
            .inspect_agent_work_sessions(route, task, before, limit)
            .await?)
    }

    pub async fn queue_work_session_recovery(
        &self,
        route: WorkSessionRoute<'_>,
        draft: &chapchoo_persistence::WorkRecoveryDraft<'_>,
    ) -> Result<String, ServiceError> {
        Ok(self.store.queue_work_session_recovery(route, draft).await?)
    }

    pub async fn claim_work_instruction(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
    ) -> Result<Option<chapchoo_persistence::WorkInstruction>, ServiceError> {
        Ok(self.store.claim_work_instruction(route, generation).await?)
    }

    pub async fn begin_work_instruction(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        instruction: &str,
    ) -> Result<bool, ServiceError> {
        Ok(self
            .store
            .begin_work_instruction(route, generation, instruction)
            .await?)
    }

    pub async fn settle_work_instruction(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        instruction: &str,
        outcome: chapchoo_persistence::WorkInboxOutcome,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .settle_work_instruction(route, generation, instruction, outcome)
            .await?)
    }

    pub async fn accept_agent_work_instruction(
        &self,
        route: WorkSessionRoute<'_>,
        instruction: &chapchoo_persistence::WorkInstructionDraft<'_>,
    ) -> Result<String, ServiceError> {
        Ok(self
            .store
            .accept_agent_work_instruction(route, instruction)
            .await?)
    }

    pub async fn reserve_work_inbox(
        &self,
        route: WorkSessionRoute<'_>,
        target: &chapchoo_persistence::ConversationDeliveryTarget,
    ) -> Result<Option<chapchoo_persistence::WorkInboxNotice>, ServiceError> {
        Ok(self.store.reserve_work_inbox(route, target).await?)
    }

    pub async fn check_work_inbox(
        &self,
        route: WorkSessionRoute<'_>,
        target: &chapchoo_persistence::ConversationDeliveryTarget,
        id: &str,
        attempt: &str,
    ) -> Result<bool, ServiceError> {
        Ok(self
            .store
            .check_work_inbox(route, target, id, attempt)
            .await?)
    }

    pub async fn settle_work_inbox(
        &self,
        route: WorkSessionRoute<'_>,
        target: &chapchoo_persistence::ConversationDeliveryTarget,
        id: &str,
        attempt: &str,
        outcome: chapchoo_persistence::WorkInboxOutcome,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .settle_work_inbox(route, target, id, attempt, outcome)
            .await?)
    }

    pub async fn accept_work_report(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        report: &chapchoo_persistence::WorkReport<'_>,
    ) -> Result<String, ServiceError> {
        Ok(self
            .store
            .accept_work_report(route, generation, report)
            .await?)
    }

    pub async fn work_sessions_available(
        &self,
        route: WorkSessionRoute<'_>,
    ) -> Result<bool, ServiceError> {
        Ok(self.store.work_sessions_available(route).await?)
    }

    pub async fn accept_work_assignment(
        &self,
        source: &ConnectorSource<'_>,
        main: &str,
        scope: chapchoo_persistence::TaskOwnerScope<'_>,
        request_id: &str,
        assignment: chapchoo_persistence::WorkSessionAssignment<'_>,
    ) -> Result<chapchoo_persistence::WorkSessionSummary, ServiceError> {
        if !self
            .work_sessions_available(WorkSessionRoute {
                source,
                agent_id: scope.agent_id,
                main_conversation_id: main,
            })
            .await?
        {
            return Err(ServiceError::domain(DomainReason::InvalidTransition));
        }
        Ok(self
            .store
            .accept_work_session_assignment(source, main, scope, request_id, assignment)
            .await?)
    }

    pub async fn poll_work_request(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        observation: &WorkRequestObservation<'_>,
    ) -> Result<Option<Vec<u8>>, ServiceError> {
        Ok(self
            .store
            .poll_work_request(route, generation, observation)
            .await?)
    }

    pub async fn close_work_request(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        responder: &str,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .close_work_request(route, generation, responder)
            .await?)
    }

    pub async fn accept_work_answer(
        &self,
        actor: chapchoo_persistence::OwnerAdmission<'_>,
        scope: &WorkRequestOwnerScope<'_>,
        answer: ConversationAnswer,
        now: i64,
    ) -> Result<(), ServiceError> {
        let (target, original) = self.store.work_request_question(actor, scope, now).await?;
        super::answers::validate_conversation_answer(&target, &original, &answer)
            .map_err(|_| ServiceError::domain(DomainReason::InvalidInput))?;
        let payload = match super::answers::encode_native_answer(answer)
            .map_err(|_| ServiceError::domain(DomainReason::InvalidInput))?
        {
            super::answers::EncodedNativeAnswer::Permission(bytes)
            | super::answers::EncodedNativeAnswer::Form(bytes) => bytes,
        };
        Ok(self
            .store
            .accept_work_answer(actor, scope, &payload, now)
            .await?)
    }

    pub async fn work_session_stop_requested(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
    ) -> Result<bool, ServiceError> {
        Ok(self
            .store
            .work_session_stop_requested(route, generation)
            .await?)
    }
    pub async fn work_session_source(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        snapshot: &SnapshotId,
    ) -> Result<NativeConversationId, ServiceError> {
        Ok(self
            .store
            .work_session_source(route, generation, snapshot)
            .await?)
    }

    pub async fn ingest_work_session_capture(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        snapshot: &SnapshotId,
        native: &NativeConversationId,
        position: &SourcePosition,
        raw: Vec<u8>,
    ) -> Result<(), ServiceError> {
        let records = work_session_display(snapshot, native, position, &raw)
            .map_err(|_| ServiceError::domain(DomainReason::InvalidInput))?;
        self.store
            .append_work_session_capture(
                route,
                generation,
                native,
                &CapturedEventPair {
                    snapshot: snapshot.clone(),
                    position: position.clone(),
                    raw,
                    normalized: Vec::new(),
                },
                &records,
            )
            .await?;
        Ok(())
    }
    pub async fn reserve_work_session(
        &self,
        route: WorkSessionRoute<'_>,
    ) -> Result<Option<ReservedWorkSession>, ServiceError> {
        Ok(self.store.reserve_work_session(route).await?)
    }

    pub async fn begin_work_session(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
    ) -> Result<WorkSessionLaunchAdmission, ServiceError> {
        Ok(self.store.begin_work_session(route, generation).await?)
    }

    pub async fn observe_work_session_start(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        thread: &NativeConversationId,
        snapshot: &SnapshotId,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .observe_work_session_start(route, generation, thread, snapshot)
            .await?)
    }

    pub async fn rebind_work_session(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        previous_connection: &str,
        thread: &NativeConversationId,
        snapshot: &SnapshotId,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .rebind_work_session(route, generation, previous_connection, thread, snapshot)
            .await?)
    }

    pub async fn record_work_session_terminal(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        outcome: WorkSessionTerminal,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .record_work_session_terminal(route, generation, outcome)
            .await?)
    }

    pub async fn abandon_work_session_launch(
        &self,
        route: WorkSessionRoute<'_>,
        generation: &str,
        unopened_connection: &str,
        outcome: WorkSessionTerminal,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .abandon_work_session_launch(route, generation, unopened_connection, outcome)
            .await?)
    }
}

fn work_session_display(
    snapshot: &SnapshotId,
    native: &NativeConversationId,
    position: &SourcePosition,
    raw: &[u8],
) -> Result<Vec<chapchoo_persistence::ConversationRecordUpdate>, NativeNormalizationError> {
    #[derive(Deserialize)]
    struct Frame<'a> {
        method: &'a str,
        #[serde(borrow)]
        params: Params<'a>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Params<'a> {
        thread_id: &'a str,
        #[serde(borrow)]
        item: Option<Item<'a>>,
    }
    #[derive(Clone, Copy, Deserialize)]
    struct Item<'a> {
        #[serde(rename = "type")]
        kind: &'a str,
    }
    let frame: Frame<'_> =
        serde_json::from_slice(raw).map_err(|_| NativeNormalizationError::InvalidEvent)?;
    if frame.params.thread_id != native.as_str() {
        return Err(NativeNormalizationError::WrongSession);
    }
    let display = match frame.method {
        "item/agentMessage/delta" | "turn/plan/updated" => true,
        "item/started" | "item/completed" => frame.params.item.is_some_and(|item| {
            matches!(
                item.kind,
                "agentMessage" | "plan" | "commandExecution" | "fileChange"
            )
        }),
        _ => false,
    };
    if !display {
        return Ok(Vec::new());
    }
    let mut records = normalize_captured_event(snapshot, position, native, raw)?.records;
    let text_plan = frame.params.item.is_some_and(|item| item.kind == "plan");
    for record in &mut records {
        if text_plan && record.kind == ConversationRecordKind::Notice {
            record.kind = ConversationRecordKind::Plan;
        }
        if record.kind == ConversationRecordKind::Assistant {
            let status = if frame.method == "item/agentMessage/delta" {
                "in_progress"
            } else {
                "completed"
            };
            record.fields.push(super::normalize::replace(
                ConversationRecordField::Status,
                &status,
            )?);
        }
    }
    records.retain(|record| {
        matches!(
            record.kind,
            ConversationRecordKind::Assistant
                | ConversationRecordKind::Tool
                | ConversationRecordKind::Plan
                | ConversationRecordKind::Notice
        )
    });
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chapchoo_domain::EventOccurrenceId;
    use chapchoo_persistence::ConversationFieldChange;

    #[test]
    fn work_transcript_marks_assistant_messages_as_live_until_completion()
    -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let snapshot = SnapshotId::parse("work-capture".into())?;
        let thread = NativeConversationId::parse("work-thread".into())?;
        let position = SourcePosition::new(1, EventOccurrenceId::parse("event".into())?)?;
        for (method, status, fields) in [
            (
                "item/agentMessage/delta",
                "in_progress",
                serde_json::json!({"itemId":"item","delta":"Partial"}),
            ),
            (
                "item/completed",
                "completed",
                serde_json::json!({"item":{"id":"item","type":"agentMessage","text":"Final"}}),
            ),
        ] {
            let mut params = fields;
            params["threadId"] = serde_json::json!("work-thread");
            params["turnId"] = serde_json::json!("turn");
            let raw = serde_json::to_vec(&serde_json::json!({"method":method,"params":params}))?;
            let records = work_session_display(&snapshot, &thread, &position, &raw)?;
            assert_eq!(records[0].kind, ConversationRecordKind::Assistant);
            let field = records[0]
                .fields
                .iter()
                .find(|field| field.field == ConversationRecordField::Status)
                .ok_or("Missing work transcript status")?;
            let ConversationFieldChange::Replace(ref body) = field.change else {
                return Err("Work transcript status must replace the prior value".into());
            };
            assert_eq!(serde_json::from_slice::<String>(body)?, status);
        }
        Ok(())
    }

    #[test]
    fn work_transcripts_keep_command_results_and_exclude_coordination_payloads()
    -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let snapshot = SnapshotId::parse("work-capture".into())?;
        let thread = NativeConversationId::parse("work-thread".into())?;
        let position = SourcePosition::new(1, EventOccurrenceId::parse("event".into())?)?;
        let mut event = serde_json::json!({
            "method":"item/completed","params":{
                "threadId":"work-thread","turnId":"turn",
                "item":{"id":"item","type":"mcpToolCall","server":"chapchoo","tool":"report",
                        "arguments":{"text":"private-coordination-fixture"}}
            }
        });
        assert!(
            work_session_display(&snapshot, &thread, &position, event.to_string().as_bytes())?
                .is_empty()
        );
        event["params"]["item"] = serde_json::json!({
            "id":"item","type":"commandExecution","command":"echo fixture",
            "status":"completed","aggregatedOutput":"fixture"
        });
        let projected =
            work_session_display(&snapshot, &thread, &position, event.to_string().as_bytes())?;
        assert_eq!(projected.len(), 1);
        assert_eq!(projected[0].kind, ConversationRecordKind::Tool);
        let plan = serde_json::json!({
            "method":"turn/plan/updated","params":{
                "threadId":"work-thread","turnId":"turn",
                "plan":[{"step":"Review fixture","status":"completed"},
                        {"step":"Check output","status":"inProgress"}]
            }
        });
        let plan =
            work_session_display(&snapshot, &thread, &position, plan.to_string().as_bytes())?;
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].kind, ConversationRecordKind::Plan);
        event["params"]["threadId"] = "sibling".into();
        assert!(matches!(
            work_session_display(&snapshot, &thread, &position, event.to_string().as_bytes()),
            Err(NativeNormalizationError::WrongSession)
        ));
        Ok(())
    }
}
