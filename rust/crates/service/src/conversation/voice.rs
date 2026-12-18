//! Device admission only. The client cannot nominate an execution or publish speech.
use super::*;
use chapchoo_domain::ComputerKind;
use chapchoo_persistence::{
    DirectoryPolicy, OwnerAdmission, VoiceCallAction, VoiceCallOutcome, VoiceCallScope,
};

#[derive(Debug)]
pub enum CallLeaseAction<'a> {
    Start(&'a str),
    Renew(&'a str),
    End(&'a str),
}

impl ConversationService {
    pub(crate) async fn bind_voice_hangup(
        &self,
        source: &ConnectorSource<'_>,
        agent: &str,
        conversation: &str,
        launch: &str,
    ) -> Result<String, ServiceError> {
        Ok(self
            .store
            .bind_voice_hangup(source, agent, conversation, launch)
            .await?)
    }

    pub(crate) async fn retire_bound_voice_call(
        &self,
        source: &ConnectorSource<'_>,
        agent: &str,
        conversation: &str,
        call: &str,
        launch: &str,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .retire_bound_voice_call(source, agent, conversation, call, launch)
            .await?)
    }

    pub async fn voice_execution_grant(
        &self,
        source: &ConnectorSource<'_>,
        agent: &str,
        conversation: &str,
        call: &str,
        context: chapchoo_persistence::VoiceContextRequest<'_>,
    ) -> Result<chapchoo_persistence::VoiceExecutionGrant, ServiceError> {
        Ok(self
            .store
            .voice_execution_context(source, agent, conversation, call, context)
            .await?)
    }
    pub async fn call_lease(
        &self,
        actor: OwnerAdmission<'_>,
        scope: VoiceCallScope<'_>,
        action: CallLeaseAction<'_>,
        now: i64,
    ) -> Result<VoiceCallOutcome, ServiceError> {
        let route;
        let store_action = match action {
            CallLeaseAction::End(call) => VoiceCallAction::End { call },
            CallLeaseAction::Start(_) | CallLeaseAction::Renew(_) => {
                let agent = match actor {
                    OwnerAdmission::Session(token) => {
                        self.store.agent(token, scope.agent_id, now).await?
                    }
                    OwnerAdmission::Local(owner) => {
                        self.store.local_agent(owner, scope.agent_id, now).await?
                    }
                };
                route = match agent.computer.kind {
                    ComputerKind::Cloud => {
                        self.store
                            .resolve_connector_route(&agent.computer.id)
                            .await?
                    }
                    ComputerKind::Local => {
                        self.store.resolve_local_connector_route(&agent.id).await?
                    }
                }
                .ok_or_else(|| ServiceError::domain(DomainReason::InvalidTransition))?;
                if let CallLeaseAction::Start(attempt) = action {
                    VoiceCallAction::Start {
                        attempt,
                        route: &route,
                    }
                } else if let CallLeaseAction::Renew(call) = action {
                    VoiceCallAction::Renew {
                        call,
                        route: &route,
                    }
                } else {
                    return Err(ServiceError::domain(DomainReason::InvalidInput));
                }
            }
        };
        Ok(self
            .store
            .voice_call(actor, scope, store_action, DirectoryPolicy::default())
            .await?)
    }
}
