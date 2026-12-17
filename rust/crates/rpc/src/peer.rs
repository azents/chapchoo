//! Restricted-network peer boundary. Never register this on the component listener.
use crate::{ComponentConnectionServices, status::status};
use chapchoo_protocol::control as wire;
use chapchoo_service::{
    AcceptanceTime, BearerSecret, ComputerRequest, ComputersService, DeliverySnapshot,
    ManagedResource, ResolvedRoute, SecretDigest,
};
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;
use tonic::{Request, Response, Status};

const MAX_BUDGET: Duration = Duration::from_secs(10);
#[derive(Debug, Clone)]
pub struct PeerServices {
    service: Arc<ComputersService>,
    streams: ComponentConnectionServices,
    pending: Arc<tokio::sync::Semaphore>,
}
impl PeerServices {
    pub fn new(service: Arc<ComputersService>, streams: ComponentConnectionServices) -> Self {
        Self {
            service,
            streams,
            pending: Arc::new(tokio::sync::Semaphore::new(256)),
        }
    }
    pub fn server(&self) -> wire::peer_relay_server::PeerRelayServer<Self> {
        wire::peer_relay_server::PeerRelayServer::new(self.clone())
            .max_decoding_message_size(64 * 1024)
            .max_encoding_message_size(64 * 1024)
    }
    async fn authorize(
        &self,
        authority: Option<&wire::PeerAuthority>,
        context: &wire::ComputerContext,
    ) -> Result<DeliverySnapshot, Status> {
        let authority = authority
            .and_then(|a| a.context.as_ref())
            .ok_or_else(|| Status::permission_denied("Peer authority is required"))?;
        let actor = match authority {
            wire::peer_authority::Context::User(user) => Some(session_actor(user)?),
            wire::peer_authority::Context::Reconciliation(reconciliation) => {
                if reconciliation.computer.as_ref() != Some(context) {
                    return Err(Status::permission_denied(
                        "Reconciliation context does not match",
                    ));
                }
                None
            }
            wire::peer_authority::Context::QueuedInput(_) => {
                return Err(Status::permission_denied(
                    "Queued input authority requires its exact Connector Setup or Input",
                ));
            }
        };
        let snapshot = self
            .service
            .delivery_snapshot(
                actor.as_ref(),
                scope(context),
                (!context.execution_id.is_empty()).then_some(context.execution_id.as_str()),
            )
            .await
            .map_err(status)?;
        if let wire::peer_authority::Context::Reconciliation(reconciliation) = authority {
            let expected = reconciliation
                .owner
                .as_ref()
                .ok_or_else(|| Status::permission_denied("Reconciliation owner is required"))?;
            // Connector ownership takes precedence. The Provider's owner is the
            // management authority only while no eligible Connector exists.
            let route = match self
                .service
                .resolve_connector_route(&context.computer_id)
                .await
                .map_err(status)?
            {
                Some(route) => Some(route),
                None => self
                    .service
                    .resolve_provider_route(&snapshot.computer.provider_id)
                    .await
                    .map_err(status)?,
            }
            .ok_or_else(|| Status::unavailable("Reconciliation owner is unavailable"))?;
            if route.component.control_id != expected.instance_id
                || route.component.connection_id != expected.connection_id
            {
                return Err(Status::permission_denied(
                    "Reconciliation owner is no longer current",
                ));
            }
        }
        Ok(snapshot)
    }
    async fn provider(
        &self,
        invocation: wire::ProviderInvocation,
        deadline: Instant,
    ) -> Result<wire::ProviderInvocationResult, Status> {
        let command = invocation
            .command
            .ok_or_else(|| Status::invalid_argument("Provider command is required"))?;
        let context = command
            .computer
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Computer context is required"))?;
        validate_call(command.identity.as_ref(), context)?;
        let snapshot = self
            .authorize(invocation.authority.as_ref(), context)
            .await?;
        if snapshot.computer.provider_id != invocation.provider_id {
            return Err(Status::permission_denied("Provider target does not match"));
        }
        validate_provider(&command, &snapshot)?;
        validate_bootstrap(&self.service, &command).await?;
        let owner = invocation
            .owner
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Expected owner is required"))?;
        self.streams
            .invoke_provider(&invocation.provider_id, owner, command, deadline)
            .await
    }
    async fn connector(
        &self,
        invocation: wire::ConnectorInvocation,
        deadline: Instant,
    ) -> Result<wire::ConnectorInvocationResult, Status> {
        let mut command = invocation
            .command
            .ok_or_else(|| Status::invalid_argument("Connector command is required"))?;
        let context = command
            .computer
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Computer context is required"))?;
        validate_call(command.identity.as_ref(), context)?;
        if invocation.computer_id != context.computer_id
            || context.execution_id.is_empty()
            || command.operation.is_none()
        {
            return Err(Status::failed_precondition(
                "Connector command does not match current execution",
            ));
        }
        let owner = invocation
            .owner
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Expected owner is required"))?;
        let queued = invocation
            .authority
            .as_ref()
            .and_then(|authority| authority.context.as_ref());
        if let Some(agent) = &invocation.local_agent_id {
            let route = self
                .service
                .resolve_local_connector_route(agent)
                .await
                .map_err(status)?;
            let Some(route) = route.filter(|route| matches_connector_owner(route, owner, &command))
            else {
                return Ok(wire::ConnectorInvocationResult {
                    outcome: wire::ForwardingOutcome::NotOwner as i32,
                    result: None,
                });
            };
            self.authorize_local_connector(agent, queued, &command, &route, owner)
                .await?;
        } else if !self
            .authorize_cloud_connector(
                &invocation.computer_id,
                owner,
                queued,
                &command,
                invocation.authority.as_ref(),
            )
            .await?
        {
            return Ok(wire::ConnectorInvocationResult {
                outcome: wire::ForwardingOutcome::NotOwner as i32,
                result: None,
            });
        }
        let voice = match command.operation.as_ref() {
            Some(wire::connector_command::Operation::VoiceOffer(v)) => {
                if v.sdp.is_empty() || v.sdp.len() > 48 * 1024 {
                    return Err(Status::invalid_argument("Invalid call offer"));
                }
                Some((&v.agent_id, &v.conversation_id, &v.tab_id, &v.call_id))
            }
            Some(wire::connector_command::Operation::CallCaptions(v)) => {
                Some((&v.agent_id, &v.conversation_id, &v.tab_id, &v.call_id))
            }
            _ => None,
        };
        if let Some((agent_id, conversation_id, tab_id, call_id)) = voice {
            let Some(wire::peer_authority::Context::User(user)) = queued else {
                return Err(Status::permission_denied("Call requires its owner session"));
            };
            if invocation
                .local_agent_id
                .as_ref()
                .is_some_and(|agent| agent != agent_id)
            {
                return Err(Status::invalid_argument("Invalid call offer"));
            }
            let route = match &invocation.local_agent_id {
                Some(agent) => self.service.resolve_local_connector_route(agent).await,
                None => {
                    self.service
                        .resolve_connector_route(&invocation.computer_id)
                        .await
                }
            }
            .map_err(status)?
            .filter(|r| matches_connector_owner(r, owner, &command))
            .ok_or_else(|| Status::unavailable("Call route changed"))?;
            let admitted_execution = self
                .service
                .check_voice_offer(
                    (&session_actor(user)?).into(),
                    chapchoo_service::VoiceCallScope {
                        agent_id,
                        conversation_id,
                        tab_id,
                    },
                    call_id,
                    &route,
                )
                .await
                .map_err(status)?;
            if admitted_execution != context.execution_id {
                return Err(Status::failed_precondition("Call execution changed"));
            }
        }
        if let Some(wire::connector_command::Operation::ReadSharedOriginal(read)) =
            command.operation.as_mut()
        {
            let Some(wire::peer_authority::Context::User(user)) = queued else {
                return Err(Status::permission_denied(
                    "Original read requires its user session",
                ));
            };
            if read.location.is_some() {
                return Err(Status::invalid_argument(
                    "Original location is resolved by the peer",
                ));
            }
            let actor = session_actor(user)?;
            let scope = crate::attachment_original::scope(
                read.scope
                    .as_ref()
                    .ok_or_else(|| Status::invalid_argument("Original read scope is required"))?,
            )?;
            if invocation
                .local_agent_id
                .as_ref()
                .is_some_and(|agent| agent != scope.conversation.agent_id)
            {
                return Err(Status::permission_denied("Original Agent does not match"));
            }
            let original = self
                .service
                .chat_original(&actor, &scope)
                .await
                .map_err(status)?;
            if original.computer_id != context.computer_id
                || original.request_id != context.request_id
                || original.execution_id.as_deref() != Some(&context.execution_id)
            {
                return Err(Status::unavailable("Original execution changed"));
            }
            read.location = Some(
                wire::OriginalLocation {
                    path: original.original_path,
                    identity_kind: original.identity_kind,
                    volume_identity: original.volume_identity,
                    file_identity: original.file_identity,
                    mac_reference: None,
                }
                .encode_location(),
            );
        }
        match &invocation.local_agent_id {
            Some(agent) => {
                self.streams
                    .invoke_local_connector(agent, owner, command, deadline)
                    .await
            }
            None => {
                self.streams
                    .invoke_connector(&invocation.computer_id, owner, command, deadline)
                    .await
            }
        }
    }

    async fn authorize_local_connector(
        &self,
        agent: &str,
        authority: Option<&wire::peer_authority::Context>,
        command: &wire::ConnectorCommand,
        route: &ResolvedRoute,
        owner: &wire::ExpectedOwner,
    ) -> Result<(), Status> {
        use wire::{connector_command::Operation, peer_authority::Context};
        let computer = command
            .computer
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Computer context is required"))?;
        match (authority, &command.operation) {
            (Some(Context::QueuedInput(reference)), _) if reference.agent_id == agent => {
                authorize_queued_command(
                    &self.service,
                    &queued_authority(reference),
                    command,
                    Some(route),
                    Some(route),
                )
                .await?;
            }
            (Some(Context::Reconciliation(reference)), Some(Operation::Setup(setup)))
                if setup.agent_id == agent
                    && reference.computer.as_ref() == Some(computer)
                    && reference.owner.as_ref() == Some(owner) => {}
            (Some(Context::User(user)), Some(operation))
                if matches!(
                    operation,
                    Operation::Stop(_) | Operation::ReadSharedOriginal(_)
                ) || matches!(operation, Operation::Answer(answer) if answer.agent_id == agent)
                    || matches!(operation, Operation::VoiceOffer(offer) if offer.agent_id == agent)
                    || matches!(operation, Operation::CallCaptions(read) if read.agent_id == agent) =>
            {
                let summary = self
                    .service
                    .agent(&session_actor(user)?, agent, AcceptanceTime::System)
                    .await
                    .map_err(status)?;
                if summary.computer.kind != chapchoo_domain::ComputerKind::Local
                    || summary.computer.id != computer.computer_id
                    || summary.computer.current_request_id != computer.request_id
                {
                    return Err(Status::permission_denied(
                        "Local Agent scope does not match",
                    ));
                }
            }
            _ => {
                return Err(Status::permission_denied(
                    "Local Connector authority does not match",
                ));
            }
        }
        Ok(())
    }

    async fn authorize_cloud_connector(
        &self,
        computer_id: &str,
        owner: &wire::ExpectedOwner,
        queued: Option<&wire::peer_authority::Context>,
        command: &wire::ConnectorCommand,
        authority: Option<&wire::PeerAuthority>,
    ) -> Result<bool, Status> {
        let context = command
            .computer
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Computer context is required"))?;
        let attachment_route = if matches!(
            command.operation,
            Some(wire::connector_command::Operation::ForwardStagedAttachments(_))
        ) {
            if !matches!(queued, Some(wire::peer_authority::Context::QueuedInput(_))) {
                return Err(Status::permission_denied(
                    "Attachment forwarding requires its queued claim",
                ));
            }
            let route = self
                .service
                .resolve_connector_route(computer_id)
                .await
                .map_err(status)?;
            let Some(route) = route.filter(|route| matches_connector_owner(route, owner, command))
            else {
                return Ok(false);
            };
            Some(route)
        } else {
            None
        };
        let snapshot = match queued {
            Some(wire::peer_authority::Context::QueuedInput(authority)) => {
                self.authorize_queued(authority, command, attachment_route.as_ref())
                    .await?
            }
            _ if matches!(
                command.operation,
                Some(
                    wire::connector_command::Operation::StageAttachments(_)
                        | wire::connector_command::Operation::ObserveStagedAttachments(_)
                )
            ) =>
            {
                return Err(Status::permission_denied(
                    "Attachment staging requires queued input authority",
                ));
            }
            _ => self.authorize(authority, context).await?,
        };
        if snapshot.computer.current_execution_id.as_deref() != Some(context.execution_id.as_str())
            || snapshot
                .execution
                .as_ref()
                .is_none_or(|execution| execution.retired_at.is_some())
        {
            return Err(Status::failed_precondition(
                "Connector command does not match current execution",
            ));
        }
        Ok(true)
    }
    async fn authorize_queued(
        &self,
        reference: &wire::QueuedInputAuthority,
        command: &wire::ConnectorCommand,
        attachment_route: Option<&chapchoo_service::ResolvedRoute>,
    ) -> Result<DeliverySnapshot, Status> {
        authorize_queued_command(
            &self.service,
            &queued_authority(reference),
            command,
            attachment_route,
            None,
        )
        .await?
        .ok_or_else(|| Status::internal("Cloud delivery snapshot is missing"))
    }
}

fn session_actor(user: &wire::UserAuthority) -> Result<SecretDigest, Status> {
    Ok(SecretDigest::from_bytes(
        user.session_credential_digest
            .as_slice()
            .try_into()
            .map_err(|_| Status::unauthenticated("Session context is invalid"))?,
    ))
}

fn queued_authority(
    reference: &wire::QueuedInputAuthority,
) -> chapchoo_service::ConversationInputAuthority {
    chapchoo_service::ConversationInputAuthority {
        agent_id: reference.agent_id.clone(),
        conversation_id: reference.conversation_id.clone(),
        input_id: reference.input_id.clone(),
        claim_id: reference.claim_id.clone(),
    }
}

fn matches_connector_owner(
    route: &ResolvedRoute,
    owner: &wire::ExpectedOwner,
    command: &wire::ConnectorCommand,
) -> bool {
    route.component.control_id == owner.instance_id
        && route.component.connection_id == owner.connection_id
        && command
            .identity
            .as_ref()
            .is_some_and(|identity| identity.connection_id == owner.connection_id)
}

pub(crate) async fn authorize_queued_command(
    service: &ComputersService,
    authority: &chapchoo_service::ConversationInputAuthority,
    command: &wire::ConnectorCommand,
    attachment_route: Option<&chapchoo_service::ResolvedRoute>,
    local_route: Option<&chapchoo_service::ResolvedRoute>,
) -> Result<Option<DeliverySnapshot>, Status> {
    use chapchoo_protocol::conversations::setup_command::Context;
    use chapchoo_service::{
        ConversationInputPreparation, ConversationOperationForwarding, QueuedConversationCommand,
        QueuedSetupContext,
    };
    let context = command
        .computer
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Computer context is required"))?;
    let (supply, target);
    use wire::connector_command::Operation;
    let operation = command.operation.as_ref();
    let staging = match operation {
        Some(Operation::ObserveStagedAttachments(observe)) => {
            if observe.stage_call_id.is_empty() || observe.stage_call_id.len() > 128 {
                return Err(Status::invalid_argument("Staging call identity is invalid"));
            }
            Some(
                observe
                    .stage
                    .as_ref()
                    .ok_or_else(|| Status::invalid_argument("Staging scope is required"))?,
            )
        }
        Some(Operation::StageAttachments(stage)) => Some(stage),
        Some(Operation::ForwardStagedAttachments(forward)) => Some(
            forward
                .stage
                .as_ref()
                .ok_or_else(|| Status::invalid_argument("Staging scope is required"))?,
        ),
        _ => None,
    };
    let queued = match (operation, staging) {
        (Some(Operation::Setup(setup)), _) => {
            supply = crate::conversations::supply(setup.supply.clone())?;
            let context = match setup.context.as_ref() {
                Some(Context::Initial(initial)) => QueuedSetupContext::Initial {
                    allow_fresh: initial.allow_fresh,
                    require_retained_source: initial.require_retained_source,
                },
                Some(Context::Existing(native)) => {
                    target = queued_target(Some(native))?;
                    QueuedSetupContext::Existing(&target)
                }
                None => return Err(Status::invalid_argument("Setup context is required")),
            };
            QueuedConversationCommand::Setup {
                draft: ConversationInputPreparation {
                    agent_id: &setup.agent_id,
                    conversation_id: &setup.conversation_id,
                    operation_id: &setup.operation_id,
                },
                supply: &supply,
                context,
            }
        }
        (Some(Operation::Input(input)), _) => {
            target = queued_target(input.target.as_ref())?;
            QueuedConversationCommand::Input(ConversationOperationForwarding {
                agent_id: &input.agent_id,
                conversation_id: &input.conversation_id,
                operation_id: &input.operation_id,
                target: &target,
            })
        }
        (_, Some(stage)) => {
            if stage.claim_id.is_empty() || stage.claim_id != authority.claim_id {
                return Err(Status::permission_denied(
                    "Attachment staging claim does not match",
                ));
            }
            let input = stage
                .input
                .as_ref()
                .ok_or_else(|| Status::invalid_argument("Attachment input is required"))?;
            target = queued_target(input.target.as_ref())?;
            let draft = ConversationOperationForwarding {
                agent_id: &input.agent_id,
                conversation_id: &input.conversation_id,
                operation_id: &input.operation_id,
                target: &target,
            };
            if let Some(Operation::ForwardStagedAttachments(forward)) = operation {
                QueuedConversationCommand::ForwardAttachments {
                    draft,
                    stage_call_id: &forward.stage_call_id,
                    route: attachment_route.ok_or_else(|| {
                        Status::permission_denied("Exact attachment route required")
                    })?,
                }
            } else {
                QueuedConversationCommand::StageAttachments(draft)
            }
        }
        _ => {
            return Err(Status::permission_denied(
                "Queued input authority requires its exact Connector operation",
            ));
        }
    };
    if let Some(route) = local_route {
        service
            .verify_queued_local_connector_delivery(
                authority,
                scope(context),
                &context.execution_id,
                &queued,
                route,
            )
            .await
            .map_err(status)?;
        return Ok(None);
    }
    service
        .queued_connector_delivery_snapshot(
            authority,
            scope(context),
            &context.execution_id,
            &queued,
        )
        .await
        .map(Some)
        .map_err(status)
}

fn queued_target(
    target: Option<&chapchoo_protocol::conversations::NativeTarget>,
) -> Result<chapchoo_service::ConversationDeliveryTarget, Status> {
    let target = target.ok_or_else(|| Status::invalid_argument("Native target is required"))?;
    Ok(chapchoo_service::ConversationDeliveryTarget {
        snapshot: chapchoo_domain::SnapshotId::parse(target.snapshot_id.clone())
            .map_err(|_| Status::invalid_argument("Snapshot is invalid"))?,
        native_session: chapchoo_domain::NativeConversationId::parse(
            target.native_session_id.clone(),
        )
        .map_err(|_| Status::invalid_argument("Native conversation is invalid"))?,
    })
}
pub(crate) async fn validate_bootstrap(
    service: &ComputersService,
    command: &wire::ProviderCommand,
) -> Result<(), Status> {
    if let Some(wire::provider_command::Operation::Prepare(prepare)) = &command.operation {
        let context = command
            .computer
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Computer context is required"))?;
        let key = BearerSecret::parse(prepare.connector_initial_key.clone())
            .map_err(|_| Status::invalid_argument("Bootstrap key is invalid"))?;
        service
            .verify_delivery_bootstrap(
                scope(context),
                &context.execution_id,
                &prepare.connector_session_id,
                &key.digest(),
            )
            .await
            .map_err(status)?;
    }
    Ok(())
}
pub(crate) fn scope(context: &wire::ComputerContext) -> ComputerRequest<'_> {
    ComputerRequest {
        computer_id: &context.computer_id,
        request_id: &context.request_id,
    }
}
pub(crate) fn validate_call(
    identity: Option<&wire::CallIdentity>,
    context: &wire::ComputerContext,
) -> Result<(), Status> {
    let identity = identity.ok_or_else(|| Status::invalid_argument("Call identity is required"))?;
    if identity.request_id != context.request_id
        || identity.call_id.is_empty()
        || identity.call_id.len() > 128
        || identity.connection_id.is_empty()
    {
        return Err(Status::invalid_argument("Call identity does not match"));
    }
    Ok(())
}
fn resource_matches(resource: &wire::ManagedResource, saved: &ManagedResource) -> bool {
    crate::native_resources::decode(resource).is_ok_and(|decoded| {
        saved.absence_confirmed_at.is_some() == decoded.absence_confirmed
            && saved.allocation() == &decoded.allocation
            && saved.native() == &decoded.native
            && saved.identity() == decoded.identity.as_ref()
            && saved.execution_id == decoded.execution_id
    })
}
pub(crate) fn validate_provider(
    command: &wire::ProviderCommand,
    snapshot: &DeliverySnapshot,
) -> Result<(), Status> {
    let computer = &snapshot.computer;
    let context = command
        .computer
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Computer context is required"))?;
    let invalid = || {
        Status::failed_precondition(
            "Provider command does not match current intent or reserved resources",
        )
    };
    let check = |resources: &[wire::ManagedResource]| -> Result<(), Status> {
        if resources.is_empty() || resources.len() > 32 {
            return Err(invalid());
        }
        for (i, resource) in resources.iter().enumerate() {
            if !snapshot
                .resources
                .iter()
                .any(|saved| resource_matches(resource, saved))
                || resources[..i].contains(resource)
            {
                return Err(invalid());
            }
        }
        Ok(())
    };
    match command.operation.as_ref().ok_or_else(invalid)? {
        wire::provider_command::Operation::Observe(observe) => check(&observe.resources),
        wire::provider_command::Operation::Prepare(prepare) => {
            let execution = snapshot.execution.as_ref().ok_or_else(invalid)?;
            if computer.desired_state != "RUNNING"
                || computer.current_phase != "STARTING"
                || computer.current_execution_id.as_deref() != Some(&context.execution_id)
                || execution.retired_at.is_some()
                || execution.initial_allocation != prepare.initial_allocation
                || (matches!(computer.current_action.as_str(), "STOP" | "RESTART")
                    && computer.expected_old_execution_id.as_deref() == Some(&context.execution_id))
            {
                return Err(invalid());
            }
            let resources = match snapshot.substrate.kind() {
                chapchoo_domain::ProviderKind::Kubernetes if prepare.docker.is_none() => vec![
                    prepare.saved_pvc.clone().ok_or_else(invalid)?,
                    prepare.bootstrap_secret.clone().ok_or_else(invalid)?,
                    prepare.pod.clone().ok_or_else(invalid)?,
                ],
                chapchoo_domain::ProviderKind::Docker
                    if prepare.saved_pvc.is_none()
                        && prepare.bootstrap_secret.is_none()
                        && prepare.pod.is_none() =>
                {
                    let docker = prepare.docker.as_ref().ok_or_else(invalid)?;
                    vec![
                        docker.saved_volume.clone().ok_or_else(invalid)?,
                        docker.container.clone().ok_or_else(invalid)?,
                    ]
                }
                _ => return Err(invalid()),
            };
            let expected = match snapshot.substrate.kind() {
                chapchoo_domain::ProviderKind::Kubernetes => vec![
                    wire::ResourceKind::Pvc,
                    wire::ResourceKind::BootstrapSecret,
                    wire::ResourceKind::Pod,
                ],
                chapchoo_domain::ProviderKind::Docker => vec![
                    wire::ResourceKind::DockerVolume,
                    wire::ResourceKind::DockerContainer,
                ],
            };
            if resources
                .iter()
                .zip(expected)
                .any(|(resource, kind)| resource.kind != kind as i32)
                || resources[0].execution_id.is_some()
                || resources[1..]
                    .iter()
                    .any(|r| r.execution_id.as_deref() != Some(&context.execution_id))
                || (!prepare.initial_allocation
                    && crate::native_resources::decode(&resources[0])?
                        .identity
                        .is_none())
            {
                return Err(invalid());
            }
            check(&resources)
        }
        wire::provider_command::Operation::Retire(retire) => {
            if !matches!(computer.desired_state.as_str(), "STOPPED" | "DELETING")
                && !(computer.desired_state == "RUNNING"
                    && computer.current_phase == "UNCERTAIN"
                    && retire.require_terminal)
                && !((computer.current_action == "RESTART"
                    || (computer.current_action == "STOP"
                        && matches!(computer.current_phase.as_str(), "RETIRING" | "UNCERTAIN")))
                    && computer.expected_old_execution_id.as_deref() == Some(&context.execution_id))
            {
                return Err(invalid());
            }
            let (resource, expected_kind) = match snapshot.substrate.kind() {
                chapchoo_domain::ProviderKind::Kubernetes
                    if retire.docker_container.is_none() && retire.saved_volume.is_none() =>
                {
                    (
                        retire.pod.as_ref().ok_or_else(invalid)?,
                        wire::ResourceKind::Pod,
                    )
                }
                chapchoo_domain::ProviderKind::Docker
                    if retire.pod.is_none() && computer.current_phase == "UNCERTAIN" =>
                {
                    let saved = retire.saved_volume.as_ref().ok_or_else(invalid)?;
                    if saved.kind != wire::ResourceKind::DockerVolume as i32
                        || saved.execution_id.is_some()
                    {
                        return Err(invalid());
                    }
                    check(std::slice::from_ref(saved))?;
                    (
                        retire.docker_container.as_ref().ok_or_else(invalid)?,
                        wire::ResourceKind::DockerContainer,
                    )
                }
                _ => return Err(invalid()),
            };
            if resource.kind != expected_kind as i32
                || resource.execution_id.as_deref() != Some(&context.execution_id)
            {
                return Err(invalid());
            }
            check(std::slice::from_ref(resource))
        }
        wire::provider_command::Operation::Cleanup(cleanup) => {
            if computer.desired_state != "DELETING" {
                return Err(invalid());
            }
            check(&cleanup.resources)
        }
    }
}
fn deadline(remaining: u32) -> Result<Instant, Status> {
    if remaining == 0 {
        return Err(Status::deadline_exceeded("Peer deadline expired"));
    }
    Ok(Instant::now() + Duration::from_millis(u64::from(remaining)).min(MAX_BUDGET))
}
#[tonic::async_trait]
impl wire::peer_relay_server::PeerRelay for PeerServices {
    async fn converge_provider(
        &self,
        request: Request<wire::ProviderConvergence>,
    ) -> Result<Response<wire::ProviderInvocationResult>, Status> {
        let _permit = self
            .pending
            .try_acquire()
            .map_err(|_| Status::resource_exhausted("Peer pending capacity is exhausted"))?;
        let value = request.into_inner();
        let deadline = deadline(value.remaining_ms)?;
        let context = value
            .computer
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Computer context is required"))?;
        if !matches!(
            value.authority.as_ref().and_then(|a| a.context.as_ref()),
            Some(wire::peer_authority::Context::Reconciliation(_))
        ) {
            return Err(Status::permission_denied(
                "Current reconciliation authority is required",
            ));
        }
        let snapshot = self.authorize(value.authority.as_ref(), context).await?;
        if snapshot.computer.provider_id != value.provider_id {
            return Err(Status::permission_denied("Provider target does not match"));
        }
        let owner = value
            .owner
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Expected owner is required"))?;
        tokio::time::timeout_at(
            deadline,
            self.streams
                .converge_provider(&value.provider_id, owner, context, deadline),
        )
        .await
        .map_err(|_| Status::deadline_exceeded("Reconciliation deadline expired"))?
        .map(Response::new)
    }
    async fn invoke_provider(
        &self,
        request: Request<wire::ProviderInvocation>,
    ) -> Result<Response<wire::ProviderInvocationResult>, Status> {
        let _permit = self
            .pending
            .try_acquire()
            .map_err(|_| Status::resource_exhausted("Peer pending capacity is exhausted"))?;
        let invocation = request.into_inner();
        let deadline = deadline(invocation.command.as_ref().map_or(0, |c| c.remaining_ms))?;
        tokio::time::timeout_at(deadline, self.provider(invocation, deadline))
            .await
            .map_err(|_| Status::deadline_exceeded("Peer deadline expired"))?
            .map(Response::new)
    }
    async fn invoke_connector(
        &self,
        request: Request<wire::ConnectorInvocation>,
    ) -> Result<Response<wire::ConnectorInvocationResult>, Status> {
        let _permit = self
            .pending
            .try_acquire()
            .map_err(|_| Status::resource_exhausted("Peer pending capacity is exhausted"))?;
        let invocation = request.into_inner();
        let deadline = deadline(invocation.command.as_ref().map_or(0, |c| c.remaining_ms))?;
        tokio::time::timeout_at(deadline, self.connector(invocation, deadline))
            .await
            .map_err(|_| Status::deadline_exceeded("Peer deadline expired"))?
            .map(Response::new)
    }
}
