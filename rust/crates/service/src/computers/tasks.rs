//! Owner-scoped reads and explicit task lifecycle commands.

use super::*;
use crate::{AgentTask, AgentTaskCommand, AgentTaskPage, AgentTaskReceipt};

impl ComputersService {
    pub async fn agent_tasks(
        &self,
        actor: &SecretDigest,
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

    pub async fn agent_task(
        &self,
        actor: &SecretDigest,
        agent_id: &str,
        task_id: &str,
        clock: AcceptanceTime,
    ) -> Result<AgentTask, ServiceError> {
        Ok(self
            .store
            .agent_task(actor, agent_id, task_id, clock.now()?)
            .await?)
    }

    pub async fn change_agent_task(
        &self,
        actor: &SecretDigest,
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
