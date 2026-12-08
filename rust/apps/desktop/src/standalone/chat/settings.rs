//! Settings are fenced to the launch evidence and installation-owned source.
use super::{Decimal, DesktopResult, Host, NativeTarget, now};
use chapchoo_domain::{ConversationModelTuning, ConversationPermissionMode, InstructionSourceKind};
use chapchoo_persistence::{
    ConversationModelChoice, ConversationModelProjection, ConversationModelSave,
    ConversationModelSaveReceipt, ConversationModelTarget, ProjectInstructionEvidence,
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ModelTarget {
    conversation_id: String,
    native: NativeTarget,
    launch_operation_id: String,
}

impl From<ConversationModelTarget> for ModelTarget {
    fn from(value: ConversationModelTarget) -> Self {
        Self {
            conversation_id: value.conversation_id,
            native: NativeTarget {
                snapshot_id: value.snapshot.as_str().to_owned(),
                native_session_id: value.native_session.as_str().to_owned(),
            },
            launch_operation_id: value.launch_operation_id,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct Model {
    target: ModelTarget,
    model: Option<ConversationModelChoice>,
    saved_request_id: Option<String>,
    options: Option<Vec<ConversationModelChoice>>,
    recovery_operation_id: Option<String>,
    tuning: ConversationModelTuning,
    permission_modes: Vec<ConversationPermissionMode>,
}

impl From<ConversationModelProjection> for Model {
    fn from(value: ConversationModelProjection) -> Self {
        Self {
            target: value.target.into(),
            model: value.model,
            saved_request_id: value.saved_request_id,
            options: value.options,
            recovery_operation_id: value.recovery_operation_id,
            tuning: value.tuning,
            permission_modes: value.permission_modes,
        }
    }
}

pub(in crate::standalone) async fn chat_model(
    host: &Host,
    agent_id: String,
) -> DesktopResult<Option<Model>> {
    Ok(host
        .conversation
        .model(&host.owner, &agent_id, now()?)
        .await?
        .map(Model::from))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct ModelDraft {
    agent_id: String,
    target: ModelTarget,
    request_id: String,
    expected_request_id: Option<String>,
    model_id: Option<String>,
    tuning: ConversationModelTuning,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct ModelReceipt {
    request_id: String,
    model: Option<ConversationModelChoice>,
    tuning: ConversationModelTuning,
}

impl From<ConversationModelSaveReceipt> for ModelReceipt {
    fn from(value: ConversationModelSaveReceipt) -> Self {
        Self {
            request_id: value.request_id,
            model: value.model,
            tuning: value.tuning,
        }
    }
}

pub(in crate::standalone) async fn chat_save_model(
    host: &Host,
    draft: ModelDraft,
) -> DesktopResult<ModelReceipt> {
    let target: chapchoo_persistence::ConversationDeliveryTarget =
        draft.target.native.try_into()?;
    let value = host
        .conversation
        .save_model(
            &host.owner,
            &draft.agent_id,
            &ConversationModelSave {
                target: ConversationModelTarget {
                    conversation_id: draft.target.conversation_id,
                    snapshot: target.snapshot,
                    native_session: target.native_session,
                    launch_operation_id: draft.target.launch_operation_id,
                },
                request_id: draft.request_id,
                expected_request_id: draft.expected_request_id,
                model_id: draft.model_id,
                tuning: draft.tuning,
            },
            now()?,
        )
        .await?;
    Ok(value.into())
}

pub(in crate::standalone) async fn chat_model_result(
    host: &Host,
    agent_id: String,
    request_id: String,
) -> DesktopResult<Option<ModelReceipt>> {
    Ok(host
        .conversation
        .model_save_result(&host.owner, &agent_id, &request_id, now()?)
        .await?
        .map(ModelReceipt::from))
}

#[derive(Serialize)]
struct InstructionSource {
    role: &'static str,
    text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct InstructionEvidence {
    agent_id: String,
    conversation_id: String,
    operation_id: String,
    execution_id: String,
    created_at: Decimal,
    applied_at: Option<Decimal>,
    sources: Vec<InstructionSource>,
    document: String,
}

impl From<ProjectInstructionEvidence> for InstructionEvidence {
    fn from(value: ProjectInstructionEvidence) -> Self {
        Self {
            agent_id: value.agent_id,
            conversation_id: value.conversation_id,
            operation_id: value.operation_id,
            execution_id: value.execution_id,
            created_at: Decimal(value.created_at),
            applied_at: value.applied_at.map(Decimal),
            sources: value
                .instructions
                .sources
                .into_iter()
                .map(|source| InstructionSource {
                    role: match source.kind {
                        InstructionSourceKind::Product => "product",
                        InstructionSourceKind::Function => "function",
                        InstructionSourceKind::Owner => "owner",
                        InstructionSourceKind::Execution => "execution",
                    },
                    text: source.text,
                })
                .collect(),
            document: value.rendered_document,
        }
    }
}

pub(in crate::standalone) async fn chat_system_prompt(
    host: &Host,
    agent_id: String,
) -> DesktopResult<Option<InstructionEvidence>> {
    Ok(host
        .conversation
        .latest_system_prompt(&host.owner, &agent_id, now()?)
        .await?
        .map(InstructionEvidence::from))
}

pub(in crate::standalone) async fn chat_open_external(
    _host: &Host,
    url: String,
) -> DesktopResult<()> {
    let url = tauri::Url::parse(&url).map_err(|_| super::DesktopError::InvalidInput)?;
    if !matches!(url.scheme(), "http" | "https" | "mailto") {
        return Err(super::DesktopError::InvalidInput);
    }
    let status = tokio::process::Command::new("/usr/bin/open")
        .args(["--", url.as_str()])
        .status()
        .await
        .map_err(|_| super::DesktopError::Unavailable)?;
    if !status.success() {
        return Err(super::DesktopError::Unavailable);
    }
    Ok(())
}
