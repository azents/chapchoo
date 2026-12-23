//! Values which cross the GitHub authorization and persistence boundaries.

use std::{collections::BTreeMap, num::NonZeroU64};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GitHubRepositoryId(NonZeroU64);

impl GitHubRepositoryId {
    pub const fn new(value: u64) -> Option<Self> {
        match NonZeroU64::new(value) {
            Some(id) => Some(Self(id)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitHubPermission {
    Actions,
    Contents,
    Discussions,
    Issues,
    PullRequests,
}

impl GitHubPermission {
    pub const fn provider_name(self) -> &'static str {
        match self {
            Self::Actions => "actions",
            Self::Contents => "contents",
            Self::Discussions => "discussions",
            Self::Issues => "issues",
            Self::PullRequests => "pull_requests",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitHubAccess {
    Read,
    Write,
}

impl GitHubAccess {
    pub const fn provider_name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubScope {
    account_id: NonZeroU64,
    repositories: Vec<GitHubRepositoryId>,
    permissions: BTreeMap<GitHubPermission, GitHubAccess>,
}

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
#[error("GitHub access must include an account, distinct repositories and at least one permission")]
pub struct InvalidGitHubScope;

impl GitHubScope {
    pub const MAX_REPOSITORIES: usize = 500;

    pub fn new(
        account_id: NonZeroU64,
        mut repositories: Vec<GitHubRepositoryId>,
        permissions: BTreeMap<GitHubPermission, GitHubAccess>,
    ) -> Result<Self, InvalidGitHubScope> {
        if repositories.is_empty()
            || repositories.len() > Self::MAX_REPOSITORIES
            || permissions.is_empty()
        {
            return Err(InvalidGitHubScope);
        }
        repositories.sort_unstable();
        if repositories.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(InvalidGitHubScope);
        }
        Ok(Self {
            account_id,
            repositories,
            permissions,
        })
    }

    pub const fn account_id(&self) -> NonZeroU64 {
        self.account_id
    }

    pub fn repositories(&self) -> &[GitHubRepositoryId] {
        &self.repositories
    }

    pub const fn permissions(&self) -> &BTreeMap<GitHubPermission, GitHubAccess> {
        &self.permissions
    }

    /// GitHub always includes read access to repository metadata.
    pub fn matches_permissions(&self, actual: &BTreeMap<String, String>) -> bool {
        self.permissions.iter().all(|(name, access)| {
            actual
                .get(name.provider_name())
                .is_some_and(|value| value == access.provider_name())
        }) && actual.iter().all(|(name, access)| {
            (name == "metadata" && access == "read")
                || self
                    .permissions
                    .iter()
                    .any(|(expected_name, expected_access)| {
                        name == expected_name.provider_name()
                            && access == expected_access.provider_name()
                    })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_selected_grant_and_mandatory_metadata_are_accepted()
    -> Result<(), Box<dyn std::error::Error>> {
        let owner = NonZeroU64::new(2).ok_or(InvalidGitHubScope)?;
        let repo = GitHubRepositoryId::new(7).ok_or(InvalidGitHubScope)?;
        let permissions = BTreeMap::from([(GitHubPermission::Contents, GitHubAccess::Read)]);
        assert!(GitHubScope::new(owner, vec![repo, repo], permissions.clone()).is_err());
        assert!(GitHubScope::new(owner, vec![], permissions.clone()).is_err());
        let scope = GitHubScope::new(owner, vec![repo], permissions)?;
        let mut actual = BTreeMap::from([
            ("metadata".to_owned(), "read".to_owned()),
            ("contents".to_owned(), "read".to_owned()),
        ]);
        assert!(scope.matches_permissions(&actual));
        actual.insert("contents".to_owned(), "write".to_owned());
        assert!(!scope.matches_permissions(&actual));
        actual.insert("contents".to_owned(), "read".to_owned());
        actual.insert("issues".to_owned(), "read".to_owned());
        assert!(!scope.matches_permissions(&actual));
        actual.clear();
        assert!(!scope.matches_permissions(&actual));
        Ok(())
    }
}
