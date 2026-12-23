use chapchoo_protocol::computers as wire;
use chapchoo_service::{
    AgentGitHubPatSelection, GitHubConnectionError, GitHubPatChange, GitHubPatGrant,
    github::GitHubProviderError,
};
use tonic::Status;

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
                source: Some(source),
            }
        }),
    }
}
