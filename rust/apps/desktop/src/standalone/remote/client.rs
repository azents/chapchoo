use crate::standalone::{DesktopError, chat, commands, execution::Host, now};
use chapchoo_persistence::{
    AuthenticationScope, CreateAgentProfile, CreateLocalAgent, UpdateAgentProfile,
};
use chapchoo_protocol::{
    accounts::{
        ChangeScope, ClientChange,
        client_changes_server::{ClientChanges, ClientChangesServer},
    },
    authentication::AuthenticationList,
    computers::{
        self as wire,
        local_agents_server::{LocalAgents, LocalAgentsServer},
    },
};
use chapchoo_rpc::ComputerServices;
use std::{pin::Pin, sync::Arc};
use tokio_stream::Stream;
use tonic::{Request, Response, Status, service::Routes};

#[derive(Clone)]
pub(in crate::standalone) struct Client(pub Arc<Host>, pub chapchoo_service::Notifications);
impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalClient")
    }
}
pub(in crate::standalone) fn unavailable() -> Status {
    Status::unavailable("Mac unavailable")
}
pub(in crate::standalone) fn invalid() -> Status {
    Status::invalid_argument("Invalid local request")
}
pub(in crate::standalone) fn error(e: impl Into<DesktopError>) -> Status {
    match e.into() {
        DesktopError::NotFound => Status::not_found("Item unavailable"),
        DesktopError::InvalidInput => invalid(),
        DesktopError::Conflict => Status::already_exists("Conflicting request"),
        DesktopError::AttachmentFileBytes
        | DesktopError::AttachmentMessageBytes
        | DesktopError::AttachmentCount => Status::resource_exhausted("Attachment limit"),
        DesktopError::InputNotAdmitted => Status::failed_precondition("Input not admitted"),
        _ => unavailable(),
    }
}
fn clock() -> Result<i64, Status> {
    now().map_err(error)
}
fn limit(page: &wire::Page) -> Result<i64, Status> {
    match page.limit {
        0 => Ok(50),
        1..=100 => Ok(i64::from(page.limit)),
        _ => Err(invalid()),
    }
}
fn next(count: usize, limit: i64, id: Option<&String>) -> Option<String> {
    id.filter(|_| i64::try_from(count) == Ok(limit)).cloned()
}
impl Client {
    #[cfg(test)]
    pub(in crate::standalone) fn for_test(host: Arc<Host>) -> Self {
        let notifications = chapchoo_service::Notifications::new(host.store.clone());
        Self(host, notifications)
    }

    pub(in crate::standalone) fn routes(&self) -> Result<Routes, Status> {
        let h = &self.0;
        h.check().map_err(error)?;
        let chats = h.client_conversations()?.with_notifications(self.1.clone());
        Ok(Routes::new(LocalAgentsServer::new(self.clone()).max_decoding_message_size(65536))
            .add_service(chats.server())
            .add_service(ClientChangesServer::new(self.clone()))
            .add_service(chapchoo_protocol::conversations::chat_attachment_upload_server::ChatAttachmentUploadServer::new(self.clone()).max_decoding_message_size(270_000))
            .prepare())
    }
    fn team(&self, value: &str) -> Result<(), Status> {
        if value != self.0.team {
            return Err(Status::permission_denied("Local account required"));
        }
        self.0.check().map_err(error)
    }
    async fn project(
        &self,
        agent: chapchoo_persistence::AgentSummary,
    ) -> Result<wire::Agent, Status> {
        self.team(&agent.team_id)?;
        ComputerServices::new(self.0.computers.clone())
            .agent(agent)
            .await
    }
    async fn read(&self, id: &str) -> Result<wire::Agent, Status> {
        let h = &self.0;
        self.project(
            h.store
                .local_agent(&h.owner, id, clock()?)
                .await
                .map_err(error)?,
        )
        .await
    }
}

#[tonic::async_trait]
impl LocalAgents for Client {
    async fn list_tasks(
        &self,
        request: Request<wire::AgentTaskPageRequest>,
    ) -> Result<Response<wire::AgentTaskPage>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .list_tasks(request)
            .await
    }

    async fn get_task(
        &self,
        request: Request<wire::AgentTaskRequest>,
    ) -> Result<Response<wire::AgentTaskDetail>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .get_task(request)
            .await
    }

    async fn list_work_sessions(
        &self,
        request: Request<wire::WorkSessionListRequest>,
    ) -> Result<Response<wire::WorkSessionList>, Status> {
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .list_work_sessions(request)
            .await
    }

    async fn work_session_history(
        &self,
        request: Request<wire::WorkSessionTimelineRequest>,
    ) -> Result<Response<wire::WorkSessionTimeline>, Status> {
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .work_session_history(request)
            .await
    }

    async fn read_work_session_field(
        &self,
        request: Request<wire::WorkSessionTimelineMore>,
    ) -> Result<Response<wire::WorkSessionTimelineField>, Status> {
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .read_work_session_field(request)
            .await
    }

    async fn instruct_work_session(
        &self,
        request: Request<wire::WorkSessionOwnerInstruction>,
    ) -> Result<Response<wire::WorkSessionInstructionReceipt>, Status> {
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .instruct_work_session(request)
            .await
    }

    async fn stop_work_session(
        &self,
        request: Request<wire::WorkSessionOwnerStop>,
    ) -> Result<Response<()>, Status> {
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .stop_work_session(request)
            .await
    }

    async fn get_work_session_limit(
        &self,
        request: Request<wire::AgentRequest>,
    ) -> Result<Response<wire::WorkSessionLimitStatus>, Status> {
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .get_work_session_limit(request)
            .await
    }

    async fn set_work_session_limit(
        &self,
        request: Request<wire::WorkSessionOwnerLimit>,
    ) -> Result<Response<wire::WorkSessionLimitStatus>, Status> {
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .set_work_session_limit(request)
            .await
    }

    async fn work_session_approvals(
        &self,
        request: Request<wire::WorkSessionApprovalQuery>,
    ) -> Result<Response<wire::WorkSessionLiveApprovals>, Status> {
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .work_session_approvals(request)
            .await
    }

    async fn answer_work_session(
        &self,
        request: Request<wire::WorkSessionOwnerAnswer>,
    ) -> Result<Response<()>, Status> {
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .answer_work_session(request)
            .await
    }

    async fn read_task_document(
        &self,
        request: Request<wire::AgentTaskDocumentRequest>,
    ) -> Result<Response<wire::AgentTaskDocumentChunk>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .read_task_document(request)
            .await
    }

    async fn task_activity(
        &self,
        request: Request<wire::AgentTaskActivityRequest>,
    ) -> Result<Response<wire::AgentTaskActivity>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .task_activity(request)
            .await
    }

    async fn control_task_execution(
        &self,
        request: Request<wire::AgentTaskExecutionCommand>,
    ) -> Result<Response<wire::AgentTaskExecutionReceipt>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .control_task_execution(request)
            .await
    }

    async fn change_task(
        &self,
        request: Request<wire::AgentTaskChange>,
    ) -> Result<Response<wire::AgentTaskChangeReceipt>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::TaskClient::new(&self.0.computers, (&self.0.owner).into())
            .change_task(request)
            .await
    }

    async fn input_state(
        &self,
        request: Request<wire::LocalInputRequest>,
    ) -> Result<Response<wire::LocalInputState>, Status> {
        let q = request.into_inner();
        self.0.check().map_err(error)?;
        let scope = chat::MessageScope {
            agent_id: q.agent_id,
            conversation_id: q.conversation_id,
        };
        let current = chat::inputs::chat_input_status(&self.0, scope, q.request_id)
            .await
            .map_err(error)?;
        Ok(Response::new(wire::LocalInputState {
            needs_execution: current.is_some_and(|state| state.needs_execution(&q.input_id)),
        }))
    }

    async fn resume_input(
        &self,
        request: Request<wire::LocalInputRequest>,
    ) -> Result<Response<()>, Status> {
        let q = request.into_inner();
        self.0.check().map_err(error)?;
        let scope = chat::MessageScope {
            agent_id: q.agent_id,
            conversation_id: q.conversation_id,
        };
        chat::inputs::chat_resume_input(&self.0, scope, q.request_id, q.input_id)
            .await
            .map_err(error)?;
        Ok(Response::new(()))
    }

    async fn list(
        &self,
        request: Request<wire::AgentListRequest>,
    ) -> Result<Response<wire::AgentList>, Status> {
        let q = request.into_inner();
        self.team(&q.team_id)?;
        let page = q.page.unwrap_or_default();
        let size = limit(&page)?;
        let h = &self.0;
        let agents = h
            .store
            .local_agents(&h.owner, page.after.as_deref(), size, clock()?)
            .await
            .map_err(error)?;
        let next_after = next(agents.len(), size, agents.last().map(|a| &a.id));
        let mut items = Vec::with_capacity(agents.len());
        for agent in agents {
            items.push(self.project(agent).await?)
        }
        Ok(Response::new(wire::AgentList { items, next_after }))
    }
    async fn get(
        &self,
        request: Request<wire::AgentRequest>,
    ) -> Result<Response<wire::Agent>, Status> {
        self.read(&request.into_inner().agent_id)
            .await
            .map(Response::new)
    }
    async fn prepare(
        &self,
        request: Request<wire::AgentRequest>,
    ) -> Result<Response<wire::Agent>, Status> {
        let id = request.into_inner().agent_id;
        self.read(&id).await?;
        chat::chat_prepare(&self.0, id.clone())
            .await
            .map_err(error)?;
        self.read(&id).await.map(Response::new)
    }
    async fn check_handle(
        &self,
        request: Request<wire::AgentHandleRequest>,
    ) -> Result<Response<wire::HandleAvailability>, Status> {
        let q = request.into_inner();
        self.team(&q.team_id)?;
        let available = self
            .0
            .store
            .local_agent_handle_available(&self.0.owner, &q.candidate)
            .await
            .map_err(error)?;
        Ok(Response::new(wire::HandleAvailability { available }))
    }
    async fn list_profile_images(
        &self,
        request: Request<wire::Page>,
    ) -> Result<Response<wire::AgentProfileImages>, Status> {
        let page = request.into_inner();
        let size = limit(&page)?;
        let images = self
            .0
            .store
            .agent_profile_images(&self.0.owner, page.after.as_deref(), size, clock()?)
            .await
            .map_err(error)?;
        let next_after = next(images.len(), size, images.last().map(|i| &i.id));
        let items = images
            .into_iter()
            .map(|image| wire::AgentProfileImage {
                id: image.id,
                internal_name: image.internal_name,
                asset_key: image.asset_key,
            })
            .collect();
        Ok(Response::new(wire::AgentProfileImages {
            items,
            next_after,
        }))
    }
    async fn list_connections(
        &self,
        request: Request<wire::Page>,
    ) -> Result<Response<AuthenticationList>, Status> {
        let page = request.into_inner();
        let size = limit(&page)?;
        let values = self
            .0
            .device
            .list(
                &self.0.owner,
                &AuthenticationScope::Personal,
                page.after.as_deref(),
                u32::try_from(size).map_err(|_| invalid())?,
                clock()?,
            )
            .await
            .map_err(error)?;
        let next_after = next(values.len(), size, values.last().map(|v| &v.id));
        let items = values
            .into_iter()
            .map(chapchoo_rpc::authentication_summary)
            .collect::<Result<_, _>>()?;
        Ok(Response::new(AuthenticationList { items, next_after }))
    }
    async fn create(
        &self,
        request: Request<wire::CreateAgentRequest>,
    ) -> Result<Response<wire::CreateAgentResult>, Status> {
        let q = request.into_inner();
        self.team(&q.team_id)?;
        if !matches!(
            q.environment,
            Some(wire::create_agent_request::Environment::LocalInstallation(
                ()
            ))
        ) {
            return Err(invalid());
        }
        let agent = commands::create_local(
            &self.0,
            CreateLocalAgent {
                request_id: q.request_id,
                name: q.name,
                authentication_id: q.authentication_id,
                profile: CreateAgentProfile {
                    handle: q.handle,
                    image_id: q.profile_image_id,
                    palette_key: q.palette_key,
                },
            },
        )
        .await
        .map_err(error)?;
        Ok(Response::new(wire::CreateAgentResult {
            outcome: Some(wire::create_agent_result::Outcome::Agent(
                self.project(agent).await?,
            )),
        }))
    }
    async fn creation_result(
        &self,
        request: Request<wire::CreationResultRequest>,
    ) -> Result<Response<wire::HistoricalCreationResult>, Status> {
        let receipt = self
            .0
            .store
            .local_creation_receipt(&self.0.owner, &request.into_inner().request_id)
            .await
            .map_err(error)?;
        use chapchoo_persistence::AgentCreationResult;
        use wire::historical_creation_result::Outcome;
        let outcome = receipt.map(|result| match result {
            AgentCreationResult::Present {
                assigned_agent_id,
                team_id,
            } => Outcome::Present(wire::PresentCreation {
                assigned_agent_id,
                team_id,
            }),
            AgentCreationResult::Removed { assigned_agent_id } => {
                Outcome::Removed(wire::RemovedCreation { assigned_agent_id })
            }
        });
        Ok(Response::new(wire::HistoricalCreationResult { outcome }))
    }
    async fn update_profile(
        &self,
        request: Request<wire::UpdateAgentProfileRequest>,
    ) -> Result<Response<wire::Agent>, Status> {
        let q = request.into_inner();
        let expected = q.expected.ok_or_else(invalid)?;
        let agent = self
            .0
            .store
            .update_local_agent_profile(
                &self.0.owner,
                &q.agent_id,
                &UpdateAgentProfile {
                    name: q.name,
                    image_id: q.profile_image_id,
                    palette_key: q.palette_key,
                },
                &UpdateAgentProfile {
                    name: expected.name,
                    image_id: expected.profile_image_id,
                    palette_key: expected.palette_key,
                },
                clock()?,
            )
            .await
            .map_err(error)?;
        self.project(agent).await.map(Response::new)
    }

    async fn git_hub_scope_choices(
        &self,
        request: Request<wire::GitHubScopeChoicesRequest>,
    ) -> Result<Response<wire::GitHubScopeChoices>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .git_hub_scope_choices(request)
            .await
    }

    async fn save_git_hub_app(
        &self,
        request: Request<wire::SaveGitHubAppRequest>,
    ) -> Result<Response<wire::GitHubAppRegistration>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .save_git_hub_app(request)
            .await
    }

    async fn withdraw_git_hub_app(
        &self,
        request: Request<wire::WithdrawGitHubAppRequest>,
    ) -> Result<Response<()>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .withdraw_git_hub_app(request)
            .await
    }

    async fn list_git_hub_apps(
        &self,
        request: Request<wire::GitHubAppsRequest>,
    ) -> Result<Response<wire::GitHubApps>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .list_git_hub_apps(request)
            .await
    }

    async fn list_git_hub_app_grants(
        &self,
        request: Request<wire::GitHubAppGrantsRequest>,
    ) -> Result<Response<wire::GitHubAppGrants>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .list_git_hub_app_grants(request)
            .await
    }

    async fn start_git_hub_device(
        &self,
        request: Request<wire::StartGitHubDeviceRequest>,
    ) -> Result<Response<wire::GitHubDeviceSession>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .start_git_hub_device(request)
            .await
    }

    async fn git_hub_device_status(
        &self,
        request: Request<wire::GitHubDeviceRequest>,
    ) -> Result<Response<wire::GitHubDeviceSession>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .git_hub_device_status(request)
            .await
    }

    async fn poll_git_hub_device(
        &self,
        request: Request<wire::GitHubDeviceRequest>,
    ) -> Result<Response<wire::GitHubDeviceSession>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .poll_git_hub_device(request)
            .await
    }

    async fn cancel_git_hub_device(
        &self,
        request: Request<wire::GitHubDeviceRequest>,
    ) -> Result<Response<wire::GitHubDeviceSession>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .cancel_git_hub_device(request)
            .await
    }

    async fn get_git_hub_app(
        &self,
        request: Request<wire::AgentRequest>,
    ) -> Result<Response<wire::AgentGitHubAppSelection>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .get_git_hub_app(request)
            .await
    }

    async fn select_git_hub_app(
        &self,
        request: Request<wire::SelectGitHubAppRequest>,
    ) -> Result<Response<wire::AgentIntegrationReceipt>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .select_git_hub_app(request)
            .await
    }

    async fn register_git_hub_pat(
        &self,
        request: Request<wire::RegisterGitHubPatRequest>,
    ) -> Result<Response<wire::GitHubPatGrant>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .register_git_hub_pat(request)
            .await
    }

    async fn list_git_hub_pat_grants(
        &self,
        request: Request<wire::GitHubPatPageRequest>,
    ) -> Result<Response<wire::GitHubPatGrants>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .list_git_hub_pat_grants(request)
            .await
    }

    async fn get_git_hub_pat(
        &self,
        request: Request<wire::AgentRequest>,
    ) -> Result<Response<wire::AgentGitHubPatSelection>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .get_git_hub_pat(request)
            .await
    }

    async fn change_git_hub_pat(
        &self,
        request: Request<wire::ChangeGitHubPatRequest>,
    ) -> Result<Response<wire::AgentIntegrationReceipt>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .change_git_hub_pat(request)
            .await
    }

    async fn integration_result(
        &self,
        request: Request<wire::AgentIntegrationResultRequest>,
    ) -> Result<Response<wire::AgentIntegrationResult>, Status> {
        self.0.check().map_err(error)?;
        chapchoo_rpc::GitHubClient::new(&self.0.computers, (&self.0.owner).into())
            .integration_result(request)
            .await
    }

    async fn get_system_prompt(
        &self,
        request: Request<wire::AgentRequest>,
    ) -> Result<Response<wire::SystemPrompt>, Status> {
        let content = commands::desktop_get_system_prompt(&self.0, request.into_inner().agent_id)
            .await
            .map_err(error)?;
        Ok(Response::new(wire::SystemPrompt { content }))
    }

    async fn save_system_prompt(
        &self,
        request: Request<wire::SaveSystemPromptRequest>,
    ) -> Result<Response<wire::SystemPrompt>, Status> {
        let request = request.into_inner();
        let content =
            commands::desktop_save_system_prompt(&self.0, request.agent_id, request.content)
                .await
                .map_err(error)?;
        Ok(Response::new(wire::SystemPrompt { content }))
    }
}

#[tonic::async_trait]
impl ClientChanges for Client {
    type WatchStream = Pin<Box<dyn Stream<Item = Result<ClientChange, Status>> + Send>>;
    async fn watch(&self, _request: Request<()>) -> Result<Response<Self::WatchStream>, Status> {
        let mut changes = self
            .0
            .store
            .changes()
            .subscribe()
            .map_err(|_| unavailable())?;
        self.0.store.await_change_commits().await.map_err(error)?;
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tx.try_send(Ok(ClientChange {
            scope: ChangeScope::Ready.into(),
            agent_ids: vec![],
        }))
        .map_err(|_| unavailable())?;
        let host = self.0.clone();
        tokio::spawn(async move {
            loop {
                let change = tokio::select! {()=tx.closed()=>break,result=changes.next()=>result};
                let Ok(change) = change else { break };
                let (scope, agent_ids) = match change {
                    chapchoo_changes::Change::Conversation(_) => {
                        let Ok(time) = now() else { break };
                        let Ok(ids) = host.store.visible_agents(&host.owner, &change, time).await
                        else {
                            break;
                        };
                        if ids.is_empty() {
                            continue;
                        }
                        (ChangeScope::Chat, ids)
                    }
                    chapchoo_changes::Change::Agent(id) => (ChangeScope::Agent, vec![id]),
                    _ => (ChangeScope::Account, vec![]),
                };
                if tx
                    .try_send(Ok(ClientChange {
                        scope: scope.into(),
                        agent_ids,
                    }))
                    .is_err()
                {
                    break;
                }
            }
        });
        Ok(Response::new(Box::pin(
            tokio_stream::wrappers::ReceiverStream::new(rx),
        )))
    }
}
