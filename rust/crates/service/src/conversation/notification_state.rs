use super::ConversationService;
use crate::{
    AgentNotificationState, NotificationStateFilter, NotificationStatePage, OwnerAdmission,
    ReadPositionAdvance, ServiceError,
};

impl ConversationService {
    pub async fn notification_state(
        &self,
        actor: OwnerAdmission<'_>,
        filter: NotificationStateFilter<'_>,
        now: i64,
    ) -> Result<NotificationStatePage, ServiceError> {
        Ok(self.store.notification_state(actor, filter, now).await?)
    }

    pub async fn advance_read_position(
        &self,
        actor: OwnerAdmission<'_>,
        request: ReadPositionAdvance<'_>,
        now: i64,
    ) -> Result<AgentNotificationState, ServiceError> {
        Ok(self
            .store
            .advance_read_position(actor, request, now)
            .await?)
    }

    pub async fn set_agent_mute(
        &self,
        actor: OwnerAdmission<'_>,
        agent: &str,
        muted: bool,
        now: i64,
    ) -> Result<AgentNotificationState, ServiceError> {
        Ok(self.store.set_agent_mute(actor, agent, muted, now).await?)
    }
}
