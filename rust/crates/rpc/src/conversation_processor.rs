//! Actual server input processing over existing exact-call PeerDelivery.
use crate::PeerDelivery;
use chapchoo_domain::{
    ComputerKind, ConversationSource, ConversationTarget, ExecutionConfiguration, HarnessSupply,
    Initialization,
};
use chapchoo_protocol::{control, conversations as wire};
use chapchoo_service::OwnerInputEpoch;
use chapchoo_service::{
    AcceptanceTime, AcceptedConversationInput, AgentSummary, AttachmentForwardingStage,
    ComputersService, ConversationForwardingAdmission, ConversationInputAuthority,
    ConversationInputFuture, ConversationInputPreparation, ConversationInputProcessor,
    ConversationOperationForwarding, ConversationPreparationAdmission,
    ConversationPreparationOutcome, ConversationPreparationState, ConversationService,
    DomainReason, OwnerAdmission, QueuedAttachmentPreparation, ResolvedRoute, ServiceError,
    StagedAttachment, VerifiedAttachmentPickup,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::time::Instant;

fn may_observe_setup(admission: &AtomicBool, deadline: Instant) -> Result<bool, ServiceError> {
    if !admission.load(Ordering::Acquire) {
        return Ok(false);
    }
    if Instant::now() >= deadline {
        return Err(ServiceError::infrastructure(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "Codex preparation did not complete before the input deadline",
        )));
    }
    Ok(true)
}

#[cfg(test)]
mod setup_observation_tests {
    use super::*;

    #[test]
    fn preparation_timeout_is_a_failure_but_shutdown_is_not() -> Result<(), ServiceError> {
        let admission = AtomicBool::new(true);
        let expired = Instant::now();
        let live = expired + Duration::from_secs(300);
        assert!(may_observe_setup(&admission, live)?);
        assert!(matches!(
            may_observe_setup(&admission, expired),
            Err(error)
                if error.reason() != DomainReason::InvalidTransition && error.report().is_some()
        ));
        admission.store(false, Ordering::Release);
        assert!(!may_observe_setup(&admission, expired)?);
        Ok(())
    }
}

/// Positive pre-forward observation, not a forwarding grant.
pub struct PreparedAttachmentObservation {
    pub stage_call_id: String,
    pub measured_set: Vec<StagedAttachment>,
    pub proof: VerifiedAttachmentPickup,
}
impl std::fmt::Debug for PreparedAttachmentObservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreparedAttachmentObservation([REDACTED])")
    }
}

#[derive(Clone)]
pub struct ConversationControlProcessor {
    computers: Arc<ComputersService>,
    conversation: Arc<ConversationService>,
    delivery: PeerDelivery,
    admission: Arc<AtomicBool>,
    staging_peer: Option<Arc<StagingPeer>>,
    forwarding_peer: Option<Arc<StagingPeer>>,
    require_live_hosted_mount: bool,
}
type StagingPeer = dyn Fn(&ResolvedRoute, &control::ComputerContext) -> bool + Send + Sync;

#[derive(Clone, Copy)]
struct AttachmentRoute<'a> {
    route: &'a ResolvedRoute,
    local_agent: Option<&'a str>,
    publication: Option<&'a wire::InputPublicationGrant>,
}

impl std::fmt::Debug for ConversationControlProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConversationControlProcessor([REDACTED])")
    }
}
impl ConversationControlProcessor {
    pub fn new(
        computers: Arc<ComputersService>,
        conversation: Arc<ConversationService>,
        delivery: PeerDelivery,
        admission: Arc<AtomicBool>,
    ) -> Self {
        Self {
            computers,
            conversation,
            delivery,
            admission,
            staging_peer: None,
            forwarding_peer: None,
            require_live_hosted_mount: false,
        }
    }
    /// A composition owner with verified staging support can select exact peers.
    /// This enables preparation only, not native attachment forwarding.
    pub fn with_attachment_staging(
        mut self,
        can_stage: impl Fn(&ResolvedRoute, &control::ComputerContext) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.staging_peer = Some(Arc::new(can_stage));
        self
    }

    /// Requires a peer qualified for retained originals and positive native
    /// pickup reporting, not merely a staging-capable Connector.
    pub fn with_attachment_forwarding(
        mut self,
        can_forward: impl Fn(&ResolvedRoute, &control::ComputerContext) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.forwarding_peer = Some(Arc::new(can_forward));
        self
    }
    pub fn with_live_hosted_mount(mut self) -> Self {
        self.require_live_hosted_mount = true;
        self
    }
    async fn resolve_agent_route(
        &self,
        agent: &AgentSummary,
    ) -> Result<Option<ResolvedRoute>, ServiceError> {
        match agent.computer.kind {
            ComputerKind::Cloud => {
                self.computers
                    .resolve_connector_route(&agent.computer.id)
                    .await
            }
            ComputerKind::Local => {
                self.computers
                    .resolve_local_connector_route(&agent.id)
                    .await
            }
        }
    }

    async fn process_owned(&self, input: AcceptedConversationInput) -> Result<(), ServiceError> {
        if !self.admission.load(Ordering::Acquire) {
            return Ok(());
        }
        let deadline = input.deadline;
        let authority = input.authority();
        let publication =
            (input.epoch == OwnerInputEpoch::Independent).then(|| wire::InputPublicationGrant {
                id: input.claim_id.clone(),
                expires_at: input.receipt.expires_at(),
                admission_order: input.admission_order,
            });
        let mut agent = self.conversation.queued_agent(&authority).await?;
        let Some(route) = self.resolve_agent_route(&agent).await? else {
            return Ok(());
        };
        if input.epoch == OwnerInputEpoch::Independent && route.input_epoch != input.epoch {
            return Ok(());
        }
        let draft = ConversationInputPreparation {
            agent_id: &authority.agent_id,
            conversation_id: &authority.conversation_id,
            operation_id: &authority.input_id,
        };
        let admission = self
            .conversation
            .queued_begin_setup(&authority, &route, &draft)
            .await?;
        let mut startup_operation = None;
        let mut shared_preparation = None;
        let owned_setup = match admission {
            ConversationPreparationAdmission::Granted {
                grant,
                requested_supply,
                fresh_native_allowed,
                require_retained_source,
                ..
            } => Some((
                grant.execution_id,
                requested_supply,
                fresh_native_allowed,
                require_retained_source,
            )),
            // A processing task has no authority to repeat another setup grant.
            ConversationPreparationAdmission::Existing(_) => return Ok(()),
            ConversationPreparationAdmission::ObservedStartup { operation_id, .. } => {
                startup_operation = Some(operation_id);
                None
            }
            ConversationPreparationAdmission::SharedReadyInput {
                operation_id,
                target,
            } => {
                shared_preparation = Some((operation_id, target));
                None
            }
        };
        if let Some((execution, supply, fresh, retained)) = owned_setup {
            let current = self
                .conversation
                .queued_owner_conversation(&authority)
                .await?;
            let Some(context) =
                setup_context(&input.receipt.target, current.as_ref(), fresh, retained)?
            else {
                return Ok(());
            };
            self.preserve_input(&input, &route, &draft, deadline)
                .await?;
            let setup = wire::SetupCommand {
                agent_id: input.agent_id.clone(),
                conversation_id: input.receipt.conversation_id.clone(),
                operation_id: input.receipt.id.clone(),
                supply: Some(wire_supply(supply)),
                context: Some(context),
                expires_at: Some(input.receipt.expires_at()),
            };
            if !command_admitted(
                &self
                    .invoke_queued(
                        &input,
                        &agent,
                        &route,
                        &execution,
                        control::connector_command::Operation::Setup(setup),
                    )
                    .await?,
            ) {
                return Ok(());
            }
        }
        // Product acceptance has already returned. This finite setup observation
        // budget is not a native task queue or model-completion waiter.
        let (target, grant, route) = loop {
            if !may_observe_setup(&self.admission, deadline)? {
                return Ok(());
            }
            let state = if let Some((_, target)) = &shared_preparation {
                ConversationPreparationState::Known(ConversationPreparationOutcome::SessionReady(
                    target.clone(),
                ))
            } else if let Some(operation_id) = &startup_operation {
                let Some(observed) = self
                    .conversation
                    .queued_connection_startup(&authority)
                    .await?
                else {
                    return Ok(());
                };
                if &observed.operation_id != operation_id {
                    startup_operation = Some(observed.operation_id.clone());
                }
                observed.facts.state
            } else {
                let Some(facts) = self
                    .conversation
                    .queued_setup_facts(&authority, &draft)
                    .await?
                else {
                    return Ok(());
                };
                facts.state
            };
            match state {
                ConversationPreparationState::Known(ConversationPreparationOutcome::Failed(
                    failure,
                )) if startup_operation.is_some() && failure.safe_before_launch_rejection() => {
                    agent = self.conversation.queued_agent(&authority).await?;
                    let Some(route) = self.resolve_agent_route(&agent).await? else {
                        return Ok(());
                    };
                    if input.epoch == OwnerInputEpoch::Independent
                        && route.input_epoch != input.epoch
                    {
                        return Ok(());
                    }
                    match self
                        .conversation
                        .queued_begin_setup(&authority, &route, &draft)
                        .await?
                    {
                        ConversationPreparationAdmission::Granted {
                            grant,
                            requested_supply,
                            fresh_native_allowed,
                            require_retained_source,
                            ..
                        } => {
                            startup_operation = None;
                            self.preserve_input(&input, &route, &draft, deadline)
                                .await?;
                            let current = self
                                .conversation
                                .queued_owner_conversation(&authority)
                                .await?;
                            let Some(context) = setup_context(
                                &input.receipt.target,
                                current.as_ref(),
                                fresh_native_allowed,
                                require_retained_source,
                            )?
                            else {
                                return Ok(());
                            };
                            let setup = wire::SetupCommand {
                                agent_id: input.agent_id.clone(),
                                conversation_id: input.receipt.conversation_id.clone(),
                                operation_id: input.receipt.id.clone(),
                                supply: Some(wire_supply(requested_supply)),
                                context: Some(context),
                                expires_at: Some(input.receipt.expires_at()),
                            };
                            if !command_admitted(
                                &self
                                    .invoke_queued(
                                        &input,
                                        &agent,
                                        &route,
                                        &grant.execution_id,
                                        control::connector_command::Operation::Setup(setup),
                                    )
                                    .await?,
                            ) {
                                return Ok(());
                            }
                        }
                        ConversationPreparationAdmission::Existing(_) => return Ok(()),
                        ConversationPreparationAdmission::ObservedStartup {
                            operation_id, ..
                        } => {
                            startup_operation = Some(operation_id);
                        }
                        ConversationPreparationAdmission::SharedReadyInput {
                            operation_id,
                            target,
                        } => {
                            startup_operation = None;
                            shared_preparation = Some((operation_id, target));
                        }
                    }
                }
                ConversationPreparationState::Known(ConversationPreparationOutcome::Failed(
                    failure,
                )) => {
                    return Err(ServiceError::infrastructure(std::io::Error::other(
                        format!("Codex preparation failed: {failure:?}"),
                    )));
                }
                ConversationPreparationState::Known(
                    ConversationPreparationOutcome::SessionReady(target),
                ) => {
                    let Some(current) = self
                        .conversation
                        .queued_owner_conversation(&authority)
                        .await?
                    else {
                        return Ok(());
                    };
                    if matches!(current.source, ConversationSource::Ready { .. })
                        && current.source.snapshot() == Some(&target.snapshot)
                        && current.native_session_id.as_ref() == Some(&target.native_session)
                    {
                        let required = ConversationService::required_session_instructions()?;
                        let effective_operation = shared_preparation
                            .as_ref()
                            .map(|(id, _)| id.as_str())
                            .or(startup_operation.as_deref())
                            .unwrap_or(&input.receipt.id);
                        let evidence = self
                            .conversation
                            .queued_latest_system_prompt(&authority)
                            .await?;
                        agent = self.conversation.queued_agent(&authority).await?;
                        let Some(route) = self.resolve_agent_route(&agent).await? else {
                            return Ok(());
                        };
                        if input.epoch == OwnerInputEpoch::Independent
                            && route.input_epoch != input.epoch
                        {
                            return Ok(());
                        }
                        let catalog =
                            chapchoo_service::ConversationToolBackend::catalog_definition_with_delegation(route.work_sessions)?;
                        if evidence.as_ref().is_none_or(|evidence| {
                            evidence.operation_id != effective_operation
                                || evidence.conversation_id != input.receipt.conversation_id
                                || ExecutionConfiguration {
                                    instructions: &evidence.instructions,
                                    tools: &evidence.tool_catalog,
                                }
                                .initialization_for(
                                    &ExecutionConfiguration {
                                        instructions: &required,
                                        tools: &catalog,
                                    },
                                ) == Initialization::BeforeInput
                        }) {
                            if shared_preparation.is_some() {
                                return Err(ServiceError::domain(DomainReason::InvalidTransition));
                            }
                            if let Some(latest) = self
                                .conversation
                                .queued_connection_startup(&authority)
                                .await?
                            {
                                startup_operation = Some(latest.operation_id);
                            }
                            tokio::time::sleep(Duration::from_millis(200)).await;
                            continue;
                        }
                        let operation = ConversationOperationForwarding {
                            agent_id: &authority.agent_id,
                            conversation_id: &authority.conversation_id,
                            operation_id: &authority.input_id,
                            target: &target,
                        };
                        let request_id = &agent.computer.current_request_id;
                        let selection = self
                            .conversation
                            .queued_attachment_preparation(
                                &authority,
                                &route,
                                &operation,
                                request_id,
                                self.require_live_hosted_mount,
                            )
                            .await;
                        match selection {
                            Ok(QueuedAttachmentPreparation::TextOnly) => {}
                            Ok(QueuedAttachmentPreparation::AlreadyAttempted) => return Ok(()),
                            Ok(QueuedAttachmentPreparation::Stage {
                                computer_id,
                                execution_id,
                            }) => {
                                let computer = control::ComputerContext {
                                    computer_id,
                                    execution_id,
                                    request_id: request_id.clone(),
                                };
                                if self
                                    .staging_peer
                                    .as_ref()
                                    .is_some_and(|can_stage| can_stage(&route, &computer))
                                {
                                    let connector = AttachmentRoute {
                                        route: &route,
                                        local_agent: (agent.computer.kind == ComputerKind::Local)
                                            .then_some(agent.id.as_str()),
                                        publication: publication.as_ref(),
                                    };
                                    let prepared = self
                                        .prepare_attachment_observation(
                                            &authority, connector, &computer, &operation, deadline,
                                        )
                                        .await?;
                                    if let Some(prepared) = prepared {
                                        drop(input);
                                        self.forward_verified_attachments(
                                            &authority, connector, &computer, &operation,
                                            &prepared, deadline,
                                        )
                                        .await?;
                                    }
                                }
                                return Ok(());
                            }
                            Err(error) if error.reason() == DomainReason::InvalidTransition => {
                                tokio::time::sleep(Duration::from_millis(200)).await;
                                continue;
                            }
                            Err(error) => return Err(error),
                        }
                        let grant = match self
                            .conversation
                            .queued_begin_input(&authority, &route, &operation, input.epoch)
                            .await
                        {
                            Ok(ConversationForwardingAdmission::Granted(grant)) => grant,
                            Ok(ConversationForwardingAdmission::Existing(_)) => return Ok(()),
                            Ok(ConversationForwardingAdmission::EarlierReadyInput) => {
                                tokio::time::sleep(Duration::from_millis(25)).await;
                                continue;
                            }
                            // This transaction committed no forwarding grant. Reobserve
                            // configuration within the original setup budget, never a
                            // delivery that may already have crossed the boundary.
                            Err(error) if error.reason() == DomainReason::InvalidTransition => {
                                tokio::time::sleep(Duration::from_millis(200)).await;
                                continue;
                            }
                            Err(error) => return Err(error),
                        };
                        break (target, grant, route);
                    }
                }
                ConversationPreparationState::PossibleForwarding => {}
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        let independent = publication.is_some();
        let command = wire::InputCommand {
            publication,
            agent_id: input.agent_id.clone(),
            conversation_id: input.receipt.conversation_id.clone(),
            operation_id: input.receipt.id.clone(),
            target: Some(wire::NativeTarget {
                snapshot_id: target.snapshot.as_str().into(),
                native_session_id: target.native_session.as_str().into(),
            }),
        };
        let dispatched = self
            .invoke_queued(
                &input,
                &agent,
                &route,
                &grant.execution_id,
                control::connector_command::Operation::Input(command),
            )
            .await?;
        drop(input);
        if independent {
            if definitely_not_admitted(&dispatched) {
                self.conversation
                    .reject_unforwarded_independent_input(&authority, &grant.execution_id)
                    .await?;
            }
            return Ok(());
        }
        if agent.computer.kind == ComputerKind::Local
            && !self.delivery.has_private_local_connectors()
            && definitely_not_admitted(&dispatched)
        {
            self.conversation
                .reject_unforwarded_mac_input(&authority, &grant.execution_id)
                .await?;
        }
        if !command_admitted(&dispatched) {
            return Ok(());
        }
        // This is a queue-consumer/report lifetime, not model completion.
        // Connector terminal errors are explicitly reported even when no
        // physical outcome can be asserted.
        while self.admission.load(Ordering::Acquire)
            && Instant::now() < deadline
            && self
                .conversation
                .queued_input_pending(&authority, &grant.execution_id)
                .await?
        {
            // The acknowledged attempt is owned by the execution, not by a
            // particular Control stream. This observes; it never redispatches.
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        Ok(())
    }
    async fn preserve_input(
        &self,
        input: &AcceptedConversationInput,
        route: &chapchoo_service::ResolvedRoute,
        draft: &ConversationInputPreparation<'_>,
        deadline: Instant,
    ) -> Result<(), ServiceError> {
        let result = async {
            let catalog =
                chapchoo_service::ConversationToolBackend::catalog_definition_with_delegation(
                    route.work_sessions,
                )?;
            loop {
                if Instant::now() >= deadline || !self.admission.load(Ordering::Acquire) {
                    return Err(ServiceError::domain(DomainReason::InvalidTransition));
                }
                let selected = self
                    .conversation
                    .queued_project_instructions(&input.authority())
                    .await?;
                match self
                    .conversation
                    .queued_seal_project_instructions(
                        &input.authority(),
                        route,
                        draft,
                        &selected,
                        &catalog,
                    )
                    .await
                {
                    Ok(_) => return Ok(()),
                    Err(error) if error.reason() == DomainReason::InvalidTransition => {
                        let pending = self
                            .conversation
                            .queued_setup_facts(&input.authority(), draft)
                            .await?;
                        if !pending.is_some_and(|facts| {
                            matches!(
                                facts.state,
                                ConversationPreparationState::PossibleForwarding
                            )
                        }) {
                            return Err(error);
                        }
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                    Err(error) => return Err(error),
                }
            }
        }
        .await;
        if result.is_err()
            && let Err(error) = self
                .conversation
                .reject_unsealed_preparation(route, draft)
                .await
        {
            tracing::warn!(error=?error, "Unsealed input preparation could not be settled");
        }
        result
    }
    /// Performs only the attachment staging portion of the queue operation.
    /// No result from here may replace one-effect grant admission.
    pub async fn prepare_queued_attachment_observation(
        &self,
        authority: &ConversationInputAuthority,
        route: &ResolvedRoute,
        computer: &control::ComputerContext,
        draft: &ConversationOperationForwarding<'_>,
        deadline: Instant,
    ) -> Result<Option<PreparedAttachmentObservation>, ServiceError> {
        self.prepare_attachment_observation(
            authority,
            AttachmentRoute {
                route,
                local_agent: None,
                publication: None,
            },
            computer,
            draft,
            deadline,
        )
        .await
    }

    async fn prepare_attachment_observation(
        &self,
        authority: &ConversationInputAuthority,
        connector: AttachmentRoute<'_>,
        computer: &control::ComputerContext,
        draft: &ConversationOperationForwarding<'_>,
        deadline: Instant,
    ) -> Result<Option<PreparedAttachmentObservation>, ServiceError> {
        if authority.agent_id != draft.agent_id
            || authority.conversation_id != draft.conversation_id
            || authority.input_id != draft.operation_id
        {
            return Err(ServiceError::domain(DomainReason::InvalidInput));
        }
        let route = connector.route;
        let stage = attachment_stage(authority, draft, connector.publication);
        let result = stage_then_observe(stage, deadline, &self.admission, |operation, call_id| {
            let invocation = control::ConnectorInvocation {
                computer_id: computer.computer_id.clone(),
                local_agent_id: connector.local_agent.map(str::to_owned),
                owner: Some(control::ExpectedOwner {
                    instance_id: route.component.control_id.clone(),
                    connection_id: route.component.connection_id.clone(),
                }),
                authority: Some(control::PeerAuthority {
                    context: Some(control::peer_authority::Context::QueuedInput(
                        control::QueuedInputAuthority {
                            agent_id: authority.agent_id.clone(),
                            conversation_id: authority.conversation_id.clone(),
                            input_id: authority.input_id.clone(),
                            claim_id: authority.claim_id.clone(),
                        },
                    )),
                }),
                command: Some(control::ConnectorCommand {
                    identity: Some(control::CallIdentity {
                        request_id: computer.request_id.clone(),
                        call_id,
                        connection_id: route.component.connection_id.clone(),
                    }),
                    computer: Some(computer.clone()),
                    remaining_ms: 10_000,
                    operation: Some(operation),
                }),
            };
            self.dispatch_attachment(authority, connector, invocation, deadline)
        })
        .await
        .map_err(ServiceError::infrastructure)?;
        let Some(result) = result else {
            return Ok(None);
        };
        let measured_set = result
            .members
            .into_iter()
            .map(|member| {
                Ok(StagedAttachment {
                    attachment_id: member.attachment_id,
                    size_bytes: member.size_bytes,
                    sha256: member
                        .sha256
                        .try_into()
                        .map_err(|_| ServiceError::domain(DomainReason::InvalidInput))?,
                })
            })
            .collect::<Result<Vec<_>, ServiceError>>()?;
        let proof = self
            .conversation
            .verify_queued_attachment_observation(
                authority,
                route,
                &computer.execution_id,
                draft,
                (&result.stage_call_id, &measured_set),
                self.require_live_hosted_mount,
            )
            .await?;
        Ok(Some(PreparedAttachmentObservation {
            stage_call_id: result.stage_call_id,
            measured_set,
            proof,
        }))
    }

    async fn forward_verified_attachments(
        &self,
        authority: &ConversationInputAuthority,
        connector: AttachmentRoute<'_>,
        computer: &control::ComputerContext,
        draft: &ConversationOperationForwarding<'_>,
        prepared: &PreparedAttachmentObservation,
        deadline: Instant,
    ) -> Result<(), ServiceError> {
        let route = connector.route;
        let peer_is_capable = || {
            self.forwarding_peer
                .as_ref()
                .is_some_and(|allowed| allowed(route, computer))
        };
        let acquire = || async {
            let invocation = control::ConnectorInvocation {
                computer_id: computer.computer_id.clone(),
                local_agent_id: connector.local_agent.map(str::to_owned),
                owner: Some(control::ExpectedOwner {
                    instance_id: route.component.control_id.clone(),
                    connection_id: route.component.connection_id.clone(),
                }),
                authority: Some(control::PeerAuthority {
                    context: Some(control::peer_authority::Context::QueuedInput(
                        control::QueuedInputAuthority {
                            agent_id: authority.agent_id.clone(),
                            conversation_id: authority.conversation_id.clone(),
                            input_id: authority.input_id.clone(),
                            claim_id: authority.claim_id.clone(),
                        },
                    )),
                }),
                command: Some(control::ConnectorCommand {
                    identity: Some(control::CallIdentity {
                        request_id: computer.request_id.clone(),
                        call_id: crate::delivery::new_call_id()
                            .map_err(ServiceError::infrastructure)?,
                        connection_id: route.component.connection_id.clone(),
                    }),
                    computer: Some(computer.clone()),
                    remaining_ms: 10_000,
                    operation: Some(
                        control::connector_command::Operation::ForwardStagedAttachments(
                            control::ForwardStagedAttachments {
                                stage_call_id: prepared.stage_call_id.clone(),
                                stage: Some(attachment_stage(
                                    authority,
                                    draft,
                                    connector.publication,
                                )),
                            },
                        ),
                    ),
                }),
            };
            let stage = AttachmentForwardingStage {
                call_id: &prepared.stage_call_id,
                verification: &prepared.proof,
                measured: &prepared.measured_set,
                require_live_hosted_mount: self.require_live_hosted_mount,
            };
            let grant = loop {
                let result = self
                    .conversation
                    .queued_begin_attachment_forwarding(authority, route, draft, &stage)
                    .await?;
                if !matches!(result, ConversationForwardingAdmission::EarlierReadyInput)
                    || !may_observe_setup(&self.admission, deadline)?
                {
                    break result;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            };
            Ok((grant, invocation))
        };
        let hosted_mac =
            connector.local_agent.is_some() && !self.delivery.has_private_local_connectors();
        let unforwarded = coordinate_attachment_forwarding(
            &computer.execution_id,
            deadline,
            &self.admission,
            peer_is_capable,
            acquire,
            |invocation| async move {
                let sent = self
                    .dispatch_attachment(authority, connector, invocation, deadline)
                    .await;
                if connector.publication.is_some() {
                    if sent.as_ref().is_ok_and(definitely_not_admitted) {
                        return self
                            .conversation
                            .reject_unforwarded_independent_input(authority, &computer.execution_id)
                            .await;
                    }
                    return Ok(());
                }
                if hosted_mac && sent.as_ref().is_ok_and(definitely_not_admitted) {
                    return self
                        .conversation
                        .reject_unforwarded_mac_input(authority, &computer.execution_id)
                        .await;
                }
                let receipt_deadline = deadline;
                observe_attachment_attempt(
                    sent,
                    &self.admission,
                    receipt_deadline,
                    || self.conversation.fail_queued_attachment_pickup(authority),
                    || async {
                        if !self
                            .conversation
                            .queued_input_pending(authority, &computer.execution_id)
                            .await?
                        {
                            return Ok(false);
                        }
                        let current = match connector.local_agent {
                            Some(agent) => {
                                self.computers.resolve_local_connector_route(agent).await?
                            }
                            None => {
                                self.computers
                                    .resolve_connector_route(&computer.computer_id)
                                    .await?
                            }
                        };
                        Ok(current.is_some_and(|current| {
                            current.component.owner() == route.component.owner()
                        }))
                    },
                )
                .await
            },
        )
        .await?;
        if connector.publication.is_some() && unforwarded.is_some() {
            self.conversation
                .reject_unforwarded_independent_input(authority, &computer.execution_id)
                .await?;
        } else if hosted_mac && unforwarded.is_some() {
            self.conversation
                .reject_unforwarded_mac_input(authority, &computer.execution_id)
                .await?;
        }
        Ok(())
    }

    async fn dispatch_attachment(
        &self,
        authority: &ConversationInputAuthority,
        connector: AttachmentRoute<'_>,
        invocation: control::ConnectorInvocation,
        deadline: Instant,
    ) -> Result<control::ConnectorInvocationResult, tonic::Status> {
        let Some(agent) = connector
            .local_agent
            .filter(|_| self.delivery.has_private_local_connectors())
        else {
            return self.delivery.connector(invocation, deadline).await;
        };
        let command = invocation
            .command
            .ok_or_else(|| tonic::Status::invalid_argument("Connector command is required"))?;
        crate::peer::authorize_queued_command(
            &self.computers,
            authority,
            &command,
            Some(connector.route),
            Some(connector.route),
        )
        .await?;
        self.delivery
            .local_connector(agent, connector.route, command, deadline)
            .await
    }

    async fn invoke_queued(
        &self,
        input: &AcceptedConversationInput,
        agent: &AgentSummary,
        route: &ResolvedRoute,
        execution: &str,
        operation: control::connector_command::Operation,
    ) -> Result<control::ConnectorInvocationResult, ServiceError> {
        let computer = &agent.computer.id;
        let request = &agent.computer.current_request_id;
        if agent.computer.kind == ComputerKind::Local
            && self.delivery.has_private_local_connectors()
        {
            let command = connector_command(computer, request, execution, operation)?;
            crate::peer::authorize_queued_command(
                &self.computers,
                &input.authority(),
                &command,
                None,
                Some(route),
            )
            .await
            .map_err(ServiceError::infrastructure)?;
            let result = self
                .delivery
                .local_connector(
                    &agent.id,
                    route,
                    command,
                    input.deadline.min(Instant::now() + Duration::from_secs(10)),
                )
                .await
                .map_err(ServiceError::infrastructure)?;
            return Ok(result);
        }
        self.invoke_authorized(
            control::peer_authority::Context::QueuedInput(control::QueuedInputAuthority {
                agent_id: input.agent_id.clone(),
                conversation_id: input.receipt.conversation_id.clone(),
                input_id: input.receipt.id.clone(),
                claim_id: input.claim_id.clone(),
            }),
            agent,
            execution,
            operation,
            input.deadline.min(Instant::now() + Duration::from_secs(10)),
        )
        .await
    }
    async fn invoke(
        &self,
        actor: &chapchoo_crypto::SecretDigest,
        agent: &AgentSummary,
        execution: &str,
        operation: control::connector_command::Operation,
    ) -> Result<control::ConnectorInvocationResult, ServiceError> {
        self.invoke_authorized(
            control::peer_authority::Context::User(control::UserAuthority {
                session_credential_digest: actor.as_bytes().into(),
            }),
            agent,
            execution,
            operation,
            Instant::now() + Duration::from_secs(10),
        )
        .await
    }
    async fn invoke_authorized(
        &self,
        authority: control::peer_authority::Context,
        agent: &AgentSummary,
        execution: &str,
        operation: control::connector_command::Operation,
        deadline: Instant,
    ) -> Result<control::ConnectorInvocationResult, ServiceError> {
        let computer = &agent.computer;
        let command = connector_command(
            &computer.id,
            &computer.current_request_id,
            execution,
            operation,
        )?;
        self.delivery
            .connector(
                control::ConnectorInvocation {
                    computer_id: computer.id.clone(),
                    local_agent_id: (computer.kind == ComputerKind::Local)
                        .then(|| agent.id.clone()),
                    owner: None,
                    authority: Some(control::PeerAuthority {
                        context: Some(authority),
                    }),
                    command: Some(command),
                },
                deadline,
            )
            .await
            .map_err(ServiceError::infrastructure)
    }
}

fn connector_command(
    computer: &str,
    request: &str,
    execution: &str,
    operation: control::connector_command::Operation,
) -> Result<control::ConnectorCommand, ServiceError> {
    let call_id = crate::delivery::new_call_id().map_err(ServiceError::infrastructure)?;
    Ok(control::ConnectorCommand {
        identity: Some(control::CallIdentity {
            request_id: request.into(),
            call_id,
            connection_id: String::new(),
        }),
        computer: Some(control::ComputerContext {
            computer_id: computer.into(),
            request_id: request.into(),
            execution_id: execution.into(),
        }),
        remaining_ms: 10_000,
        operation: Some(operation),
    })
}

fn command_admitted(result: &control::ConnectorInvocationResult) -> bool {
    result.outcome == control::ForwardingOutcome::Completed as i32
        && result
            .result
            .as_ref()
            .is_some_and(|result| result.admitted == Some(true))
}

/// These typed outcomes carry proof. A network error or an uncertain reply
/// cannot establish that the Connector never admitted the command.
fn definitely_not_admitted(reply: &control::ConnectorInvocationResult) -> bool {
    use control::ForwardingOutcome;
    match ForwardingOutcome::try_from(reply.outcome).ok() {
        Some(
            ForwardingOutcome::NotOwner
            | ForwardingOutcome::Unavailable
            | ForwardingOutcome::Overloaded,
        ) => true,
        Some(ForwardingOutcome::Completed) => reply
            .result
            .as_ref()
            .is_some_and(|result| result.admitted == Some(false)),
        _ => false,
    }
}
fn attachment_stage(
    authority: &ConversationInputAuthority,
    draft: &ConversationOperationForwarding<'_>,
    publication: Option<&wire::InputPublicationGrant>,
) -> control::StageInputAttachments {
    control::StageInputAttachments {
        input: Some(wire::InputCommand {
            publication: publication.cloned(),
            agent_id: draft.agent_id.into(),
            conversation_id: draft.conversation_id.into(),
            operation_id: draft.operation_id.into(),
            target: Some(wire::NativeTarget {
                snapshot_id: draft.target.snapshot.as_str().into(),
                native_session_id: draft.target.native_session.as_str().into(),
            }),
        }),
        claim_id: authority.claim_id.clone(),
    }
}

async fn coordinate_attachment_forwarding<T, G, F>(
    execution_id: &str,
    deadline: Instant,
    admission: &AtomicBool,
    peer_is_capable: impl Fn() -> bool,
    acquire: impl FnOnce() -> G,
    dispatch: impl FnOnce(T) -> F,
) -> Result<Option<T>, ServiceError>
where
    G: Future<Output = Result<(ConversationForwardingAdmission, T), ServiceError>>,
    F: Future<Output = Result<(), ServiceError>>,
{
    let allowed =
        || peer_is_capable() && admission.load(Ordering::Acquire) && Instant::now() < deadline;
    if !allowed() {
        return Ok(None);
    }
    let (grant, command) = acquire().await?;
    let ConversationForwardingAdmission::Granted(grant) = grant else {
        return Ok(None);
    };
    if grant.execution_id != execution_id {
        return Err(ServiceError::domain(DomainReason::Conflict));
    }
    // Only the owner can record that this granted command was never dispatched.
    if !allowed() {
        return Ok(Some(command));
    }
    dispatch(command).await?;
    Ok(None)
}

async fn observe_attachment_attempt<F, E>(
    sent: Result<control::ConnectorInvocationResult, tonic::Status>,
    admission: &AtomicBool,
    receipt_deadline: Instant,
    fail_exact_input: impl FnOnce() -> E,
    mut pending_on_original_route: impl FnMut() -> F,
) -> Result<(), ServiceError>
where
    F: Future<Output = Result<bool, ServiceError>>,
    E: Future<Output = Result<(), ServiceError>>,
{
    if sent.as_ref().is_ok_and(definitely_not_admitted) {
        return Ok(());
    }
    // A positive command ACK only admitted the Connector's spawned task.
    // A missing ACK could have admitted it too. Keep the renewing claim
    // through the original route's body read and receipt; never send again.
    while admission.load(Ordering::Acquire) {
        match tokio::time::timeout_at(receipt_deadline, pending_on_original_route()).await {
            Ok(Ok(false)) => break,
            Ok(Err(error)) => return Err(error),
            Ok(Ok(true)) | Err(_) => {}
        }
        if !admission.load(Ordering::Acquire) {
            break;
        }
        let now = Instant::now();
        if now >= receipt_deadline {
            return fail_exact_input().await;
        }
        tokio::time::sleep_until((now + Duration::from_millis(200)).min(receipt_deadline)).await;
    }
    Ok(())
}

async fn stage_then_observe<F>(
    stage: control::StageInputAttachments,
    deadline: Instant,
    admission: &AtomicBool,
    mut invoke: impl FnMut(control::connector_command::Operation, String) -> F,
) -> Result<Option<control::StagedAttachmentSet>, tonic::Status>
where
    F: Future<Output = Result<control::ConnectorInvocationResult, tonic::Status>>,
{
    use control::{ForwardingOutcome, connector_command::Operation};
    if Instant::now() >= deadline || !admission.load(Ordering::Acquire) {
        return Ok(None);
    }
    let call = crate::delivery::new_call_id()?;
    let start = invoke(Operation::StageAttachments(stage.clone()), call.clone()).await?;
    tracing::debug!(
        status = start.outcome,
        admitted = start.result.as_ref().and_then(|result| result.admitted),
        "Connector staging admission"
    );
    // A failed Stage response may have admitted the exact call. Observe its
    // existing result; never stage it again to recover a lost response.
    match ForwardingOutcome::try_from(start.outcome).ok() {
        Some(ForwardingOutcome::Failed) => {}
        Some(ForwardingOutcome::Completed)
            if start.result.is_some_and(|result| {
                result.admitted == Some(true)
                    && result
                        .identity
                        .as_ref()
                        .is_some_and(|identity| identity.call_id == call)
            }) => {}
        _ => return Ok(None),
    }
    while Instant::now() < deadline && admission.load(Ordering::Acquire) {
        let request = control::ObserveStagedAttachments {
            stage: Some(stage.clone()),
            stage_call_id: call.clone(),
        };
        let observed = invoke(
            Operation::ObserveStagedAttachments(request),
            crate::delivery::new_call_id()?,
        )
        .await?;
        match ForwardingOutcome::try_from(observed.outcome).ok() {
            Some(ForwardingOutcome::Failed) => {}
            Some(ForwardingOutcome::Completed) => {
                if let Some(set) = observed.result.and_then(|reply| reply.staged_attachments) {
                    if set.stage_call_id != call || set.members.is_empty() {
                        return Err(tonic::Status::data_loss(
                            "Staging result does not match its call",
                        ));
                    }
                    if !set.originals_qualified {
                        return Ok(None);
                    }
                    return Ok(Some(set));
                }
            }
            _ => return Ok(None),
        }
        tokio::time::sleep_until(deadline.min(Instant::now() + Duration::from_millis(500))).await;
    }
    Ok(None)
}

fn wire_supply(supply: HarnessSupply) -> wire::HarnessSupply {
    wire::HarnessSupply {
        choice: Some(match supply {
            HarnessSupply::Managed => wire::harness_supply::Choice::Managed(()),
            HarnessSupply::Existing(path) => {
                wire::harness_supply::Choice::ExistingCodexPath(path.as_str().into())
            }
        }),
    }
}
fn setup_context(
    target: &ConversationTarget,
    current: Option<&chapchoo_service::ConversationSummary>,
    fresh: bool,
    require_retained_source: bool,
) -> Result<Option<wire::setup_command::Context>, ServiceError> {
    Ok(Some(match (target, current) {
        (ConversationTarget::NotStarted, Some(current))
            if matches!(current.source, ConversationSource::Ready { .. }) =>
        {
            let snapshot = current
                .source
                .snapshot()
                .ok_or_else(|| ServiceError::domain(DomainReason::InvalidTransition))?;
            let native = current
                .native_session_id
                .as_ref()
                .ok_or_else(|| ServiceError::domain(DomainReason::InvalidTransition))?;
            wire::setup_command::Context::Existing(wire::NativeTarget {
                snapshot_id: snapshot.as_str().into(),
                native_session_id: native.as_str().into(),
            })
        }
        (ConversationTarget::NotStarted, _) => {
            wire::setup_command::Context::Initial(wire::InitialNativeContext {
                allow_fresh: fresh,
                require_retained_source,
            })
        }
        (ConversationTarget::Snapshot(snapshot), _) => {
            let Some(current) = current else {
                return Ok(None);
            };
            if current.source.snapshot() != Some(snapshot) {
                return Ok(None);
            }
            let Some(native) = current.native_session_id.as_ref() else {
                return Err(ServiceError::domain(DomainReason::InvalidTransition));
            };
            wire::setup_command::Context::Existing(wire::NativeTarget {
                snapshot_id: snapshot.as_str().into(),
                native_session_id: native.as_str().into(),
            })
        }
    }))
}
impl ConversationInputProcessor for ConversationControlProcessor {
    fn process(&self, input: AcceptedConversationInput) -> ConversationInputFuture {
        let processor = self.clone();
        Box::pin(async move { processor.process_owned(input).await })
    }
    fn wake(&self, wake: chapchoo_service::ConversationInputWake) -> ConversationInputFuture {
        let computers = self.computers.clone();
        Box::pin(async move {
            computers.start_waiting_conversation_input(&wake).await?;
            Ok(())
        })
    }
}
impl chapchoo_service::ConversationAnswerProcessor for ConversationControlProcessor {
    fn answer(
        &self,
        answer: chapchoo_service::AcceptedConversationAnswer,
    ) -> chapchoo_service::ConversationAnswerFuture {
        let processor = self.clone();
        Box::pin(async move {
            if !processor.admission.load(Ordering::Acquire) {
                return Ok(());
            }
            let actor = answer.admission();
            let (agent, route) = match actor {
                OwnerAdmission::Session(actor) => {
                    let agent = processor
                        .computers
                        .agent(actor, &answer.agent_id, AcceptanceTime::System)
                        .await?;
                    let route = processor.resolve_agent_route(&agent).await?;
                    (agent, route)
                }
                OwnerAdmission::Local(owner) => {
                    let agent = processor
                        .computers
                        .local_agent(owner, &answer.agent_id, AcceptanceTime::System)
                        .await?;
                    let route = processor
                        .computers
                        .resolve_local_connector_route(&answer.agent_id)
                        .await?;
                    (agent, route)
                }
            };
            let Some(route) = route else {
                return Ok(());
            };
            let grant = processor
                .conversation
                .begin_answer(
                    actor,
                    &route,
                    &ConversationOperationForwarding {
                        agent_id: &answer.agent_id,
                        conversation_id: &answer.receipt.conversation_id,
                        operation_id: &answer.receipt.id,
                        target: &answer.target,
                    },
                    AcceptanceTime::System.now()?,
                )
                .await?;
            let chapchoo_service::ConversationAnswerForwardingAdmission::Granted(grant) = grant
            else {
                return Ok(());
            };
            let command = wire::AnswerCommand {
                agent_id: answer.agent_id.clone(),
                conversation_id: answer.receipt.conversation_id.clone(),
                operation_id: answer.receipt.id.clone(),
                target: Some(wire::NativeTarget {
                    snapshot_id: answer.target.snapshot.as_str().into(),
                    native_session_id: answer.target.native_session.as_str().into(),
                }),
            };
            let operation = control::connector_command::Operation::Answer(command);
            match actor {
                OwnerAdmission::Session(actor) => {
                    let _ = processor
                        .invoke(actor, &agent, &grant.execution_id, operation)
                        .await?;
                }
                OwnerAdmission::Local(_) => {
                    let command = connector_command(
                        &agent.computer.id,
                        &agent.computer.current_request_id,
                        &grant.execution_id,
                        operation,
                    )?;
                    let _ = processor
                        .delivery
                        .local_connector(
                            &agent.id,
                            &route,
                            command,
                            Instant::now() + Duration::from_secs(10),
                        )
                        .await
                        .map_err(ServiceError::infrastructure)?;
                }
            }
            Ok(())
        })
    }
}
impl chapchoo_service::ConversationStopProcessor for ConversationControlProcessor {
    fn stop(
        &self,
        stop: chapchoo_service::AcceptedConversationStop,
    ) -> chapchoo_service::ConversationStopFuture {
        let processor = self.clone();
        Box::pin(async move {
            if !processor.admission.load(Ordering::Acquire) {
                return Ok(());
            }
            let actor = stop.admission();
            let command = wire::StopCommand {
                conversation_id: stop.receipt.conversation_id.clone(),
                operation_id: stop.receipt.id.clone(),
                target: Some(wire::WorkTarget {
                    source: Some(wire::NativeTarget {
                        snapshot_id: stop.receipt.target.source.snapshot.as_str().into(),
                        native_session_id: stop
                            .receipt
                            .target
                            .source
                            .native_session
                            .as_str()
                            .into(),
                    }),
                    work_id: stop.receipt.target.work_id.clone(),
                }),
            };
            let operation = control::connector_command::Operation::Stop(command);
            match actor {
                OwnerAdmission::Session(actor) => {
                    let agent = processor
                        .computers
                        .agent(actor, &stop.agent_id, AcceptanceTime::System)
                        .await?;
                    let _ = processor
                        .invoke(actor, &agent, &stop.receipt.execution_id, operation)
                        .await?;
                }
                OwnerAdmission::Local(owner) => {
                    let agent = processor
                        .computers
                        .local_agent(owner, &stop.agent_id, AcceptanceTime::System)
                        .await?;
                    let Some(route) = processor
                        .computers
                        .resolve_local_connector_route(&agent.id)
                        .await?
                    else {
                        return Ok(());
                    };
                    let command = connector_command(
                        &agent.computer.id,
                        &agent.computer.current_request_id,
                        &stop.receipt.execution_id,
                        operation,
                    )?;
                    let _ = processor
                        .delivery
                        .local_connector(
                            &agent.id,
                            &route,
                            command,
                            Instant::now() + Duration::from_secs(10),
                        )
                        .await
                        .map_err(ServiceError::infrastructure)?;
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod attachment_coordination_tests {
    use super::*;
    use chapchoo_persistence::{ConversationForwardingGrant, ConversationInputDelivery};
    use control::{ForwardingOutcome, connector_command::Operation};
    use std::future::ready;

    fn grant(execution_id: &str) -> ConversationForwardingAdmission {
        ConversationForwardingAdmission::Granted(ConversationForwardingGrant {
            execution_id: execution_id.into(),
            connector_session_id: "fixture-session".into(),
        })
    }

    #[tokio::test]
    async fn only_new_exact_attachment_grant_dispatches_even_if_ack_is_lost()
    -> Result<(), ServiceError> {
        let deadline = Instant::now() + Duration::from_secs(2);
        let admission = AtomicBool::new(true);
        let mut calls = 0;
        let mut dispatch = |stage_call| {
            calls += 1;
            assert_eq!(stage_call, "original-stage-call");
            ready(Err(ServiceError::infrastructure(
                tonic::Status::unavailable("fixture lost ACK"),
            )))
        };
        let acquire = |result| ready(Ok((result, "original-stage-call")));
        let stale = coordinate_attachment_forwarding(
            "current",
            deadline,
            &admission,
            || true,
            || acquire(grant("obsolete")),
            &mut dispatch,
        )
        .await;
        assert!(matches!(stale, Err(error) if error.reason() == DomainReason::Conflict));
        assert!(
            coordinate_attachment_forwarding(
                "current",
                deadline,
                &admission,
                || true,
                || acquire(grant("current")),
                &mut dispatch,
            )
            .await
            .is_err()
        );
        coordinate_attachment_forwarding(
            "current",
            deadline,
            &admission,
            || true,
            || {
                acquire(ConversationForwardingAdmission::Existing(
                    ConversationInputDelivery::PossibleForwarding,
                ))
            },
            &mut dispatch,
        )
        .await?;
        assert_eq!(calls, 1);
        Ok(())
    }

    #[tokio::test]
    async fn command_ack_or_lost_ack_preserves_claim_until_receipt_observation()
    -> Result<(), ServiceError> {
        let admission = AtomicBool::new(true);
        for reply in [
            Ok(control::ConnectorInvocationResult {
                outcome: ForwardingOutcome::Completed as i32,
                result: Some(control::ConnectorResult {
                    admitted: Some(true),
                    ..Default::default()
                }),
            }),
            Err(tonic::Status::unavailable("fixture lost ACK")),
        ] {
            let observations = std::cell::Cell::new(0);
            let failures = std::cell::Cell::new(0);
            let mut waiting = std::pin::pin!(observe_attachment_attempt(
                reply,
                &admission,
                Instant::now() + Duration::from_secs(5),
                || {
                    failures.set(failures.get() + 1);
                    ready(Ok(()))
                },
                || {
                    let observed = observations.get();
                    observations.set(observed + 1);
                    // The first observation precedes the body read, the second
                    // precedes receipt, and the third sees the consumed input.
                    ready(Ok(observed < 2))
                }
            ));
            std::future::poll_fn(|cx| {
                assert!(waiting.as_mut().poll(cx).is_pending());
                std::task::Poll::Ready(())
            })
            .await;
            assert_eq!(observations.get(), 1);
            waiting.await?;
            assert_eq!(observations.get(), 3);
            assert_eq!(failures.get(), 0);
        }
        Ok(())
    }

    #[tokio::test]
    async fn missing_attachment_receipt_fails_only_the_affected_input() -> Result<(), ServiceError>
    {
        let admission = AtomicBool::new(true);
        let failures = std::cell::Cell::new(0);
        let fail = || {
            failures.set(failures.get() + 1);
            ready(Ok(()))
        };
        for ack in [
            Ok(control::ConnectorInvocationResult {
                outcome: control::CommandOutcome::Completed as i32,
                ..Default::default()
            }),
            Err(tonic::Status::unavailable("fixture lost ACK")),
        ] {
            observe_attachment_attempt(ack, &admission, Instant::now(), fail, || ready(Ok(true)))
                .await?;
        }
        observe_attachment_attempt(
            Err(tonic::Status::unavailable("fixture lost ACK")),
            &admission,
            Instant::now(),
            fail,
            std::future::pending,
        )
        .await?;
        assert_eq!(failures.get(), 3);
        Ok(())
    }

    #[tokio::test]
    async fn stopping_attachment_observation_does_not_reopen_delivery() -> Result<(), ServiceError>
    {
        let admission = AtomicBool::new(true);
        let failures = std::cell::Cell::new(0);
        observe_attachment_attempt(
            Err(tonic::Status::unavailable("fixture lost ACK")),
            &admission,
            Instant::now(),
            || {
                failures.set(failures.get() + 1);
                ready(Ok(()))
            },
            || {
                admission.store(false, Ordering::Release);
                ready(Ok(true))
            },
        )
        .await?;
        assert_eq!(failures.get(), 0);
        Ok(())
    }

    #[tokio::test]
    async fn attachment_forwarding_checks_capability_and_budget_before_acquiring()
    -> Result<(), ServiceError> {
        let now = Instant::now();
        let live = now + Duration::from_secs(2);
        for (capable, open, deadline) in
            [(false, true, live), (true, false, live), (true, true, now)]
        {
            let admission = AtomicBool::new(open);
            let mut acquired = false;
            let mut sent = false;
            coordinate_attachment_forwarding(
                "current",
                deadline,
                &admission,
                || capable,
                || {
                    acquired = true;
                    ready(Ok((grant("current"), ())))
                },
                |()| {
                    sent = true;
                    ready(Ok(()))
                },
            )
            .await?;
            assert!(!acquired && !sent);
        }
        Ok(())
    }

    #[tokio::test]
    async fn attachment_forwarding_does_not_dispatch_if_admission_closes_during_grant()
    -> Result<(), ServiceError> {
        let admission = AtomicBool::new(true);
        let mut acquired = false;
        let mut sent = false;
        let unforwarded = coordinate_attachment_forwarding(
            "current",
            Instant::now() + Duration::from_secs(2),
            &admission,
            || true,
            || {
                acquired = true;
                admission.store(false, Ordering::Release);
                ready(Ok((grant("current"), ())))
            },
            |()| {
                sent = true;
                ready(Ok(()))
            },
        )
        .await?;
        assert_eq!(unforwarded, Some(()));
        assert!(acquired && !sent);
        Ok(())
    }

    #[tokio::test]
    async fn lost_stage_result_is_observed_without_replay() -> Result<(), tonic::Status> {
        let mut sent = None;
        let result = stage_then_observe(
            control::StageInputAttachments::default(),
            Instant::now() + Duration::from_secs(2),
            &AtomicBool::new(true),
            |command, id| {
                std::future::ready(match command {
                    Operation::StageAttachments(_) => {
                        assert!(sent.replace(id).is_none());
                        Ok(control::ConnectorInvocationResult {
                            outcome: ForwardingOutcome::Failed as i32,
                            result: None,
                        })
                    }
                    Operation::ObserveStagedAttachments(observation) => {
                        assert_eq!(sent.as_deref(), Some(observation.stage_call_id.as_str()));
                        assert_ne!(id, observation.stage_call_id);
                        Ok(control::ConnectorInvocationResult {
                            outcome: ForwardingOutcome::Completed as i32,
                            result: Some(control::ConnectorResult {
                                staged_attachments: Some(control::StagedAttachmentSet {
                                    stage_call_id: observation.stage_call_id,
                                    originals_qualified: true,
                                    members: vec![wire::StagedInputAttachment {
                                        attachment_id: "file".into(),
                                        size_bytes: 1,
                                        sha256: vec![0; 32],
                                    }],
                                }),
                                ..Default::default()
                            }),
                        })
                    }
                    _ => Err(tonic::Status::internal("Unexpected command")),
                })
            },
        )
        .await?;
        assert!(result.is_some());
        Ok(())
    }

    #[tokio::test]
    async fn obsolete_route_stops_without_observing_or_replaying() -> Result<(), tonic::Status> {
        let mut calls = 0;
        let result = stage_then_observe(
            control::StageInputAttachments::default(),
            Instant::now() + Duration::from_secs(2),
            &AtomicBool::new(true),
            |command, _| {
                calls += 1;
                assert!(matches!(command, Operation::StageAttachments(_)));
                std::future::ready(Ok(control::ConnectorInvocationResult {
                    outcome: ForwardingOutcome::NotOwner as i32,
                    result: None,
                }))
            },
        )
        .await?;
        assert_eq!(calls, 1);
        assert!(result.is_none());
        Ok(())
    }
}
