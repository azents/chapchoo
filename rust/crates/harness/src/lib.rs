//! Execution-local native preparation and physical ownership. No server authority.
mod attachment_files;
mod attachment_preview;
mod authentication;
mod capture;
mod codex_captions;
mod preparation;
mod project;
mod runtime;
mod server_tools;
mod storage;

pub use attachment_files::{AttachmentDirectory, OpenAttachmentFile};
pub use attachment_preview::{AttachmentPreview, AttachmentPreviewError, AttachmentPreviewWorkers};
pub use authentication::{
    NativeAuthentication, NativeAuthenticationBinding, NativeAuthenticationFuture,
    NativeAuthenticationProvider, NativeCredentials,
};
pub use capture::{
    AttachmentPublication, CaptureBoundary, CaptureLog, CapturePass, CapturedEvent, InputInsertion,
    InputInsertionPage, InputPublication, PublicationOriginal,
};
pub use chapchoo_attachment_raster::AttachmentRasterFormat;
pub use codex_captions::{CaptionSegment, CaptionSpeaker, CaptionWindow, SpeechUpdate};
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub use preparation::macos::{MacCodexInstallation, MacCodexPreparer};
pub use preparation::{
    AppliedSupply, Freshness, NativeComponentVersions, NativePreparationObservation, Preparer,
};
pub use project::MAX_PROJECT_INSTRUCTION_BYTES;
#[cfg(target_os = "macos")]
pub use runtime::macos_scope::Identity as MacProcess;
pub use runtime::voice::{NativeVoiceContext, NativeVoiceItem, NativeVoiceRole};
pub use runtime::{
    CaptureReplay, ContinuationRoute, ContinuationRouteLease, InteractiveRequest,
    InteractiveResponse, NativeAnswerObservation, NativeAnswerOperation, NativeCaptureReader,
    NativeContext, NativeForeground, NativeHandle, NativeInputObservation, NativeInputOperation,
    NativeModelAuthority, NativeModelChoice, NativeModelDispatch, NativeModelFuture,
    NativeModelObservation, NativeModelOptions, NativeModelReservation, NativeModelStart,
    NativeModelStartOutcome, NativeNormalEnding, NativeObservation, NativeOwner,
    NativePrivateNotice, NativePromptAcceptance, NativeReportedOperation, NativeSetupFailure,
    NativeSetupIntent, NativeSetupObservation, NativeSetupOperation, NativeSetupRecovery,
    NativeSetupRequest, NativeShutdown, NativeStopObservation, NativeTaskOperation,
    NativeTextTarget, NativeWorkTarget, NativeWorkerGroup, NativeWorkerPreparation,
    NativeWorkerSession, Retirement, ScopeEvidence,
};
pub use runtime::{JudgeDecision, TaskJudge};
pub use runtime::{
    MAX_NATIVE_INPUT_FRAME_BYTES, TaskGuidance, check_codex_attachment_prompt_budget,
};
pub use runtime::{
    NativeGitHubAccess, NativeGitHubAccount, NativeGitHubProgram, NativeGitHubRequest,
    run_native_git_hub_helper,
};
pub use server_tools::{
    NativeExternalPreparation, NativeExternalSupply, NativeGitHubProfile, NativeGoalContext,
    NativeGoalRestore, NativeMcpDeclaration, NativeOptionalTools, NativeToolLifetime,
    NativeToolProvision, NativeToolScope, NativeToolsError, NativeToolsFuture, NativeToolsProvider,
};
pub use storage::NativeStorage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolStage {
    Initialize,
    Authentication,
    Session,
    ServerTools,
}

/// Body-safe classifications. Native output and paths are not error messages.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Native storage is unavailable or outside its allowed boundary")]
    Storage,
    #[error("Native runtime does not satisfy the supported restricted profile")]
    UnsupportedRuntime,
    #[error("Native acquisition temporarily failed")]
    Transient,
    #[error("Native artifact integrity or layout is invalid")]
    Integrity,
    #[error("Native supply is incompatible")]
    Incompatible,
    #[error("Native protocol operation failed")]
    Protocol,
    #[error("Native protocol rejected {stage:?} (code {code})")]
    ProtocolRejected { stage: ProtocolStage, code: i32 },
    #[error("This native adapter does not support realtime calls")]
    UnsupportedVoiceAdapter,
    #[error("Isolated task review could not complete using the applied authentication")]
    TaskJudgeUnavailable,
    #[error("The managed task skill is unavailable for this execution")]
    TaskGuidanceUnavailable,
    #[error("Native operation was not admitted")]
    NotAdmitted,
    #[error("Native authentication material is invalid or unavailable")]
    Authentication,
    #[error("Native server tool provision failed")]
    ToolsProvision(#[source] NativeToolsError),
    #[error("Native server tool endpoint or catalog was not established")]
    ToolsVerification(#[source] NativeToolsError),
    #[error("Native server tool cleanup failed")]
    ToolsCleanup(#[source] NativeToolsError),
    #[error("The native operation conflicts with its original payload or target")]
    OperationConflict,
    #[error("Native delivery may have occurred and cannot be replayed")]
    DeliveryUncertain,
    #[error("The previous native ending awaits a decision; this input was not consumed")]
    EndingDecisionPending,
    #[error("Native predecessor retirement is unconfirmed")]
    RetirementUnknown,
    #[error("Native start failed and predecessor retirement is unconfirmed")]
    StartAndRetirement {
        #[source]
        primary: Box<Error>,
        cleanup: Box<Error>,
    },
    #[error("Native cleanup retained multiple failures")]
    CleanupFailed {
        #[source]
        primary: Box<Error>,
        secondary: Box<Error>,
    },
    #[error("Native process operation failed")]
    Process,
    #[error("The Codex process could not start")]
    CodexSpawnFailed,
    #[error("The configured Codex executable does not exist")]
    CodexExecutableMissing,
    #[error("The captured source or requested cursor is unavailable")]
    CaptureUnavailable,
    #[error("The captured source is incomplete or malformed")]
    CaptureCorrupt,
    #[error("The captured source conflicts with its exact binding or occurrence")]
    CaptureConflict,
}
