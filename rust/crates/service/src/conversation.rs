//! Typed native normalization and private conversation orchestration.
mod answer_owner;
mod answers;
pub use answer_owner::{
    AcceptedConversationAnswer, ConversationAnswerAcceptance, ConversationAnswerDraft,
    ConversationAnswerFuture, ConversationAnswerProcessor, ConversationAnswerService,
};
mod input_consumer;
mod input_dispatcher;
mod input_owner;
mod input_work;
mod messages;
mod notification_state;
mod records;
mod stop_owner;
mod system_prompts;
pub use system_prompts::TASK_GUIDANCE;
pub(crate) mod tasks;
mod voice;
pub use stop_owner::{
    AcceptedConversationStop, ConversationStopFuture, ConversationStopProcessor,
    ConversationStopService,
};
pub use voice::CallLeaseAction;
mod model_selection;
pub(crate) mod normalize;
mod queued;
use crate::{DomainReason, ServiceError};
pub use answers::{
    EncodedNativeAnswer, NativeAnswerError, encode_native_answer, validate_conversation_answer,
};
use chapchoo_domain::{SnapshotId, SourcePosition};
use chapchoo_persistence::{ConnectorSource, ConversationSummary, Store};
pub use input_owner::{
    AcceptedConversationInput, ConversationInputAcceptance, ConversationInputFuture,
    ConversationInputOwnership, ConversationInputProcessor, ConversationInputService,
    ConversationInputStatus, InputSubmitter,
};
pub use normalize::{NativeNormalizationError, NormalizedCapture, normalize_captured_event};
use std::fmt;

mod work_sessions;

#[derive(Clone)]
pub struct ConversationService {
    store: Store,
    external_previews: Option<crate::ExternalMcpRuntime>,
}
impl fmt::Debug for ConversationService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConversationService")
    }
}
impl ConversationService {
    /// Owner read only: selecting or inspecting authentication never acquires native credentials.
    pub async fn saved_authentication_id<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        agent: &str,
        now: i64,
    ) -> Result<Option<String>, ServiceError> {
        let agent = match actor.into() {
            crate::OwnerAdmission::Session(token) => self.store.agent(token, agent, now).await?,
            crate::OwnerAdmission::Local(owner) => {
                self.store.local_agent(owner, agent, now).await?
            }
        };
        Ok(agent
            .authentication
            .map(|selection| selection.authentication_id))
    }
    pub async fn local_input_id(
        &self,
        owner: &crate::LocalOwner,
        agent: &str,
        conversation: &str,
        request: &str,
        now: i64,
    ) -> Result<Option<String>, ServiceError> {
        Ok(self
            .store
            .local_conversation_input_id(owner, agent, conversation, request, now)
            .await?)
    }
    pub async fn request_answer<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        agent: &str,
        conversation: &str,
        snapshot: &SnapshotId,
        occurrence: &chapchoo_domain::EventOccurrenceId,
        now: i64,
    ) -> Result<Option<ConversationAnswerAcceptance>, ServiceError> {
        Ok(self
            .store
            .conversation_request_answer(actor, agent, conversation, snapshot, occurrence, now)
            .await?
            .map(Into::into))
    }
    pub async fn retained_answer<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        agent: &str,
        conversation: &str,
        snapshot: &SnapshotId,
        operation: &str,
        now: i64,
    ) -> Result<chapchoo_persistence::ConversationAnswer, ServiceError> {
        Ok(self
            .store
            .conversation_retained_answer(actor, agent, conversation, snapshot, operation, now)
            .await?)
    }
    pub async fn live_requests<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        agent: &str,
        conversation: &str,
        target: &chapchoo_persistence::ConversationDeliveryTarget,
        now: i64,
    ) -> Result<Vec<chapchoo_persistence::ConversationLiveRequestReference>, ServiceError> {
        Ok(self
            .store
            .conversation_live_requests(actor, agent, conversation, target, now)
            .await?)
    }
    pub async fn begin_answer<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        route: &chapchoo_persistence::ResolvedRoute,
        draft: &chapchoo_persistence::ConversationOperationForwarding<'_>,
        now: i64,
    ) -> Result<chapchoo_persistence::ConversationAnswerForwardingAdmission, ServiceError> {
        Ok(self
            .store
            .begin_conversation_answer_forwarding(actor, route, draft, now)
            .await?)
    }
    pub async fn answer_chunk(
        &self,
        source: &ConnectorSource<'_>,
        draft: &chapchoo_persistence::ConversationOperationForwarding<'_>,
        offset: u32,
    ) -> Result<chapchoo_persistence::ConversationAnswerChunk, ServiceError> {
        Ok(self
            .store
            .connector_answer_chunk(source, draft, offset)
            .await?)
    }
    pub async fn report_answer(
        &self,
        source: &ConnectorSource<'_>,
        draft: &chapchoo_persistence::ConversationOperationForwarding<'_>,
        result: chapchoo_persistence::ConversationAnswerResult,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .complete_conversation_answer_forwarding(source, draft, result)
            .await?)
    }
    pub async fn native_observation<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        agent: &str,
        conversation: &str,
        now: i64,
    ) -> Result<Option<chapchoo_persistence::ConversationNativeObservation>, ServiceError> {
        Ok(self
            .store
            .conversation_native_observation(actor, agent, conversation, now)
            .await?)
    }
    pub async fn saved_supply(
        &self,
        actor: &chapchoo_crypto::SecretDigest,
        agent: &str,
        now: i64,
    ) -> Result<chapchoo_persistence::HarnessSupplySelection, ServiceError> {
        Ok(self.store.harness_supply(actor, agent, now).await?)
    }
    pub async fn supply_save_result(
        &self,
        actor: &chapchoo_crypto::SecretDigest,
        agent: &str,
        operation_id: &str,
        now: i64,
    ) -> Result<Option<chapchoo_persistence::HarnessSupplySelection>, ServiceError> {
        Ok(self
            .store
            .harness_supply_save_result(actor, agent, operation_id, now)
            .await?)
    }
    pub async fn save_supply(
        &self,
        actor: &chapchoo_crypto::SecretDigest,
        draft: &chapchoo_persistence::SaveHarnessSupply,
        now: i64,
    ) -> Result<chapchoo_persistence::HarnessSupplyReceipt, ServiceError> {
        Ok(self.store.save_harness_supply(actor, draft, now).await?)
    }
    pub async fn check_stop(
        &self,
        source: &ConnectorSource<'_>,
        conversation: &str,
        operation: &str,
        target: &chapchoo_persistence::ConversationWorkTarget,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .check_conversation_stop(source, conversation, operation, target)
            .await?)
    }
    pub async fn report_stop(
        &self,
        source: &ConnectorSource<'_>,
        conversation: &str,
        operation: &str,
        target: &chapchoo_persistence::ConversationWorkTarget,
        published: bool,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .complete_conversation_stop(source, conversation, operation, target, published)
            .await?)
    }
    pub async fn observe_native(
        &self,
        source: &ConnectorSource<'_>,
        conversation: &str,
        observation: &chapchoo_persistence::ConversationNativeObservation,
        activity: Option<&chapchoo_persistence::NativeActivitySample>,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .observe_conversation_native(source, conversation, observation, activity)
            .await?)
    }
    pub async fn observe_request(
        &self,
        source: &ConnectorSource<'_>,
        conversation: &str,
        target: &chapchoo_persistence::ConversationDeliveryTarget,
        request: &chapchoo_persistence::LiveConversationRequest,
    ) -> Result<crate::ConversationRequestObservation, ServiceError> {
        Ok(self
            .store
            .observe_conversation_request(source, conversation, target, request)
            .await?)
    }
    pub async fn handle_normal_ending(
        &self,
        source: &ConnectorSource<'_>,
        conversation: &str,
        ending: &chapchoo_persistence::ConversationNormalEnding,
    ) -> Result<chapchoo_persistence::ConversationContinuationDecision, ServiceError> {
        Ok(self
            .store
            .admit_conversation_continuation(source, conversation, ending)
            .await?)
    }
    pub async fn read_goal_context(
        &self,
        source: &ConnectorSource<'_>,
        conversation: &str,
        target: &chapchoo_persistence::ConversationDeliveryTarget,
    ) -> Result<Vec<u8>, ServiceError> {
        Ok(self
            .store
            .conversation_goal_context(source, conversation, target)
            .await?)
    }
    pub async fn begin_continuation(
        &self,
        source: &ConnectorSource<'_>,
        conversation: &str,
        operation: &str,
        ending: &chapchoo_persistence::ConversationNormalEnding,
    ) -> Result<Option<crate::ConversationContinuationContext>, ServiceError> {
        Ok(self
            .store
            .begin_conversation_continuation(source, conversation, operation, ending)
            .await?)
    }
    pub async fn close_continuation(
        &self,
        source: &ConnectorSource<'_>,
        conversation: &str,
        operation: &str,
        ending: &chapchoo_persistence::ConversationNormalEnding,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .close_conversation_continuation(source, conversation, operation, ending)
            .await?)
    }
    pub async fn begin_setup(
        &self,
        actor: &chapchoo_crypto::SecretDigest,
        route: &chapchoo_persistence::ResolvedRoute,
        draft: &chapchoo_persistence::ConversationInputPreparation<'_>,
        now: i64,
        claim_id: &str,
    ) -> Result<chapchoo_persistence::ConversationPreparationAdmission, ServiceError> {
        Ok(self
            .store
            .begin_conversation_input_preparation(actor, route, draft, now, claim_id)
            .await?)
    }
    pub async fn codex_launch_failure<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        agent_id: &str,
        conversation_id: &str,
        now: i64,
    ) -> Result<Option<chapchoo_persistence::CodexLaunchFailure>, ServiceError> {
        Ok(self
            .store
            .codex_launch_failure(actor, agent_id, conversation_id, now)
            .await?)
    }

    pub async fn connection_startup<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        agent_id: &str,
        now: i64,
    ) -> Result<Option<chapchoo_persistence::ConnectionStartupObservation>, ServiceError> {
        Ok(self.store.connection_startup(actor, agent_id, now).await?)
    }
    pub async fn admit_connection_startup(
        &self,
        computer_id: &str,
        route: &chapchoo_persistence::ResolvedRoute,
        execution_id: &str,
    ) -> Result<Vec<chapchoo_persistence::ConnectionStartupAdmission>, ServiceError> {
        Ok(self
            .store
            .admit_scoped_connection_startup(computer_id, route, Some(execution_id))
            .await?)
    }
    pub async fn connection_startup_may_dispatch(
        &self,
        computer_id: &str,
        route: &chapchoo_persistence::ResolvedRoute,
        operation_id: &str,
    ) -> Result<bool, ServiceError> {
        Ok(self
            .store
            .connection_startup_may_dispatch(computer_id, route, operation_id)
            .await?)
    }
    pub async fn setup_facts<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        draft: &chapchoo_persistence::ConversationInputPreparation<'_>,
        now: i64,
    ) -> Result<Option<chapchoo_persistence::ConversationPreparationFacts>, ServiceError> {
        Ok(self
            .store
            .conversation_input_preparation(actor, draft, now)
            .await?)
    }
    pub async fn workspace_maintenance<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        agent_id: &str,
        now: i64,
    ) -> Result<bool, ServiceError> {
        Ok(self
            .store
            .workspace_maintenance(actor, agent_id, now)
            .await?)
    }
    pub async fn owner_conversation<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        agent_id: &str,
        now: i64,
    ) -> Result<Option<ConversationSummary>, ServiceError> {
        Ok(self
            .store
            .current_conversation(actor, agent_id, now)
            .await?)
    }
    pub async fn begin_input(
        &self,
        actor: &chapchoo_crypto::SecretDigest,
        route: &chapchoo_persistence::ResolvedRoute,
        draft: &chapchoo_persistence::ConversationOperationForwarding<'_>,
        now: i64,
        claim_id: &str,
    ) -> Result<chapchoo_persistence::ConversationForwardingAdmission, ServiceError> {
        Ok(self
            .store
            .begin_conversation_input_forwarding(actor, route, draft, now, claim_id)
            .await?)
    }
    pub async fn input_chunk(
        &self,
        source: &ConnectorSource<'_>,
        draft: &chapchoo_persistence::ConversationOperationForwarding<'_>,
        offset: u32,
        publication: Option<(&str, i64)>,
    ) -> Result<chapchoo_persistence::ConversationInputChunk, ServiceError> {
        Ok(match publication {
            Some((id, expires_at)) => {
                self.store
                    .connector_independent_input_chunk(source, draft, offset, id, expires_at)
                    .await?
            }
            None => {
                self.store
                    .connector_input_chunk(source, draft, offset)
                    .await?
            }
        })
    }
    pub async fn staged_input_chunk(
        &self,
        source: &ConnectorSource<'_>,
        pickup: &chapchoo_persistence::AttachmentPickup<'_>,
        stage_call_id: &str,
        offset: u32,
    ) -> Result<chapchoo_persistence::ConversationInputChunk, ServiceError> {
        Ok(self
            .store
            .connector_staged_input_chunk(source, pickup, stage_call_id, offset)
            .await?)
    }
    pub async fn report_input(
        &self,
        source: &ConnectorSource<'_>,
        draft: &chapchoo_persistence::ConversationOperationForwarding<'_>,
        outcome: &chapchoo_persistence::ConversationInputOutcome,
    ) -> Result<chapchoo_persistence::ConversationInputReportAcknowledgement, ServiceError> {
        Ok(self
            .store
            .complete_conversation_input_forwarding(source, draft, outcome)
            .await?)
    }
    pub async fn report_attachment_pickup(
        &self,
        source: &ConnectorSource<'_>,
        draft: &crate::ConversationOperationForwarding<'_>,
        report: &crate::AttachmentPickupCompletion<'_>,
    ) -> Result<crate::ConversationInputReportAcknowledgement, ServiceError> {
        Ok(self
            .store
            .complete_attachment_pickup(source, draft, report)
            .await?)
    }
    pub async fn report_independent_text_insertion(
        &self,
        source: &ConnectorSource<'_>,
        draft: &chapchoo_persistence::ConversationOperationForwarding<'_>,
        insertion: chapchoo_persistence::IndependentTextInsertion<'_>,
    ) -> Result<String, ServiceError> {
        Ok(self
            .store
            .record_independent_text_insertion(source, draft, insertion)
            .await?)
    }
    pub async fn report_independent_attachment_insertion(
        &self,
        source: &ConnectorSource<'_>,
        draft: &chapchoo_persistence::ConversationOperationForwarding<'_>,
        insertion: chapchoo_persistence::IndependentAttachmentInsertion<'_>,
    ) -> Result<String, ServiceError> {
        Ok(self
            .store
            .record_independent_attachment_insertion(source, draft, insertion)
            .await?)
    }
    pub async fn seal_input_publication_drain(
        &self,
        source: &ConnectorSource<'_>,
        scope: &chapchoo_persistence::ConversationMessageScope<'_>,
        execution: &str,
        target: &chapchoo_persistence::ConversationDeliveryTarget,
        settled_count: i64,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .seal_input_publication_drain(source, scope, execution, target, settled_count)
            .await?)
    }
    pub async fn report_input_attempt_error(
        &self,
        source: &ConnectorSource<'_>,
        draft: &chapchoo_persistence::ConversationOperationForwarding<'_>,
        publication_id: Option<&str>,
    ) -> Result<(), ServiceError> {
        match publication_id {
            Some(id) => {
                self.store
                    .fail_independent_input_attempt(source, draft, id)
                    .await
            }
            None => {
                self.store
                    .fail_conversation_input_attempt(source, draft)
                    .await
            }
        }?;
        Ok(())
    }
    pub async fn input_pending(
        &self,
        actor: &chapchoo_crypto::SecretDigest,
        agent_id: &str,
        conversation_id: &str,
        input_id: &str,
    ) -> Result<bool, ServiceError> {
        self.owner_conversation(actor, agent_id, crate::AcceptanceTime::System.now()?)
            .await?;
        Ok(self
            .store
            .conversation_input_queue_state(conversation_id, input_id)
            .await?
            == chapchoo_persistence::ConversationInputQueueState::Pending)
    }
    pub async fn check_setup(
        &self,
        source: &ConnectorSource<'_>,
        draft: &chapchoo_persistence::ConversationInputPreparation<'_>,
        supply: &chapchoo_domain::HarnessSupply,
        fresh: Option<(bool, bool)>,
        target: Option<&chapchoo_persistence::ConversationDeliveryTarget>,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .check_conversation_input_preparation(source, draft, supply, fresh, target)
            .await?)
    }
    pub async fn report_setup(
        &self,
        source: &ConnectorSource<'_>,
        draft: &chapchoo_persistence::ConversationInputPreparation<'_>,
        outcome: &chapchoo_persistence::ConversationPreparationOutcome,
        application_connection_id: Option<&str>,
        external_tools_applied: bool,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .report_conversation_input_preparation(
                source,
                draft,
                outcome,
                application_connection_id,
                external_tools_applied,
            )
            .await?)
    }
    pub fn new(store: Store) -> Self {
        Self {
            store,
            external_previews: None,
        }
    }
    pub fn with_external_previews(mut self, runtime: crate::ExternalMcpRuntime) -> Self {
        self.external_previews = Some(runtime);
        self
    }
    pub async fn current_captured_source(
        &self,
        source: &ConnectorSource<'_>,
    ) -> Result<Option<ConversationSummary>, ServiceError> {
        Ok(self.store.connector_current_conversation(source).await?)
    }
    pub async fn captured_source(
        &self,
        source: &ConnectorSource<'_>,
        conversation_id: &str,
    ) -> Result<ConversationSummary, ServiceError> {
        Ok(self
            .store
            .connector_conversation(source, conversation_id)
            .await?)
    }
    pub async fn bind_capture(
        &self,
        source: &ConnectorSource<'_>,
        binding: &chapchoo_persistence::SourceBinding,
    ) -> Result<ConversationSummary, ServiceError> {
        Ok(self.store.bind_conversation_source(source, binding).await?)
    }
    pub async fn complete_capture(
        &self,
        source: &ConnectorSource<'_>,
        conversation_id: &str,
        snapshot: &SnapshotId,
        boundary: Option<&SourcePosition>,
    ) -> Result<ConversationSummary, ServiceError> {
        Ok(self
            .store
            .complete_conversation_source(source, conversation_id, snapshot, boundary)
            .await?)
    }
    /// Pure decoding occurs outside DB authority locks; the completed Store
    /// publication revalidates the exact current source before all writes.
    pub async fn ingest(
        &self,
        source: &ConnectorSource<'_>,
        conversation_id: &str,
        snapshot: &SnapshotId,
        position: &SourcePosition,
        raw: &[u8],
    ) -> Result<ConversationSummary, ServiceError> {
        let current = self
            .store
            .connector_conversation(source, conversation_id)
            .await?;
        if current.source.snapshot() != Some(snapshot) {
            return Err(ServiceError::domain(DomainReason::Conflict));
        }
        if current
            .source
            .position()
            .is_some_and(|seen| seen.ordinal() >= position.ordinal())
        {
            return Ok(self
                .store
                .replay_captured_source(source, conversation_id, snapshot, position, raw)
                .await?);
        }
        let native = current
            .native_session_id
            .ok_or_else(|| ServiceError::domain(DomainReason::InvalidTransition))?;
        let mut normalized = normalize_captured_event(snapshot, position, &native, raw)
            .map_err(|_| ServiceError::domain(DomainReason::InvalidInput))?;
        let target = chapchoo_persistence::ConversationDeliveryTarget {
            snapshot: snapshot.clone(),
            native_session: native,
        };
        let needs_preview = normalized.github_comment.is_some();
        if let (Some(runtime), Some(candidate)) =
            (&self.external_previews, normalized.github_comment.take())
            && self
                .store
                .captured_running_turn(source, conversation_id, &target, position, &candidate.turn)
                .await?
            && let Some(preview) = runtime
                .github_comment_preview(source, conversation_id, &target, candidate)
                .await
        {
            normalize::github::attach(&mut normalized, &preview)
                .map_err(|_| ServiceError::domain(DomainReason::InvalidInput))?;
        }
        match self
            .store
            .ingest_conversation_records(
                source,
                conversation_id,
                &normalized.pair,
                &normalized.records,
            )
            .await
        {
            Err(chapchoo_persistence::StoreError::Conflict) if needs_preview => Ok(self
                .store
                .replay_captured_source(source, conversation_id, snapshot, position, raw)
                .await?),
            result => Ok(result?),
        }
    }
}
