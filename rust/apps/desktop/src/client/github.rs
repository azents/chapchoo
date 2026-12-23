use chapchoo_protocol::computers::{self, agents_client::AgentsClient};
use prost::Message;
use serde::Deserialize;
use tauri::State;
use zeroize::Zeroizing;

use super::{
    connections::{ClientState, Error, authorized, grpc},
    operations::Scope,
};

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GitHubOperation {
    GetPat,
    RegisterPat,
    ListPats,
    ChangePat,
    GetApp,
    SaveApp,
    WithdrawApp,
    ListApps,
    ListGrants,
    StartDevice,
    DeviceStatus,
    PollDevice,
    CancelDevice,
    ScopeChoices,
    SelectApp,
    IntegrationResult,
}

macro_rules! dispatch {
    ($operation:expr, $call:ident, $scope:ident) => {{
        use GitHubOperation::*;
        match $operation {
            GetPat => $call!(
                get_git_hub_pat,
                computers::AgentRequest,
                request,
                $scope.agent(&request.agent_id)
            ),
            RegisterPat => $call!(
                register_git_hub_pat,
                computers::RegisterGitHubPatRequest,
                request,
                true
            ),
            ListPats => $call!(
                list_git_hub_pat_grants,
                computers::GitHubPatPageRequest,
                request,
                true
            ),
            ChangePat => $call!(
                change_git_hub_pat,
                computers::ChangeGitHubPatRequest,
                request,
                $scope.agent(&request.agent_id)
            ),
            GetApp => $call!(
                get_git_hub_app,
                computers::AgentRequest,
                request,
                $scope.agent(&request.agent_id)
            ),
            SaveApp => $call!(
                save_git_hub_app,
                computers::SaveGitHubAppRequest,
                request,
                $scope.authentication(request.scope.as_ref())
            ),
            WithdrawApp => $call!(
                withdraw_git_hub_app,
                computers::WithdrawGitHubAppRequest,
                request,
                $scope.authentication(request.scope.as_ref())
            ),
            ListApps => $call!(
                list_git_hub_apps,
                computers::GitHubAppsRequest,
                request,
                $scope.authentication(request.scope.as_ref())
            ),
            ListGrants => $call!(
                list_git_hub_app_grants,
                computers::GitHubAppGrantsRequest,
                request,
                $scope.authentication(request.scope.as_ref())
            ),
            StartDevice => $call!(
                start_git_hub_device,
                computers::StartGitHubDeviceRequest,
                request,
                $scope.authentication(request.scope.as_ref())
            ),
            DeviceStatus => $call!(
                git_hub_device_status,
                computers::GitHubDeviceRequest,
                request,
                $scope.authentication(request.scope.as_ref())
            ),
            PollDevice => $call!(
                poll_git_hub_device,
                computers::GitHubDeviceRequest,
                request,
                $scope.authentication(request.scope.as_ref())
            ),
            CancelDevice => $call!(
                cancel_git_hub_device,
                computers::GitHubDeviceRequest,
                request,
                $scope.authentication(request.scope.as_ref())
            ),
            ScopeChoices => $call!(
                git_hub_scope_choices,
                computers::GitHubScopeChoicesRequest,
                request,
                $scope.agent(&request.agent_id)
                    && request.source.as_ref().is_some_and(|source| match source {
                        computers::git_hub_scope_choices_request::Source::User(user) =>
                            $scope.authentication(user.registration_scope.as_ref()),
                        computers::git_hub_scope_choices_request::Source::Bot(_) => true,
                    })
            ),
            IntegrationResult => $call!(
                integration_result,
                computers::AgentIntegrationResultRequest,
                request,
                $scope.agent(&request.agent_id)
            ),
            SelectApp => $call!(
                select_git_hub_app,
                computers::SelectGitHubAppRequest,
                request,
                $scope.agent(&request.agent_id)
                    && request.source.as_ref().is_some_and(|source| match source {
                        computers::select_git_hub_app_request::Source::User(user) =>
                            $scope.authentication(user.registration_scope.as_ref()),
                        computers::select_git_hub_app_request::Source::Bot(_) => true,
                    })
            ),
        }
    }};
}

#[tauri::command]
pub(crate) async fn desktop_github_call(
    state: State<'_, ClientState>,
    scope: Scope,
    operation: GitHubOperation,
    payload: Vec<u8>,
) -> Result<Vec<u8>, Error> {
    let payload = Zeroizing::new(payload);
    if payload.len() > 65_536 || scope.workspace_id.is_empty() {
        return Err(Error::InvalidInput);
    }
    let (channel, credential) = scope.connect(&state).await?;
    macro_rules! call {
        ($method:ident, $message:ty, $request:ident, $check:expr) => {{
            let $request =
                <$message>::decode(payload.as_slice()).map_err(|_| Error::InvalidInput)?;
            if !$check {
                return Err(Error::InvalidInput);
            }
            let response =
                grpc(AgentsClient::new(channel).$method(authorized(&credential, $request)?))
                    .await?
                    .into_inner();
            Ok(response.encode_to_vec())
        }};
    }
    dispatch!(operation, call, scope)
}

pub(crate) async fn local_call(
    service: &chapchoo_service::ComputersService,
    owner: &chapchoo_persistence::LocalOwner,
    operation: GitHubOperation,
    payload: Vec<u8>,
) -> Result<Vec<u8>, Error> {
    let payload = Zeroizing::new(payload);
    if payload.len() > 65_536 {
        return Err(Error::InvalidInput);
    }
    let client = chapchoo_rpc::GitHubClient::new(service, owner.into());
    macro_rules! call {
        ($method:ident, $message:ty, $request:ident, $check:expr) => {{
            let $request =
                <$message>::decode(payload.as_slice()).map_err(|_| Error::InvalidInput)?;
            let response = grpc(client.$method(tonic::Request::new($request)))
                .await?
                .into_inner();
            Ok(response.encode_to_vec())
        }};
    }
    dispatch!(operation, call, scope)
}
