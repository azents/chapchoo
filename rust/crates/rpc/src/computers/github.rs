use chapchoo_protocol::computers as wire;
use chapchoo_service::{
    AgentGitHubPatSelection, GitHubConnectionError, GitHubPatChange, GitHubPatGrant,
    github::GitHubProviderError,
};
use tonic::Status;

use crate::status::status;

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
                GitHubProviderError::Rejected => tonic::Code::FailedPrecondition,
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
