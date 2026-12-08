use super::{DesktopError, DesktopResult, DesktopState, Host, now, prepare_workspace};
use chapchoo_crypto::ExternalSecret;
use chapchoo_domain::{ConversationSource, ConversationTarget, ConversationText, SnapshotId};
use chapchoo_persistence::{
    AcceptConversationInput, AgentProfileImage, AgentSummary, AuthenticationAcceptedResult,
    AuthenticationKind, AuthenticationScope, AuthenticationSummary, ConversationAnswer,
    ConversationDeliveryTarget, ConversationForeground, ConversationInputDelivery,
    ConversationInputOutcome, ConversationInputPreparation, ConversationInputScope,
    ConversationMessageRead, ConversationMessageRole, ConversationMessageScope,
    ConversationMessageWindow, ConversationPreparationFailure, ConversationPreparationOutcome,
    ConversationPreparationState, ConversationRequestKind, CreateAgentProfile, CreateLocalAgent,
    DeviceAuthenticationState, LocalAgentSave, RegisterApiKey, RetryConversationInput,
    StandaloneCodexSource, StartDeviceAuthentication,
};
use chapchoo_service::{AcceptanceTime, AuthenticationProgress, ConversationAnswerDraft};
use serde::{Deserialize, Serialize};
use tauri::State;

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

#[tauri::command]
pub(super) async fn desktop_start(state: State<'_, DesktopState>) -> DesktopResult<DesktopStartup> {
    let host = state.host().await?;
    let install = host.store.bootstrap_standalone(now()?).await?;
    Ok(DesktopStartup {
        codex_source: install.codex_source.into(),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Agent {
    id: String,
    name: String,
    handle: String,
    image_asset_key: String,
    palette_key: String,
}
impl From<AgentSummary> for Agent {
    fn from(value: AgentSummary) -> Self {
        Self {
            id: value.id,
            name: value.name,
            handle: value.handle,
            image_asset_key: value.image_asset_key,
            palette_key: value.palette_key,
        }
    }
}

#[tauri::command]
pub(super) async fn desktop_agents(
    state: State<'_, DesktopState>,
    after: Option<String>,
) -> DesktopResult<Vec<Agent>> {
    let host = state.host().await?;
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
}
impl From<AuthenticationSummary> for ModelConnection {
    fn from(value: AuthenticationSummary) -> Self {
        Self {
            id: value.id,
            name: value.name,
            kind: match value.kind {
                AuthenticationKind::ChatGpt => "chat_gpt",
                AuthenticationKind::OpenAiApiKey => "openai_api_key",
            },
        }
    }
}

#[tauri::command]
pub(super) async fn desktop_connections(
    state: State<'_, DesktopState>,
    after: Option<String>,
) -> DesktopResult<Vec<ModelConnection>> {
    let host = state.host().await?;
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

#[tauri::command]
pub(super) async fn desktop_register_key(
    state: State<'_, DesktopState>,
    request_id: String,
    name: String,
    key: String,
) -> DesktopResult<ModelConnection> {
    let host = state.host().await?;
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

#[tauri::command]
pub(super) async fn desktop_start_device(
    state: State<'_, DesktopState>,
    request_id: String,
    name: String,
) -> DesktopResult<DeviceProgress> {
    let host = state.host().await?;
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
#[tauri::command]
pub(super) async fn desktop_poll_device(
    state: State<'_, DesktopState>,
    attempt_id: String,
) -> DesktopResult<DeviceProgress> {
    let host = state.host().await?;
    Ok(host
        .device
        .poll_device(&host.owner, attempt_id, AcceptanceTime::System)
        .await?
        .into())
}
#[tauri::command]
pub(super) async fn desktop_cancel_device(
    state: State<'_, DesktopState>,
    attempt_id: String,
    request_id: String,
) -> DesktopResult<DeviceProgress> {
    let host = state.host().await?;
    Ok(host
        .device
        .cancel_device(&host.owner, &attempt_id, &request_id, now()?)
        .await?
        .into())
}

#[tauri::command]
pub(super) async fn desktop_open_device(state: State<'_, DesktopState>) -> DesktopResult<()> {
    state.host().await?;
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
#[tauri::command]
pub(super) async fn desktop_profiles(
    state: State<'_, DesktopState>,
    after: Option<String>,
) -> DesktopResult<Vec<Profile>> {
    let host = state.host().await?;
    Ok(host
        .store
        .agent_profile_images(&host.owner, after.as_deref(), 50, now()?)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AgentDraft {
    request_id: String,
    name: String,
    handle: String,
    image_id: String,
    palette_key: String,
    authentication_id: String,
}
#[tauri::command]
pub(super) async fn desktop_create_agent(
    state: State<'_, DesktopState>,
    draft: AgentDraft,
) -> DesktopResult<Agent> {
    let host = state.host().await?;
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
        LocalAgentSave::Ready(agent) => Ok((*agent).into()),
        LocalAgentSave::Removed => Err(DesktopError::NotFound),
        LocalAgentSave::Prepare(_) => Err(DesktopError::Workspace),
    }
}

#[tauri::command]
pub(super) async fn desktop_codex_source(
    state: State<'_, DesktopState>,
    source: CodexSource,
) -> DesktopResult<()> {
    let host = state.host().await?;
    host.set_codex_source(source.into()).await?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MessageReceipt {
    id: String,
    role: &'static str,
    order: i64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DesktopConversation {
    id: String,
    source: &'static str,
    snapshot: Option<String>,
    messages: Vec<MessageReceipt>,
    pending_input: Option<PendingInput>,
    completed_input: bool,
    activity: Option<&'static str>,
    approvals: Vec<Approval>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Approval {
    responder_token: String,
    title: String,
    description: Option<String>,
    choices: Vec<ApprovalChoice>,
}

#[derive(Serialize)]
struct ApprovalChoice {
    id: String,
    label: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PendingInput {
    id: String,
    conversation_id: String,
    request_id: String,
    status: InputStatus,
}

#[tauri::command]
pub(super) async fn desktop_conversation(
    state: State<'_, DesktopState>,
    agent_id: String,
    before: Option<i64>,
    request_id: Option<String>,
) -> DesktopResult<Option<DesktopConversation>> {
    let host = state.host().await?;
    let Some(conversation) = host
        .store
        .current_conversation(&host.owner, &agent_id, now()?)
        .await?
    else {
        return Ok(None);
    };
    let scope = ConversationMessageScope {
        agent_id: &agent_id,
        conversation_id: &conversation.id,
    };
    let window = before.map_or(
        ConversationMessageWindow::Latest,
        ConversationMessageWindow::Before,
    );
    let messages = host
        .store
        .conversation_messages(&host.owner, &scope, window, 25, now()?)
        .await?;
    let native = host
        .store
        .conversation_native_observation(&host.owner, &agent_id, &conversation.id, now()?)
        .await?;
    let activity = native.as_ref().map(|value| match value.foreground {
        ConversationForeground::Idle => "idle",
        ConversationForeground::Running | ConversationForeground::OtherActive => "running",
        ConversationForeground::RequiresAction => "requires_action",
    });
    let mut approvals = Vec::new();
    if let Some(value) = native
        && matches!(conversation.source, ConversationSource::Ready { .. })
        && conversation.source.snapshot() == Some(&value.target.snapshot)
    {
        let requests = host
            .store
            .conversation_live_requests(
                &host.owner,
                &agent_id,
                &conversation.id,
                &value.target,
                now()?,
            )
            .await?;
        for request in requests {
            if request.kind != ConversationRequestKind::Permission
                || request.answer_request_id.is_some()
            {
                continue;
            }
            let question = host
                .conversation
                .permission_question(
                    (&host.owner).into(),
                    &scope,
                    &value.target,
                    &request.responder_token,
                    now()?,
                )
                .await?;
            approvals.push(Approval {
                responder_token: request.responder_token,
                title: question.title,
                description: question.description,
                choices: question
                    .options
                    .into_iter()
                    .map(|option| ApprovalChoice {
                        id: option.option_id.to_string(),
                        label: option.name,
                    })
                    .collect(),
            });
        }
    }
    let mut pending_input = None;
    if before.is_none() {
        let input_target = conversation
            .source
            .snapshot()
            .map_or(ConversationTarget::NotStarted, |snapshot| {
                ConversationTarget::Snapshot(snapshot.clone())
            });
        let retained = host
            .store
            .conversation_inputs(
                &host.owner,
                &ConversationInputScope {
                    agent_id: &agent_id,
                    conversation_id: &conversation.id,
                    target: &input_target,
                },
                None,
                1,
                now()?,
            )
            .await;
        match retained {
            Ok(retained) => {
                if let Some(input) = retained.into_iter().next()
                    && let Some(status) = input_status(
                        &host,
                        &agent_id,
                        &conversation.id,
                        &input.reference.request_id,
                        &input.reference.id,
                    )
                    .await?
                    && status.delivery != "delivered"
                {
                    pending_input = Some(PendingInput {
                        id: input.reference.id,
                        conversation_id: conversation.id.clone(),
                        request_id: input.reference.request_id,
                        status,
                    });
                }
            }
            Err(chapchoo_persistence::StoreError::Conflict) => {}
            Err(error) => return Err(error.into()),
        }
    }
    let completed_input = if let Some(request_id) = request_id {
        host.store
            .local_conversation_input_completed(
                &host.owner,
                &agent_id,
                &conversation.id,
                &request_id,
                now()?,
            )
            .await?
    } else {
        false
    };
    Ok(Some(DesktopConversation {
        id: conversation.id,
        snapshot: conversation
            .source
            .snapshot()
            .map(|snapshot| snapshot.as_str().to_owned()),
        source: match conversation.source {
            ConversationSource::NotStarted => "not_started",
            ConversationSource::Loading { .. } => "loading",
            ConversationSource::Ready { .. } => "ready",
        },
        messages: messages
            .messages
            .into_iter()
            .map(|record| MessageReceipt {
                id: record.receipt.id,
                role: match record.receipt.role {
                    ConversationMessageRole::User => "user",
                    ConversationMessageRole::Agent => "agent",
                },
                order: record.receipt.receipt_order,
            })
            .collect(),
        pending_input,
        completed_input,
        activity,
        approvals,
    }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MessageChunk {
    bytes: Vec<u8>,
    total_bytes: i64,
}
#[tauri::command]
pub(super) async fn desktop_read_message(
    state: State<'_, DesktopState>,
    agent_id: String,
    conversation_id: String,
    message_id: String,
    offset: u32,
) -> DesktopResult<MessageChunk> {
    let host = state.host().await?;
    let chunk = host
        .store
        .conversation_message_chunk(
            &host.owner,
            &ConversationMessageRead {
                scope: ConversationMessageScope {
                    agent_id: &agent_id,
                    conversation_id: &conversation_id,
                },
                message_id: &message_id,
                offset,
                length: 32 * 1024,
            },
            now()?,
        )
        .await?;
    Ok(MessageChunk {
        bytes: chunk.bytes,
        total_bytes: chunk.total_bytes,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MessageDraft {
    agent_id: String,
    conversation_id: Option<String>,
    request_id: String,
    snapshot: Option<String>,
    text: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InputAcceptance {
    id: String,
    conversation_id: String,
}
#[tauri::command]
pub(super) async fn desktop_send(
    state: State<'_, DesktopState>,
    draft: MessageDraft,
) -> DesktopResult<InputAcceptance> {
    let host = state.host().await?;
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
    host.ensure_execution(&draft.agent_id).await?;
    let result = host
        .input
        .accept_local(host.owner.clone(), draft, AcceptanceTime::System)
        .await?;
    Ok(InputAcceptance {
        id: result.id,
        conversation_id: result.conversation_id,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RetryDraft {
    agent_id: String,
    conversation_id: String,
    snapshot: Option<String>,
    original_input_id: String,
    original_request_id: String,
    request_id: String,
}

#[tauri::command]
pub(super) async fn desktop_retry(
    state: State<'_, DesktopState>,
    draft: RetryDraft,
) -> DesktopResult<InputAcceptance> {
    let host = state.host().await?;
    let target = draft
        .snapshot
        .map(SnapshotId::parse)
        .transpose()
        .map_err(|_| DesktopError::InvalidInput)?
        .map_or(ConversationTarget::NotStarted, ConversationTarget::Snapshot);
    host.ensure_execution(&draft.agent_id).await?;
    let result = host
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
        .await?;
    Ok(InputAcceptance {
        id: result.id,
        conversation_id: result.conversation_id,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InputStatus {
    delivery: &'static str,
    preparation_failure: Option<&'static str>,
    needs_execution: bool,
}

async fn input_status(
    host: &Host,
    agent_id: &str,
    conversation_id: &str,
    request_id: &str,
    input_id: &str,
) -> DesktopResult<Option<InputStatus>> {
    let Some(status) = host
        .input
        .input(
            &host.owner,
            agent_id,
            conversation_id,
            request_id,
            AcceptanceTime::System,
        )
        .await?
    else {
        return Ok(None);
    };
    if status.acceptance.id != input_id {
        return Ok(None);
    }
    let preparation = host
        .store
        .conversation_input_preparation(
            &host.owner,
            &ConversationInputPreparation {
                agent_id,
                conversation_id,
                operation_id: &status.acceptance.id,
            },
            now()?,
        )
        .await?;
    let preparation_failure = match preparation.map(|facts| facts.state) {
        Some(ConversationPreparationState::Known(ConversationPreparationOutcome::Failed(
            failure,
        ))) => Some(match failure {
            ConversationPreparationFailure::NotAdmitted => "connection_unavailable",
            ConversationPreparationFailure::BeforeNativeLaunch => "runtime_preparation",
            ConversationPreparationFailure::NativeRejected => "native_rejected",
            ConversationPreparationFailure::SourceUnavailable => "source_unavailable",
            ConversationPreparationFailure::RetirementUnknown => "retirement",
            ConversationPreparationFailure::CodexSpawnFailed => "runtime",
            ConversationPreparationFailure::CodexExecutableMissing => "local_codex",
        }),
        _ => None,
    };
    let delivery = match status.delivery {
        Some(ConversationInputDelivery::PossibleForwarding) => "possible_forwarding",
        Some(ConversationInputDelivery::Known(ConversationInputOutcome::Failed)) => "failed",
        Some(ConversationInputDelivery::Known(_)) => "delivered",
        None if status.failed => "failed",
        None => "queued",
    };
    Ok(Some(InputStatus {
        delivery,
        preparation_failure,
        needs_execution: delivery == "queued" && !host.has_execution(agent_id).await,
    }))
}

#[tauri::command]
pub(super) async fn desktop_resume(
    state: State<'_, DesktopState>,
    agent_id: String,
    conversation_id: String,
    request_id: String,
    input_id: String,
) -> DesktopResult<()> {
    let host = state.host().await?;
    resume_input(&host, &agent_id, &conversation_id, &request_id, &input_id).await
}

pub(super) async fn resume_input(
    host: &Host,
    agent_id: &str,
    conversation_id: &str,
    request_id: &str,
    input_id: &str,
) -> DesktopResult<()> {
    let status = input_status(host, agent_id, conversation_id, request_id, input_id)
        .await?
        .ok_or(DesktopError::NotFound)?;
    if status.delivery != "queued" {
        return Err(DesktopError::Conflict);
    }
    host.ensure_execution(agent_id).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ApprovalDraft {
    agent_id: String,
    conversation_id: String,
    snapshot: String,
    request_id: String,
    responder_token: String,
    option_id: String,
}

#[tauri::command]
pub(super) async fn desktop_answer(
    state: State<'_, DesktopState>,
    draft: ApprovalDraft,
) -> DesktopResult<String> {
    let host = state.host().await?;
    let conversation = host
        .store
        .current_conversation(&host.owner, &draft.agent_id, now()?)
        .await?
        .filter(|current| current.id == draft.conversation_id)
        .ok_or(DesktopError::NotFound)?;
    let snapshot = SnapshotId::parse(draft.snapshot).map_err(|_| DesktopError::InvalidInput)?;
    if !matches!(conversation.source, ConversationSource::Ready { .. })
        || conversation.source.snapshot() != Some(&snapshot)
    {
        return Err(DesktopError::Conflict);
    }
    let native_session = conversation
        .native_session_id
        .ok_or(DesktopError::Conflict)?;
    let accepted = host
        .answers
        .accept_local(
            host.owner.clone(),
            ConversationAnswerDraft {
                agent_id: draft.agent_id,
                conversation_id: draft.conversation_id,
                request_id: draft.request_id,
                target: ConversationDeliveryTarget {
                    snapshot,
                    native_session,
                },
                responder_token: draft.responder_token,
                answer: ConversationAnswer::PermissionSelected {
                    option_id: draft.option_id,
                },
            },
            AcceptanceTime::System,
        )
        .await?;
    Ok(accepted.id)
}
