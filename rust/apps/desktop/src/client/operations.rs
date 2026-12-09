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
use serde::Deserialize;
use std::time::Duration;
use tauri::{State, ipc::Response};
use zeroize::Zeroizing;

use super::{
    connections::{ClientState, Error, authorized, grpc, rpc_error},
    registry::{AccountKey, Credential},
};

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Scope {
    account: AccountKey,
    client_api_url: String,
    workspace_id: String,
    agent_id: Option<String>,
    agent_handle: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Operation {
    ListAgents,
    GetAgentInTeam,
    UpdateAgentProfile,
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
    InputTarget,
    SystemPrompt,
    GetSupply,
    SaveSupply,
    SupplyResult,
    Model,
    SaveModel,
    ModelResult,
    SubmitInput,
    SubmitAttachedInput,
    InputResult,
    Inputs,
    ReadInput,
    DeleteInput,
    RetryInput,
    Messages,
    ReadMessage,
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

    fn authentication(&self, scope: Option<&auth::Scope>) -> bool {
        scope
            .and_then(|value| value.owner.as_ref())
            .is_some_and(|owner| match owner {
                auth::scope::Owner::Personal(()) => true,
                auth::scope::Owner::TeamId(team) => team == &self.workspace_id,
            })
    }
}

#[tauri::command]
pub(crate) async fn desktop_client_message_page(
    state: State<'_, ClientState>,
    scope: Scope,
    payload: Vec<u8>,
) -> Result<Response, Error> {
    if payload.len() > 64 * 1024 {
        return Err(Error::InvalidInput);
    }
    let request =
        chat::OwnerMessagesRequest::decode(payload.as_slice()).map_err(|_| Error::InvalidInput)?;
    if !request
        .scope
        .as_ref()
        .is_some_and(|owner| scope.agent(&owner.agent_id))
    {
        return Err(Error::AccessDenied);
    }
    let (channel, credential) = scope.connect(&state).await?;
    tokio::time::timeout(Duration::from_secs(15), async {
        let response = ConversationsClient::new(channel)
            .read_message_page(authorized(&credential, request)?)
            .await;
        let mut stream = match response {
            Err(status) if status.code() == tonic::Code::Unimplemented => {
                return Ok(Response::new(Vec::<u8>::new()));
            }
            result => result.map_err(rpc_error)?.into_inner(),
        };
        let mut page = Vec::new();
        while let Some(frame) = stream.message().await.map_err(rpc_error)? {
            let size = u32::try_from(frame.encoded_len()).map_err(|_| Error::UnexpectedResponse)?;
            page.try_reserve(4 + size as usize)
                .map_err(|_| Error::Transport)?;
            page.extend_from_slice(&size.to_le_bytes());
            frame
                .encode(&mut page)
                .map_err(|_| Error::UnexpectedResponse)?;
        }
        if page.is_empty() {
            return Err(Error::UnexpectedResponse);
        }
        Ok(Response::new(page))
    })
    .await
    .map_err(|_| Error::Transport)?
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
        Operation::Current => direct!(current, chat::OwnerConversationRequest),
        Operation::InputTarget => direct!(input_target, chat::OwnerConversationRequest),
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
        Operation::InputResult => direct!(input_result, chat::OwnerInputResultRequest),
        Operation::Inputs => scoped!(inputs, chat::OwnerInputsRequest, scope),
        Operation::ReadInput => scoped!(read_input, chat::OwnerInputRead, scope),
        Operation::DeleteInput => scoped!(delete_input, chat::OwnerDeleteInput, scope),
        Operation::RetryInput => scoped!(retry_input, chat::OwnerRetryInput, scope),
        Operation::Messages => scoped!(messages, chat::OwnerMessagesRequest, scope),
        Operation::ReadMessage => scoped!(read_message, chat::OwnerMessageRead, scope),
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
