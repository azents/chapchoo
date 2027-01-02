use chapchoo_protocol::computers::{self as wire, agents_client::AgentsClient};
use chapchoo_protocol::conversations::{
    OwnerAllStopRequest, conversations_client::ConversationsClient,
};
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
    WorkList,
    WorkHistory,
    WorkField,
    WorkSend,
    WorkStop,
    WorkStopAll,
    WorkGetLimit,
    WorkSetLimit,
    WorkApprovals,
    WorkAnswer,
}

macro_rules! dispatch {
    ($operation:expr, $call:ident, $scope:ident, $stop_all:expr) => {{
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
            WorkList => $call!(
                list_work_sessions,
                wire::WorkSessionListRequest,
                request,
                $scope.agent(&request.agent_id)
            ),
            WorkHistory => $call!(
                work_session_history,
                wire::WorkSessionTimelineRequest,
                request,
                request
                    .scope
                    .as_ref()
                    .and_then(|scope| scope.task.as_ref())
                    .is_some_and(|task| $scope.agent(&task.agent_id))
            ),
            WorkField => $call!(
                read_work_session_field,
                wire::WorkSessionTimelineMore,
                request,
                request
                    .scope
                    .as_ref()
                    .and_then(|scope| scope.task.as_ref())
                    .is_some_and(|task| $scope.agent(&task.agent_id))
            ),
            WorkSend => $call!(
                instruct_work_session,
                wire::WorkSessionOwnerInstruction,
                request,
                request
                    .scope
                    .as_ref()
                    .and_then(|scope| scope.task.as_ref())
                    .is_some_and(|task| $scope.agent(&task.agent_id))
            ),
            WorkStopAll => $stop_all,
            WorkStop => $call!(
                stop_work_session,
                wire::WorkSessionOwnerStop,
                request,
                request
                    .scope
                    .as_ref()
                    .and_then(|scope| scope.task.as_ref())
                    .is_some_and(|task| $scope.agent(&task.agent_id))
            ),
            WorkGetLimit => $call!(
                get_work_session_limit,
                wire::AgentRequest,
                request,
                $scope.agent(&request.agent_id)
            ),
            WorkSetLimit => $call!(
                set_work_session_limit,
                wire::WorkSessionOwnerLimit,
                request,
                $scope.agent(&request.agent_id)
            ),
            WorkApprovals => $call!(
                work_session_approvals,
                wire::WorkSessionApprovalQuery,
                request,
                $scope.agent(&request.agent_id)
            ),
            WorkAnswer => $call!(
                answer_work_session,
                wire::WorkSessionOwnerAnswer,
                request,
                request
                    .scope
                    .as_ref()
                    .and_then(|scope| scope.task.as_ref())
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
            let request = authorized(&credential, $request)?;
            let reply = grpc(async {
                match AgentsClient::new(channel).$method(request).await {
                    Err(error)
                        if error.code() == tonic::Code::Unimplemented
                            && matches!(
                                operation,
                                TaskOperation::WorkList
                                    | TaskOperation::WorkHistory
                                    | TaskOperation::WorkGetLimit
                                    | TaskOperation::WorkApprovals
                            ) =>
                    {
                        Ok(tonic::Response::new(Default::default()))
                    }
                    result => result,
                }
            })
            .await?;
            Ok(reply.into_inner().encode_to_vec())
        }};
    }
    dispatch!(operation, call, scope, {
        let request =
            OwnerAllStopRequest::decode(payload.as_slice()).map_err(|_| Error::InvalidInput)?;
        if !scope.agent(&request.agent_id) {
            return Err(Error::InvalidInput);
        }
        grpc(ConversationsClient::new(channel).stop_all_work(authorized(&credential, request)?))
            .await?;
        Ok(Vec::new())
    })
}

pub(crate) async fn local_call(
    service: &chapchoo_service::ComputersService,
    owner: &chapchoo_persistence::LocalOwner,
    stops: &chapchoo_service::ConversationStopService,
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
    dispatch!(operation, call, scope, {
        let request =
            OwnerAllStopRequest::decode(payload.as_slice()).map_err(|_| Error::InvalidInput)?;
        chapchoo_rpc::owners_stop_all_local(stops, owner, request)
            .await
            .map_err(super::connections::rpc_error)?;
        Ok(Vec::new())
    })
}
