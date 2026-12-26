//! Owner-scoped reads and explicit task lifecycle commands.

use super::*;
use crate::{AgentTask, AgentTaskCommand, AgentTaskPage, AgentTaskReceipt};
use chapchoo_domain::ConversationSource;
use chapchoo_persistence::{
    ConversationDeliveryTarget, ConversationRequestKind, OwnerAdmission, StoreError,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskOwnerAttention {
    Approval,
    Connection,
}

impl ComputersService {
    pub async fn agent_tasks<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        before: Option<&str>,
        limit: i64,
        clock: AcceptanceTime,
    ) -> Result<AgentTaskPage, ServiceError> {
        Ok(self
            .store
            .agent_tasks(actor, agent_id, before, limit, clock.now()?)
            .await?)
    }

    pub async fn agent_task_attention<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        clock: AcceptanceTime,
    ) -> Result<Option<TaskOwnerAttention>, ServiceError> {
        let actor = actor.into();
        let now = clock.now()?;
        let waiting = self
            .store
            .agent_tasks_waiting_for_connection(actor, agent_id, now)
            .await?;
        if waiting {
            return Ok(Some(TaskOwnerAttention::Connection));
        }
        let Some(conversation) = self
            .store
            .current_conversation(actor, agent_id, now)
            .await?
        else {
            return Ok(None);
        };
        let (ConversationSource::Ready { snapshot, .. }, Some(native_session)) =
            (conversation.source, conversation.native_session_id)
        else {
            return Ok(None);
        };
        let target = ConversationDeliveryTarget {
            snapshot,
            native_session,
        };
        match self
            .store
            .conversation_live_requests(actor, agent_id, &conversation.id, &target, now)
            .await
        {
            Ok(requests) => Ok(requests
                .iter()
                .any(|request| {
                    request.kind == ConversationRequestKind::Permission
                        && request.answer_request_id.is_none()
                })
                .then_some(TaskOwnerAttention::Approval)),
            Err(StoreError::NotFound | StoreError::InvalidTransition | StoreError::Conflict) => {
                Ok(None)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn agent_task<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        task_id: &str,
        clock: AcceptanceTime,
    ) -> Result<AgentTask, ServiceError> {
        Ok(self
            .store
            .agent_task(actor, agent_id, task_id, clock.now()?)
            .await?)
    }

    pub async fn agent_task_activity<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &crate::TaskOwnerScope<'_>,
        before: Option<&str>,
        limit: i64,
        clock: AcceptanceTime,
    ) -> Result<crate::TaskActivity, ServiceError> {
        Ok(self
            .store
            .agent_task_activity(actor, scope, before, limit, clock.now()?)
            .await?)
    }

    pub async fn control_task_execution<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        scope: &crate::TaskOwnerScope<'_>,
        request_id: &str,
        action: crate::TaskExecutionAction<'_>,
        clock: AcceptanceTime,
    ) -> Result<String, ServiceError> {
        Ok(self
            .store
            .control_agent_task_execution(actor, scope, request_id, action, clock.now()?)
            .await?)
    }

    pub async fn change_agent_task<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        agent_id: &str,
        request_id: &str,
        command: AgentTaskCommand,
        clock: AcceptanceTime,
    ) -> Result<AgentTaskReceipt, ServiceError> {
        Ok(self
            .store
            .apply_agent_task_command(actor, agent_id, request_id, command, clock.now()?)
            .await?)
    }
}
