//! Private conversation storage; no native effects or credential payloads belong here.

mod answers;
mod attachment_original;
mod attachment_pickup;
mod attachment_retry;
mod attachments;
pub(crate) mod authority;
mod continuation;
mod delivery;
mod external_mcp;
mod goals;
mod input_admissions;
pub(crate) mod input_queue;
mod input_reads;
mod inputs;
mod messages;
mod notification_delivery;
pub use notification_delivery::{
    BindNotificationRegistration, NotificationClaim, NotificationConnection,
    NotificationDestination, NotificationEvent, NotificationHandoff, NotificationRegistration,
    NotificationResult, NotificationTransport,
};
mod notification_state;
pub use notification_state::{
    AgentNotificationState, NotificationStateFilter, NotificationStatePage, ReadPositionAdvance,
    ReceiptPosition,
};
mod model_selection;
mod native_state;
mod peer;
mod preparation;
mod project_refresh;
mod projection;
mod records;
pub(crate) mod restart;
mod startup;
mod stops;
mod supply;
mod system_prompts;
mod task_activity;
mod task_dispatch;
mod task_presentation;
mod task_recovery;
mod task_results;
mod task_reviews;
mod task_schedules;
mod tasks;
mod voice_calls;
mod waiting;
mod work;
mod work_sessions;
pub use attachment_original::{ChatOriginalScope, OwnedChatOriginal};
pub use system_prompts::{MAX_SYSTEM_PROMPT_BYTES, ProjectInstructionEvidence};
pub use task_activity::{
    TaskActivity, TaskExecutionAction, TaskExecutionCause, TaskExecutionState,
    TaskExecutionSummary, TaskOwnerScope, TaskReviewOutcome, TaskReviewSummary,
    TaskScheduleSummary,
};
pub use task_dispatch::{AssignedTaskPurpose, AssignedTaskRun, TaskDispatch, TaskDispatchScope};
pub use task_results::{
    TaskDocumentWrite, TaskResultBatch, TaskResultDisposition, TaskResultEdit, TaskResultInput,
    TaskResultOutcome, TaskResultReceipt, TaskResultReport,
};
pub use task_reviews::{ReviewWorkSession, TaskReview, TaskReviewCandidate, TaskReviewDecision};
pub use task_schedules::{
    AgentTaskRunAdmission, AgentTaskScheduleDefinition, AgentTaskSchedulePurpose, OccurrenceMove,
    TaskReportPolicy, TaskScheduleTiming,
};
pub use tasks::{
    AgentTask, AgentTaskAuthority, AgentTaskCommand, AgentTaskContent, AgentTaskMutation,
    AgentTaskPage, AgentTaskReceipt, AgentTaskState, AgentTaskSummary,
};
pub use voice_calls::{
    RetainedCaption, VoiceCallAction, VoiceCallOutcome, VoiceCallScope, VoiceContextRequest,
    VoiceExecutionGrant, VoiceHistoryReceipt, VoiceStartup,
};
pub use waiting::{
    ClaimedConversationInput, ConversationInputAuthority, ConversationInputCandidate,
    ConversationInputWake, QueuedInputCursor, QueuedInputEntry,
};
pub use work_sessions::{
    DEFAULT_WORK_SESSION_LIMIT, ReservedWorkSession, WorkApprovalPage, WorkApprovalQuery,
    WorkCoordinationEvent, WorkInboxNotice, WorkInboxOutcome, WorkInstruction,
    WorkInstructionDraft, WorkOwnerLiveRequest, WorkRecoveryDraft, WorkReport, WorkReportKind,
    WorkRequestObservation, WorkRequestOwnerScope, WorkSessionAssignment,
    WorkSessionLaunchAdmission, WorkSessionOverview, WorkSessionRoute, WorkSessionSummary,
    WorkSessionTerminal, WorkTimelineField, WorkTimelineItem, WorkTimelinePage, WorkTimelineRead,
};

use crate::{
    Store, StoreError,
    entity_id::{EntityId, EntityKind, IdentitySql},
    store::{Dialect, operation},
};
use chapchoo_crypto::SecretDigest;
use chapchoo_domain::{
    ConversationSource, ConversationTarget, ConversationText, EventOccurrenceId, ExistingCodexPath,
    HarnessSupply, NativeConversationId, SnapshotId, SourcePosition,
};
use diesel::{
    OptionalExtension,
    sql_types::{BigInt, Binary, Nullable, Text},
};
use diesel_async::RunQueryDsl;
use std::fmt;

pub use answers::{
    AcceptConversationAnswer, ConversationAnswer, ConversationAnswerAdmission,
    ConversationAnswerChunk, ConversationAnswerDelivery, ConversationAnswerForwardingAdmission,
    ConversationAnswerQuestion, ConversationAnswerReceipt, ConversationAnswerReference,
    ConversationAnswerResult, ConversationAnswerValue, ConversationFormAnswer,
    ConversationLiveRequestReference, ConversationRequestKind, ConversationRequestObservation,
    LiveConversationRequest,
};
pub use attachment_pickup::{
    AttachmentPickup, PendingAttachment, QueuedAttachmentPreparation, StagedAttachment,
    VerifiedAttachmentPickup,
};
pub use attachment_retry::{AttachmentRetryDisposition, AttachmentRetryPlan};
pub use attachments::{
    ChatObjectNamespace, ChatUploadScope, FinalizedPendingUpload, IssuedUserS3Preview,
    PendingS3Write, PendingS3WriteOwner, ReservedPendingUpload, ReservedUserFilesystemPreview,
    ReservedUserS3Preview, RetiredChatObject, SettledUserS3Preview, VerifiedPendingBytes,
};
use authority::{connector, owned_agent};
pub use continuation::{
    ConversationContinuationContext, ConversationContinuationDecision, ConversationNormalEnding,
};
pub use delivery::{
    AttachmentForwardingStage, AttachmentPickupCompletion, ConversationDeliveryTarget,
    ConversationForwardingAdmission, ConversationForwardingGrant, ConversationInputChunk,
    ConversationInputDelivery, ConversationInputOutcome, ConversationInputReportAcknowledgement,
    ConversationOperationForwarding, IndependentAttachmentInsertion, IndependentTextInsertion,
    NativeInputEvent, PickedUpOriginal,
};
pub use external_mcp::{
    BoundExternalMcpTarget, GitHubConnectionIdentity, McpAppliedScope, McpExecutionScope,
    McpPreparationScope, McpRetainedSelection, SavedComputerGitHub, SavedGitHubConnection,
    SavedMcpConnection, SavedMcpPage,
};
pub use goals::ConversationGoalChange;
pub use input_admissions::{
    ConversationAdmissionStatus, ConversationAttemptDisposition, ConversationAttemptFailure,
    ConversationResultReference, IndependentInputKey, IndependentInputParent, OwnerInputEpoch,
};
pub use input_queue::ConversationInputQueueState;
pub use input_reads::{
    ConversationInputAnchor, ConversationInputScope, RetainedConversationInput,
    RetryConversationInput,
};
pub use inputs::{
    AcceptConversationInput, ConversationInputAdmission, ConversationInputReceipt,
    ConversationInputReference, InputAdmissionPolicy,
};
pub use messages::{
    ChatPreviewScope, ConversationMessageAttachment, ConversationMessageChunk,
    ConversationMessageMetadata, ConversationMessageRead, ConversationMessageReceipt,
    ConversationMessageRegion, ConversationMessageRole, ConversationMessageScope,
    ConversationMessageWindow, CurrentMessagePage, CurrentMessagePageRequest,
    PublishConversationMessage, StoredChatPreview,
};
pub use model_selection::{
    ConversationModelChoice, ConversationModelObservation, ConversationModelProjection,
    ConversationModelSave, ConversationModelSaveReceipt, ConversationModelStart,
    ConversationModelStartAdmission, ConversationModelStartOutcome, ConversationModelTarget,
};
pub use native_state::{
    ChatProgress, ConversationForeground, ConversationNativeObservation,
    ConversationNativePreparation, ConversationPreparationFreshness, NativeActivitySample,
};
pub use peer::{QueuedConversationCommand, QueuedSetupContext};
pub use preparation::{
    CodexLaunchFailure, ConversationInputPreparation, ConversationPreparationAdmission,
    ConversationPreparationFacts, ConversationPreparationFailure, ConversationPreparationOutcome,
    ConversationPreparationState,
};
pub use projection::{
    ConversationFieldChange, ConversationFieldChunkRead, ConversationFieldMetadata,
    ConversationFieldRead, ConversationFieldUpdate, ConversationRecordAnchor,
    ConversationRecordField, ConversationRecordKind, ConversationRecordMetadata,
    ConversationRecordUpdate, ConversationRegionRead,
};
pub use records::{
    CapturedEventPair, EventChunkRead, EventMetadataRead, EventPairMetadata, EventPayloadChunk,
    EventPayloadKind, SourceBinding,
};
pub use startup::{
    ConnectionStartupAdmission, ConnectionStartupContext, ConnectionStartupObservation,
    ConnectionStartupTarget,
};
pub use stops::{
    AcceptConversationStop, ConversationStopAdmission, ConversationStopReceipt,
    ConversationStopState, ConversationWorkTarget,
};
pub use supply::{HarnessSupplyReceipt, HarnessSupplySelection, SaveHarnessSupply};
pub use work::{
    AgentAttachmentFile, AttachmentPublicationScope, ConversationWorkSummary, IssuedAgentS3Preview,
    PreparedAgentAttachmentSend, ReservedAgentFilesystemPreview, ReservedAgentS3Preview,
    SettledAgentS3Preview,
};

pub struct ConversationSummary {
    pub id: String,
    pub agent_id: String,
    pub native_session_id: Option<NativeConversationId>,
    pub source: ConversationSource,
    pub created_at: i64,
}
impl fmt::Debug for ConversationSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConversationSummary([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
pub(super) struct ConversationRow {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    agent_id: EntityId,
    #[diesel(sql_type=Nullable<Text>)]
    native_session_id: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    source_snapshot: Option<String>,
    #[diesel(sql_type=Text)]
    source_state: String,
    #[diesel(sql_type=BigInt)]
    source_ordinal: i64,
    #[diesel(sql_type=Nullable<Text>)]
    source_event_id: Option<String>,
    #[diesel(sql_type=BigInt)]
    created_at: i64,
}
impl ConversationRow {
    fn source(&self) -> Result<ConversationSource, StoreError> {
        let position = match (self.source_ordinal, &self.source_event_id) {
            (0, None) => None,
            (ordinal, Some(id)) => Some(
                SourcePosition::new(
                    ordinal,
                    EventOccurrenceId::parse(id.clone()).map_err(|_| StoreError::Integrity)?,
                )
                .map_err(|_| StoreError::Integrity)?,
            ),
            _ => return Err(StoreError::Integrity),
        };
        match (&self.source_snapshot, self.source_state.as_str()) {
            (None, "NOT_STARTED") if position.is_none() && self.native_session_id.is_none() => {
                Ok(ConversationSource::NotStarted)
            }
            (Some(snapshot), state @ ("LOADING" | "READY")) if self.native_session_id.is_some() => {
                let snapshot =
                    SnapshotId::parse(snapshot.clone()).map_err(|_| StoreError::Integrity)?;
                if state == "LOADING" {
                    Ok(ConversationSource::Loading { snapshot, position })
                } else {
                    Ok(ConversationSource::Ready { snapshot, position })
                }
            }
            _ => Err(StoreError::Integrity),
        }
    }
    fn summary(&self) -> Result<ConversationSummary, StoreError> {
        Ok(ConversationSummary {
            id: self.id.to_dto(EntityKind::Conversation),
            agent_id: self.agent_id.to_dto(EntityKind::Agent),
            native_session_id: self
                .native_session_id
                .clone()
                .map(NativeConversationId::parse)
                .transpose()
                .map_err(|_| StoreError::Integrity)?,
            source: self.source()?,
            created_at: self.created_at,
        })
    }
}

fn request_id(value: &str) -> Result<(), StoreError> {
    if value.is_empty() || value.len() > 128 || !value.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(StoreError::InvalidInput);
    }
    Ok(())
}

macro_rules! conversation {
    ($connection:expr, $dialect:expr, $id:expr) => {{
        diesel::sql_query($dialect.query("SELECT * FROM conversations WHERE id=?"))
            .bind::<IdentitySql, _>($id)
            .get_result::<ConversationRow>($connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?
    }};
}
use conversation;

fn valid_original(mac: bool, kind: &str, path: &str, volume: &[u8], file: &[u8]) -> bool {
    if mac {
        kind == "macos-token-v2" && path.is_empty() && volume.len() == 16 && file.len() == 16
    } else {
        kind != "macos-token-v2" && path.starts_with('/')
    }
}

impl Store {
    pub async fn workspace_maintenance<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        agent_id: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let admission = actor.into();
        operation!(self, |connection, dialect| {
            let owner =
                authority::product_owned_agent!(self, connection, dialect, admission, agent, now);
            Ok(diesel::sql_query(dialect.query("SELECT EXISTS(SELECT 1 FROM mac_workspace_moves WHERE computer_id=? AND NOT ended) AS paused")).bind::<IdentitySql,_>(owner.computer_id).get_result::<crate::computers::Gate>(connection).await?.paused)
        })
    }
    /// Reading does not create a conversation or start a Computer/harness.
    pub async fn current_conversation<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        agent_id: &str,
        now: i64,
    ) -> Result<Option<ConversationSummary>, StoreError> {
        self.current_conversation_for(
            authority::OwnerAuthority::Product {
                actor: actor.into(),
                now,
            },
            agent_id,
        )
        .await
    }
    pub async fn queued_current_conversation(
        &self,
        authority: &ConversationInputAuthority,
    ) -> Result<Option<ConversationSummary>, StoreError> {
        self.current_conversation_for(
            authority::OwnerAuthority::Queued(authority),
            &authority.agent_id,
        )
        .await
    }
    async fn current_conversation_for(
        &self,
        authority: authority::OwnerAuthority<'_>,
        agent_id: &str,
    ) -> Result<Option<ConversationSummary>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        operation!(self, |connection, dialect| {
            let Some((_owner, _now)) =
                authority::owned_authority!(self, connection, dialect, &authority, agent, None)
            else {
                return Ok(None);
            };
            let row = diesel::sql_query(dialect.query("SELECT c.* FROM conversations c JOIN agent_conversations a ON a.conversation_id=c.id AND a.agent_id=c.agent_id WHERE a.agent_id=?"))
                .bind::<IdentitySql,_>(agent).get_result::<ConversationRow>(connection)
                .await.optional()?;
            if let (Some(row), authority::OwnerAuthority::Queued(bound)) = (&row, &authority)
                && row.id != EntityId::from_dto(EntityKind::Conversation, &bound.conversation_id)?
            {
                return Err(StoreError::Conflict);
            }
            row.map(|row| row.summary()).transpose()
        })
    }
}
