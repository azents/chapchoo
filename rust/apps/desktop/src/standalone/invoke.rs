use super::{
    DesktopResult, DesktopState,
    commands::{self, *},
};
use tauri::State;

macro_rules! native_commands {
    ($($command:ident($($parameter:ident: $ty:ty),*) -> $result:ty),+ $(,)?) => {
        $(
            #[tauri::command]
            pub(super) async fn $command(
                state: State<'_, DesktopState>,
                $($parameter: $ty),*
            ) -> DesktopResult<$result> {
                let host = state.host().await?;
                commands::$command(&host, $($parameter),*).await
            }
        )+
    };
}

native_commands! {
    desktop_start() -> DesktopStartup,
    desktop_agents(after: Option<String>) -> Vec<Agent>,
    desktop_connections(after: Option<String>) -> Vec<ModelConnection>,
    desktop_register_key(request_id: String, name: String, key: String) -> ModelConnection,
    desktop_start_device(request_id: String, name: String) -> DeviceProgress,
    desktop_poll_device(attempt_id: String) -> DeviceProgress,
    desktop_cancel_device(attempt_id: String, request_id: String) -> DeviceProgress,
    desktop_open_device() -> (),
    desktop_profiles(after: Option<String>) -> Vec<Profile>,
    desktop_create_agent(draft: AgentDraft) -> Agent,
    desktop_codex_source(source: CodexSource) -> (),
    desktop_conversation(agent_id: String, before: Option<i64>, request_id: Option<String>) -> Option<DesktopConversation>,
    desktop_read_message(agent_id: String, conversation_id: String, message_id: String, offset: u32) -> MessageChunk,
    desktop_send(draft: MessageDraft) -> InputAcceptance,
    desktop_retry(draft: RetryDraft) -> InputAcceptance,
    desktop_resume(agent_id: String, conversation_id: String, request_id: String, input_id: String) -> (),
    desktop_stop(draft: StopDraft) -> (),
    desktop_answer(draft: ApprovalDraft) -> String,
}
