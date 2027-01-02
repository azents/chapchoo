//! Internal processing uses the issued input and exact claim, not a token snapshot.
use super::*;
use chapchoo_domain::{InstructionSource, InstructionSourceKind, ProjectInstructions};
use chapchoo_persistence::{
    AgentSummary, ConnectionStartupObservation, ConversationForwardingAdmission,
    ConversationInputAuthority, ConversationInputPreparation, ConversationOperationForwarding,
    ConversationPreparationAdmission, ConversationPreparationFacts, ProjectInstructionEvidence,
    QueuedAttachmentPreparation, ResolvedRoute, StagedAttachment, VerifiedAttachmentPickup,
};

impl ConversationService {
    /// Fail the exact claimed input without resolving its delivery evidence.
    pub async fn fail_queued_attachment_pickup(
        &self,
        authority: &ConversationInputAuthority,
    ) -> Result<(), ServiceError> {
        self.store
            .release_conversation_input_claim(
                &authority.conversation_id,
                &authority.input_id,
                &authority.claim_id,
                true,
            )
            .await?;
        Ok(())
    }

    pub async fn queued_begin_attachment_forwarding(
        &self,
        authority: &ConversationInputAuthority,
        route: &ResolvedRoute,
        draft: &ConversationOperationForwarding<'_>,
        stage: &chapchoo_persistence::AttachmentForwardingStage<'_>,
    ) -> Result<ConversationForwardingAdmission, ServiceError> {
        Ok(self
            .store
            .queued_begin_attachment_forwarding(authority, route, draft, stage)
            .await?)
    }

    pub async fn queued_attachment_preparation(
        &self,
        authority: &ConversationInputAuthority,
        route: &ResolvedRoute,
        draft: &ConversationOperationForwarding<'_>,
        request_id: &str,
        hosted: bool,
    ) -> Result<QueuedAttachmentPreparation, ServiceError> {
        Ok(self
            .store
            .queued_attachment_preparation_for_storage(authority, route, draft, request_id, hosted)
            .await?)
    }

    pub async fn queued_agent(
        &self,
        authority: &ConversationInputAuthority,
    ) -> Result<AgentSummary, ServiceError> {
        Ok(self.store.queued_conversation_agent(authority).await?)
    }
    pub async fn queued_owner_conversation(
        &self,
        authority: &ConversationInputAuthority,
    ) -> Result<Option<ConversationSummary>, ServiceError> {
        Ok(self.store.queued_current_conversation(authority).await?)
    }
    pub async fn queued_begin_setup(
        &self,
        authority: &ConversationInputAuthority,
        route: &ResolvedRoute,
        draft: &ConversationInputPreparation<'_>,
    ) -> Result<ConversationPreparationAdmission, ServiceError> {
        let instructions = Self::required_session_instructions()?;
        let tools = crate::ConversationToolBackend::catalog_definition_with_delegation(
            route.work_sessions,
        )?;
        Ok(self
            .store
            .queued_begin_configured_input_preparation(
                authority,
                route,
                draft,
                Some(&chapchoo_domain::ExecutionConfiguration {
                    instructions: &instructions,
                    tools: &tools,
                }),
            )
            .await?)
    }
    pub async fn queued_setup_facts(
        &self,
        authority: &ConversationInputAuthority,
        draft: &ConversationInputPreparation<'_>,
    ) -> Result<Option<ConversationPreparationFacts>, ServiceError> {
        Ok(self
            .store
            .queued_conversation_input_preparation(authority, draft)
            .await?)
    }
    pub async fn queued_connection_startup(
        &self,
        authority: &ConversationInputAuthority,
    ) -> Result<Option<ConnectionStartupObservation>, ServiceError> {
        Ok(self.store.queued_connection_startup(authority).await?)
    }
    pub async fn queued_begin_input(
        &self,
        authority: &ConversationInputAuthority,
        route: &ResolvedRoute,
        draft: &ConversationOperationForwarding<'_>,
        epoch: chapchoo_persistence::OwnerInputEpoch,
    ) -> Result<ConversationForwardingAdmission, ServiceError> {
        Ok(match epoch {
            chapchoo_persistence::OwnerInputEpoch::Legacy => {
                self.store
                    .queued_begin_conversation_input_forwarding(authority, route, draft)
                    .await?
            }
            chapchoo_persistence::OwnerInputEpoch::Independent => {
                self.store
                    .queued_begin_independent_text_forwarding(authority, route, draft)
                    .await?
            }
        })
    }
    pub async fn reject_unforwarded_mac_input(
        &self,
        authority: &ConversationInputAuthority,
        execution: &str,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .reject_unforwarded_mac_input(authority, execution)
            .await?)
    }
    pub async fn reject_unforwarded_independent_input(
        &self,
        authority: &ConversationInputAuthority,
        execution: &str,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .reject_unforwarded_independent_input(authority, execution)
            .await?)
    }
    pub async fn verify_queued_attachment_observation(
        &self,
        authority: &ConversationInputAuthority,
        route: &ResolvedRoute,
        execution: &str,
        draft: &ConversationOperationForwarding<'_>,
        observation: (&str, &[StagedAttachment]),
        hosted: bool,
    ) -> Result<VerifiedAttachmentPickup, ServiceError> {
        Ok(self
            .store
            .verify_queued_attachment_observation_for_storage(
                authority,
                route,
                execution,
                draft,
                observation,
                hosted,
            )
            .await?)
    }

    pub async fn queued_input_pending(
        &self,
        authority: &ConversationInputAuthority,
        execution: &str,
    ) -> Result<bool, ServiceError> {
        Ok(self
            .store
            .queued_execution_input_pending(authority, execution)
            .await?)
    }
    pub async fn queued_project_instructions(
        &self,
        authority: &ConversationInputAuthority,
    ) -> Result<ProjectInstructions, ServiceError> {
        let text = self
            .store
            .queued_system_prompt(authority)
            .await?
            .ok_or_else(|| ServiceError::domain(DomainReason::InvalidTransition))?;
        super::system_prompts::selected(vec![InstructionSource {
            kind: InstructionSourceKind::Owner,
            text,
        }])
    }
    pub async fn queued_seal_project_instructions(
        &self,
        authority: &ConversationInputAuthority,
        route: &ResolvedRoute,
        draft: &ConversationInputPreparation<'_>,
        instructions: &ProjectInstructions,
        catalog: &[u8],
    ) -> Result<ProjectInstructionEvidence, ServiceError> {
        Ok(self
            .store
            .seal_queued_project_instructions(authority, route, draft, instructions, catalog)
            .await?)
    }
    pub async fn queued_latest_system_prompt(
        &self,
        authority: &ConversationInputAuthority,
    ) -> Result<Option<ProjectInstructionEvidence>, ServiceError> {
        Ok(self.store.queued_latest_system_prompt(authority).await?)
    }
}
