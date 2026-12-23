//! GitHub provider operations. Callers own authorization, deadlines and persistence.

mod provider;

pub use provider::{
    DeviceChallenge, DevicePoll, GitHubActor, GitHubBotGrant, GitHubCredential, GitHubProvider,
    GitHubProviderError, GitHubScopeRequest, GitHubUserGrant,
};
