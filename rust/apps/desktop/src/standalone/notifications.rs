use super::{DesktopError, DesktopResult, DesktopState};
use chapchoo_protocol::conversations::{self as wire, conversations_server::Conversations};
use prost::Message;
use serde::Deserialize;
use tauri::{State, WebviewWindow};
use tonic::{Code, Request, Status};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum NotificationOperation {
    ReadNotificationState,
    AdvanceReadPosition,
    SetAgentMute,
}

fn error(status: Status) -> DesktopError {
    match status.code() {
        Code::InvalidArgument => DesktopError::InvalidInput,
        Code::NotFound => DesktopError::NotFound,
        Code::Aborted => DesktopError::Conflict,
        _ => DesktopError::Unavailable,
    }
}

#[tauri::command]
pub(super) async fn desktop_local_notification_state(
    state: State<'_, DesktopState>,
    operation: NotificationOperation,
    payload: Vec<u8>,
) -> DesktopResult<Vec<u8>> {
    if payload.len() > 64 * 1024 {
        return Err(DesktopError::InvalidInput);
    }
    let api = state.host().await?.client_conversations().map_err(error)?;
    macro_rules! call {
        ($method:ident, $message:ty) => {{
            let request =
                <$message>::decode(payload.as_slice()).map_err(|_| DesktopError::InvalidInput)?;
            let response = api.$method(Request::new(request)).await.map_err(error)?;
            Ok(response.into_inner().encode_to_vec())
        }};
    }
    match operation {
        NotificationOperation::ReadNotificationState => {
            call!(read_notification_state, wire::NotificationStateRequest)
        }
        NotificationOperation::AdvanceReadPosition => {
            call!(advance_read_position, wire::AdvanceReadPositionRequest)
        }
        NotificationOperation::SetAgentMute => call!(set_agent_mute, wire::SetAgentMuteRequest),
    }
}

#[tauri::command]
pub(super) fn desktop_notification_badge(
    window: WebviewWindow,
    count: String,
) -> DesktopResult<()> {
    let count = count
        .parse::<u64>()
        .map_err(|_| DesktopError::InvalidInput)?;
    let label = (count > 0).then(|| count.to_string());
    window
        .set_badge_label(label)
        .map_err(|_| DesktopError::Unavailable)
}
