use super::{DesktopError, DesktopResult, Host, now, prepare_workspace};
use chapchoo_crypto::ExternalSecret;
use chapchoo_domain::{ConversationTarget, ConversationText, SnapshotId};
use chapchoo_persistence::{
    AcceptConversationInput, AgentProfileImage, AgentSummary, AuthenticationAcceptedResult,
    AuthenticationKind, AuthenticationScope, AuthenticationSummary, CreateAgentProfile,
    CreateLocalAgent, DeviceAuthenticationState, LocalAgentSave, RegisterApiKey,
    RetryConversationInput, StandaloneCodexSource, StartDeviceAuthentication, UpdateAgentProfile,
};
use chapchoo_service::{AcceptanceTime, AuthenticationProgress};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CodexSource {
    Managed,
    Local,
}
impl From<StandaloneCodexSource> for CodexSource {
    fn from(source: StandaloneCodexSource) -> Self {
        match source {
            StandaloneCodexSource::Managed => Self::Managed,
            StandaloneCodexSource::Local => Self::Local,
        }
    }
}
impl From<CodexSource> for StandaloneCodexSource {
    fn from(source: CodexSource) -> Self {
        match source {
            CodexSource::Managed => Self::Managed,
            CodexSource::Local => Self::Local,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DesktopStartup {
    codex_source: CodexSource,
}

pub(super) async fn desktop_start(host: &Host) -> DesktopResult<DesktopStartup> {
    let source = host.store.standalone_codex_source(&host.owner).await?;
    Ok(DesktopStartup {
        codex_source: source.into(),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Agent {
    id: String,
    name: String,
    handle: String,
    image_id: String,
    image_asset_key: String,
    palette_key: String,
    authentication_name: Option<String>,
}
impl From<AgentSummary> for Agent {
    fn from(value: AgentSummary) -> Self {
        Self {
            id: value.id,
            name: value.name,
            handle: value.handle,
            image_id: value.image_id,
            image_asset_key: value.image_asset_key,
            palette_key: value.palette_key,
            authentication_name: value
                .authentication
                .map(|authentication| authentication.name),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ProfileDraft {
    name: String,
    image_id: String,
    palette_key: String,
}

pub(super) async fn desktop_get_system_prompt(
    host: &Host,
    agent_id: String,
) -> DesktopResult<String> {
    host.check()?;
    Ok(host
        .store
        .system_prompt(&host.owner, &agent_id, now()?)
        .await?)
}

pub(super) async fn desktop_save_system_prompt(
    host: &Host,
    agent_id: String,
    content: String,
) -> DesktopResult<String> {
    host.check()?;
    Ok(host
        .store
        .save_system_prompt(&host.owner, &agent_id, &content, now()?)
        .await?)
}

pub(super) async fn desktop_update_agent_profile(
    host: &Host,
    agent_id: String,
    draft: ProfileDraft,
    expected: ProfileDraft,
) -> DesktopResult<Agent> {
    Ok(host
        .store
        .update_local_agent_profile(
            &host.owner,
            &agent_id,
            &UpdateAgentProfile {
                name: draft.name,
                image_id: draft.image_id,
                palette_key: draft.palette_key,
            },
            &UpdateAgentProfile {
                name: expected.name,
                image_id: expected.image_id,
                palette_key: expected.palette_key,
            },
            now()?,
        )
        .await?
        .into())
}

pub(super) async fn desktop_check_agent_handle(
    host: &Host,
    candidate: String,
) -> DesktopResult<bool> {
    Ok(host
        .store
        .local_agent_handle_available(&host.owner, &candidate)
        .await?)
}

pub(super) async fn desktop_agents(
    host: &Host,
    after: Option<String>,
) -> DesktopResult<Vec<Agent>> {
    Ok(host
        .store
        .local_agents(&host.owner, after.as_deref(), 50, now()?)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ModelConnection {
    id: String,
    name: String,
    kind: &'static str,
    created_at: i64,
    email: Option<String>,
}
impl From<AuthenticationSummary> for ModelConnection {
    fn from(value: AuthenticationSummary) -> Self {
        Self {
            id: value.id,
            name: value.name,
            created_at: value.created_at,
            email: value.email,
            kind: match value.kind {
                AuthenticationKind::ChatGpt => "chat_gpt",
                AuthenticationKind::OpenAiApiKey => "openai_api_key",
            },
        }
    }
}

pub(super) async fn desktop_connections(
    host: &Host,
    after: Option<String>,
) -> DesktopResult<Vec<ModelConnection>> {
    Ok(host
        .device
        .list(
            &host.owner,
            &AuthenticationScope::Personal,
            after.as_deref(),
            50,
            now()?,
        )
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub(super) async fn desktop_register_key(
    host: &Host,
    request_id: String,
    name: String,
    key: String,
) -> DesktopResult<ModelConnection> {
    let draft = RegisterApiKey {
        scope: AuthenticationScope::Personal,
        request_id,
        name,
        key: ExternalSecret::new(key.into_bytes()).map_err(|_| DesktopError::InvalidInput)?,
    };
    let AuthenticationAcceptedResult::Record { authentication_id } = host
        .device
        .register_key(&host.owner, &draft, now()?)
        .await?
    else {
        return Err(DesktopError::Unavailable);
    };
    Ok(host
        .device
        .get(
            &host.owner,
            &AuthenticationScope::Personal,
            &authentication_id,
            now()?,
        )
        .await?
        .into())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DeviceProgress {
    attempt_id: String,
    expires_at: i64,
    state: DeviceState,
}
#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum DeviceState {
    Starting,
    Pending {
        user_code: String,
        next_check_at: i64,
    },
    Checking,
    Exchanging,
    Registered {
        authentication_id: String,
    },
    Cancelled,
    Expired,
    Failed,
    Superseded,
    Uncertain,
}
impl From<AuthenticationProgress> for DeviceProgress {
    fn from(value: AuthenticationProgress) -> Self {
        let status = match value {
            AuthenticationProgress::Current(status)
            | AuthenticationProgress::ProviderFailure { status, .. } => status,
        };
        let state = match status.state {
            DeviceAuthenticationState::Starting => DeviceState::Starting,
            DeviceAuthenticationState::Pending {
                user_code,
                next_check_at,
            } => DeviceState::Pending {
                user_code,
                next_check_at,
            },
            DeviceAuthenticationState::Checking => DeviceState::Checking,
            DeviceAuthenticationState::Exchanging => DeviceState::Exchanging,
            DeviceAuthenticationState::Registered { authentication_id } => {
                DeviceState::Registered { authentication_id }
            }
            DeviceAuthenticationState::Cancelled => DeviceState::Cancelled,
            DeviceAuthenticationState::Expired => DeviceState::Expired,
            DeviceAuthenticationState::Failed => DeviceState::Failed,
            DeviceAuthenticationState::Superseded => DeviceState::Superseded,
            DeviceAuthenticationState::Uncertain => DeviceState::Uncertain,
        };
        Self {
            attempt_id: status.attempt_id,
            expires_at: status.expires_at,
            state,
        }
    }
}

pub(super) async fn desktop_start_device(
    host: &Host,
    request_id: String,
    name: String,
) -> DesktopResult<DeviceProgress> {
    let draft = StartDeviceAuthentication {
        scope: AuthenticationScope::Personal,
        request_id,
        name,
        target: None,
    };
    Ok(host
        .device
        .start_device(&host.owner, draft, AcceptanceTime::System)
        .await?
        .into())
}
pub(super) async fn desktop_poll_device(
    host: &Host,
    attempt_id: String,
) -> DesktopResult<DeviceProgress> {
    Ok(host
        .device
        .poll_device(&host.owner, attempt_id, AcceptanceTime::System)
        .await?
        .into())
}
pub(super) async fn desktop_cancel_device(
    host: &Host,
    attempt_id: String,
    request_id: String,
) -> DesktopResult<DeviceProgress> {
    Ok(host
        .device
        .cancel_device(&host.owner, &attempt_id, &request_id, now()?)
        .await?
        .into())
}

pub(super) async fn desktop_open_device() -> DesktopResult<()> {
    let status = tokio::process::Command::new("/usr/bin/open")
        .arg(chapchoo_openai_auth::DEVICE_VERIFICATION_URI)
        .status()
        .await
        .map_err(|_| DesktopError::Unavailable)?;
    if !status.success() {
        return Err(DesktopError::Unavailable);
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Profile {
    id: String,
    name: String,
    asset_key: String,
}
impl From<AgentProfileImage> for Profile {
    fn from(value: AgentProfileImage) -> Self {
        Self {
            id: value.id,
            name: value.internal_name,
            asset_key: value.asset_key,
        }
    }
}
pub(super) async fn desktop_profiles(
    host: &Host,
    after: Option<String>,
) -> DesktopResult<Vec<Profile>> {
    Ok(host
        .store
        .agent_profile_images(&host.owner, after.as_deref(), 50, now()?)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AgentDraft {
    request_id: String,
    name: String,
    handle: String,
    image_id: String,
    palette_key: String,
    authentication_id: String,
}
pub(super) async fn desktop_create_agent(host: &Host, draft: AgentDraft) -> DesktopResult<Agent> {
    let draft = CreateLocalAgent {
        request_id: draft.request_id,
        name: draft.name,
        authentication_id: draft.authentication_id,
        profile: CreateAgentProfile {
            handle: draft.handle,
            image_id: draft.image_id,
            palette_key: draft.palette_key,
        },
    };
    Ok(create_local(host, draft).await?.into())
}

pub(super) async fn create_local(
    host: &Host,
    draft: CreateLocalAgent,
) -> DesktopResult<AgentSummary> {
    let result = host
        .store
        .reserve_local_agent(&host.owner, &draft, now()?)
        .await?;
    let result = match result {
        LocalAgentSave::Prepare(intent) => {
            prepare_workspace(host.root.clone(), &host.store, &host.owner, &intent).await?;
            host.store
                .reserve_local_agent(&host.owner, &draft, now()?)
                .await?
        }
        ready => ready,
    };
    match result {
        LocalAgentSave::Ready(agent) => Ok(*agent),
        LocalAgentSave::Removed => Err(DesktopError::NotFound),
        LocalAgentSave::Prepare(_) => Err(DesktopError::Workspace),
    }
}

pub(super) async fn desktop_codex_source(host: &Host, source: CodexSource) -> DesktopResult<()> {
    host.set_codex_source(source.into()).await?;
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MessageDraft {
    agent_id: String,
    conversation_id: Option<String>,
    request_id: String,
    snapshot: Option<String>,
    text: String,
    expires_at: Option<i64>,
    #[serde(default)]
    upload_ids: Vec<String>,
    #[serde(default)]
    independent: bool,
    retry_parent: Option<super::chat::inputs::AttemptKey>,
}
pub(super) async fn submit_text(
    host: &Host,
    draft: MessageDraft,
) -> DesktopResult<chapchoo_service::ConversationInputAcceptance> {
    let upload_ids = draft.upload_ids;
    if !upload_ids.is_empty() && host.attachments.is_none() {
        return Err(DesktopError::InputNotAdmitted);
    }
    let independent = draft.independent;
    let expires_at = draft.expires_at;
    let check_expiry = || -> DesktopResult<()> {
        if let Some(expires_at) = expires_at
            && chapchoo_service::AcceptanceTime::System.now()? >= expires_at
        {
            return Err(DesktopError::InputNotAdmitted);
        }
        Ok(())
    };
    check_expiry()?;
    let parent = draft
        .retry_parent
        .map(|key| key.retry_parent(&draft.agent_id))
        .transpose()?;
    let draft = AcceptConversationInput {
        agent_id: draft.agent_id,
        conversation_id: draft.conversation_id,
        request_id: draft.request_id,
        text: ConversationText::parse(draft.text).map_err(|_| DesktopError::InvalidInput)?,
        target: draft
            .snapshot
            .map(SnapshotId::parse)
            .transpose()
            .map_err(|_| DesktopError::InvalidInput)?
            .map_or(ConversationTarget::NotStarted, ConversationTarget::Snapshot),
    };
    host.ensure_execution(&draft.agent_id)
        .await
        .map_err(|error| match error {
            DesktopError::Unavailable => DesktopError::InputNotAdmitted,
            _ => error,
        })?;
    check_expiry()?;
    let result = if independent {
        host.input
            .accept_independent(
                chapchoo_service::InputSubmitter::Local(host.owner.clone()),
                draft,
                upload_ids,
                parent,
                AcceptanceTime::System,
            )
            .await
    } else {
        host.input
            .accept_local_with_uploads(
                host.owner.clone(),
                draft,
                upload_ids,
                AcceptanceTime::System,
            )
            .await
    };
    result.map_err(|error| match error.reason() {
        chapchoo_service::DomainReason::PermissionDenied
        | chapchoo_service::DomainReason::CapacityExhausted => DesktopError::InputNotAdmitted,
        _ => DesktopError::from(error),
    })
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RetryDraft {
    agent_id: String,
    conversation_id: String,
    snapshot: Option<String>,
    original_input_id: String,
    original_request_id: String,
    request_id: String,
}

pub(super) async fn retry_input(
    host: &Host,
    draft: RetryDraft,
) -> DesktopResult<chapchoo_service::ConversationInputAcceptance> {
    let target = draft
        .snapshot
        .map(SnapshotId::parse)
        .transpose()
        .map_err(|_| DesktopError::InvalidInput)?
        .map_or(ConversationTarget::NotStarted, ConversationTarget::Snapshot);
    host.ensure_execution(&draft.agent_id).await?;
    Ok(host
        .input
        .retry_local(
            host.owner.clone(),
            RetryConversationInput {
                agent_id: draft.agent_id,
                conversation_id: draft.conversation_id,
                target,
                original_input_id: draft.original_input_id,
                original_request_id: draft.original_request_id,
                request_id: draft.request_id,
            },
            AcceptanceTime::System,
        )
        .await?)
}
