//! Engine-specific completed storage operations for one installation.

mod accounts;
mod agent_cleanup;
mod attachment_limits;
mod blob_settings;
mod challenges;
mod changes;
mod component_keys;
mod computer_display_settings;
mod computer_executions;
mod computers;
mod connector_keys;
mod conversations;
pub use conversations::{
    BindNotificationRegistration, NotificationClaim, NotificationConnection,
    NotificationDestination, NotificationEvent, NotificationHandoff, NotificationRegistration,
    NotificationResult, NotificationTransport,
};
pub use conversations::{
    ConversationAdmissionStatus, ConversationAttemptDisposition, ConversationAttemptFailure,
    ConversationResultReference, IndependentAttachmentInsertion, IndependentInputKey,
    IndependentInputParent, InputAdmissionPolicy, OwnerInputEpoch,
};
pub use conversations::{
    DEFAULT_WORK_SESSION_LIMIT, ReservedWorkSession, WorkApprovalPage, WorkApprovalQuery,
    WorkCoordinationEvent, WorkInboxNotice, WorkInboxOutcome, WorkInstruction,
    WorkInstructionDraft, WorkOwnerLiveRequest, WorkRecoveryDraft, WorkReport, WorkReportKind,
    WorkRequestObservation, WorkRequestOwnerScope, WorkSessionAssignment,
    WorkSessionLaunchAdmission, WorkSessionOverview, WorkSessionRoute, WorkSessionSummary,
    WorkSessionTerminal, WorkTimelineField, WorkTimelineItem, WorkTimelinePage, WorkTimelineRead,
};
pub use conversations::{QueuedInputCursor, QueuedInputEntry};
mod creation_results;
mod delivery;
mod directory;
mod display;
mod entity_id;
mod external_auth;
mod identity;
mod identity_transition;
mod installation_identity;
mod kubernetes_mounts;
mod models;
mod native_resources;
mod preparation;
mod profile_catalogue;
mod profile_initialization;
mod profile_preparation;
mod push_forwarder;
mod push_policy;
pub use push_forwarder::{PushForwarderDestination, PushForwarderUse};
pub use push_policy::{PUSH_ENABLED_ENV, PushPolicy};
mod session_settings;
mod sessions;
mod standalone;
mod store;
mod teams;

pub use accounts::{GrantDraft, GrantKind, GrantSummary, NewAccount, ProofPreview};
pub use blob_settings::{
    BlobAdminPolicy, BlobAdminScope, BlobAdmission, BlobEdit, BlobField, BlobFieldView,
    BlobOverrides, BlobSettingsView, ChatBlobConnection,
};
pub use challenges::{EmailLoginOutcome, NewChallenge};
pub use component_keys::{
    ComponentKeyDraft, ComponentKeyPolicy, ComponentKeyResult, ProviderCredentialResult,
    ProviderOwner, ProviderRegistrationOwner, provider_registration_context,
};
pub use computer_display_settings::{
    ComputerDisplayOverrides, ComputerDisplaySettingsView, DEFAULT_START_DELAY_MS, START_DELAY_ENV,
    StartDelayEdit,
};
pub use computer_executions::{
    ComputerRequest, ExecutionDraft, ExecutionReservation, ExecutionResources,
    FreshPrepareDispatch, ManagedComputer, ManagedResourceKind, NativeRetirementAdmission,
    PrepareDispatchAdmission, ProviderMountReport, ProviderSource,
};
pub use computers::integrations::github::{
    AgentGitHubApp, AgentGitHubAppSelection, AgentGitHubPat, AgentGitHubPatSelection,
    GitHubAppSelection, GitHubAppSource, GitHubAppSourceView, GitHubAppUserRevisions,
    GitHubPatChange, GitHubPatGrant, GitHubPatPage, GitHubPatRegistration, GitHubPatSelection,
    GitHubPatSelectionPreparation, VerifiedGitHubAppSelection, VerifiedGitHubPat,
};
pub use computers::integrations::{
    AgentIntegrationAction, AgentIntegrationChange, AgentIntegrationReceipt, AgentMcpPage,
    AgentMcpSummary, McpAuthEdit, McpBearer, McpEndpoint, McpSettingsDraft, McpTestTarget,
};
pub use computers::{
    AgentEnvironment, AgentRemoval, AgentSummary, ComputerInventorySummary, ComputerSummary,
    CreateAgentProfile, CreateCloudAgent, CreateServerAgent, CreationOutcome, LifecycleRequest,
    MacAssignment, MacComputerProof, MacMove, MacMoveAction, MacMoveState, ProviderCapabilities,
    ProviderChoice, ProviderIdentity, ProviderInventorySummary, ResourceCursor,
    ServerAgentCreation, UpdateAgentProfile,
};
pub use connector_keys::{
    ConnectorCapabilities, ConnectorIdentity, ConnectorSessionDraft, ConnectorSessionResult,
    ConnectorSource, MacExecutionRequest,
};
pub use conversations::{
    AcceptConversationAnswer, AcceptConversationInput, AcceptConversationStop,
    BoundExternalMcpTarget, CapturedEventPair, ChatPreviewScope, ChatProgress,
    ClaimedConversationInput, CodexLaunchFailure, ConnectionStartupAdmission,
    ConnectionStartupContext, ConnectionStartupObservation, ConnectionStartupTarget,
    ConversationAnswer, ConversationAnswerAdmission, ConversationAnswerChunk,
    ConversationAnswerDelivery, ConversationAnswerForwardingAdmission, ConversationAnswerQuestion,
    ConversationAnswerReceipt, ConversationAnswerReference, ConversationAnswerResult,
    ConversationAnswerValue, ConversationContinuationContext, ConversationContinuationDecision,
    ConversationDeliveryTarget, ConversationFieldChange, ConversationFieldChunkRead,
    ConversationFieldMetadata, ConversationFieldRead, ConversationFieldUpdate,
    ConversationForeground, ConversationFormAnswer, ConversationForwardingAdmission,
    ConversationForwardingGrant, ConversationGoalChange, ConversationInputAdmission,
    ConversationInputAnchor, ConversationInputAuthority, ConversationInputCandidate,
    ConversationInputChunk, ConversationInputDelivery, ConversationInputOutcome,
    ConversationInputPreparation, ConversationInputQueueState, ConversationInputReceipt,
    ConversationInputReference, ConversationInputReportAcknowledgement, ConversationInputScope,
    ConversationInputWake, ConversationLiveRequestReference, ConversationMessageAttachment,
    ConversationMessageChunk, ConversationMessageMetadata, ConversationMessageRead,
    ConversationMessageReceipt, ConversationMessageRegion, ConversationMessageRole,
    ConversationMessageScope, ConversationMessageWindow, ConversationNativeObservation,
    ConversationNativePreparation, ConversationNormalEnding, ConversationOperationForwarding,
    ConversationPreparationAdmission, ConversationPreparationFacts, ConversationPreparationFailure,
    ConversationPreparationFreshness, ConversationPreparationOutcome, ConversationPreparationState,
    ConversationRecordAnchor, ConversationRecordField, ConversationRecordKind,
    ConversationRecordMetadata, ConversationRecordUpdate, ConversationRegionRead,
    ConversationRequestKind, ConversationRequestObservation, ConversationStopAdmission,
    ConversationStopReceipt, ConversationStopState, ConversationSummary, ConversationWorkSummary,
    ConversationWorkTarget, CurrentMessagePage, CurrentMessagePageRequest, EventChunkRead,
    EventMetadataRead, EventPairMetadata, EventPayloadChunk, EventPayloadKind,
    GitHubConnectionIdentity, HarnessSupplyReceipt, HarnessSupplySelection,
    IndependentTextInsertion, LiveConversationRequest, MAX_SYSTEM_PROMPT_BYTES, McpAppliedScope,
    McpExecutionScope, McpPreparationScope, McpRetainedSelection, NativeActivitySample,
    NativeInputEvent, ProjectInstructionEvidence, PublishConversationMessage,
    QueuedConversationCommand, QueuedSetupContext, RetainedConversationInput,
    RetryConversationInput, SaveHarnessSupply, SavedComputerGitHub, SavedGitHubConnection,
    SavedMcpConnection, SavedMcpPage, SourceBinding, StoredChatPreview,
};
pub use conversations::{
    AgentAttachmentFile, AttachmentForwardingStage, AttachmentPickup, AttachmentPickupCompletion,
    AttachmentPublicationScope, AttachmentRetryDisposition, AttachmentRetryPlan,
    ChatObjectNamespace, ChatOriginalScope, ChatUploadScope, FinalizedPendingUpload,
    IssuedAgentS3Preview, IssuedUserS3Preview, OwnedChatOriginal, PendingAttachment,
    PendingS3Write, PendingS3WriteOwner, PickedUpOriginal, PreparedAgentAttachmentSend,
    QueuedAttachmentPreparation, ReservedAgentFilesystemPreview, ReservedAgentS3Preview,
    ReservedPendingUpload, ReservedUserFilesystemPreview, ReservedUserS3Preview, RetiredChatObject,
    SettledAgentS3Preview, SettledUserS3Preview, StagedAttachment, VerifiedAttachmentPickup,
    VerifiedPendingBytes,
};
pub use conversations::{
    AgentNotificationState, NotificationStateFilter, NotificationStatePage, ReadPositionAdvance,
    ReceiptPosition,
};
pub use conversations::{
    AgentTask, AgentTaskAuthority, AgentTaskCommand, AgentTaskContent, AgentTaskMutation,
    AgentTaskPage, AgentTaskReceipt, AgentTaskState, AgentTaskSummary,
};
pub use conversations::{
    AgentTaskRunAdmission, AgentTaskScheduleDefinition, AgentTaskSchedulePurpose, OccurrenceMove,
    TaskReportPolicy, TaskScheduleTiming,
};
pub use conversations::{AssignedTaskPurpose, AssignedTaskRun, TaskDispatch, TaskDispatchScope};
pub use conversations::{
    ConversationModelChoice, ConversationModelObservation, ConversationModelProjection,
    ConversationModelSave, ConversationModelSaveReceipt, ConversationModelStart,
    ConversationModelStartAdmission, ConversationModelStartOutcome, ConversationModelTarget,
};
pub use conversations::{
    RetainedCaption, VoiceCallAction, VoiceCallOutcome, VoiceCallScope, VoiceContextRequest,
    VoiceExecutionGrant, VoiceHistoryReceipt, VoiceStartup,
};
pub use conversations::{ReviewWorkSession, TaskReview, TaskReviewCandidate, TaskReviewDecision};
pub use conversations::{
    TaskActivity, TaskExecutionAction, TaskExecutionCause, TaskExecutionState,
    TaskExecutionSummary, TaskOwnerScope, TaskReviewOutcome, TaskReviewSummary,
    TaskScheduleSummary,
};
pub use conversations::{
    TaskDocumentWrite, TaskResultBatch, TaskResultDisposition, TaskResultEdit, TaskResultInput,
    TaskResultOutcome, TaskResultReceipt, TaskResultReport,
};
pub use creation_results::AgentCreationResult;
pub use delivery::{DeliveryComputer, DeliveryExecution, DeliverySnapshot};
pub use directory::{
    ComponentRoute, ConnectionOwner, ConnectionPreparation, ControlRegistration, DirectoryPolicy,
    ResolvedRoute,
};
pub use external_auth::github::{
    GitHubAppChange, GitHubAppCredential, GitHubAppGrant, GitHubAppGrantPage, GitHubAppPage,
    GitHubAppRegistration, GitHubAppReplacement, GitHubAppUserCredential, GitHubAppWithdrawal,
    GitHubDeviceAdmission, GitHubDeviceFailure, GitHubDeviceSession, GitHubDeviceStartAdmission,
    GitHubDeviceState, GitHubDeviceTarget, GitHubDeviceUpdate, GitHubGrantPrincipal,
    GitHubGrantTarget, GitHubIssuedDevice, GitHubRotation, GitHubRotationUpdate,
    GitHubUserCredentialAdmission, NewGitHubDeviceSession, RuntimeGitHubPrincipal,
    VerifiedGitHubUser,
};
pub use external_auth::{
    AgentAuthenticationSelection, AppliedExecutionAuthentication, AuthenticationAcceptedResult,
    AuthenticationCredentialMaterial, AuthenticationCredentialSource, AuthenticationKind,
    AuthenticationOperation, AuthenticationRefreshAdmission, AuthenticationRefreshState,
    AuthenticationRefreshStep, AuthenticationRequestResult, AuthenticationScope,
    AuthenticationSummary, CheckDeviceAdmission, DeleteAuthentication, DeleteAuthenticationOutcome,
    DeviceAuthenticationState, DeviceAuthenticationStatus, DeviceAuthenticationStep,
    DeviceAuthenticationTokens, DeviceAuthorizationDraft, DeviceCheck, DeviceStepFailure,
    DeviceStepSettlement, ExchangeDeviceAdmission, ExecutionAuthenticationMaterial,
    ExpectedAgentAuthentication, MAX_AUTHENTICATION_EXPIRY_MILLIS, ReauthenticateTarget,
    RegisterApiKey, RenameAuthentication, ReplaceApiKey, SelectAgentAuthentication,
    StartDeviceAdmission, StartDeviceAuthentication,
};
pub use models::{CredentialSnapshot, OwnerAdmission, UserSummary, VerifiedCredential};
pub use native_resources::{ManagedResource, ResourceEvidence, ResourceReport};
pub use preparation::{
    POSTGRES_MIGRATIONS, PreparationError, SQLITE_MIGRATIONS, postgres_ready, prepare_postgres,
    prepare_sqlite, sqlite_ready,
};
pub use profile_catalogue::AgentProfileImage;
pub use session_settings::{
    SESSION_ABSOLUTE_ENV, SESSION_VALIDITY_ENV, SessionDaysEdit, SessionDaysView,
    SessionPolicyEdits, SessionPolicyOverrides, SessionPolicyView,
};
pub use sessions::{NewSession, SessionPolicy, SessionResult};
pub use standalone::{
    CreateLocalAgent, LocalAgentSave, LocalOwner, LocalWorkspaceIntent, StandaloneCodexSource,
    StandaloneInstallation, WorkspacePreparation,
};
pub use store::{Store, StoreError};
pub use teams::{
    CreateTeam, InvitationResult, InvitationStatus, InvitationSummary, InviteMember, MemberSummary,
    TeamPatch, TeamSignupGrant, TeamSummary,
};
