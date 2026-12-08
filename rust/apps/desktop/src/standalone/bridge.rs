use super::{DesktopError, DesktopResult, Host, background::DesktopState, commands::*};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

macro_rules! operations {
    ($($operation:ident => $method:ident ($($name:ident: $ty:ty),*)),+ $(,)?) => {
        #[derive(Deserialize, Serialize)]
        #[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
        pub(super) enum Request {
            $($operation { $($name: $ty),* }),+
        }

        impl Request {
            pub async fn dispatch(self, host: &Host) -> DesktopResult<Value> {
                host.check()?;
                match self {
                    $(Self::$operation { $($name),* } => {
                        let result = $method(host, $($name),*).await?;
                        serde_json::to_value(result).map_err(|_| DesktopError::Unavailable)
                    }),+
                }
            }
        }

        pub(super) mod commands_to_worker {
            use super::*;

            $(
                #[tauri::command]
                pub(in super::super) async fn $method(
                    state: State<'_, DesktopState>,
                    $($name: $ty),*
                ) -> DesktopResult<Value> {
                    state.call(Request::$operation { $($name),* }).await
                }
            )+
        }
    };
}

operations! {
    Start => desktop_start(),
    Agents => desktop_agents(after: Option<String>),
    Connections => desktop_connections(after: Option<String>),
    RegisterKey => desktop_register_key(request_id: String, name: String, key: String),
    StartDevice => desktop_start_device(request_id: String, name: String),
    PollDevice => desktop_poll_device(attempt_id: String),
    CancelDevice => desktop_cancel_device(attempt_id: String, request_id: String),
    OpenDevice => desktop_open_device(),
    Profiles => desktop_profiles(after: Option<String>),
    CreateAgent => desktop_create_agent(draft: AgentDraft),
    CodexSource => desktop_codex_source(source: CodexSource),
    Conversation => desktop_conversation(agent_id: String, before: Option<i64>, request_id: Option<String>),
    ReadMessage => desktop_read_message(agent_id: String, conversation_id: String, message_id: String, offset: u32),
    Send => desktop_send(draft: MessageDraft),
    Retry => desktop_retry(draft: RetryDraft),
    Resume => desktop_resume(agent_id: String, conversation_id: String, request_id: String, input_id: String),
    Stop => desktop_stop(draft: StopDraft),
    Answer => desktop_answer(draft: ApprovalDraft),
}
