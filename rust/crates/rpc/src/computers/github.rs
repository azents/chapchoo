use super::integrations;
use chapchoo_protocol::computers as wire;
use chapchoo_service::OwnerAdmission;
use chapchoo_service::{AcceptanceTime, ComputersService};
use chapchoo_service::{
    AgentGitHubPatSelection, GitHubConnectionError, GitHubPatChange, GitHubPatGrant,
    github::GitHubProviderError,
};
use tonic::{Request, Response, Status};

use crate::{authentication::scope_wire, mapping::timestamp, status::status};
use chapchoo_service::{
    GitHubAppDeviceState, GitHubAppDeviceView, GitHubAppRegistration, GitHubDeviceFailure,
};

pub(super) fn registration(value: GitHubAppRegistration) -> wire::GitHubAppRegistration {
    wire::GitHubAppRegistration {
        id: value.id,
        scope: Some(scope_wire(value.scope)),
        name: value.name,
        client_id: value.client_id,
        revision: value.revision,
    }
}

pub(super) fn device(value: GitHubAppDeviceView) -> Result<wire::GitHubDeviceSession, Status> {
    use wire::{GitHubDeviceFailure as Failure, git_hub_device_session::State};
    let state = match value.state {
        GitHubAppDeviceState::Starting => State::Starting(()),
        GitHubAppDeviceState::Pending {
            verification_uri,
            user_code,
            next_poll_at,
        } => State::Pending(wire::GitHubDeviceChallenge {
            verification_uri: verification_uri.to_owned(),
            user_code,
            next_poll_at: Some(timestamp(next_poll_at)?),
        }),
        GitHubAppDeviceState::Polling => State::Polling(()),
        GitHubAppDeviceState::Succeeded { grant_id } => {
            State::Authorized(wire::GitHubDeviceAuthorized { grant_id })
        }
        GitHubAppDeviceState::Failed(failure) => State::Failed(match failure {
            GitHubDeviceFailure::Expired => Failure::Expired,
            GitHubDeviceFailure::Access => Failure::Access,
            GitHubDeviceFailure::Provider => Failure::Provider,
            GitHubDeviceFailure::Superseded => Failure::Superseded,
            GitHubDeviceFailure::MissingResult => Failure::MissingResult,
            GitHubDeviceFailure::Configuration => Failure::Configuration,
        } as i32),
        GitHubAppDeviceState::Cancelled => State::Cancelled(()),
    };
    Ok(wire::GitHubDeviceSession {
        id: value.id,
        expires_at: Some(timestamp(value.expires_at)?),
        state: Some(state),
    })
}

pub(super) fn grant(value: GitHubPatGrant) -> wire::GitHubPatGrant {
    wire::GitHubPatGrant {
        id: value.id,
        account_id: value.actor_id.get(),
        login: value.login,
    }
}

pub(super) fn selection(value: AgentGitHubPatSelection) -> wire::AgentGitHubPatSelection {
    wire::AgentGitHubPatSelection {
        revision: value.revision,
        binding: value.binding.map(|value| wire::AgentGitHubPat {
            integration_id: value.integration_id,
            grant: Some(grant(value.grant)),
            computer_authentication: value.computer_authentication,
            computer_authentication_applied: false,
        }),
    }
}

pub(super) fn change(
    value: Option<&wire::change_git_hub_pat_request::Change>,
) -> Result<GitHubPatChange<'_>, Status> {
    use wire::change_git_hub_pat_request::Change;
    match value {
        Some(Change::Select(value)) => Ok(GitHubPatChange::Select {
            grant_id: &value.grant_id,
            computer_authentication: value.computer_authentication,
        }),
        Some(Change::Disconnect(())) => Ok(GitHubPatChange::Disconnect),
        Some(Change::ComputerAuthentication(value)) => {
            Ok(GitHubPatChange::SetComputerAuthentication(value.enabled))
        }
        None => Err(Status::invalid_argument(
            "A GitHub connection change is required",
        )),
    }
}

pub(super) fn error(error: GitHubConnectionError) -> Status {
    match error {
        GitHubConnectionError::Service(error) => status(error),
        GitHubConnectionError::Busy => {
            Status::resource_exhausted("GitHub connection verification is busy")
        }
        GitHubConnectionError::Provider(error) => {
            let code = match error {
                GitHubProviderError::Rejected
                | GitHubProviderError::DeviceExpired
                | GitHubProviderError::DeviceDisabled => tonic::Code::FailedPrecondition,
                GitHubProviderError::Scope => tonic::Code::PermissionDenied,
                GitHubProviderError::TimedOut => tonic::Code::DeadlineExceeded,
                GitHubProviderError::InvalidResponse | GitHubProviderError::Unavailable => {
                    tonic::Code::Unavailable
                }
            };
            Status::new(code, error.to_string())
        }
    }
}

pub(super) fn repository_access(
    value: Option<wire::GitHubRepositoryAccess>,
) -> Result<chapchoo_domain::GitHubScope, Status> {
    use chapchoo_domain::{GitHubAccess, GitHubPermission, GitHubRepositoryId, GitHubScope};
    use std::{collections::BTreeMap, num::NonZeroU64};
    let invalid = || Status::invalid_argument("GitHub repository access is invalid");
    let value = value.ok_or_else(invalid)?;
    let account_id = NonZeroU64::new(value.account_id).ok_or_else(invalid)?;
    let repositories = value
        .repository_ids
        .into_iter()
        .map(|id| GitHubRepositoryId::new(id).ok_or_else(invalid))
        .collect::<Result<Vec<_>, _>>()?;
    let mut permissions = BTreeMap::new();
    for grant in value.permissions {
        let permission = match wire::GitHubPermission::try_from(grant.permission) {
            Ok(wire::GitHubPermission::Actions) => GitHubPermission::Actions,
            Ok(wire::GitHubPermission::Contents) => GitHubPermission::Contents,
            Ok(wire::GitHubPermission::Discussions) => GitHubPermission::Discussions,
            Ok(wire::GitHubPermission::Issues) => GitHubPermission::Issues,
            Ok(wire::GitHubPermission::PullRequests) => GitHubPermission::PullRequests,
            _ => return Err(invalid()),
        };
        let access = match wire::GitHubAccess::try_from(grant.access) {
            Ok(wire::GitHubAccess::Read) => GitHubAccess::Read,
            Ok(wire::GitHubAccess::Write) => GitHubAccess::Write,
            _ => return Err(invalid()),
        };
        if permissions.insert(permission, access).is_some() {
            return Err(invalid());
        }
    }
    GitHubScope::new(account_id, repositories, permissions).map_err(|_| invalid())
}

pub(super) fn app_selection(
    value: chapchoo_service::AgentGitHubAppSelection,
) -> wire::AgentGitHubAppSelection {
    use chapchoo_domain::{GitHubAccess, GitHubPermission};
    use chapchoo_service::GitHubAppSourceView;
    use wire::agent_git_hub_app::Source;
    wire::AgentGitHubAppSelection {
        revision: value.revision,
        binding: value.binding.map(|value| {
            let permissions = value
                .scope
                .permissions()
                .iter()
                .map(|(permission, access)| wire::GitHubPermissionGrant {
                    permission: match permission {
                        GitHubPermission::Actions => wire::GitHubPermission::Actions,
                        GitHubPermission::Contents => wire::GitHubPermission::Contents,
                        GitHubPermission::Discussions => wire::GitHubPermission::Discussions,
                        GitHubPermission::Issues => wire::GitHubPermission::Issues,
                        GitHubPermission::PullRequests => wire::GitHubPermission::PullRequests,
                    } as i32,
                    access: match access {
                        GitHubAccess::Read => wire::GitHubAccess::Read,
                        GitHubAccess::Write => wire::GitHubAccess::Write,
                    } as i32,
                })
                .collect();
            let source = match value.source {
                GitHubAppSourceView::User {
                    registration_id,
                    grant_id,
                } => Source::User(wire::GitHubAppUserIdentity {
                    registration_id,
                    grant_id,
                }),
                GitHubAppSourceView::Bot { app_id } => Source::Bot(wire::GitHubAppBotIdentity {
                    app_id: app_id.get(),
                }),
            };
            wire::AgentGitHubApp {
                integration_id: value.id,
                installation_id: value.installation_id.get(),
                repository_access: Some(wire::GitHubRepositoryAccess {
                    account_id: value.scope.account_id().get(),
                    repository_ids: value
                        .scope
                        .repositories()
                        .iter()
                        .map(|id| id.get())
                        .collect(),
                    permissions,
                }),
                actor_id: value.actor_id.get(),
                login: value.login,
                computer_authentication: value.computer_authentication,
                computer_authentication_applied: false,
                source: Some(source),
            }
        }),
    }
}

/// Adapts GitHub commands for a caller already admitted by its product client.
#[derive(Debug)]
pub struct GitHubClient<'a> {
    service: &'a ComputersService,
    actor: OwnerAdmission<'a>,
}

impl<'a> GitHubClient<'a> {
    pub fn new(service: &'a ComputersService, actor: OwnerAdmission<'a>) -> Self {
        Self { service, actor }
    }

    pub async fn git_hub_scope_choices(
        &self,
        request: Request<wire::GitHubScopeChoicesRequest>,
    ) -> Result<Response<wire::GitHubScopeChoices>, Status> {
        use chapchoo_service::GitHubScopeSource;
        use std::num::NonZeroU64;
        use wire::git_hub_scope_choices_request::Source;
        let value = request.into_inner();
        let scope;
        let identity;
        let key;
        let source = match value
            .source
            .ok_or_else(|| Status::invalid_argument("GitHub identity is required"))?
        {
            Source::User(user) => {
                scope = crate::authentication::scope(user.registration_scope.clone())?;
                identity = user;
                GitHubScopeSource::User(chapchoo_service::GitHubGrantTarget {
                    scope: &scope,
                    registration_id: &identity.registration_id,
                    grant_id: &identity.grant_id,
                })
            }
            Source::Bot(bot) => {
                key = chapchoo_service::ExternalSecret::new(bot.private_key)
                    .map_err(|_| Status::invalid_argument("GitHub App private key is required"))?;
                GitHubScopeSource::Bot {
                    app: NonZeroU64::new(bot.app_id)
                        .ok_or_else(|| Status::invalid_argument("GitHub App ID is required"))?,
                    private_key: &key,
                }
            }
        };
        let choices = self
            .service
            .github_scope_choices(
                self.actor,
                &value.agent_id,
                source,
                NonZeroU64::new(value.installation_id),
                value.page.max(1),
                AcceptanceTime::System,
            )
            .await
            .map_err(error)?;
        Ok(Response::new(wire::GitHubScopeChoices {
            installations: choices
                .installations
                .into_iter()
                .map(|choice| wire::GitHubInstallationChoice {
                    id: choice.id.get(),
                    account_id: choice.account_id.get(),
                    account: choice.account,
                    permissions: choice
                        .permissions
                        .into_iter()
                        .map(|(permission, access)| {
                            use chapchoo_domain::{GitHubAccess as A, GitHubPermission as P};
                            let permission = match permission {
                                P::Actions => wire::GitHubPermission::Actions,
                                P::Contents => wire::GitHubPermission::Contents,
                                P::Issues => wire::GitHubPermission::Issues,
                                P::Discussions => wire::GitHubPermission::Discussions,
                                P::PullRequests => wire::GitHubPermission::PullRequests,
                            };
                            let access = match access {
                                A::Read => wire::GitHubAccess::Read,
                                A::Write => wire::GitHubAccess::Write,
                            };
                            wire::GitHubPermissionGrant {
                                permission: permission as i32,
                                access: access as i32,
                            }
                        })
                        .collect(),
                })
                .collect(),
            repositories: choices
                .repositories
                .into_iter()
                .map(|choice| wire::GitHubRepositoryChoice {
                    id: choice.id.get(),
                    full_name: choice.full_name,
                })
                .collect(),
            next_page: choices.next_page.unwrap_or_default(),
            actor_login: choices.actor_login,
        }))
    }

    pub async fn save_git_hub_app(
        &self,
        request: Request<wire::SaveGitHubAppRequest>,
    ) -> Result<Response<wire::GitHubAppRegistration>, Status> {
        let value = request.into_inner();
        let scope = crate::authentication::scope(value.scope)?;
        let secret = chapchoo_service::ExternalSecret::new(value.client_secret)
            .map_err(|_| Status::invalid_argument("A GitHub App client secret is required"))?;
        let registration = self
            .service
            .save_github_app(
                self.actor,
                chapchoo_service::GitHubAppChange {
                    scope: &scope,
                    request_id: &value.request_id,
                    name: &value.name,
                    client_id: &value.client_id,
                    client_secret: &secret,
                    replace: value.replace.as_ref().map(|replace| {
                        chapchoo_service::GitHubAppReplacement {
                            id: &replace.id,
                            revision: &replace.revision,
                        }
                    }),
                },
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(self::registration(registration)))
    }

    pub async fn withdraw_git_hub_app(
        &self,
        request: Request<wire::WithdrawGitHubAppRequest>,
    ) -> Result<Response<()>, Status> {
        let value = request.into_inner();
        let scope = crate::authentication::scope(value.scope)?;
        let registration = value
            .registration
            .ok_or_else(|| Status::invalid_argument("A GitHub App registration is required"))?;
        self.service
            .withdraw_github_app(
                self.actor,
                chapchoo_service::GitHubAppWithdrawal {
                    scope: &scope,
                    registration_id: &registration.id,
                    request_id: &value.request_id,
                    prior_revision: &registration.revision,
                },
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(()))
    }

    pub async fn list_git_hub_apps(
        &self,
        request: Request<wire::GitHubAppsRequest>,
    ) -> Result<Response<wire::GitHubApps>, Status> {
        let value = request.into_inner();
        let scope = crate::authentication::scope(value.scope)?;
        let result = self
            .service
            .github_apps(
                self.actor,
                &scope,
                value.after.as_deref(),
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(wire::GitHubApps {
            items: result.items.into_iter().map(self::registration).collect(),
            next_after: result.next_after,
        }))
    }

    pub async fn list_git_hub_app_grants(
        &self,
        request: Request<wire::GitHubAppGrantsRequest>,
    ) -> Result<Response<wire::GitHubAppGrants>, Status> {
        let value = request.into_inner();
        let scope = crate::authentication::scope(value.scope)?;
        let page = self
            .service
            .github_app_grants(
                self.actor,
                &scope,
                &value.registration_id,
                value.after.as_deref(),
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        let items = page
            .items
            .into_iter()
            .map(|item| wire::GitHubAppGrant {
                id: item.id,
                account_id: item.actor_id.get(),
                login: item.login,
                sign_in_required: item.sign_in_required,
            })
            .collect();
        Ok(Response::new(wire::GitHubAppGrants {
            items,
            next_after: page.next_after,
        }))
    }

    pub async fn start_git_hub_device(
        &self,
        request: Request<wire::StartGitHubDeviceRequest>,
    ) -> Result<Response<wire::GitHubDeviceSession>, Status> {
        let value = request.into_inner();
        let scope = crate::authentication::scope(value.scope)?;
        let result = self
            .service
            .start_github_device(
                self.actor,
                chapchoo_service::GitHubDeviceStart {
                    scope: &scope,
                    registration_id: &value.registration_id,
                    request_id: &value.request_id,
                    reauthorize_grant_id: value.reauthorize_grant_id.as_deref(),
                },
                AcceptanceTime::System,
            )
            .await
            .map_err(self::error)?;
        Ok(Response::new(self::device(result)?))
    }

    pub async fn git_hub_device_status(
        &self,
        request: Request<wire::GitHubDeviceRequest>,
    ) -> Result<Response<wire::GitHubDeviceSession>, Status> {
        let value = request.into_inner();
        let scope = crate::authentication::scope(value.scope)?;
        let result = self
            .service
            .github_device_status(
                self.actor,
                chapchoo_service::GitHubDeviceTarget {
                    scope: &scope,
                    registration_id: &value.registration_id,
                    session_id: &value.session_id,
                    poll_id: None,
                },
                AcceptanceTime::System,
            )
            .await
            .map_err(self::error)?;
        Ok(Response::new(self::device(result)?))
    }

    pub async fn poll_git_hub_device(
        &self,
        request: Request<wire::GitHubDeviceRequest>,
    ) -> Result<Response<wire::GitHubDeviceSession>, Status> {
        let value = request.into_inner();
        let scope = crate::authentication::scope(value.scope)?;
        let result = self
            .service
            .poll_github_device(
                self.actor,
                chapchoo_service::GitHubDeviceTarget {
                    scope: &scope,
                    registration_id: &value.registration_id,
                    session_id: &value.session_id,
                    poll_id: None,
                },
                AcceptanceTime::System,
            )
            .await
            .map_err(self::error)?;
        Ok(Response::new(self::device(result)?))
    }

    pub async fn cancel_git_hub_device(
        &self,
        request: Request<wire::GitHubDeviceRequest>,
    ) -> Result<Response<wire::GitHubDeviceSession>, Status> {
        let value = request.into_inner();
        let scope = crate::authentication::scope(value.scope)?;
        let result = self
            .service
            .cancel_github_device(
                self.actor,
                chapchoo_service::GitHubDeviceTarget {
                    scope: &scope,
                    registration_id: &value.registration_id,
                    session_id: &value.session_id,
                    poll_id: None,
                },
                AcceptanceTime::System,
            )
            .await
            .map_err(self::error)?;
        Ok(Response::new(self::device(result)?))
    }

    pub async fn get_git_hub_app(
        &self,
        request: Request<wire::AgentRequest>,
    ) -> Result<Response<wire::AgentGitHubAppSelection>, Status> {
        let value = request.into_inner();
        let selection = self
            .service
            .agent_github_app(self.actor, &value.agent_id, AcceptanceTime::System)
            .await
            .map_err(status)?;
        let mut response = self::app_selection(selection);
        if let (Some(binding), Some(revision)) = (&mut response.binding, &response.revision)
            && binding.computer_authentication
        {
            binding.computer_authentication_applied = self
                .service
                .github_computer_authentication_applied(
                    self.actor,
                    &value.agent_id,
                    revision,
                    AcceptanceTime::System,
                )
                .await
                .map_err(status)?;
        }
        Ok(Response::new(response))
    }

    pub async fn select_git_hub_app(
        &self,
        request: Request<wire::SelectGitHubAppRequest>,
    ) -> Result<Response<wire::AgentIntegrationReceipt>, Status> {
        use chapchoo_service::{GitHubAppSelection, GitHubAppSource};
        use std::num::NonZeroU64;
        use wire::select_git_hub_app_request::Source;
        let value = request.into_inner();
        let installation_id = NonZeroU64::new(value.installation_id)
            .ok_or_else(|| Status::invalid_argument("A GitHub App installation is required"))?;
        let access = self::repository_access(value.repository_access)?;
        let (source, scope, key, grant_id, registration_id);
        match value.source {
            Some(Source::User(user)) => {
                scope = Some(crate::authentication::scope(user.registration_scope)?);
                grant_id = user.grant_id;
                registration_id = user.registration_id;
                source = GitHubAppSource::User {
                    grant_id: &grant_id,
                    registration_id: &registration_id,
                };
            }
            Some(Source::Bot(bot)) => {
                let app_id = NonZeroU64::new(bot.app_id)
                    .ok_or_else(|| Status::invalid_argument("A GitHub App identity is required"))?;
                key = chapchoo_service::ExternalSecret::new(bot.private_key).map_err(|_| {
                    Status::invalid_argument("A GitHub App private key is required")
                })?;
                scope = None;
                source = GitHubAppSource::Bot {
                    app_id,
                    private_key: &key,
                };
            }
            None => {
                return Err(Status::invalid_argument(
                    "A GitHub App authorization is required",
                ));
            }
        }
        let receipt = self
            .service
            .select_github_app(
                self.actor,
                &GitHubAppSelection {
                    agent_id: &value.agent_id,
                    request_id: &value.request_id,
                    prior_revision: value.prior_revision.as_deref(),
                    installation_id,
                    scope: &access,
                    source,
                    computer_authentication: value.computer_authentication,
                },
                scope.as_ref(),
                AcceptanceTime::System,
            )
            .await
            .map_err(self::error)?;
        Ok(Response::new(integrations::receipt(receipt)?))
    }

    pub async fn register_git_hub_pat(
        &self,
        request: Request<wire::RegisterGitHubPatRequest>,
    ) -> Result<Response<wire::GitHubPatGrant>, Status> {
        let value = request.into_inner();
        let pat = chapchoo_service::ExternalSecret::new(value.token)
            .map_err(|_| Status::invalid_argument("A GitHub personal access token is required"))?;
        let grant = self
            .service
            .register_github_pat(self.actor, &value.request_id, &pat, AcceptanceTime::System)
            .await
            .map_err(self::error)?;
        Ok(Response::new(self::grant(grant)))
    }

    pub async fn list_git_hub_pat_grants(
        &self,
        request: Request<wire::GitHubPatPageRequest>,
    ) -> Result<Response<wire::GitHubPatGrants>, Status> {
        let value = request.into_inner();
        let page = self
            .service
            .github_pat_grants(self.actor, value.after.as_deref(), AcceptanceTime::System)
            .await
            .map_err(status)?;
        Ok(Response::new(wire::GitHubPatGrants {
            items: page.items.into_iter().map(self::grant).collect(),
            next_after: page.next_after,
        }))
    }

    pub async fn get_git_hub_pat(
        &self,
        request: Request<wire::AgentRequest>,
    ) -> Result<Response<wire::AgentGitHubPatSelection>, Status> {
        let value = request.into_inner();
        let selection = self
            .service
            .agent_github_pat(self.actor, &value.agent_id, AcceptanceTime::System)
            .await
            .map_err(status)?;
        let mut response = self::selection(selection);
        if let (Some(binding), Some(revision)) = (&mut response.binding, &response.revision)
            && binding.computer_authentication
        {
            binding.computer_authentication_applied = self
                .service
                .github_computer_authentication_applied(
                    self.actor,
                    &value.agent_id,
                    revision,
                    AcceptanceTime::System,
                )
                .await
                .map_err(status)?;
        }
        Ok(Response::new(response))
    }

    pub async fn integration_result(
        &self,
        request: Request<wire::AgentIntegrationResultRequest>,
    ) -> Result<Response<wire::AgentIntegrationResult>, Status> {
        let value = request.into_inner();
        let receipt = self
            .service
            .agent_integration_result(
                self.actor,
                &value.agent_id,
                &value.request_id,
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?
            .map(integrations::receipt)
            .transpose()?;
        Ok(Response::new(wire::AgentIntegrationResult { receipt }))
    }

    pub async fn change_git_hub_pat(
        &self,
        request: Request<wire::ChangeGitHubPatRequest>,
    ) -> Result<Response<wire::AgentIntegrationReceipt>, Status> {
        let value = request.into_inner();
        let change = self::change(value.change.as_ref())?;
        let receipt = self
            .service
            .change_agent_github_pat(
                self.actor,
                &value.agent_id,
                &value.request_id,
                value.prior_revision.as_deref(),
                change,
                AcceptanceTime::System,
            )
            .await
            .map_err(self::error)?;
        Ok(Response::new(integrations::receipt(receipt)?))
    }
}
