use super::*;
use crate::{
    ConversationMessageScope, ConversationService, DomainReason, conversation::tasks::TaskTool,
};
use chapchoo_domain::SendAction;
use serde_json::json;

mod task_catalog;

pub struct ConversationToolBackend {
    conversation: Arc<ConversationService>,
}
redacted!(ConversationToolBackend);
impl ConversationToolBackend {
    pub fn new(conversation: Arc<ConversationService>) -> Self {
        Self { conversation }
    }
    pub fn catalog_definition() -> Result<Vec<u8>, ServiceError> {
        let send = json!({
            "name":"send",
            "description":concat!(
                "Reply in Chat or update Conversation Work. User input opens reply work without a visible plan. ",
                "Use action \"continue\" with the complete ordered tasks array (an empty list clears tasks). ",
                "Supply title when first publishing a plan; omit it on updates to retain the current title. Message is optional. ",
                "Use \"request_input\" with message to ask and wait, or \"finish\" with message to reply and complete work without a plan. ",
                "Supply only action for \"ignore\" to complete work silently. ",
                "When ending work because it failed or was cancelled, complete it the same way: use finish to send a message or ignore to close silently. ",
                "Ordinary model output is not sent."
            ),
            "inputSchema":{
                "type":"object",
                "properties":{
                    "action":{"type":"string","enum":["continue","request_input","finish","ignore"]},
                    "title":{"type":"string","description":"For continue only. Required for the first published plan; optional on updates."},
                    "tasks":{"type":"array","description":"Required for continue only. Full ordered task list.","items":{
                        "type":"object","properties":{
                            "text":{"type":"string"},
                            "status":{"type":"string","enum":["pending","in_progress","completed"]}
                        },"required":["text","status"],"additionalProperties":false
                    }},
                    "message":{"type":"string","description":"Required for request_input and finish, optional for continue. Omit for ignore."}
                },
                "required":["action"],"additionalProperties":false
            },
            "outputSchema":{"type":"object","properties":{"message_id":{"type":"string"}},"additionalProperties":false}
        });
        let mut tools = vec![send];
        tools.extend(task_catalog::definitions());
        serde_json::to_vec(&json!({"tools": tools})).map_err(ServiceError::infrastructure)
    }
}
pub(super) fn action(name: &str, arguments: &[u8]) -> Result<SendAction, ServerToolValidation> {
    if name != "send" {
        return Err(ServerToolValidation::UnknownTool);
    }
    SendAction::from_json(arguments).ok_or(ServerToolValidation::InvalidArguments)
}

pub(super) fn send_result(
    receipt: Option<chapchoo_persistence::ConversationMessageReceipt>,
) -> Result<Vec<u8>, ServiceError> {
    let (text, structured) = match receipt {
        Some(receipt) => ("Message accepted.", json!({"message_id":receipt.id})),
        None => ("Work action accepted.", json!({})),
    };
    serde_json::to_vec(&json!({
        "content":[{"type":"text","text":text}],
        "structuredContent":structured,
        "isError":false
    }))
    .map_err(ServiceError::infrastructure)
}

#[cfg(test)]
mod tests;

impl ServerToolBackend for ConversationToolBackend {
    fn authorize<'a>(&'a self, scope: &'a ServerToolScope) -> ServerToolFuture<'a, ()> {
        Box::pin(async move {
            self.conversation
                .check_tool_scope(
                    &scope.source(),
                    &ConversationMessageScope {
                        agent_id: &scope.agent_id,
                        conversation_id: &scope.conversation_id,
                    },
                )
                .await
        })
    }
    fn catalog(&self) -> Result<Vec<u8>, ServiceError> {
        Self::catalog_definition()
    }
    fn supports_voice_hangup(&self) -> bool {
        true
    }
    fn validate(&self, name: &str, arguments: &[u8]) -> Result<(), ServerToolValidation> {
        if name == "hang_up" {
            return validate_hangup(arguments);
        }
        match name {
            "send" => action(name, arguments).map(|_| ()),
            _ => TaskTool::decode(name, arguments).map(|_| ()),
        }
    }
    fn bind_voice<'a>(
        &'a self,
        request: &'a ServerToolRequest,
    ) -> ServerToolFuture<'a, Option<String>> {
        Box::pin(async move {
            if request.name != "hang_up" {
                return Ok(None);
            }
            let launch = request
                .voice_launch_operation_id
                .as_deref()
                .ok_or_else(|| ServiceError::domain(DomainReason::PermissionDenied))?;
            self.conversation
                .bind_voice_hangup(
                    &request.scope.source(),
                    &request.scope.agent_id,
                    &request.scope.conversation_id,
                    launch,
                )
                .await
                .map(Some)
        })
    }
    fn execute_bound<'a>(
        &'a self,
        request: &'a ServerToolRequest,
        voice: Option<&'a str>,
        cancellation: ToolCancellation,
    ) -> ServerToolFuture<'a, Vec<u8>> {
        if request.name != "hang_up" {
            return self.execute(request, cancellation);
        }
        Box::pin(async move {
            let call =
                voice.ok_or_else(|| ServiceError::domain(DomainReason::InvalidTransition))?;
            let launch = request
                .voice_launch_operation_id
                .as_deref()
                .ok_or_else(|| ServiceError::domain(DomainReason::PermissionDenied))?;
            self.conversation
                .retire_bound_voice_call(
                    &request.scope.source(),
                    &request.scope.agent_id,
                    &request.scope.conversation_id,
                    call,
                    launch,
                )
                .await?;
            serde_json::to_vec(&json!({
                "content":[{"type":"text","text":"Voice call ended."}],
                "isError":false
            }))
            .map_err(ServiceError::infrastructure)
        })
    }
    fn execute<'a>(
        &'a self,
        request: &'a ServerToolRequest,
        _cancellation: ToolCancellation,
    ) -> ServerToolFuture<'a, Vec<u8>> {
        Box::pin(async move {
            let scope = ConversationMessageScope {
                agent_id: &request.scope.agent_id,
                conversation_id: &request.scope.conversation_id,
            };
            if request.name != "send" {
                let tool = TaskTool::decode(&request.name, &request.arguments)
                    .map_err(|_| ServiceError::domain(DomainReason::InvalidInput))?;
                return self
                    .conversation
                    .execute_task_tool(&request.scope.source(), &scope, tool)
                    .await;
            }
            let action = action(&request.name, &request.arguments)
                .map_err(|_| ServiceError::domain(DomainReason::InvalidInput))?;
            // No recall promise: once dispatch wins, finish the database write.
            let receipt = self
                .conversation
                .send_work(&request.scope.source(), &scope, &action)
                .await?;
            send_result(receipt)
        })
    }
}

fn validate_hangup(arguments: &[u8]) -> Result<(), ServerToolValidation> {
    let parsed = serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(arguments)
        .map_err(|_| ServerToolValidation::InvalidArguments)?;
    if !parsed.is_empty() {
        return Err(ServerToolValidation::InvalidArguments);
    }
    Ok(())
}
