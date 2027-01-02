use super::{
    DesktopResult, DesktopState,
    chat::{
        self, ChatHeader, Chunk, MessagePageEvent, MessagePageScope, MessageScope, MessageWindow,
    },
    chat::{
        NativeTarget,
        actions::{self, AnswerDraft, AnswerReceipt, StopDraft as ChatStopDraft, StopReceipt},
        files::{
            self, FilePreviewScope, OriginalScope, OriginalStatus, UploadDraft, UploadSession,
        },
        inputs::{
            self, AttemptKey, AttemptStatus, InputAnchor, InputPage, InputReceipt, InputScope,
            InputState, SendResult,
        },
        records::{
            self, Field, FieldScope, LiveRequest, ReadField, Record, RecordAnchor, RetainedAnswer,
            SourceScope,
        },
        settings::{self, InstructionEvidence, Model, ModelDraft, ModelReceipt},
    },
    commands::{self, *},
};
use tauri::State;

macro_rules! native_commands {
    ($module:ident; $($command:ident($($parameter:ident: $ty:ty),*) -> $result:ty),+ $(,)?) => {
        $(
            #[tauri::command]
            pub(super) async fn $command(
                state: State<'_, DesktopState>,
                $($parameter: $ty),*
            ) -> DesktopResult<$result> {
                let host = state.host().await?;
                $module::$command(&host, $($parameter),*).await
            }
        )+
    };
}

native_commands! {
    commands;
    desktop_start() -> DesktopStartup,
    desktop_agents(after: Option<String>) -> Vec<Agent>,
    desktop_connections(after: Option<String>) -> Vec<ModelConnection>,
    desktop_register_key(request_id: String, name: String, key: String) -> ModelConnection,
    desktop_start_device(request_id: String, name: String) -> DeviceProgress,
    desktop_poll_device(attempt_id: String) -> DeviceProgress,
    desktop_cancel_device(attempt_id: String, request_id: String) -> DeviceProgress,
    desktop_profiles(after: Option<String>) -> Vec<Profile>,
    desktop_create_agent(draft: AgentDraft) -> Agent,
    desktop_update_agent_profile(agent_id: String, draft: ProfileDraft, expected: ProfileDraft) -> Agent,
    desktop_get_system_prompt(agent_id: String) -> String,
    desktop_save_system_prompt(agent_id: String, content: String) -> String,
    desktop_check_agent_handle(candidate: String) -> bool,
    desktop_codex_source(source: CodexSource) -> (),
}

native_commands! {
    chat;
    chat_prepare(agent_id: String) -> (),
    chat_current(agent_id: String) -> ChatHeader,
    chat_messages(scope: MessagePageScope, window: MessageWindow, events: tauri::ipc::Channel<MessagePageEvent>) -> (),
}

native_commands! {
    records;
    chat_records(scope: SourceScope, before: Option<RecordAnchor>) -> Vec<Record>,
    chat_latest_plan(scope: SourceScope) -> Option<Record>,
    chat_fields(scope: FieldScope) -> Vec<Field>,
    chat_read_field(read: ReadField) -> Chunk,
    chat_live_requests(agent_id: String, conversation_id: String, target: NativeTarget) -> Vec<LiveRequest>,
    chat_historical_answer(scope: SourceScope, occurrence_id: String) -> Option<RetainedAnswer>,
}

native_commands! {
    actions;
    chat_answer(draft: AnswerDraft) -> AnswerReceipt,
    chat_answer_result(scope: MessageScope, request_id: String) -> Option<AnswerReceipt>,
    chat_read_answer(scope: SourceScope, operation_id: String, offset: u32) -> Chunk,
    chat_stop(draft: ChatStopDraft) -> StopReceipt,
    chat_stop_result(scope: MessageScope, request_id: String) -> Option<StopReceipt>,
}

native_commands! {
    inputs;
    chat_inputs(scope: InputScope, before: Option<InputAnchor>, known: Vec<String>) -> InputPage,
    chat_read_input(scope: InputScope, request_id: String, offset: u32) -> Chunk,
    chat_delete_input(scope: InputScope, request_id: String, input_id: String) -> (),
    chat_retry_input(draft: RetryDraft) -> InputReceipt,
    chat_input_acceptance(agent_id: String, conversation_id: Option<String>, request_id: String) -> Option<InputReceipt>,
    chat_input_status(scope: MessageScope, request_id: String) -> Option<InputState>,
    chat_read_attempt(key: AttemptKey) -> AttemptStatus,
    chat_close_attempt(key: AttemptKey) -> AttemptStatus,
    chat_resume_input(scope: MessageScope, request_id: String, input_id: String) -> (),
}

native_commands! {
    settings;
    chat_model(agent_id: String) -> Option<Model>,
    chat_save_model(draft: ModelDraft) -> ModelReceipt,
    chat_model_result(agent_id: String, request_id: String) -> Option<ModelReceipt>,
    chat_system_prompt(agent_id: String) -> Option<InstructionEvidence>,
}

native_commands! {
    files;
    chat_begin_upload(draft: UploadDraft) -> UploadSession,
    chat_upload_piece(transfer_id: String, offset: u64, content: Vec<u8>) -> u64,
    chat_finish_upload(transfer_id: String) -> String,
    chat_cancel_upload(transfer_id: String) -> (),
    chat_preview_file(scope: FilePreviewScope) -> tauri::ipc::Response,
    chat_probe_original(scope: OriginalScope) -> OriginalStatus,
    chat_open_original(scope: OriginalScope) -> tauri::ipc::Response,
}

#[tauri::command]
pub(super) async fn chat_send(
    state: State<'_, DesktopState>,
    draft: MessageDraft,
) -> DesktopResult<SendResult> {
    match state.host().await {
        Ok(host) => inputs::chat_send(&host, draft).await,
        Err(error) => Ok(SendResult::Rejected { error }),
    }
}

#[tauri::command]
pub(super) async fn chat_save_original(
    state: State<'_, DesktopState>,
    app: tauri::AppHandle,
    scope: OriginalScope,
) -> DesktopResult<()> {
    let host = state.host().await?;
    files::chat_save_original(&host, app, scope).await
}

#[tauri::command]
pub(super) async fn desktop_open_device() -> DesktopResult<()> {
    commands::desktop_open_device().await
}

#[tauri::command]
pub(super) async fn chat_open_external(url: String) -> DesktopResult<()> {
    settings::chat_open_external(url).await
}

#[tauri::command]
pub(super) async fn desktop_local_github_call(
    state: State<'_, DesktopState>,
    operation: crate::client::github::GitHubOperation,
    payload: Vec<u8>,
) -> Result<Vec<u8>, crate::client::connections::Error> {
    use crate::client::connections::Error;
    let host = state.host().await.map_err(|_| Error::MacUnavailable)?;
    host.check().map_err(|_| Error::MacUnavailable)?;
    crate::client::github::local_call(&host.computers, &host.owner, operation, payload).await
}

#[tauri::command]
pub(super) async fn desktop_local_task_call(
    state: State<'_, DesktopState>,
    operation: crate::client::tasks::TaskOperation,
    payload: Vec<u8>,
) -> Result<Vec<u8>, crate::client::connections::Error> {
    use crate::client::connections::Error;
    let host = state.host().await.map_err(|_| Error::MacUnavailable)?;
    host.check().map_err(|_| Error::MacUnavailable)?;
    crate::client::tasks::local_call(
        &host.computers,
        &host.owner,
        &host.stops,
        operation,
        payload,
    )
    .await
}
