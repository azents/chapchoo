//! Explicit application orchestration without persistence handles or transport types.
mod attachment_filesystem;
mod attachment_pickup;
mod attachment_retirement;
mod attachment_retry;
mod attachment_s3;
mod attachment_upload;
mod authentication;
mod computers;
mod conversation;
mod notification_forwarder;
mod notification_push;
mod notifications;
pub use chapchoo_persistence::{NotificationHandoff, NotificationResult, PushPolicy};
pub use notification_forwarder::{
    ForwarderBinding, ForwarderDelivery, ForwarderEnrollment, ForwarderExpiry, ForwarderReceipt,
    PushForwarder,
};
pub use notification_push::{
    ApplePushConfig, ApplePushEnvironment, ApplePushOutcome, ApplePushProvider,
};
pub use notifications::{
    DeliveryRegistration, NotificationAudience, NotificationEvent, Notifications, PushChoice,
    PushEnrollment, PushProvider, PushTransport, VerifiedPushEnrollment,
};
mod error;
mod external_mcp;
pub mod github;
mod mail;
mod password;
mod server_tools;
mod service;
mod time;

pub use attachment_filesystem::{FilesystemChatUploads, FilesystemUploadError};
pub use attachment_pickup::{
    AttachmentByteStore, AttachmentPull, AttachmentPullError, ConnectorAttachmentData,
};
pub use attachment_retirement::{AttachmentRetirementReport, AttachmentRetirementWorker};
pub use attachment_retry::{AttachmentRetryVerificationError, AttachmentRetryVerifier};
pub use attachment_s3::{S3ChatUploads, S3ConnectionSource, S3UploadError, S3UploadRuntime};
pub use attachment_upload::{AttachmentConnection, AttachmentUploadError};
pub use authentication::{
    AuthenticationProgress, AuthenticationRefreshProgress, AuthenticationRefreshService,
    AuthenticationService, ChatGptRefreshProvider, DEVICE_VERIFICATION_URI, DeviceApproval,
    DeviceAuthenticationProvider, DevicePollOutcome, DeviceProviderFailure, DeviceProviderFuture,
    ExecutionAuthenticationChunk, ExecutionAuthenticationConsumer,
    ExecutionAuthenticationDescriptor, ExecutionAuthenticationProgress,
    ExecutionAuthenticationService, NativeTokenEncoder, NativeTokenEncodingFailure,
    RefreshProviderFailure, RefreshProviderFuture,
};
pub use chapchoo_crypto::{BearerSecret, EmailCode, ExternalSecret, PasswordCost, SecretDigest};
pub use chapchoo_domain::{
    DisplaySettings, DockerDaemonId, EmailAddress, MembershipRole, Password, ProviderKind,
    ProviderSubstrate, TeamKind, TeamRole,
};
pub use chapchoo_persistence::{
    AcceptConversationInput, AgentAttachmentFile, AgentAuthenticationSelection,
    AgentCreationResult, AgentProfileImage, AgentRemoval, AgentSummary,
    AppliedExecutionAuthentication, AuthenticationAcceptedResult, AuthenticationCredentialSource,
    AuthenticationKind, AuthenticationOperation, AuthenticationRefreshState,
    AuthenticationRequestResult, AuthenticationScope, AuthenticationSummary, BlobEdit, BlobField,
    BlobOverrides, BlobSettingsView, ChatProgress, CodexLaunchFailure, ComponentKeyPolicy,
    ComponentKeyResult, ComponentRoute, ComputerInventorySummary, ComputerRequest, ComputerSummary,
    ConnectionOwner, ConnectionStartupAdmission, ConnectionStartupContext,
    ConnectionStartupObservation, ConnectionStartupTarget, ConnectorCapabilities,
    ConnectorIdentity, ConnectorSessionResult, ConnectorSource, ControlRegistration,
    ConversationAnswer, ConversationAnswerChunk, ConversationAnswerDelivery,
    ConversationAnswerForwardingAdmission, ConversationAnswerResult, ConversationAnswerValue,
    ConversationContinuationContext, ConversationContinuationDecision, ConversationDeliveryTarget,
    ConversationFieldChunkRead, ConversationFieldMetadata, ConversationFieldRead,
    ConversationForeground, ConversationFormAnswer, ConversationForwardingAdmission,
    ConversationInputAnchor, ConversationInputAuthority, ConversationInputDelivery,
    ConversationInputOutcome, ConversationInputPreparation, ConversationInputReportAcknowledgement,
    ConversationInputScope, ConversationInputWake, ConversationMessageChunk,
    ConversationMessageMetadata, ConversationMessageRead, ConversationMessageReceipt,
    ConversationMessageRegion, ConversationMessageRole, ConversationMessageScope,
    ConversationMessageWindow, ConversationModelChoice, ConversationModelObservation,
    ConversationModelProjection, ConversationModelSave, ConversationModelSaveReceipt,
    ConversationModelStart, ConversationModelStartAdmission, ConversationModelStartOutcome,
    ConversationModelTarget, ConversationNativeObservation, ConversationNativePreparation,
    ConversationNormalEnding, ConversationOperationForwarding, ConversationPreparationAdmission,
    ConversationPreparationFacts, ConversationPreparationFailure, ConversationPreparationFreshness,
    ConversationPreparationOutcome, ConversationPreparationState, ConversationRecordAnchor,
    ConversationRecordField, ConversationRecordKind, ConversationRecordMetadata,
    ConversationRegionRead, ConversationRequestKind, ConversationRequestObservation,
    ConversationStopReceipt, ConversationStopState, ConversationSummary, ConversationWorkTarget,
    CreateAgentProfile, CreateCloudAgent, CreationOutcome, CurrentMessagePage,
    CurrentMessagePageRequest, DeleteAuthentication, DeleteAuthenticationOutcome, DeliveryComputer,
    DeliveryExecution, DeliverySnapshot, DeviceAuthenticationState, DeviceAuthenticationStatus,
    DeviceAuthenticationTokens, DeviceAuthorizationDraft, DirectoryPolicy, EventPayloadChunk,
    ExecutionReservation, ExpectedAgentAuthentication, GrantKind, GrantSummary, InvitationStatus,
    InvitationSummary, LifecycleRequest, LiveConversationRequest, MAX_AUTHENTICATION_EXPIRY_MILLIS,
    MAX_SYSTEM_PROMPT_BYTES, ManagedComputer, ManagedResource, ManagedResourceKind, MemberSummary,
    NativeActivitySample, NativeRetirementAdmission, ProjectInstructionEvidence, ProofPreview,
    ProviderCapabilities, ProviderChoice, ProviderCredentialResult, ProviderIdentity,
    ProviderInventorySummary, ProviderMountReport, ProviderSource, PublishConversationMessage,
    QueuedConversationCommand, QueuedSetupContext, ReauthenticateTarget, RegisterApiKey,
    RenameAuthentication, ReplaceApiKey, ResolvedRoute, ResourceCursor, ResourceEvidence,
    ResourceReport, RetainedConversationInput, RetryConversationInput, SaveHarnessSupply,
    SelectAgentAuthentication, SessionPolicy, SessionResult, SourceBinding,
    StartDeviceAuthentication, TeamPatch, TeamSummary, UpdateAgentProfile, UserSummary,
};
pub use chapchoo_persistence::{
    AgentEnvironment, CreateServerAgent, MacComputerProof, MacExecutionRequest, MacMove,
    MacMoveAction, MacMoveState,
};
pub use chapchoo_persistence::{
    AgentGitHubApp, AgentGitHubAppSelection, GitHubAppChange, GitHubAppGrant, GitHubAppGrantPage,
    GitHubAppPage, GitHubAppRegistration, GitHubAppReplacement, GitHubAppSelection,
    GitHubAppSource, GitHubAppSourceView, GitHubAppWithdrawal, GitHubDeviceFailure,
    GitHubDeviceTarget, GitHubGrantTarget,
};
pub use chapchoo_persistence::{
    AgentGitHubPatSelection, GitHubPatChange, GitHubPatGrant, GitHubPatPage,
    PrepareDispatchAdmission,
};
pub use chapchoo_persistence::{
    AgentIntegrationAction, AgentIntegrationChange, AgentIntegrationReceipt, AgentMcpPage,
    McpAuthEdit, McpBearer, McpEndpoint, McpSettingsDraft,
};
pub use chapchoo_persistence::{
    AgentNotificationState, NotificationStateFilter, NotificationStatePage, ReadPositionAdvance,
    ReceiptPosition,
};
pub use chapchoo_persistence::{
    AgentTask, AgentTaskCommand, AgentTaskMutation, AgentTaskPage, AgentTaskReceipt,
    AgentTaskState, AgentTaskSummary, LocalOwner, OwnerAdmission,
};
pub use chapchoo_persistence::{
    AgentTaskSchedulePurpose, TaskActivity, TaskExecutionAction, TaskExecutionCause,
    TaskExecutionState, TaskOwnerScope, TaskReviewOutcome, TaskReviewSummary, TaskScheduleSummary,
};
pub use chapchoo_persistence::{
    AssignedTaskPurpose, AssignedTaskRun, TaskDispatch, TaskDispatchScope, TaskReportPolicy,
};
pub use chapchoo_persistence::{
    AttachmentForwardingStage, AttachmentPickup, AttachmentPickupCompletion, ChatOriginalScope,
    ChatPreviewScope, ChatUploadScope, IndependentTextInsertion, NativeInputEvent,
    OwnedChatOriginal, PickedUpOriginal, QueuedAttachmentPreparation, StagedAttachment,
    VerifiedAttachmentPickup,
};
pub use chapchoo_persistence::{ComputerDisplaySettingsView, StartDelayEdit};
pub use chapchoo_persistence::{
    ConversationAdmissionStatus, ConversationAttemptDisposition, ConversationAttemptFailure,
    IndependentAttachmentInsertion, IndependentInputKey, IndependentInputParent, OwnerInputEpoch,
};
pub use chapchoo_persistence::{McpAppliedScope, McpExecutionScope, McpPreparationScope};
pub use chapchoo_persistence::{
    RetainedCaption, VoiceCallOutcome, VoiceCallScope, VoiceContextRequest, VoiceHistoryReceipt,
    VoiceStartup,
};
pub use chapchoo_persistence::{
    SessionDaysEdit, SessionDaysView, SessionPolicyEdits, SessionPolicyView,
};
pub use chapchoo_persistence::{TaskReview, TaskReviewDecision};
pub use chapchoo_persistence::{
    WorkApprovalQuery, WorkCoordinationEvent, WorkInboxNotice, WorkInboxOutcome, WorkInstruction,
    WorkInstructionDraft, WorkOwnerLiveRequest, WorkRecoveryDraft, WorkReport, WorkReportKind,
    WorkRequestObservation, WorkRequestOwnerScope, WorkSessionLaunchAdmission, WorkSessionOverview,
    WorkSessionRoute, WorkSessionTerminal, WorkTimelineRead,
};
pub use computers::{
    ComputerPolicy, ComputersService, GitHubAppDeviceState, GitHubAppDeviceView,
    GitHubConnectionError, GitHubDeviceStart, GitHubResolvedUser, PreparedComponentConnection,
    TaskOwnerAttention,
};
pub use conversation::TASK_GUIDANCE;
pub use conversation::{
    AcceptedConversationAnswer, AcceptedConversationInput, AcceptedConversationStop,
    CallLeaseAction, ConversationAnswerAcceptance, ConversationAnswerDraft,
    ConversationAnswerFuture, ConversationAnswerProcessor, ConversationAnswerService,
    ConversationInputAcceptance, ConversationInputFuture, ConversationInputOwnership,
    ConversationInputProcessor, ConversationInputService, ConversationInputStatus,
    ConversationService, ConversationStopFuture, ConversationStopProcessor,
    ConversationStopService, EncodedNativeAnswer, InputSubmitter, NativeAnswerError,
    NativeNormalizationError, NormalizedCapture, encode_native_answer, normalize_captured_event,
    validate_conversation_answer,
};
pub use error::{DomainReason, InfrastructureReport, ServiceError};
pub use external_mcp::{
    AgentMcpTestOutcome, CompleteMcpCatalogue, EXTERNAL_CALL_REJECTION_FIELD,
    ExternalCallRejection, ExternalCatalogue, ExternalCataloguePage, ExternalMcpCall,
    ExternalMcpCallOutcome, ExternalMcpInvocation, ExternalMcpRejection, ExternalMcpRuntime,
    McpCatalogueCandidate, McpCatalogueCandidatePage, McpCatalogueDiscovery, McpDiscoveryFailure,
    McpPreparationFailure, McpTestEdit, native_mcp_list,
};
pub use mail::{MailFailure, MailFuture, MailMessage, MailPurpose, Mailer};
pub use password::PasswordWork;
pub use server_tools::{
    AgentAttachmentCall, AgentAttachmentCommit, AgentAttachmentLaunch, AgentPreviewIngress,
    ConversationToolBackend, MAX_TOOL_PAYLOAD, ServerToolBackend, ServerToolFailure,
    ServerToolFuture, ServerToolObservation, ServerToolOutcome, ServerToolRejection,
    ServerToolRequest, ServerToolScope, ServerToolValidation, ServerTools, ToolCancellation,
    ToolInvocation, ToolInvocationControl,
};
pub use service::{
    AccountsConfig, AccountsService, CodeChallenge, GrantsPage, IssuedGrant, LoginMethods,
};
pub use time::AcceptanceTime;

pub use computers::GitHubScopeSource;
