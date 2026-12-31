//! Owner-facing Client operations over the validated native session.

use chapchoo_protocol::{
    authentication::{self as auth, authentications_client::AuthenticationsClient},
    computers::{
        self, agents_client::AgentsClient, computers_client::ComputersClient,
        provider_catalog_client::ProviderCatalogClient,
    },
    conversations::{
        self as chat, chat_attachment_upload_client::ChatAttachmentUploadClient,
        conversations_client::ConversationsClient,
    },
};
use prost::Message;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::{
    State,
    ipc::{Channel, Response},
};
use zeroize::Zeroizing;

use super::{
    connections::{ClientState, Error, authorized, grpc, rpc_error},
    message_cache::{CacheScope, CachedPage},
    registry::{AccountKey, Credential},
};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Scope {
    pub(super) account: AccountKey,
    pub(super) client_api_url: String,
    pub(super) workspace_id: String,
    agent_id: Option<String>,
    agent_handle: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Operation {
    ListAgents,
    GetAgentInTeam,
    UpdateAgentProfile,
    GetSystemPrompt,
    SaveSystemPrompt,
    CheckAgentHandle,
    RequestComputerLifecycle,
    RetryComputerPreparation,
    ListProfiles,
    ListEnvironments,
    CreateAgent,
    CreationResult,
    ListAuthentications,
    GetAuthentication,
    RegisterKey,
    StartDevice,
    PollDevice,
    CancelDevice,
    AuthenticationResult,
    Current,
    ReadNotificationState,
    AdvanceReadPosition,
    SetAgentMute,
    CallLease,
    ExchangeCallOffer,
    ReadCallCaptions,
    SystemPrompt,
    GetSupply,
    SaveSupply,
    SupplyResult,
    Model,
    SaveModel,
    ModelResult,
    SubmitInput,
    SubmitAttachedInput,
    SubmitIndependentInput,
    ReadInputAttempt,
    CloseInputAttempt,
    InputResult,
    Inputs,
    ReadInput,
    DeleteInput,
    RetryInput,
    SubmitAnswer,
    AnswerResult,
    RequestAnswer,
    ReadAnswer,
    LiveRequests,
    Records,
    LatestPlan,
    Fields,
    ReadField,
    Stop,
    StopResult,
    ReadPreview,
}

impl Scope {
    pub(super) fn agent(&self, id: &str) -> bool {
        !id.is_empty() && self.agent_id.as_deref() == Some(id)
    }

    pub(super) fn authentication(&self, scope: Option<&auth::Scope>) -> bool {
        scope
            .and_then(|value| value.owner.as_ref())
            .is_some_and(|owner| match owner {
                auth::scope::Owner::Personal(()) => true,
                auth::scope::Owner::TeamId(team) => team == &self.workspace_id,
            })
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MessagePageRead {
    frames: u32,
    expires_at: i64,
}

#[tauri::command]
pub(crate) async fn desktop_client_message_page(
    state: State<'_, ClientState>,
    scope: Scope,
    payload: Vec<u8>,
    events: Channel<Response>,
    cached: Channel<Response>,
) -> Result<MessagePageRead, Error> {
    use chat::{message_page_frame::Part, owner_messages_request::Window};

    if payload.len() > 64 * 1024 || scope.workspace_id.is_empty() {
        return Err(Error::InvalidInput);
    }
    let mut request =
        chat::OwnerMessagesRequest::decode(payload.as_slice()).map_err(|_| Error::InvalidInput)?;
    let owner = request.scope.as_ref().ok_or(Error::InvalidInput)?;
    if !scope.agent(&owner.agent_id) {
        return Err(Error::AccessDenied);
    }
    let cache = state.message_cache.clone();
    let key = CacheScope::new(
        &scope.account,
        &scope.client_api_url,
        &scope.workspace_id,
        &owner.agent_id,
    );
    let ticket = cache.ticket();
    request.cached_head = None;
    let result = async {
        let owner = request.scope.as_ref().ok_or(Error::InvalidInput)?;
        let (channel, credential) = state
            .channel_for(&scope.account, &scope.client_api_url)
            .await?;
        request.team_id = Some(scope.workspace_id);
        let expires_at = credential.expires_at.saturating_mul(1000);
        let restore = if owner.conversation_id.is_empty()
            && request.expected_conversation_id.is_none()
            && request.window.is_none()
        {
            let cache = cache.clone();
            let key = key.clone();
            let stored = tokio::task::spawn_blocking(move || cache.lookup(ticket, &key))
                .await
                .ok()
                .flatten();
            if let Some(region) = stored.as_ref().and_then(CachedPage::region)
                && let (Some(id), Some(head)) = (&region.conversation_id, region.messages.last())
            {
                request.expected_conversation_id = Some(id.clone());
                request.cached_head = Some(chat::MessageCacheHead {
                    order: head.receipt_order,
                    receipt_id: head.id.clone(),
                });
                stored
            } else {
                None
            }
        } else {
            None
        };
        let keep = !matches!(request.window, Some(Window::Before(_)));
        let after = match &request.window {
            Some(Window::After(value)) => Some(value.order),
            _ => None,
        };
        let mut stream = ConversationsClient::new(channel)
            .read_message_page(authorized(&credential, request)?)
            .await
            .map_err(rpc_error)?
            .into_inner();
        let mut frames = 0_u32;
        let mut stored = Vec::new();
        let mut size = 0_usize;
        while let Some(mut frame) = stream.message().await.map_err(rpc_error)? {
            if let Some(Part::Region(region)) = &mut frame.part
                && let Some(page) = &restore
            {
                if region.cache_verified
                    && cache.ticket() == ticket
                    && page
                        .region()
                        .is_some_and(|old| old.conversation_id == region.conversation_id)
                {
                    let mut bytes = expires_at.to_le_bytes().to_vec();
                    for previous in &page.frames {
                        let length = u32::try_from(previous.encoded_len())
                            .map_err(|_| Error::UnexpectedResponse)?;
                        bytes.extend_from_slice(&length.to_le_bytes());
                        previous
                            .encode(&mut bytes)
                            .map_err(|_| Error::UnexpectedResponse)?;
                    }
                    cached
                        .send(Response::new(bytes))
                        .map_err(|_| Error::Transport)?;
                }
                // The initial caller requested latest without a known conversation.
                region.reset = true;
            }
            if keep {
                size = size.saturating_add(frame.encoded_len());
                if size <= 2 * 1024 * 1024 {
                    stored.push(frame.clone());
                }
            }
            events
                .send(Response::new(frame.encode_to_vec()))
                .map_err(|_| Error::Transport)?;
            frames = frames.checked_add(1).ok_or(Error::UnexpectedResponse)?;
        }
        if frames == 0 {
            return Err(Error::UnexpectedResponse);
        }
        if keep && size <= 2 * 1024 * 1024 {
            let page = CachedPage { frames: stored };
            if page
                .region()
                .is_some_and(|region| !region.messages.is_empty())
            {
                std::mem::drop(tokio::task::spawn_blocking({
                    let cache = cache.clone();
                    let key = key.clone();
                    move || cache.save(ticket, &key, page, after)
                }));
            }
        }
        Ok(MessagePageRead { frames, expires_at })
    };
    let result = tokio::time::timeout(Duration::from_secs(15), result)
        .await
        .map_err(|_| Error::Transport)?;
    match &result {
        Err(Error::SignInRequired | Error::AccountRemoved | Error::SessionChanged) => {
            cache.invalidate();
            std::mem::drop(tokio::task::spawn_blocking(move || {
                cache.purge(
                    &scope.account.installation_address,
                    Some(&scope.account.account_id),
                )
            }));
        }
        Err(Error::AccessDenied) => {
            cache.invalidate();
            std::mem::drop(tokio::task::spawn_blocking(move || cache.purge_item(&key)));
        }
        _ => {}
    }
    result
}

impl Scope {
    pub(super) async fn connect(
        &self,
        state: &ClientState,
    ) -> Result<(tonic::transport::Channel, Credential), Error> {
        if self.workspace_id.is_empty() {
            return Err(Error::InvalidInput);
        }
        let (channel, credential) = state
            .channel_for(&self.account, &self.client_api_url)
            .await?;
        if let Some(id) = self.agent_id.as_deref() {
            let handle = self
                .agent_handle
                .clone()
                .filter(|value| !value.is_empty())
                .ok_or(Error::InvalidInput)?;
            let request = computers::TeamAgentRequest {
                team_id: self.workspace_id.clone(),
                handle,
            };
            let agent = grpc(
                AgentsClient::new(channel.clone()).get_in_team(authorized(&credential, request)?),
            )
            .await?
            .into_inner();
            if agent.id != id || agent.team_id != self.workspace_id {
                return Err(Error::AccessDenied);
            }
        }

        Ok((channel, credential))
    }
}

#[tauri::command]
pub(crate) async fn desktop_client_unread_total(
    state: State<'_, ClientState>,
    account: AccountKey,
    client_api_url: String,
) -> Result<String, Error> {
    let (channel, credential) = state.channel_for(&account, &client_api_url).await?;
    let request = chat::NotificationStateRequest {
        limit: 1,
        ..Default::default()
    };
    let value = grpc(
        ConversationsClient::new(channel)
            .read_notification_state(authorized(&credential, request)?),
    )
    .await?
    .into_inner();
    Ok(value.unread_total.to_string())
}

#[tauri::command]
pub(crate) async fn desktop_client_call(
    state: State<'_, ClientState>,
    scope: Scope,
    operation: Operation,
    payload: Vec<u8>,
) -> Result<Vec<u8>, Error> {
    let payload = Zeroizing::new(payload);
    if scope.workspace_id.is_empty() || payload.len() > 128 * 1024 {
        return Err(Error::InvalidInput);
    }
    let (channel, credential) = scope.connect(&state).await?;

    macro_rules! call {
        ($client:ident, $method:ident, $message:ty) => {{ call!($client, $method, $message, |_: &$message| true) }};
        ($client:ident, $method:ident, $message:ty, $admit:expr) => {{
            let request =
                <$message>::decode(payload.as_slice()).map_err(|_| Error::InvalidInput)?;
            if !($admit)(&request) {
                return Err(Error::AccessDenied);
            }
            let value = grpc($client::new(channel).$method(authorized(&credential, request)?))
                .await?
                .into_inner();
            Ok(value.encode_to_vec())
        }};
    }
    macro_rules! owned {
        ($method:ident, $message:ty, $request:ident, $owner:expr) => {
            call!(
                ConversationsClient,
                $method,
                $message,
                |$request: &$message| $owner
            )
        };
    }
    macro_rules! direct {
        ($method:ident, $message:ty) => {
            owned!($method, $message, request, scope.agent(&request.agent_id))
        };
    }
    macro_rules! scoped {
        ($method:ident, $message:ty, $scope:ident) => {
            owned!(
                $method,
                $message,
                request,
                request
                    .$scope
                    .as_ref()
                    .is_some_and(|owner| scope.agent(&owner.agent_id))
            )
        };
    }

    match operation {
        Operation::ListAgents => call!(
            AgentsClient,
            list,
            computers::AgentListRequest,
            |request: &computers::AgentListRequest| request.team_id == scope.workspace_id
        ),
        Operation::GetAgentInTeam => call!(
            AgentsClient,
            get_in_team,
            computers::TeamAgentRequest,
            |request: &computers::TeamAgentRequest| request.team_id == scope.workspace_id
        ),
        Operation::UpdateAgentProfile => call!(
            AgentsClient,
            update_profile,
            computers::UpdateAgentProfileRequest,
            |request: &computers::UpdateAgentProfileRequest| scope.agent(&request.agent_id)
        ),
        Operation::GetSystemPrompt => call!(
            AgentsClient,
            get_system_prompt,
            computers::AgentRequest,
            |request: &computers::AgentRequest| scope.agent(&request.agent_id)
        ),
        Operation::SaveSystemPrompt => call!(
            AgentsClient,
            save_system_prompt,
            computers::SaveSystemPromptRequest,
            |request: &computers::SaveSystemPromptRequest| scope.agent(&request.agent_id)
        ),
        Operation::CheckAgentHandle => call!(
            AgentsClient,
            check_handle,
            computers::AgentHandleRequest,
            |request: &computers::AgentHandleRequest| request.team_id == scope.workspace_id
        ),
        Operation::RequestComputerLifecycle => call!(
            ComputersClient,
            request_lifecycle,
            computers::LifecycleRequest,
            |request: &computers::LifecycleRequest| scope.agent(&request.agent_id)
                && matches!(
                    computers::Action::try_from(request.action),
                    Ok(computers::Action::Start
                        | computers::Action::Stop
                        | computers::Action::Restart)
                )
        ),
        Operation::RetryComputerPreparation => call!(
            ComputersClient,
            retry_preparation,
            computers::PreparationRetryRequest,
            |request: &computers::PreparationRetryRequest| scope.agent(&request.agent_id)
        ),
        Operation::ListProfiles => call!(AgentsClient, list_profile_images, computers::Page),
        Operation::ListEnvironments => call!(ProviderCatalogClient, list, computers::Page),
        Operation::CreateAgent => call!(
            AgentsClient,
            create,
            computers::CreateAgentRequest,
            |request: &computers::CreateAgentRequest| request.team_id == scope.workspace_id
        ),
        Operation::CreationResult => call!(
            AgentsClient,
            creation_result,
            computers::CreationResultRequest
        ),
        Operation::ListAuthentications => call!(
            AuthenticationsClient,
            list,
            auth::ListRequest,
            |request: &auth::ListRequest| scope.authentication(request.scope.as_ref())
        ),
        Operation::GetAuthentication => call!(
            AuthenticationsClient,
            get,
            auth::RecordRequest,
            |request: &auth::RecordRequest| scope.authentication(request.scope.as_ref())
        ),
        Operation::RegisterKey => call!(
            AuthenticationsClient,
            register_key,
            auth::RegisterKeyRequest,
            |request: &auth::RegisterKeyRequest| scope.authentication(request.scope.as_ref())
        ),
        Operation::StartDevice => call!(
            AuthenticationsClient,
            start_device,
            auth::StartDeviceRequest,
            |request: &auth::StartDeviceRequest| scope.authentication(request.scope.as_ref())
        ),
        Operation::PollDevice => call!(AuthenticationsClient, poll_device, auth::DeviceRequest),
        Operation::CancelDevice => call!(
            AuthenticationsClient,
            cancel_device,
            auth::CancelDeviceRequest
        ),
        Operation::AuthenticationResult => call!(
            AuthenticationsClient,
            request_result,
            auth::RequestResultRequest
        ),
        Operation::CallLease => direct!(call_lease, chat::OwnerCallLeaseRequest),
        Operation::ExchangeCallOffer => direct!(exchange_call_offer, chat::OwnerCallOffer),
        Operation::ReadCallCaptions => direct!(read_call_captions, chat::CallCaptionRead),
        Operation::Current => direct!(current, chat::OwnerConversationRequest),
        Operation::ReadNotificationState => owned!(
            read_notification_state,
            chat::NotificationStateRequest,
            request,
            request
                .team_id
                .as_deref()
                .is_none_or(|team| team == scope.workspace_id)
                && request
                    .agent_id
                    .as_deref()
                    .is_none_or(|agent| scope.agent(agent))
        ),
        Operation::AdvanceReadPosition => {
            scoped!(
                advance_read_position,
                chat::AdvanceReadPositionRequest,
                scope
            )
        }
        Operation::SetAgentMute => direct!(set_agent_mute, chat::SetAgentMuteRequest),
        Operation::SystemPrompt => direct!(system_prompt, chat::OwnerConversationRequest),
        Operation::GetSupply => direct!(get_supply, chat::OwnerConversationRequest),
        Operation::SaveSupply => direct!(save_supply, chat::SaveSupplyRequest),
        Operation::SupplyResult => direct!(supply_save_result, chat::SupplySaveResultRequest),
        Operation::Model => direct!(model, chat::OwnerConversationRequest),
        Operation::SaveModel => direct!(save_model, chat::OwnerModelSave),
        Operation::ModelResult => direct!(model_save_result, chat::OwnerModelSaveResult),
        Operation::SubmitInput => direct!(submit_input, chat::OwnerInputPiece),
        Operation::SubmitAttachedInput => owned!(
            submit_attached_input,
            chat::OwnerAttachedInputPiece,
            request,
            request
                .piece
                .as_ref()
                .is_some_and(|piece| scope.agent(&piece.agent_id))
        ),
        Operation::SubmitIndependentInput => owned!(
            submit_independent_input,
            chat::OwnerIndependentInputPiece,
            request,
            request
                .piece
                .as_ref()
                .is_some_and(|piece| scope.agent(&piece.agent_id))
                && request
                    .retry_parent
                    .as_ref()
                    .is_none_or(|key| scope.agent(&key.agent_id))
        ),
        Operation::ReadInputAttempt => {
            scoped!(read_input_attempt, chat::OwnerInputAttemptRead, key)
        }
        Operation::CloseInputAttempt => {
            scoped!(close_input_attempt, chat::OwnerInputAttemptClose, key)
        }
        Operation::InputResult => direct!(input_result, chat::OwnerInputResultRequest),
        Operation::Inputs => scoped!(inputs, chat::OwnerInputsRequest, scope),
        Operation::ReadInput => scoped!(read_input, chat::OwnerInputRead, scope),
        Operation::DeleteInput => scoped!(delete_input, chat::OwnerDeleteInput, scope),
        Operation::RetryInput => scoped!(retry_input, chat::OwnerRetryInput, scope),
        Operation::SubmitAnswer => direct!(submit_answer, chat::OwnerAnswerPiece),
        Operation::AnswerResult => direct!(answer_result, chat::OwnerAnswerResultRequest),
        Operation::RequestAnswer => scoped!(request_answer, chat::OwnerRequestAnswer, source),
        Operation::ReadAnswer => scoped!(read_answer, chat::OwnerAnswerRead, source),
        Operation::LiveRequests => direct!(live_requests, chat::OwnerLiveRequests),
        Operation::Records => scoped!(records, chat::OwnerRecordsRequest, source),
        Operation::LatestPlan => direct!(latest_plan, chat::RecordSource),
        Operation::Fields => scoped!(fields, chat::OwnerFieldsRequest, source),
        Operation::ReadField => owned!(
            read_field,
            chat::OwnerFieldRead,
            request,
            request
                .record
                .as_ref()
                .and_then(|item| item.source.as_ref())
                .is_some_and(|owner| scope.agent(&owner.agent_id))
        ),
        Operation::Stop => direct!(stop, chat::OwnerStopRequest),
        Operation::StopResult => direct!(stop_result, chat::OwnerStopResultRequest),
        Operation::ReadPreview => call!(
            ChatAttachmentUploadClient,
            read_preview,
            chat::ChatPreviewRequest,
            |request: &chat::ChatPreviewRequest| request
                .scope
                .as_ref()
                .is_some_and(|owner| scope.agent(&owner.agent_id))
        ),
    }
}
