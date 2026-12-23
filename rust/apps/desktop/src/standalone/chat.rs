//! Standalone projections for the shared Chat workspace.
pub(super) mod actions;
pub(crate) mod files;
pub(super) mod inputs;
pub(super) mod records;
pub(super) mod settings;

use super::{DesktopError, DesktopResult, execution::Host, now};
use chapchoo_domain::{ConversationSource, HarnessSupply, NativeConversationId, SnapshotId};
use chapchoo_persistence::{
    ChatProgress, CodexLaunchFailure, ConversationDeliveryTarget, ConversationForeground,
    ConversationMessageAttachment, ConversationMessageMetadata, ConversationMessageRead,
    ConversationMessageRole, ConversationMessageScope, ConversationMessageWindow,
    ConversationNativePreparation, ConversationPreparationFailure,
    ConversationPreparationFreshness, ConversationPreparationOutcome, ConversationPreparationState,
    ConversationWorkSummary, CurrentMessagePageRequest, EventPayloadChunk,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub(super) struct Decimal(i64);

impl TryFrom<String> for Decimal {
    type Error = DesktopError;

    fn try_from(input: String) -> DesktopResult<Self> {
        let value: i64 = input.parse().map_err(|_| DesktopError::InvalidInput)?;
        if value.to_string() != input {
            return Err(DesktopError::InvalidInput);
        }
        Ok(Self(value))
    }
}

impl From<Decimal> for String {
    fn from(value: Decimal) -> Self {
        value.0.to_string()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NativeTarget {
    snapshot_id: String,
    native_session_id: String,
}

impl From<ConversationDeliveryTarget> for NativeTarget {
    fn from(value: ConversationDeliveryTarget) -> Self {
        Self {
            snapshot_id: value.snapshot.as_str().to_owned(),
            native_session_id: value.native_session.as_str().to_owned(),
        }
    }
}

impl TryFrom<NativeTarget> for ConversationDeliveryTarget {
    type Error = DesktopError;

    fn try_from(value: NativeTarget) -> DesktopResult<Self> {
        Ok(Self {
            snapshot: SnapshotId::parse(value.snapshot_id)
                .map_err(|_| DesktopError::InvalidInput)?,
            native_session: NativeConversationId::parse(value.native_session_id)
                .map_err(|_| DesktopError::InvalidInput)?,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MessageScope {
    pub(super) agent_id: String,
    pub(super) conversation_id: String,
}

impl MessageScope {
    fn read(&self) -> ConversationMessageScope<'_> {
        ConversationMessageScope {
            agent_id: &self.agent_id,
            conversation_id: &self.conversation_id,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MessagePageScope {
    agent_id: String,
    conversation_id: String,
    expected_conversation_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Attachment {
    id: String,
    display_name: String,
    has_saved_preview: bool,
}

impl From<ConversationMessageAttachment> for Attachment {
    fn from(value: ConversationMessageAttachment) -> Self {
        Self {
            id: value.id,
            display_name: value.display_name,
            has_saved_preview: value.has_saved_preview,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Chunk {
    offset: u32,
    total_bytes: Decimal,
    content: Vec<u8>,
}

impl From<EventPayloadChunk> for Chunk {
    fn from(value: EventPayloadChunk) -> Self {
        Self {
            offset: value.offset,
            total_bytes: Decimal(value.total_bytes),
            content: value.bytes,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum MessageWindow {
    Latest,
    Before {
        order: Decimal,
    },
    After {
        order: Decimal,
        through: Option<Decimal>,
    },
}

impl From<MessageWindow> for ConversationMessageWindow {
    fn from(value: MessageWindow) -> Self {
        match value {
            MessageWindow::Latest => Self::Latest,
            MessageWindow::Before { order } => Self::Before(order.0),
            MessageWindow::After { order, through } => Self::After {
                order: order.0,
                through: through.map(|value| value.0),
            },
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Message {
    id: String,
    role: &'static str,
    order: Decimal,
    received_at: Decimal,
    source_input_id: Option<String>,
    source_input_request_id: Option<String>,
    original_accepted_at: Option<Decimal>,
    total_bytes: Decimal,
    text: String,
    attachments: Vec<Attachment>,
}

impl Message {
    fn new(value: ConversationMessageMetadata, text: String) -> Self {
        let receipt = value.receipt;
        Self {
            id: receipt.id,
            role: match receipt.role {
                ConversationMessageRole::User => "user",
                ConversationMessageRole::Agent => "agent",
            },
            order: Decimal(receipt.receipt_order),
            received_at: Decimal(receipt.received_at),
            source_input_id: receipt.source_input_id,
            source_input_request_id: receipt.source_input_request_id,
            original_accepted_at: receipt.original_accepted_at.map(Decimal),
            total_bytes: Decimal(value.bytes),
            text,
            attachments: value
                .attachments
                .into_iter()
                .map(Attachment::from)
                .collect(),
        }
    }
}

#[derive(Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(super) enum MessagePageEvent {
    Message {
        message: Message,
    },
    Complete {
        through: Decimal,
        conversation_id: Option<String>,
        reset: bool,
    },
}

pub(super) async fn chat_messages(
    host: &Host,
    scope: MessagePageScope,
    window: MessageWindow,
    events: tauri::ipc::Channel<MessagePageEvent>,
) -> DesktopResult<()> {
    const CHUNK_BYTES: u32 = 32 * 1024;
    let time = now()?;
    let page = host
        .conversation
        .current_message_page(
            &host.owner,
            CurrentMessagePageRequest {
                agent_id: &scope.agent_id,
                team_id: None,
                exact_conversation_id: (!scope.conversation_id.is_empty())
                    .then_some(scope.conversation_id.as_str()),
                expected_conversation_id: scope.expected_conversation_id.as_deref().or_else(|| {
                    (!scope.conversation_id.is_empty()).then_some(scope.conversation_id.as_str())
                }),
                cached_head: None,
                window: window.into(),
                limit: 25,
            },
            time,
        )
        .await?;
    let reset = page.reset;
    let Some(conversation_id) = page.conversation_id else {
        return events
            .send(MessagePageEvent::Complete {
                through: Decimal(0),
                conversation_id: None,
                reset,
            })
            .map_err(|_| DesktopError::Unavailable);
    };
    let scope = ConversationMessageScope {
        agent_id: &scope.agent_id,
        conversation_id: &conversation_id,
    };
    let page = page.region;
    let bodies = host
        .conversation
        .message_page_bodies(&host.owner, &scope, &page, time)
        .await?;
    let send_message = |metadata, text| {
        events
            .send(MessagePageEvent::Message {
                message: Message::new(metadata, text),
            })
            .map_err(|_| DesktopError::Unavailable)
    };
    if let Some(bodies) = bodies {
        for (metadata, text) in page.messages.into_iter().zip(bodies) {
            send_message(metadata, text)?;
        }
    } else {
        for message in page.messages {
            let length = u32::try_from(message.bytes).map_err(|_| DesktopError::Storage)?;
            let mut body = Vec::new();
            for offset in (0..length).step_by(CHUNK_BYTES as usize) {
                let chunk = host
                    .conversation
                    .message_chunk(
                        &host.owner,
                        &ConversationMessageRead {
                            scope: ConversationMessageScope { ..scope },
                            message_id: &message.receipt.id,
                            offset,
                            length: CHUNK_BYTES,
                        },
                        time,
                    )
                    .await?;
                if chunk.offset != offset
                    || chunk.total_bytes != i64::from(length)
                    || chunk.bytes.len() != (length - offset).min(CHUNK_BYTES) as usize
                {
                    return Err(DesktopError::Storage);
                }
                body.extend(chunk.bytes);
            }
            let text = String::from_utf8(body).map_err(|_| DesktopError::Storage)?;
            send_message(message, text)?;
        }
    }
    events
        .send(MessagePageEvent::Complete {
            through: Decimal(page.through),
            conversation_id: Some(conversation_id),
            reset,
        })
        .map_err(|_| DesktopError::Unavailable)
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum SetupPreparation {
    Preparing,
    Ready,
    Failed { reason: &'static str },
}

impl From<ConversationPreparationState> for SetupPreparation {
    fn from(value: ConversationPreparationState) -> Self {
        use ConversationPreparationFailure as Failure;
        match value {
            ConversationPreparationState::PossibleForwarding => Self::Preparing,
            ConversationPreparationState::Known(ConversationPreparationOutcome::SessionReady(
                _,
            )) => Self::Ready,
            ConversationPreparationState::Known(ConversationPreparationOutcome::Failed(reason)) => {
                Self::Failed {
                    reason: match reason {
                        Failure::NotAdmitted => "notAdmitted",
                        Failure::BeforeNativeLaunch
                        | Failure::CodexSpawnFailed
                        | Failure::CodexExecutableMissing => "launchFailed",
                        Failure::NativeRejected => "nativeRejected",
                        Failure::SourceUnavailable => "sourceUnavailable",
                        Failure::RetirementUnknown => "retirementUnknown",
                    },
                }
            }
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum SupplyChoice {
    Managed,
    Existing { path: String },
}

impl From<HarnessSupply> for SupplyChoice {
    fn from(value: HarnessSupply) -> Self {
        match value {
            HarnessSupply::Managed => Self::Managed,
            HarnessSupply::Existing(path) => Self::Existing {
                path: path.as_str().to_owned(),
            },
        }
    }
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Progress {
    Thinking,
    Computer,
    Writing,
    OtherBuiltin,
    Github,
    External { display_name: Option<String> },
}

impl From<ChatProgress> for Progress {
    fn from(value: ChatProgress) -> Self {
        match value {
            ChatProgress::Thinking => Self::Thinking,
            ChatProgress::Computer => Self::Computer,
            ChatProgress::Writing => Self::Writing,
            ChatProgress::OtherBuiltin => Self::OtherBuiltin,
            ChatProgress::GitHub => Self::Github,
            ChatProgress::External(display_name) => Self::External { display_name },
        }
    }
}

#[derive(Serialize)]
struct Preparation {
    freshness: &'static str,
    node: String,
    adapter: String,
    codex: String,
}

impl From<ConversationNativePreparation> for Preparation {
    fn from(value: ConversationNativePreparation) -> Self {
        Self {
            freshness: match value.freshness {
                ConversationPreparationFreshness::Current => "current",
                ConversationPreparationFreshness::TransientLookupFailure => "cached",
            },
            node: value.node,
            adapter: value.adapter,
            codex: value.codex,
        }
    }
}

#[derive(Serialize)]
struct WorkTask {
    text: String,
    status: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Work {
    id: String,
    title: String,
    tasks: Vec<WorkTask>,
    waiting_for_input: bool,
}

impl From<ConversationWorkSummary> for Work {
    fn from(value: ConversationWorkSummary) -> Self {
        use chapchoo_domain::WorkTaskStatus;
        Self {
            id: value.id,
            title: value.title.as_str().to_owned(),
            tasks: value
                .tasks
                .into_iter()
                .map(|task| WorkTask {
                    text: task.text.as_str().to_owned(),
                    status: match task.status {
                        WorkTaskStatus::Pending => "pending",
                        WorkTaskStatus::InProgress => "inProgress",
                        WorkTaskStatus::Completed => "completed",
                    },
                })
                .collect(),
            waiting_for_input: value.waiting_for_input,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Capture {
    conversation_id: String,
    state: &'static str,
    snapshot_id: Option<String>,
    native: Option<NativeTarget>,
    observed: Option<ObservedNative>,
    work: Option<Work>,
    waiting_for_input: bool,
    startup: Option<SetupPreparation>,
    codex_launch_failure: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ObservedNative {
    foreground: &'static str,
    work_id: Option<String>,
    progress: Option<Progress>,
    preparation: Option<Preparation>,
    applied_supply: Option<SupplyChoice>,
    applied_authentication_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ChatHeader {
    workspace_maintenance: bool,
    attachment_upload_available: bool,
    capture: Option<Capture>,
    saved_authentication_id: Option<String>,
}

// Opening Chat is an explicit lifecycle action. The projection reads below
// remain independent of starting a Connector or submitting input.
pub(super) async fn chat_prepare(host: &Host, agent_id: String) -> DesktopResult<()> {
    host.prepare_open_conversation(&agent_id).await
}

pub(super) async fn chat_current(host: &Host, agent_id: String) -> DesktopResult<ChatHeader> {
    let time = now()?;
    let agent = host.store.local_agent(&host.owner, &agent_id, time).await?;
    let workspace_maintenance = host
        .store
        .workspace_maintenance(&host.owner, &agent_id, time)
        .await?;
    let saved_authentication_id = agent.authentication.map(|value| value.authentication_id);
    let Some(current) = host
        .conversation
        .owner_conversation(&host.owner, &agent_id, time)
        .await?
    else {
        return Ok(ChatHeader {
            workspace_maintenance,
            attachment_upload_available: host.attachments.is_some(),
            capture: None,
            saved_authentication_id,
        });
    };
    let scope = ConversationMessageScope {
        agent_id: &agent_id,
        conversation_id: &current.id,
    };
    let (work, waiting_for_input) = host
        .conversation
        .work_presentation(&host.owner, &scope, time)
        .await?;
    let startup = host
        .conversation
        .connection_startup(&host.owner, &agent_id, time)
        .await?;
    let failure = host
        .conversation
        .codex_launch_failure(&host.owner, &agent_id, &current.id, time)
        .await?;
    let observed = host
        .conversation
        .native_observation(&host.owner, &agent_id, &current.id, time)
        .await?;
    let snapshot = current.source.snapshot();
    if observed.as_ref().is_some_and(|value| {
        snapshot != Some(&value.target.snapshot)
            || current.native_session_id.as_ref() != Some(&value.target.native_session)
    }) {
        return Err(DesktopError::Conflict);
    }
    let native = snapshot
        .zip(current.native_session_id)
        .map(|(snapshot, session)| NativeTarget {
            snapshot_id: snapshot.as_str().to_owned(),
            native_session_id: session.as_str().to_owned(),
        });
    Ok(ChatHeader {
        workspace_maintenance,
        attachment_upload_available: host.attachments.is_some(),
        saved_authentication_id,
        capture: Some(Capture {
            conversation_id: current.id,
            state: match current.source {
                ConversationSource::NotStarted => "notStarted",
                ConversationSource::Loading { .. } => "loading",
                ConversationSource::Ready { .. } => "ready",
            },
            snapshot_id: snapshot.map(|value| value.as_str().to_owned()),
            native,
            observed: observed.map(|value| ObservedNative {
                foreground: match value.foreground {
                    ConversationForeground::Idle => "idle",
                    ConversationForeground::Running | ConversationForeground::OtherActive => {
                        "working"
                    }
                    ConversationForeground::RequiresAction => "requiresAction",
                },
                work_id: value.work_id,
                progress: value.chat_progress.map(Progress::from),
                preparation: value.preparation.map(Preparation::from),
                applied_supply: value.applied_supply.map(SupplyChoice::from),
                applied_authentication_id: value.authentication_id,
            }),
            work: work.map(Work::from),
            waiting_for_input,
            startup: startup.map(|value| value.facts.state.into()),
            codex_launch_failure: failure.map(|value| match value {
                CodexLaunchFailure::SpawnFailed => "spawnFailed",
                CodexLaunchFailure::ExecutableMissing => "executableMissing",
            }),
        }),
    })
}
