//! Protocol- and persistence-independent account values.
//!
//! Credential contents cannot be accessed without the explicit boundary method:
//!
//! ```compile_fail
//! let password = chapchoo_domain::Password::parse("Aa1!xxxx".to_owned()).unwrap();
//! let plaintext = password.0;
//! ```
//!
//! Neither persistence nor protocol adapters are dependencies of this crate:
//!
//! ```compile_fail
//! use diesel::Connection;
//! use tonic::Request;
//! ```

mod agent_profile;
mod computer;
mod computer_resource;
mod conversation;
mod conversation_work;
mod display;
mod email;
mod form_text;
mod github;
mod handle;
mod initialization;
mod installation_setting;
pub mod local_mcp;
mod password;
mod project_instructions;
mod provider_request;
mod role;
mod sandbox_permissions;
mod task_schedule;

pub use agent_profile::{AgentPalette, InvalidAgentPalette};
pub use computer::{
    ActionAvailability, ActionBlockReason, ComputerActionContext, ComputerKind, ConnectionStatus,
    DesiredState, InvalidComputerValue, LifecycleAction, LifecyclePhase, LifecycleProgress,
    ObservedPower, PowerCapabilities, ResourcePresence, RestorationBlockReason,
    RestorationEvidence, SavedEnvironment,
};
pub use computer_resource::{
    DockerContainerId, DockerDaemonId, DockerVolumeIdentity, InvalidNativeResource, KubernetesUid,
    ManagedResourceKind, NativeAllocation, NativeAllocationWitness, NativeIdentity,
    NativeReservation, NativeScope, ProviderKind, ProviderSubstrate, ResourceRole,
};
pub use conversation::{
    ACTION_PERMISSION_WINDOW_MS, ConversationModelCapabilities, ConversationModelTuning,
    ConversationPermissionMode, ConversationSource, ConversationSpeed, ConversationTarget,
    ConversationText, DELEGATE_WORK_TOOL, DELEGATED_WORK_TOOLS, EventOccurrenceId,
    ExistingCodexPath, HarnessSupply, INSPECT_WORK_TOOL, INSTRUCT_WORK_TOOL,
    InvalidConversationValue, LaunchCapture, NativeConversationId, RECOVER_WORK_TOOL, SnapshotId,
    SourcePosition, WORK_INBOX_INSERTION_PREFIX, WORK_INSTRUCTION_INSERTION_PREFIX,
};
mod attachment_input;
mod attachment_limits;
pub use attachment_input::{
    ATTACHMENT_CONTEXT_CLOSE, ATTACHMENT_CONTEXT_OPEN, AttachmentInputBudgetExceeded,
    MAX_NATIVE_INPUT_FRAME_BYTES, MAX_STAGED_ATTACHMENT_PATH_BYTES, check_attachment_input_budget,
};
pub use attachment_limits::{AttachmentLimitExceeded, AttachmentLimits};
pub use conversation_work::{SendAction, WorkTask, WorkTaskStatus};
pub use task_schedule::{
    AGENT_TASK_INSERTION_PREFIX, AGENT_TASK_MANAGEMENT_TOOLS, InvalidTaskSchedule,
    LocalTimeResolution, TaskOccurrenceWindow, TaskRecurrence, TaskScheduleTime,
};

/// Display-safe classification of a live native observation, not a tool ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeChatActivity {
    Thinking,
    Computer,
    Writing,
    External(Option<String>),
    OtherBuiltin,
}
pub use display::{DisplayPatch, DisplaySettings, InvalidDisplaySettings};
pub use email::{EmailAddress, InvalidEmail};
pub use form_text::{FormTextRule, InvalidFormTextRule};
pub use github::{
    GitHubAccess, GitHubPermission, GitHubRepositoryId, GitHubScope, InvalidGitHubScope,
    is_github_app_client_id,
};
pub use handle::{Handle, InvalidHandle};
pub use installation_setting::{EffectiveSetting, SettingSource};
/// Latest millisecond representable by the account timestamp contract.
pub const MAX_ACCOUNT_TIMESTAMP_MS: i64 = 253_402_300_799_999;
pub use initialization::{ExecutionConfiguration, Initialization};
pub use password::{Password, PasswordPolicyError};
pub use project_instructions::{
    InstructionSource, InstructionSourceKind, InvalidProjectInstructions,
    MAX_OWNER_INSTRUCTION_BYTES, MAX_PROJECT_INSTRUCTION_BYTES, ProjectInstructions,
};
pub use provider_request::{InvalidProviderKeyRequest, ProviderKeyRequestId};
pub use role::{MembershipRole, TeamKind, TeamRole};
pub use sandbox_permissions::SandboxPermissionProfile;
