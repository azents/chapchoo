//! Message-only reads and receipt writes retain their completed Store boundary.
use super::ConversationService;
use crate::ServiceError;
use chapchoo_domain::SendAction;
use chapchoo_persistence::{
    ConnectorSource, ConversationMessageChunk, ConversationMessageRead, ConversationMessageReceipt,
    ConversationMessageRegion, ConversationMessageScope, ConversationWorkSummary,
    CurrentMessagePage, CurrentMessagePageRequest,
};

impl ConversationService {
    pub async fn message_page_bodies<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        scope: &ConversationMessageScope<'_>,
        page: &ConversationMessageRegion,
        now: i64,
    ) -> Result<Option<Vec<String>>, ServiceError> {
        Ok(self
            .store
            .conversation_message_bodies(actor, scope, &page.messages, now)
            .await?)
    }
    pub async fn check_tool_scope(
        &self,
        source: &ConnectorSource<'_>,
        scope: &ConversationMessageScope<'_>,
    ) -> Result<(), ServiceError> {
        Ok(self
            .store
            .check_conversation_tool_scope(source, scope)
            .await?)
    }

    pub async fn current_message_page<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        request: CurrentMessagePageRequest<'_>,
        now: i64,
    ) -> Result<CurrentMessagePage, ServiceError> {
        Ok(self.store.current_message_page(actor, request, now).await?)
    }

    pub async fn message_chunk<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        read: &ConversationMessageRead<'_>,
        now: i64,
    ) -> Result<ConversationMessageChunk, ServiceError> {
        Ok(self
            .store
            .conversation_message_chunk(actor, read, now)
            .await?)
    }

    pub async fn send_work(
        &self,
        source: &ConnectorSource<'_>,
        scope: &ConversationMessageScope<'_>,
        action: &SendAction,
    ) -> Result<Option<ConversationMessageReceipt>, ServiceError> {
        Ok(self
            .store
            .send_conversation_work(source, scope, action)
            .await?)
    }

    pub async fn work_presentation<'a>(
        &self,
        actor: impl Into<chapchoo_persistence::OwnerAdmission<'a>>,
        scope: &ConversationMessageScope<'_>,
        now: i64,
    ) -> Result<(Option<ConversationWorkSummary>, bool), ServiceError> {
        Ok(self
            .store
            .conversation_work_presentation(actor, scope, now)
            .await?)
    }
}
