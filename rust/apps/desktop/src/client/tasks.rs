use chapchoo_protocol::computers::{self as wire, agents_client::AgentsClient};
use prost::Message;
use serde::Deserialize;
use tauri::State;

use super::{
    connections::{ClientState, Error, authorized, grpc},
    operations::Scope,
};

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TaskOperation {
    List,
    Get,
    Document,
    Activity,
    Execute,
    Change,
}

macro_rules! dispatch {
    ($operation:expr, $call:ident, $scope:ident) => {{
        use TaskOperation::*;
        match $operation {
            List => $call!(
                list_tasks,
                wire::AgentTaskPageRequest,
                request,
                $scope.agent(&request.agent_id)
            ),
            Get => $call!(
                get_task,
                wire::AgentTaskRequest,
                request,
                $scope.agent(&request.agent_id)
            ),
            Document => $call!(
                read_task_document,
                wire::AgentTaskDocumentRequest,
                request,
                request
                    .task
                    .as_ref()
                    .is_some_and(|task| $scope.agent(&task.agent_id))
            ),
            Activity => $call!(
                task_activity,
                wire::AgentTaskActivityRequest,
                request,
                request
                    .task
                    .as_ref()
                    .is_some_and(|task| $scope.agent(&task.agent_id))
            ),
            Execute => $call!(
                control_task_execution,
                wire::AgentTaskExecutionCommand,
                request,
                request
                    .task
                    .as_ref()
                    .is_some_and(|task| $scope.agent(&task.agent_id))
            ),
            Change => $call!(
                change_task,
                wire::AgentTaskChange,
                request,
                request
                    .task
                    .as_ref()
                    .is_some_and(|task| $scope.agent(&task.agent_id))
            ),
        }
    }};
}

#[tauri::command]
pub(crate) async fn desktop_task_call(
    state: State<'_, ClientState>,
    scope: Scope,
    operation: TaskOperation,
    payload: Vec<u8>,
) -> Result<Vec<u8>, Error> {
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
            let reply =
                grpc(AgentsClient::new(channel).$method(authorized(&credential, $request)?))
                    .await?;
            Ok(reply.into_inner().encode_to_vec())
        }};
    }
    dispatch!(operation, call, scope)
}

pub(crate) async fn local_call(
    service: &chapchoo_service::ComputersService,
    owner: &chapchoo_persistence::LocalOwner,
    operation: TaskOperation,
    payload: Vec<u8>,
) -> Result<Vec<u8>, Error> {
    if payload.len() > 65_536 {
        return Err(Error::InvalidInput);
    }
    let client = chapchoo_rpc::TaskClient::new(service, owner.into());
    macro_rules! call {
        ($method:ident, $message:ty, $request:ident, $check:expr) => {{
            let $request =
                <$message>::decode(payload.as_slice()).map_err(|_| Error::InvalidInput)?;
            let reply = grpc(client.$method(tonic::Request::new($request))).await?;
            Ok(reply.into_inner().encode_to_vec())
        }};
    }
    dispatch!(operation, call, scope)
}
