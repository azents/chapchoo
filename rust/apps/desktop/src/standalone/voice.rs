use super::{DesktopError, DesktopResult, DesktopState, execution::Host};
use chapchoo_protocol::conversations::{self as wire, conversations_server::Conversations};
use chapchoo_rpc::ConversationServices;
use prost::Message;
use serde::Deserialize;
use tauri::State;
use tonic::{Request, Status};
use zeroize::Zeroizing;

impl Host {
    pub(crate) fn client_conversations(&self) -> Result<ConversationServices, Status> {
        ConversationServices::new(
            self.conversation.clone(),
            self.input.clone(),
            self.stops.clone(),
            self.answers.clone(),
            self.admission.clone(),
        )
        .require_independent_inputs()
        .with_notifications(chapchoo_service::Notifications::new(self.store.clone()))
        .with_voice_signaling(self.computers.clone(), self.delivery.clone())
        .for_local_connection(self.owner.clone(), self.attachments.is_some())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum VoiceOperation {
    CallLease,
    ExchangeCallOffer,
    ReadCallCaptions,
}

#[tauri::command]
pub(super) async fn desktop_local_voice(
    state: State<'_, DesktopState>,
    operation: VoiceOperation,
    payload: Vec<u8>,
) -> DesktopResult<Vec<u8>> {
    let payload = Zeroizing::new(payload);
    if payload.len() > 64 * 1024 {
        return Err(DesktopError::InvalidInput);
    }
    let api = state
        .host()
        .await?
        .client_conversations()
        .map_err(|_| DesktopError::Unavailable)?;
    macro_rules! call {
        ($method:ident, $message:ty) => {{
            let request =
                <$message>::decode(payload.as_slice()).map_err(|_| DesktopError::InvalidInput)?;
            let response = api
                .$method(Request::new(request))
                .await
                .map_err(|_| DesktopError::Unavailable)?;
            Ok(response.into_inner().encode_to_vec())
        }};
    }
    match operation {
        VoiceOperation::CallLease => call!(call_lease, wire::OwnerCallLeaseRequest),
        VoiceOperation::ExchangeCallOffer => call!(exchange_call_offer, wire::OwnerCallOffer),
        VoiceOperation::ReadCallCaptions => call!(read_call_captions, wire::CallCaptionRead),
    }
}
