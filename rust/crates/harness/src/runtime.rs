use crate::{AppliedSupply, Error, NativeStorage, Preparer};
use crate::{NativeAuthenticationBinding, NativeAuthenticationProvider, NativeCredentials};
use agent_client_protocol::{
    Agent, Client, Lines,
    schema::ProtocolVersion,
    v2::{ConnectionTo, Responder, schema},
};
use chapchoo_domain::{ConversationText, HarnessSupply, NativeConversationId};
use futures_util::{SinkExt, StreamExt};
use nix::{
    errno::Errno,
    sys::{
        signal::{Signal, kill},
        wait::{WaitPidFlag, WaitStatus, waitpid},
    },
    unistd::{Pid, getgid, getpid, getuid},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, VecDeque},
    fmt, fs,
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    process::Child,
    sync::{Mutex, OwnedSemaphorePermit, Semaphore, mpsc, oneshot},
    task::JoinHandle,
};
use tokio_util::{
    codec::{FramedRead, FramedWrite, LinesCodec},
    sync::CancellationToken,
};
mod answers;
mod authentication;
mod reported;
pub use reported::NativeReportedOperation;
mod inputs;
use answers::AnswerRegistry;
pub use answers::{NativeAnswerObservation, NativeAnswerOperation};
mod activity;
mod app_server;
#[cfg(target_os = "macos")]
pub(crate) mod macos_scope;
pub use app_server::check_codex_attachment_prompt_budget;
mod chat_items;
mod continuation_route;
pub use continuation_route::{ContinuationRoute, ContinuationRouteLease};
mod github_computer;
mod goal_restore;
pub use github_computer::{
    NativeGitHubAccess, NativeGitHubAccount, NativeGitHubProgram, NativeGitHubRequest,
    run_native_git_hub_helper,
};
mod model_selection;
pub use model_selection::{
    NativeModelAuthority, NativeModelChoice, NativeModelDispatch, NativeModelFuture,
    NativeModelObservation, NativeModelOptions, NativeModelReservation, NativeModelStart,
    NativeModelStartOutcome,
};
mod observations;
mod protocol;
mod requests;
mod session;
use inputs::InputRegistry;
pub use inputs::{NativeInputObservation, NativeInputOperation, NativeTextTarget};
mod setup;
mod steering;
mod stops;
mod task_guidance;
mod task_judge;
mod work_sessions;
pub use task_guidance::TaskGuidance;
pub use task_judge::{JudgeDecision, TaskJudge};
pub use work_sessions::{NativeWorkerGroup, NativeWorkerPreparation, NativeWorkerSession};
pub(crate) mod voice;
use observations::Observations;
pub use observations::{NativeForeground, NativeNormalEnding, NativeObservation, NativeWorkTarget};
use session::Session;
use setup::SetupRegistry;
pub use setup::{
    NativeSetupFailure, NativeSetupIntent, NativeSetupObservation, NativeSetupOperation,
    NativeSetupRecovery, NativeSetupRequest,
};
pub use stops::NativeStopObservation;
use stops::StopRegistry;

pub use chapchoo_domain::MAX_NATIVE_INPUT_FRAME_BYTES;
const MAX_LINE: usize = MAX_NATIVE_INPUT_FRAME_BYTES;
const MAX_REQUESTS: usize = 32;
type Recorder = Arc<dyn Fn(&str) -> Result<(), Error> + Send + Sync>;
type PrivateNoticeReceipt =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), Error>> + Send>>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureReplay {
    FromStart,
    AlreadyCaptured,
}
#[derive(Debug, Clone)]
pub enum NativeContext {
    New,
    Resume {
        session: NativeConversationId,
        replay: CaptureReplay,
    },
}

/// Actual verified namespace-init substrate, not a provider intention.
#[derive(Debug)]
pub struct ScopeEvidence {
    _private: (),
}
impl ScopeEvidence {
    pub fn verify(storage: &NativeStorage) -> Result<Self, Error> {
        if std::env::consts::OS != "linux"
            || getpid().as_raw() != 1
            || getuid().as_raw() != 10001
            || getgid().as_raw() != 10001
        {
            return Err(Error::UnsupportedRuntime);
        }
        let status =
            fs::read_to_string("/proc/self/status").map_err(|_| Error::UnsupportedRuntime)?;
        if !status.lines().any(|l| l == "CapEff:\t0000000000000000")
            || !status.lines().any(|l| l == "NoNewPrivs:\t1")
            || !status.lines().any(|l| l == "Seccomp:\t2")
            || !status.lines().any(|l| {
                l.strip_prefix("NSpid:")
                    .is_some_and(|v| v.split_whitespace().last() == Some("1"))
            })
        {
            return Err(Error::UnsupportedRuntime);
        }
        let mounts =
            fs::read_to_string("/proc/self/mountinfo").map_err(|_| Error::UnsupportedRuntime)?;
        let root_readonly = mounts.lines().any(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            fields.get(4) == Some(&"/")
                && fields
                    .get(5)
                    .is_some_and(|v| v.split(',').any(|o| o == "ro"))
        });
        let saved_writable = mounts.lines().any(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            fields
                .get(4)
                .is_some_and(|v| std::path::Path::new(v) == storage.saved_root())
                && fields
                    .get(5)
                    .is_some_and(|v| v.split(',').any(|o| o == "rw"))
        });
        if !root_readonly || !saved_writable {
            return Err(Error::UnsupportedRuntime);
        }
        Ok(Self { _private: () })
    }
    /// Close the verified private process scope and reap every descendant.
    pub async fn retire(self) -> Result<Retirement, Error> {
        retire_scope().await.map(|_| Retirement::Quiescent)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retirement {
    NoNativeStarted,
    Quiescent,
}
/// The exact native insertion identity; not a work-completion claim.
#[derive(Clone, PartialEq, Eq)]
pub enum NativePromptAcceptance {
    Inserted { native_message_id: String },
    Steered,
    Failed,
}
impl fmt::Debug for NativePromptAcceptance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NativePromptAcceptance([REDACTED])")
    }
}

/// A pending responder remains owned independently of a server Control stream.
#[derive(Clone)]
pub enum InteractiveRequest {
    Permission {
        id: String,
        occurrence: chapchoo_domain::SourcePosition,
        request: schema::RequestPermissionRequest,
    },
    Form {
        id: String,
        occurrence: chapchoo_domain::SourcePosition,
        request: schema::CreateElicitationRequest,
    },
}
impl fmt::Debug for InteractiveRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InteractiveRequest([REDACTED])")
    }
}
#[derive(Clone)]
pub enum InteractiveResponse {
    Permission {
        id: String,
        response: schema::RequestPermissionResponse,
    },
    Form {
        id: String,
        response: schema::CreateElicitationResponse,
    },
}
impl InteractiveResponse {
    pub fn expire_permission(id: String, request: &schema::RequestPermissionRequest) -> Self {
        let option = request.options.iter().find(|option| {
            matches!(option.kind, schema::PermissionOptionKind::RejectOnce)
                && option.option_id.0.as_ref() != "cancel"
        });
        let outcome = match option {
            Some(option) => schema::RequestPermissionOutcome::Selected(
                schema::SelectedPermissionOutcome::new(option.option_id.clone()),
            ),
            None => schema::RequestPermissionOutcome::Cancelled(
                schema::CancelledPermissionOutcome::new(),
            ),
        };
        Self::Permission {
            id,
            response: schema::RequestPermissionResponse::new(outcome),
        }
    }
}
impl fmt::Debug for InteractiveResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InteractiveResponse([REDACTED])")
    }
}
enum Pending {
    Permission(
        schema::RequestPermissionRequest,
        Responder<schema::RequestPermissionResponse>,
    ),
    Form(
        schema::CreateElicitationRequest,
        Responder<schema::CreateElicitationResponse>,
    ),
}
impl Pending {
    fn cancelled(&self) -> bool {
        match self {
            Self::Permission(_, r) => r.cancellation().is_cancelled(),
            Self::Form(_, r) => r.cancellation().is_cancelled(),
        }
    }
}
type Requests = Arc<Mutex<BTreeMap<String, (chapchoo_domain::SourcePosition, Pending)>>>;
/// One admitted task delivery tied to the current working launch and turn.
pub struct NativePrivateNotice {
    pub owner: NativeAuthenticationBinding,
    pub target: NativeTextTarget,
    pub marker: String,
    pub text: ConversationText,
}

impl fmt::Debug for NativePrivateNotice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NativePrivateNotice([REDACTED])")
    }
}

pub struct NativeTaskOperation {
    pub input: NativeInputOperation,
    pub owner: NativeAuthenticationBinding,
    pub expected_turn: Option<String>,
}
impl fmt::Debug for NativeTaskOperation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NativeTaskOperation([REDACTED])")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InputMode {
    Ordinary,
    Attachment,
    Restart,
}

struct IndependentPrompt {
    operation: NativeInputOperation,
    publication: crate::InputPublication,
    owner: NativeAuthenticationBinding,
    models: NativeModelDispatch,
    deadline: tokio::time::Instant,
    _payload: OwnedSemaphorePermit,
}

async fn next_native_command(
    receiver: &mut mpsc::Receiver<Command>,
    ready: &mut VecDeque<Command>,
) -> Option<Command> {
    let first = match ready.pop_front() {
        Some(command) => command,
        None => receiver.recv().await?,
    };
    let Command::IndependentPrompt(prompt, _) = &first else {
        return Some(first);
    };
    let mut slots = Vec::new();
    let mut peers = Vec::new();
    for _ in 0..31 {
        let Some(command) = ready.pop_front().or_else(|| receiver.try_recv().ok()) else {
            break;
        };
        match &command {
            Command::IndependentPrompt(peer, _)
                if peer.operation.target == prompt.operation.target
                    && peer.publication.conversation_id == prompt.publication.conversation_id
                    && peer.publication.execution_id == prompt.publication.execution_id =>
            {
                peers.push((peer.publication.admission_order, command));
                slots.push(None);
            }
            Command::AuthenticationBinding(_)
            | Command::Preparation(_)
            | Command::Observe(_)
            | Command::NormalEnding(_)
            | Command::PendingEnding(_)
            | Command::CapturedSource(_)
            | Command::InputObservation { .. } => slots.push(Some(command)),
            _ => {
                ready.push_front(command);
                break;
            }
        }
    }
    // Inspect buffered and newly arrived work at every decision. Observation
    // commands keep their slots. Commands that can change native state stop the scan.
    peers.insert(0, (prompt.publication.admission_order, first));
    peers.sort_by_key(|(order, _)| *order);
    let mut peers = peers.into_iter().map(|(_, command)| command);
    let chosen = peers.next();
    let restored = slots
        .into_iter()
        .filter_map(|slot| slot.or_else(|| peers.next()))
        .collect::<Vec<_>>();
    for command in restored.into_iter().rev() {
        ready.push_front(command);
    }
    chosen
}

enum Command {
    Voice(voice::Operation),
    WatchCaptions {
        target: NativeTextTarget,
        owner: NativeAuthenticationBinding,
        session: String,
        result: oneshot::Sender<Result<tokio::sync::watch::Receiver<crate::CaptionWindow>, Error>>,
    },
    Preparation(oneshot::Sender<Option<crate::NativePreparationObservation>>),
    AuthenticationBinding(oneshot::Sender<Result<Option<NativeAuthenticationBinding>, Error>>),
    PublishAuthentication {
        expected: NativeAuthenticationBinding,
        update: crate::NativeAuthentication,
        checker: Arc<dyn NativeAuthenticationProvider>,
        _permit: OwnedSemaphorePermit,
        result: oneshot::Sender<Result<(), Error>>,
    },
    Reported(NativeReportedOperation, oneshot::Sender<Result<(), Error>>),
    Answer(
        NativeAnswerOperation,
        OwnedSemaphorePermit,
        oneshot::Sender<Result<NativeAnswerObservation, Error>>,
    ),
    StopOperation(
        String,
        NativeWorkTarget,
        oneshot::Sender<Result<NativeStopObservation, Error>>,
    ),
    Setup(
        NativeSetupOperation,
        tokio::time::Instant,
        Arc<dyn NativeAuthenticationProvider>,
        Arc<dyn crate::NativeToolsProvider>,
        oneshot::Sender<Result<NativeSetupObservation, Error>>,
    ),
    SetupObservation(
        NativeSetupRequest,
        oneshot::Sender<Result<NativeSetupRecovery, Error>>,
    ),
    Prompt(
        NativeInputOperation,
        Option<NativeAuthenticationBinding>,
        Option<NativeModelDispatch>,
        InputMode,
        OwnedSemaphorePermit,
        oneshot::Sender<Result<NativePromptAcceptance, Error>>,
    ),
    IndependentPrompt(
        IndependentPrompt,
        oneshot::Sender<
            Result<crate::NativeAuthenticationFuture<'static, NativePromptAcceptance>, Error>,
        >,
    ),
    TaskJudge(
        NativeAuthenticationBinding,
        oneshot::Sender<Result<TaskJudge, Error>>,
    ),
    PrepareWorker(
        NativeAuthenticationBinding,
        oneshot::Sender<Result<NativeWorkerPreparation, Error>>,
    ),
    Task(
        NativeTaskOperation,
        NativeModelDispatch,
        OwnedSemaphorePermit,
        oneshot::Sender<Result<(), Error>>,
    ),
    PrivateNotice {
        operation: NativePrivateNotice,
        route: ContinuationRoute,
        permit: OwnedSemaphorePermit,
        result: oneshot::Sender<Result<PrivateNoticeReceipt, Error>>,
    },
    Continuation(
        NativeNormalEnding,
        ConversationText,
        String,
        NativeModelDispatch,
        OwnedSemaphorePermit,
        oneshot::Sender<Result<NativePromptAcceptance, Error>>,
    ),
    Stop(NativeWorkTarget, oneshot::Sender<Result<(), Error>>),
    Observe(oneshot::Sender<Result<NativeObservation, Error>>),
    NormalEnding(oneshot::Sender<Result<Option<NativeNormalEnding>, Error>>),
    PendingEnding(oneshot::Sender<Result<Option<NativeNormalEnding>, Error>>),
    DecideEnding(NativeNormalEnding, oneshot::Sender<Result<(), Error>>),
    CapturedSource(oneshot::Sender<Result<Option<crate::CaptureLog>, Error>>),
    InputObservation {
        id: String,
        target: NativeTextTarget,
        result: oneshot::Sender<Result<NativeInputObservation, Error>>,
    },
    Requests(oneshot::Sender<Vec<InteractiveRequest>>),
    Respond(
        InteractiveResponse,
        Option<chapchoo_domain::SourcePosition>,
        oneshot::Sender<Result<(), Error>>,
    ),
}
/// Narrow read authority for the current retained copy; it cannot start native work.
#[derive(Clone)]
pub struct NativeCaptureReader {
    sender: mpsc::Sender<Command>,
}
impl fmt::Debug for NativeCaptureReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NativeCaptureReader([REDACTED])")
    }
}
impl NativeCaptureReader {
    pub async fn current_source(&self) -> Result<Option<crate::CaptureLog>, Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::CapturedSource(result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }
}
/// Cloneable operation authority, without namespace-retirement ownership.
#[derive(Clone)]
pub struct NativeHandle {
    sender: mpsc::Sender<Command>,
    payload_budget: Arc<Semaphore>,
}
impl fmt::Debug for NativeHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NativeHandle([REDACTED])")
    }
}
/// The process retains this sole physical lifetime owner while operation handles
/// are held by stream-independent workers.
pub struct NativeOwner {
    sender: mpsc::Sender<Command>,
    task: JoinHandle<Result<Retirement, Error>>,
    shutdown: CancellationToken,
    retirement: tokio::sync::watch::Receiver<Option<(Retirement, bool)>>,
    payload_budget: Arc<Semaphore>,
}
#[derive(Clone)]
pub struct NativeShutdown {
    stop: CancellationToken,
    retirement: tokio::sync::watch::Receiver<Option<(Retirement, bool)>>,
}
impl fmt::Debug for NativeShutdown {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NativeShutdown([REDACTED])")
    }
}
impl NativeShutdown {
    pub async fn retire(mut self) -> Result<(Retirement, bool), Error> {
        self.stop.cancel();
        self.retirement
            .wait_for(Option::is_some)
            .await
            .map_err(|_| Error::RetirementUnknown)?
            .ok_or(Error::RetirementUnknown)
    }
}
impl fmt::Debug for NativeOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NativeOwner([REDACTED])")
    }
}
impl NativeOwner {
    pub fn new(storage: NativeStorage) -> Result<Self, Error> {
        let preparer = RuntimePreparation::Hosted(Preparer::new(storage.clone())?);
        Self::spawn(storage, preparer)
    }

    #[cfg(target_os = "macos")]
    pub fn new_standalone(
        storage: NativeStorage,
        preparer: Arc<crate::MacCodexPreparer>,
        source: impl Fn() -> Result<HarnessSupply, Error> + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        Self::spawn(
            storage,
            RuntimePreparation::Mac {
                preparer,
                source: Box::new(source),
            },
        )
    }

    fn spawn(storage: NativeStorage, preparer: RuntimePreparation) -> Result<Self, Error> {
        let (sender, mut receiver) = mpsc::channel(32);
        let shutdown = CancellationToken::new();
        let stopping = shutdown.clone();
        let (retired, retirement) = tokio::sync::watch::channel(None);
        let task = tokio::spawn(async move {
            let mut state = State {
                storage,
                preparer,
                live: None,
                scope: None,
                blocked: false,
                inputs: InputRegistry::default(),
                retained_capture: None,
                setups: SetupRegistry::default(),
                stops: StopRegistry::default(),
                answers: AnswerRegistry::default(),
                credential_write: None,
                project_write: None,
                preparing_tools: None,
                pending_tools: None,
                expired_setup_cleanup: None,
                cleanup_errors: Vec::new(),
            };
            let mut deferred = Vec::<DeferredSetup>::new();
            let mut ready_commands = VecDeque::new();
            let mut cadence = tokio::time::interval(Duration::from_millis(100));
            cadence.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                let native_ended = state.live.as_ref().map(|live| live.ended.clone());
                let command = tokio::select! {
                    biased;
                    _ = stopping.cancelled() => break,
                    _=async {
                        match native_ended {
                            Some(ended)=>ended.cancelled().await,
                            None=>std::future::pending::<()>().await,
                        }
                    }=>{
                        // Reuse the owned physical shutdown path after a
                        // protocol/capture failure; never leave unrecorded
                        // native work running until a later Control command.
                        state.retire().await?;
                        continue;
                    },
                    _ = cadence.tick(), if !deferred.is_empty() => {
                        discard_withdrawn_setups(&mut deferred);
                        expire_deferred_setups(&mut deferred, &mut state.setups, tokio::time::Instant::now());
                        if deferred.is_empty() {
                            continue;
                        }
                        let safe = state.refresh_safe();
                        let pending = &mut deferred[0];
                        let now = tokio::time::Instant::now();
                        let can_confirm = !safe && state.can_reuse_setup(&pending.operation, pending.tools.setup_connection_id());
                        if (can_confirm || pending.empty_confirmation_pending)
                            && pending.next_empty_check.is_none_or(|next| next <= now)
                            && pending.tools.has_pending_external()
                        {
                            pending.next_empty_check = Some(now + Duration::from_secs(15));
                            let outcome = tokio::select! {
                                _ = stopping.cancelled() => Err(Error::DeliveryUncertain),
                                result = tokio::time::timeout_at(
                                    pending.expires_at,
                                    state.try_reuse_setup(&pending.operation, pending.tools.as_ref(), !can_confirm),
                                ) => result.unwrap_or(Err(Error::DeliveryUncertain)),
                            };
                            // A negative retry is not evidence that an older
                            // confirmation cannot still commit during this generation.
                            pending.empty_confirmation_pending |= outcome.is_err();
                            if let Ok(Some(ready)) = outcome {
                                if let Some(waiter) = deferred.remove(0).waiter {
                                    let _ = waiter.send(Ok(ready));
                                }
                                continue;
                            }
                        }
                        let now = tokio::time::Instant::now();
                        if state.refresh_safe() && deferred[0].may_apply(now) {
                            let pending = deferred.remove(0);
                            let outcome = state.setup(pending.operation, pending.authentication, pending.tools, pending.expires_at).await;
                            if let Some(waiter) = pending.waiter {
                                let _ = waiter.send(outcome);
                            }
                        }
                        continue;
                    },
                    command = next_native_command(&mut receiver, &mut ready_commands) => {
                        match command { Some(command) => command, None => break }
                    },
                };
                match command {
                    Command::Preparation(result) => {
                        let observation = state.live.as_ref().map(|live| live.preparation.clone());
                        let _ = result.send(observation);
                    }
                    Command::AuthenticationBinding(result) => {
                        let _ = result.send(state.current_authentication());
                    }
                    Command::PublishAuthentication {
                        expected,
                        update,
                        checker,
                        _permit,
                        result,
                    } => {
                        let outcome = tokio::select! {
                            _=stopping.cancelled()=>Err(Error::DeliveryUncertain),
                            result=state.publish_authentication(expected,update,checker)=>result,
                        };
                        let _ = result.send(outcome);
                    }
                    Command::StopOperation(id, target, result) => {
                        let _ = result.send(state.stop_operation(&id, &target));
                    }
                    Command::Setup(operation, expires_at, authentication, tools, result) => {
                        discard_withdrawn_setups(&mut deferred);
                        expire_deferred_setups(
                            &mut deferred,
                            &mut state.setups,
                            tokio::time::Instant::now(),
                        );
                        if !setup_route_open(tools.as_ref()) {
                            let _ = result.send(Err(Error::DeliveryUncertain));
                            continue;
                        }
                        match state.setups.recover(&operation) {
                            Ok(Some(known)) => {
                                let _ = result.send(Ok(known));
                                continue;
                            }
                            Err(error) => {
                                let _ = result.send(Err(error));
                                continue;
                            }
                            Ok(None) => {}
                        }
                        if let Some(pending) = deferred.iter_mut().find(|pending| {
                            pending.operation.operation_id == operation.operation_id
                        }) {
                            if pending.operation != operation {
                                let _ = result.send(Err(Error::OperationConflict));
                            } else if pending
                                .waiter
                                .as_ref()
                                .is_none_or(oneshot::Sender::is_closed)
                            {
                                pending.waiter = Some(result);
                            } else {
                                let _ = result.send(Ok(NativeSetupObservation::PossibleForwarding));
                            }
                            continue;
                        }
                        if expires_at <= tokio::time::Instant::now() {
                            let _ = result.send(state.setups.expire_unstarted(&operation));
                            continue;
                        }
                        if state.requires_idle_application(&operation, tools.as_ref())
                            && !state.refresh_safe()
                        {
                            if deferred.len() >= 32 {
                                let _ = result.send(Err(Error::NotAdmitted));
                            } else {
                                deferred.push(DeferredSetup {
                                    operation,
                                    authentication,
                                    tools,
                                    waiter: Some(result),
                                    expires_at,
                                    next_empty_check: None,
                                    empty_confirmation_pending: false,
                                });
                            }
                            continue;
                        }
                        let outcome = tokio::select! {
                            _=stopping.cancelled()=>Err(Error::DeliveryUncertain),
                            outcome=state.setup(operation,authentication,tools,expires_at)=>outcome,
                        };
                        let _ = result.send(outcome);
                    }
                    Command::SetupObservation(request, result) => {
                        discard_withdrawn_setups(&mut deferred);
                        expire_deferred_setups(
                            &mut deferred,
                            &mut state.setups,
                            tokio::time::Instant::now(),
                        );
                        let observed = if let Some(pending) = deferred
                            .iter()
                            .find(|pending| pending.operation.operation_id == request.operation_id)
                        {
                            pending.operation.check_request(&request).map(|()| {
                                NativeSetupRecovery {
                                    outcome: NativeSetupObservation::PossibleForwarding,
                                    connection_id: None,
                                    external_tools_applied: false,
                                }
                            })
                        } else {
                            state.setups.observe(&request)
                        };
                        let _ = result.send(observed);
                    }
                    Command::Prompt(operation, expected, models, mode, _permit, result) => {
                        if let Some(expected) = expected.as_ref() {
                            match state.current_authentication() {
                                Ok(Some(current))
                                    if authentication::same_application(&current, expected) => {}
                                Ok(_) => {
                                    let _ = result.send(Err(Error::NotAdmitted));
                                    continue;
                                }
                                Err(error) => {
                                    let _ = result.send(Err(error));
                                    continue;
                                }
                            }
                        }
                        let outcome = tokio::select! {
                            _=stopping.cancelled()=>Err(Error::DeliveryUncertain),
                            outcome=state.input(operation,expected.is_some(),models.as_ref(),mode)=>outcome,
                        };
                        let _ = result.send(outcome);
                    }
                    Command::IndependentPrompt(prompt, result) => {
                        let outcome = tokio::select! {
                            _ = stopping.cancelled() => Err(Error::DeliveryUncertain),
                            outcome = tokio::time::timeout_at(prompt.deadline, state.publish_independent(&prompt)) => {
                                outcome.unwrap_or(Err(Error::DeliveryUncertain))
                            }
                        };
                        let _ = result.send(outcome);
                    }
                    Command::TaskJudge(owner, result) => {
                        let prepared = state
                            .live
                            .as_ref()
                            .filter(|live| {
                                !state.blocked
                                    && !live.protocol.is_finished()
                                    && authentication::same_application(
                                        &live._authentication,
                                        &owner,
                                    )
                            })
                            .ok_or(Error::NotAdmitted)
                            .and_then(|live| TaskJudge::for_live(live, state.storage.temporary()));
                        let _ = result.send(prepared);
                    }
                    Command::PrepareWorker(owner, result) => {
                        let prepared = state
                            .live
                            .as_ref()
                            .zip(state.scope.as_ref())
                            .filter(|(live, _)| {
                                !state.blocked
                                    && !live.protocol.is_finished()
                                    && authentication::same_application(
                                        &live._authentication,
                                        &owner,
                                    )
                            })
                            .ok_or(Error::NotAdmitted)
                            .and_then(|(live, scope)| {
                                NativeWorkerPreparation::for_live(live, &state.storage, scope)
                            });
                        let _ = result.send(prepared);
                    }
                    Command::Task(operation, models, _permit, result) => {
                        let outcome = tokio::select! {
                            _=stopping.cancelled()=>Err(Error::DeliveryUncertain),
                            outcome=state.dispatch_task(operation,&models)=>outcome,
                        };
                        let _ = result.send(outcome);
                    }
                    Command::PrivateNotice {
                        operation,
                        route,
                        permit,
                        result,
                    } => {
                        let ready = state.present_private_notice(operation, &route, permit);
                        let _ = result.send(ready);
                    }
                    Command::Continuation(ending, text, operation, models, _permit, result) => {
                        let outcome = tokio::select! {
                            _=stopping.cancelled()=>Err(Error::DeliveryUncertain),
                            outcome=state.continue_after_ending(ending,text,operation,&models)=>outcome,
                        };
                        let _ = result.send(outcome);
                    }
                    Command::Stop(target, result) => {
                        let _ = result.send(state.stop(&target));
                    }
                    Command::Voice(operation) => operation.apply(&state),
                    Command::WatchCaptions {
                        target,
                        owner,
                        session,
                        result,
                    } => {
                        let layer = state
                            .live
                            .as_ref()
                            .filter(|l| {
                                !state.blocked
                                    && !l.protocol.is_finished()
                                    && l._authentication == owner
                            })
                            .and_then(|l| l.session.as_ref());
                        let _ = result.send(match layer {
                            Some(Session::AppServer(thread)) => {
                                thread.watch_captions(&target, session)
                            }
                            _ => Err(Error::NotAdmitted),
                        });
                    }
                    Command::Observe(result) => {
                        let _ = result.send(state.observe());
                    }
                    Command::NormalEnding(result) => {
                        let _ = result.send(state.normal_ending());
                    }
                    Command::PendingEnding(result) => {
                        let _ = result.send(
                            state
                                .live
                                .as_ref()
                                .filter(|live| !state.blocked && !live.protocol.is_finished())
                                .map_or(Ok(None), |live| live.observations.pending_ending()),
                        );
                    }
                    Command::DecideEnding(ending, result) => {
                        let _ = result.send(
                            state
                                .live
                                .as_ref()
                                .map_or(Ok(()), |live| live.observations.decide_ending(&ending)),
                        );
                    }
                    Command::CapturedSource(result) => {
                        let outcome = state.captured_source().await;
                        let _ = result.send(outcome);
                    }
                    Command::InputObservation { id, target, result } => {
                        let _ = result.send(state.inputs.observe(&id, &target));
                    }
                    Command::Requests(result) => {
                        let mut visible = Vec::new();
                        if let Some(live) = &state.live
                            && !state.blocked
                            && !live.protocol.is_finished()
                        {
                            if let Some(Session::AppServer(thread)) = &live.session {
                                let _ = result.send(thread.pending().unwrap_or_default());
                                continue;
                            }
                            let mut pending = live.requests.lock().await;
                            pending.retain(|_, (_, r)| !r.cancelled());
                            for (id, (occurrence, r)) in pending.iter() {
                                visible.push(match r {
                                    Pending::Permission(request, _) => {
                                        InteractiveRequest::Permission {
                                            id: id.clone(),
                                            occurrence: occurrence.clone(),
                                            request: request.clone(),
                                        }
                                    }
                                    Pending::Form(request, _) => InteractiveRequest::Form {
                                        id: id.clone(),
                                        occurrence: occurrence.clone(),
                                        request: request.clone(),
                                    },
                                });
                            }
                        }
                        let _ = result.send(visible);
                    }
                    Command::Reported(reported, result) => {
                        let _ = result.send(state.release_reported(reported));
                    }
                    Command::Answer(operation, _permit, result) => {
                        let _ = result.send(state.answer(operation).await);
                    }
                    Command::Respond(response, exact, result) => {
                        let cancels_expired_turn = exact.is_some()
                            && matches!(
                                &response,
                                InteractiveResponse::Permission { response, .. }
                                if matches!(response.outcome, schema::RequestPermissionOutcome::Cancelled(_))
                            );
                        let _ = result.send(
                            state
                                .respond_to(response, exact.as_ref(), cancels_expired_turn)
                                .await,
                        );
                    }
                }
            }
            receiver.close();
            let outcome = state.retire_with_ingress_drain(true).await;
            match (outcome, state.finish_expired_setup_cleanup().await) {
                (Ok((proof, ingress_drained)), Ok(())) => {
                    retired.send_replace(Some((proof, ingress_drained)));
                    Ok(proof)
                }
                (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
                (Err(primary), Err(cleanup)) => Err(Error::StartAndRetirement {
                    primary: Box::new(primary),
                    cleanup: Box::new(cleanup),
                }),
            }
        });
        Ok(Self {
            sender,
            task,
            shutdown,
            retirement,
            payload_budget: Arc::new(Semaphore::new(32 * 1024 * 1024)),
        })
    }
    pub fn handle(&self) -> NativeHandle {
        NativeHandle {
            sender: self.sender.clone(),
            payload_budget: self.payload_budget.clone(),
        }
    }
    pub fn shutdown_witness(&self) -> NativeShutdown {
        NativeShutdown {
            stop: self.shutdown.clone(),
            retirement: self.retirement.clone(),
        }
    }
    pub async fn preparation(&self) -> Result<Option<crate::NativePreparationObservation>, Error> {
        self.handle().preparation().await
    }
    pub async fn prompt(
        &self,
        operation: NativeInputOperation,
    ) -> Result<NativePromptAcceptance, Error> {
        self.handle().prompt(operation).await
    }
    pub async fn stop_work(&self, target: NativeWorkTarget) -> Result<(), Error> {
        self.handle().stop_work(target).await
    }
    pub fn capture_reader(&self) -> NativeCaptureReader {
        self.handle().capture_reader()
    }
    pub async fn observe(&self) -> Result<NativeObservation, Error> {
        self.handle().observe().await
    }
    pub async fn normal_ending(&self) -> Result<Option<NativeNormalEnding>, Error> {
        self.handle().normal_ending().await
    }
    pub async fn input_observation(
        &self,
        id: String,
        target: NativeTextTarget,
    ) -> Result<NativeInputObservation, Error> {
        self.handle().input_observation(id, target).await
    }
    pub async fn pending_requests(&self) -> Result<Vec<InteractiveRequest>, Error> {
        self.handle().pending_requests().await
    }
    pub async fn respond(&self, response: InteractiveResponse) -> Result<(), Error> {
        self.handle().respond(response).await
    }
    pub async fn finish(self) -> Result<Retirement, Error> {
        self.shutdown.cancel();
        self.task.await.map_err(|_| Error::RetirementUnknown)?
    }
}
impl NativeHandle {
    /// Arm a volatile listener before native call start. This operation cannot
    /// open media, replay history, authorize a Chat receipt or submit work.
    /// Dropping the receiver withdraws the listener; disconnection invalidates
    /// the provisional view. The execution owner must admit the call separately.
    pub async fn watch_call_captions(
        &self,
        target: NativeTextTarget,
        owner: NativeAuthenticationBinding,
        session: String,
    ) -> Result<tokio::sync::watch::Receiver<crate::CaptionWindow>, Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::WatchCaptions {
                target,
                owner,
                session,
                result,
            })
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }

    /// Read the physically started combination without preparing or refreshing it.
    pub async fn preparation(&self) -> Result<Option<crate::NativePreparationObservation>, Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::Preparation(result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)
    }
    /// Acknowledges native prompt acceptance only, never completion or consumption.
    pub async fn prompt(
        &self,
        operation: NativeInputOperation,
    ) -> Result<NativePromptAcceptance, Error> {
        self.submit_input(operation, None, None, InputMode::Ordinary)
            .await
    }
    /// Bind dispatch to the launch whose tool publication fence was installed.
    pub async fn prompt_for_owner(
        &self,
        operation: NativeInputOperation,
        owner: NativeAuthenticationBinding,
        models: NativeModelDispatch,
    ) -> Result<NativePromptAcceptance, Error> {
        self.submit_input(operation, Some(owner), Some(models), InputMode::Ordinary)
            .await
    }
    /// The native actor releases its publication lane before the SDK wait.
    /// The journal owns verified insertions independently of this waiter.
    pub async fn prompt_independently(
        &self,
        operation: NativeInputOperation,
        publication: crate::InputPublication,
        owner: NativeAuthenticationBinding,
        models: NativeModelDispatch,
        expires_at: tokio::time::Instant,
    ) -> Result<NativePromptAcceptance, Error> {
        operation.validate()?;
        let deadline = expires_at.min(tokio::time::Instant::now() + Duration::from_secs(10));
        if deadline <= tokio::time::Instant::now() {
            return Err(Error::NotAdmitted);
        }
        let bytes = u32::try_from(operation.text.as_str().len()).map_err(|_| Error::NotAdmitted)?;
        let payload = self
            .payload_budget
            .clone()
            .try_acquire_many_owned(bytes)
            .map_err(|_| Error::NotAdmitted)?;
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::IndependentPrompt(
                IndependentPrompt {
                    operation,
                    publication,
                    owner,
                    models,
                    deadline,
                    _payload: payload,
                },
                result,
            ))
            .map_err(|_| Error::NotAdmitted)?;
        tokio::time::timeout_at(deadline, async {
            let pending = rx.await.map_err(|_| Error::Process)??;
            pending.await
        })
        .await
        .unwrap_or(Err(Error::DeliveryUncertain))
    }
    /// A restart may only start a fresh turn. Never steer a concurrent input.
    pub async fn resume_interrupted_work(
        &self,
        operation: NativeInputOperation,
        owner: NativeAuthenticationBinding,
        models: NativeModelDispatch,
    ) -> Result<NativePromptAcceptance, Error> {
        self.submit_input(operation, Some(owner), Some(models), InputMode::Restart)
            .await
    }

    /// Attachments require the Codex App Server's attributed input event.
    pub async fn prompt_attachment_for_owner(
        &self,
        operation: NativeInputOperation,
        owner: NativeAuthenticationBinding,
        models: NativeModelDispatch,
    ) -> Result<NativePromptAcceptance, Error> {
        self.submit_input(operation, Some(owner), Some(models), InputMode::Attachment)
            .await
    }
    pub async fn task_judge(&self, owner: NativeAuthenticationBinding) -> Result<TaskJudge, Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::TaskJudge(owner, result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }

    pub async fn prepare_worker(
        &self,
        owner: NativeAuthenticationBinding,
    ) -> Result<NativeWorkerPreparation, Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::PrepareWorker(owner, result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }

    pub async fn dispatch_task(
        &self,
        operation: NativeTaskOperation,
        models: NativeModelDispatch,
    ) -> Result<(), Error> {
        operation.input.validate()?;
        let size =
            u32::try_from(operation.input.text.as_str().len()).map_err(|_| Error::NotAdmitted)?;
        let permit = self
            .payload_budget
            .clone()
            .try_acquire_many_owned(size)
            .map_err(|_| Error::NotAdmitted)?;
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::Task(operation, models, permit, result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::DeliveryUncertain)?
    }

    pub async fn present_private_notice(
        &self,
        operation: NativePrivateNotice,
        route: ContinuationRoute,
    ) -> Result<(), Error> {
        let size = u32::try_from(operation.text.as_str().len()).map_err(|_| Error::NotAdmitted)?;
        let permit = self
            .payload_budget
            .clone()
            .try_acquire_many_owned(size)
            .map_err(|_| Error::NotAdmitted)?;
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::PrivateNotice {
                operation,
                route,
                permit,
                result,
            })
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::DeliveryUncertain)??.await
    }

    /// Consume a caller-authorized continuation at its exact live ending. A
    /// lost acceptance response cannot make that ending usable again.
    pub async fn continue_after_ending(
        &self,
        ending: NativeNormalEnding,
        text: ConversationText,
        operation_id: String,
        models: NativeModelDispatch,
    ) -> Result<NativePromptAcceptance, Error> {
        let bytes = u32::try_from(text.as_str().len()).map_err(|_| Error::NotAdmitted)?;
        if text.as_str().len() > MAX_LINE {
            return Err(Error::NotAdmitted);
        }
        let permit = self
            .payload_budget
            .clone()
            .try_acquire_many_owned(bytes)
            .map_err(|_| Error::NotAdmitted)?;
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::Continuation(
                ending,
                text,
                operation_id,
                models,
                permit,
                result,
            ))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }
    async fn submit_input(
        &self,
        operation: NativeInputOperation,
        owner: Option<NativeAuthenticationBinding>,
        models: Option<NativeModelDispatch>,
        mode: InputMode,
    ) -> Result<NativePromptAcceptance, Error> {
        operation.validate()?;
        let bytes = u32::try_from(operation.text.as_str().len()).map_err(|_| Error::NotAdmitted)?;
        let permit = self
            .payload_budget
            .clone()
            .try_acquire_many_owned(bytes)
            .map_err(|_| Error::NotAdmitted)?;
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::Prompt(
                operation, owner, models, mode, permit, result,
            ))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }
    pub async fn stop_work(&self, target: NativeWorkTarget) -> Result<(), Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::Stop(target, result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }
    pub fn capture_reader(&self) -> NativeCaptureReader {
        NativeCaptureReader {
            sender: self.sender.clone(),
        }
    }
    pub async fn observe(&self) -> Result<NativeObservation, Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::Observe(result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }
    /// Read the latest qualified occurrence while its live owner is still current.
    pub async fn normal_ending(&self) -> Result<Option<NativeNormalEnding>, Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::NormalEnding(result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }
    /// A live ending awaiting its owner's decision, never reconstructed from capture.
    pub async fn pending_ending(&self) -> Result<Option<NativeNormalEnding>, Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::PendingEnding(result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }
    pub async fn decide_ending(&self, ending: NativeNormalEnding) -> Result<(), Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::DecideEnding(ending, result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }
    pub async fn input_observation(
        &self,
        id: String,
        target: NativeTextTarget,
    ) -> Result<NativeInputObservation, Error> {
        if id.is_empty() || id.len() > 128 || !id.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::NotAdmitted);
        }
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::InputObservation { id, target, result })
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }
    pub async fn pending_requests(&self) -> Result<Vec<InteractiveRequest>, Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::Requests(result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)
    }
    pub async fn respond(&self, response: InteractiveResponse) -> Result<(), Error> {
        self.send_response(response, None).await
    }
    pub async fn respond_to_expired_permission(
        &self,
        occurrence: chapchoo_domain::SourcePosition,
        response: InteractiveResponse,
    ) -> Result<(), Error> {
        self.send_response(response, Some(occurrence)).await
    }
    async fn send_response(
        &self,
        response: InteractiveResponse,
        occurrence: Option<chapchoo_domain::SourcePosition>,
    ) -> Result<(), Error> {
        let (result, rx) = oneshot::channel();
        self.sender
            .try_send(Command::Respond(response, occurrence, result))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::Process)?
    }
}
struct State {
    storage: NativeStorage,
    preparer: RuntimePreparation,
    live: Option<Live>,
    scope: Option<PhysicalRuntime>,
    blocked: bool,
    inputs: InputRegistry,
    retained_capture: Option<crate::CaptureLog>,
    setups: SetupRegistry,
    stops: StopRegistry,
    answers: AnswerRegistry,
    credential_write: Option<JoinHandle<Result<NativeCredentials, Error>>>,
    project_write: Option<JoinHandle<Result<(), Error>>>,
    preparing_tools: Option<JoinHandle<Result<crate::NativeToolProvision, Error>>>,
    pending_tools: Option<crate::NativeToolProvision>,
    expired_setup_cleanup: Option<JoinHandle<Result<(), Error>>>,
    cleanup_errors: Vec<Error>,
}

enum RuntimePreparation {
    Hosted(Preparer),
    #[cfg(target_os = "macos")]
    Mac {
        preparer: Arc<crate::MacCodexPreparer>,
        source: Box<dyn Fn() -> Result<HarnessSupply, Error> + Send + Sync>,
    },
}

enum PhysicalRuntime {
    Hosted,
    #[cfg(target_os = "macos")]
    Mac(macos_scope::MacScope),
}

enum RuntimeInstallation {
    Hosted(AppliedSupply),
    #[cfg(target_os = "macos")]
    Mac(crate::MacCodexInstallation),
}

impl RuntimeInstallation {
    fn executable(&self) -> &std::path::Path {
        match self {
            Self::Hosted(applied) => &applied.codex,
            #[cfg(target_os = "macos")]
            Self::Mac(applied) => applied.executable(),
        }
    }

    fn hosted(&self) -> Result<&AppliedSupply, Error> {
        match self {
            Self::Hosted(applied) => Ok(applied),
            #[cfg(target_os = "macos")]
            Self::Mac(_) => Err(Error::UnsupportedRuntime),
        }
    }

    fn observation(&self) -> crate::NativePreparationObservation {
        match self {
            Self::Hosted(applied) => crate::NativePreparationObservation {
                freshness: applied.freshness,
                versions: applied.versions.clone(),
                github_computer_revision: None,
            },
            #[cfg(target_os = "macos")]
            Self::Mac(applied) => crate::NativePreparationObservation {
                freshness: crate::Freshness::Current,
                versions: crate::NativeComponentVersions {
                    node: String::new(),
                    adapter: String::new(),
                    codex: applied.version().to_owned(),
                },
                github_computer_revision: None,
            },
        }
    }

    fn search_path(&self) -> Result<std::ffi::OsString, Error> {
        match self {
            Self::Hosted(applied) => explicit_path(&applied.node),
            #[cfg(target_os = "macos")]
            Self::Mac(applied) => Ok(applied.search_path().to_owned()),
        }
    }
}
struct DeferredSetup {
    operation: NativeSetupOperation,
    authentication: Arc<dyn NativeAuthenticationProvider>,
    tools: Arc<dyn crate::NativeToolsProvider>,
    waiter: Option<oneshot::Sender<Result<NativeSetupObservation, Error>>>,
    expires_at: tokio::time::Instant,
    next_empty_check: Option<tokio::time::Instant>,
    empty_confirmation_pending: bool,
}
fn setup_route_open(tools: &dyn crate::NativeToolsProvider) -> bool {
    tools.setup_route().is_none_or(ContinuationRoute::is_open)
}
fn discard_withdrawn_setups(deferred: &mut Vec<DeferredSetup>) {
    deferred.retain_mut(|pending| {
        if setup_route_open(pending.tools.as_ref()) {
            return true;
        }
        // This unstarted local attempt must not produce a terminal report on
        // the successor route. The exact server operation is still pending.
        if let Some(waiter) = pending.waiter.take() {
            let _ = waiter.send(Err(Error::DeliveryUncertain));
        }
        false
    });
}
fn expire_deferred_setups(
    deferred: &mut Vec<DeferredSetup>,
    setups: &mut SetupRegistry,
    now: tokio::time::Instant,
) {
    deferred.retain_mut(|pending| {
        if now < pending.expires_at {
            return true;
        }
        let outcome = setups.expire_unstarted(&pending.operation);
        if let Some(waiter) = pending.waiter.take() {
            let _ = waiter.send(outcome);
        }
        false
    });
}
impl DeferredSetup {
    fn may_apply(&self, now: tokio::time::Instant) -> bool {
        now < self.expires_at && !self.empty_confirmation_pending
    }
}
#[derive(Clone, Copy)]
enum Transport {
    CodexAppServer,
    // Retained for an ACP harness composition; it is not a Codex supply.
    #[allow(dead_code)]
    Acp,
}
impl Transport {
    fn for_supply(supply: &HarnessSupply) -> Self {
        match supply {
            HarnessSupply::Managed | HarnessSupply::Existing(_) => Self::CodexAppServer,
        }
    }
}
enum PendingSession {
    Acp(oneshot::Receiver<Result<agent_client_protocol::v2::ActiveSession<Agent>, Error>>),
    AppServer(app_server::Connection, NativeCredentials),
}
struct Live {
    child: Child,
    protocol: JoinHandle<Result<(), Error>>,
    stderr: JoinHandle<Result<(), std::io::Error>>,
    done: CancellationToken,
    ended: CancellationToken,
    restore: Option<goal_restore::Listener>,
    _github: Option<github_computer::Listener>,
    session: Option<Session>,
    requests: Requests,
    _installation: RuntimeInstallation,
    preparation: crate::NativePreparationObservation,
    requested_supply: HarnessSupply,
    applied_supply: HarnessSupply,
    launch: Arc<tempfile::TempDir>,
    task_guidance: Option<TaskGuidance>,
    task_skill: Option<Arc<task_guidance::ManagedSkill>>,
    capture: crate::CaptureLog,
    observations: Arc<Observations>,
    _authentication: NativeAuthenticationBinding,
    api_key_source: Option<[u8; 24]>,
    tools: Option<crate::NativeToolProvision>,
    setup_connection_id: Option<String>,
    instructions: chapchoo_domain::ProjectInstructions,
    tool_catalog: Vec<u8>,
    github_profile: crate::NativeGitHubProfile,
}
struct StartConfiguration<'a> {
    expires_at: tokio::time::Instant,
    scope: &'a crate::NativeToolScope,
    instructions: &'a chapchoo_domain::ProjectInstructions,
    tool_catalog: &'a [u8],
    github_profile: &'a crate::NativeGitHubProfile,
    empty_scope: bool,
}
impl State {
    fn retain_expired_setup_cleanup(
        &mut self,
        cleanup: impl std::future::Future<Output = Result<(), Error>> + Send + 'static,
    ) {
        self.expired_setup_cleanup = Some(tokio::spawn(cleanup));
    }

    async fn finish_expired_setup_cleanup(&mut self) -> Result<(), Error> {
        let Some(cleanup) = self.expired_setup_cleanup.as_mut() else {
            return Ok(());
        };
        let result = cleanup.await;
        self.expired_setup_cleanup = None;
        result.map_err(|_| Error::RetirementUnknown)?
    }

    async fn provision_for_start(
        &mut self,
        provider: Arc<dyn crate::NativeToolsProvider>,
        binding: NativeAuthenticationBinding,
        expires_at: tokio::time::Instant,
    ) -> Result<(), Error> {
        self.preparing_tools = Some(tokio::spawn(async move {
            provider
                .provide(&binding)
                .await
                .map_err(Error::ToolsProvision)
        }));
        let provisioning = self.preparing_tools.as_mut().ok_or(Error::Process)?;
        self.pending_tools = match tokio::time::timeout_at(expires_at, provisioning).await {
            Ok(result) => {
                self.preparing_tools = None;
                Some(result.map_err(|_| Error::Process)??)
            }
            Err(_) => {
                let provisioning = self.preparing_tools.take().ok_or(Error::Process)?;
                self.retain_expired_setup_cleanup(async move {
                    let mut provision = provisioning.await.map_err(|_| Error::Process)??;
                    provision.close();
                    provision.finish().await.map_err(Error::ToolsCleanup)
                });
                return Err(Error::NotAdmitted);
            }
        };
        Ok(())
    }

    async fn captured_source(&mut self) -> Result<Option<crate::CaptureLog>, Error> {
        if let Some(capture) = &self.retained_capture {
            return Ok(Some(capture.clone()));
        }
        let storage = self.storage.clone();
        // The actor owns this finite blocking read beyond the caller's waiter.
        // A missing first copy is absence; an existing corrupt copy is an error.
        let source = tokio::task::spawn_blocking(move || {
            match fs::symlink_metadata(storage.capture_root().join("current")) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(_) => Err(Error::CaptureUnavailable),
                Ok(_) => crate::CaptureLog::open(&storage).map(Some),
            }
        })
        .await
        .map_err(|_| Error::Process)??;
        self.retained_capture = source;
        Ok(self.retained_capture.clone())
    }
    async fn input(
        &mut self,
        operation: NativeInputOperation,
        managed: bool,
        models: Option<&NativeModelDispatch>,
        mode: InputMode,
    ) -> Result<NativePromptAcceptance, Error> {
        if let Some(previous) = self.inputs.recover(&operation)? {
            if mode != InputMode::Ordinary {
                return Err(Error::NotAdmitted);
            }
            return Ok(previous);
        }
        let live = self.live.as_ref().ok_or(Error::NotAdmitted)?;
        let session = live.session.as_ref().ok_or(Error::NotAdmitted)?;
        if self.blocked
            || live.protocol.is_finished()
            || session.is_closed()
            || (mode != InputMode::Ordinary && !matches!(session, Session::AppServer(_)))
            || live.capture.snapshot()? != operation.target.snapshot
            || session.id() != operation.target.native_session.as_str()
        {
            return Err(Error::NotAdmitted);
        }
        if let Some(previous) = self.inputs.begin(&operation)? {
            return Ok(previous);
        }
        let outcome = match tokio::time::timeout(Duration::from_secs(10), async {
            if mode == InputMode::Restart {
                if live.observations.current()?.foreground != NativeForeground::Idle {
                    return Err(Error::NotAdmitted);
                }
            } else if let Some(accepted) = session
                .steer(&operation.text, models.map(|model| &model.route))
                .await?
            {
                return Ok(accepted);
            }
            model_selection::prompt(
                live,
                model_selection::PromptKind::Ordinary { managed },
                &operation.operation_id,
                &operation.text,
                models,
            )
            .await
        })
        .await
        {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(Error::EndingDecisionPending)) => {
                self.inputs.discard_unconsumed(&operation.operation_id)?;
                return Err(Error::EndingDecisionPending);
            }
            _ => return Err(Error::DeliveryUncertain),
        };
        self.inputs
            .completed(&operation.operation_id, outcome.clone())?;
        Ok(outcome)
    }

    async fn publish_independent(
        &self,
        prompt: &IndependentPrompt,
    ) -> Result<crate::NativeAuthenticationFuture<'static, NativePromptAcceptance>, Error> {
        let IndependentPrompt {
            operation,
            publication,
            owner,
            models,
            deadline,
            ..
        } = prompt;
        let live = self.live.as_ref().ok_or(Error::NotAdmitted)?;
        let session = live.session.as_ref().ok_or(Error::NotAdmitted)?;
        if self.blocked
            || *deadline <= tokio::time::Instant::now()
            || live.protocol.is_finished()
            || session.is_closed()
            || !authentication::same_application(&live._authentication, owner)
            || owner.agent_id != publication.agent_id
            || owner.conversation_id != publication.conversation_id
            || owner.execution_id != publication.execution_id
            || operation.operation_id != publication.operation_id
            || live.capture.snapshot()? != operation.target.snapshot
            || session.id() != operation.target.native_session.as_str()
        {
            return Err(Error::NotAdmitted);
        }
        if let Some(pending) =
            session.steer_verified(&operation.text, &models.route, (publication, *deadline))?
        {
            return Ok(Box::pin(async move {
                Ok(NativePromptAcceptance::Inserted {
                    native_message_id: pending.await?,
                })
            }));
        }
        let pending = model_selection::enqueue_prompt(
            live,
            model_selection::PromptKind::Ordinary { managed: true },
            &operation.operation_id,
            &operation.text,
            Some(models),
            None,
            Some((publication, *deadline)),
        )
        .await?;
        Ok(Box::pin(pending))
    }
    fn present_private_notice(
        &self,
        operation: NativePrivateNotice,
        route: &ContinuationRoute,
        permit: OwnedSemaphorePermit,
    ) -> Result<PrivateNoticeReceipt, Error> {
        let live = self.live.as_ref().ok_or(Error::NotAdmitted)?;
        if self.blocked
            || live.protocol.is_finished()
            || !authentication::same_application(&live._authentication, &operation.owner)
        {
            return Err(Error::NotAdmitted);
        }
        let Some(Session::AppServer(thread)) = &live.session else {
            return Err(Error::NotAdmitted);
        };
        let pending = route.publish(|| {
            thread.present_private_notice(&operation.target, &operation.marker, &operation.text)
        })?;
        Ok(Box::pin(async move {
            let _permit = permit;
            pending.await
        }))
    }

    async fn dispatch_task(
        &mut self,
        operation: NativeTaskOperation,
        models: &NativeModelDispatch,
    ) -> Result<(), Error> {
        let NativeTaskOperation {
            input,
            owner,
            expected_turn,
        } = operation;
        let live = self.live.as_mut().ok_or(Error::NotAdmitted)?;
        if self.blocked
            || live.protocol.is_finished()
            || !authentication::same_application(&live._authentication, &owner)
            || live.capture.snapshot()? != input.target.snapshot
            || !input
                .operation_id
                .starts_with(chapchoo_domain::AGENT_TASK_INSERTION_PREFIX)
        {
            return Err(Error::NotAdmitted);
        }
        task_guidance::apply(live)
            .await
            .map_err(|error| match error {
                Error::NotAdmitted => Error::NotAdmitted,
                _ => Error::TaskGuidanceUnavailable,
            })?;
        let skill = live
            .task_skill
            .as_ref()
            .ok_or(Error::TaskGuidanceUnavailable)?;
        let Some(Session::AppServer(thread)) = &live.session else {
            return Err(Error::NotAdmitted);
        };
        if thread.id() != input.target.native_session.as_str() || thread.is_closed() {
            return Err(Error::NotAdmitted);
        }
        tokio::time::timeout(Duration::from_secs(3), thread.discover_task_skill(skill))
            .await
            .map_err(|_| Error::TaskGuidanceUnavailable)?
            .map_err(|_| Error::TaskGuidanceUnavailable)?;
        let path = skill.path();
        let task = task_guidance::TaskInput {
            operation: &input.operation_id,
            skill: &path,
        };
        let id = input
            .operation_id
            .strip_prefix(chapchoo_domain::AGENT_TASK_INSERTION_PREFIX)
            .ok_or(Error::NotAdmitted)?;
        let check = NativeModelStart {
            conversation_id: owner.conversation_id,
            launch_operation_id: owner.operation_id,
            operation_id: id.to_owned(),
            target: input.target.clone(),
        };
        models.authority.check_task(&check).await?;
        if let Some(turn) = expected_turn {
            let receipt = models
                .route
                .publish(|| thread.steer_task(&input.text, &turn, task))?;
            return tokio::time::timeout(Duration::from_secs(10), receipt)
                .await
                .map_err(|_| Error::DeliveryUncertain)?
                .map(|_| ());
        }
        tokio::time::timeout(
            Duration::from_secs(10),
            model_selection::prompt_with_task(
                live,
                model_selection::PromptKind::Ordinary { managed: true },
                id,
                &input.text,
                Some(models),
                Some(task),
            ),
        )
        .await
        .map_err(|_| Error::DeliveryUncertain)?
        .map(|_| ())
    }

    async fn continue_after_ending(
        &mut self,
        ending: NativeNormalEnding,
        text: ConversationText,
        operation_id: String,
        models: &NativeModelDispatch,
    ) -> Result<NativePromptAcceptance, Error> {
        let live = self.live.as_ref().ok_or(Error::NotAdmitted)?;
        let session = live.session.as_ref().ok_or(Error::NotAdmitted)?;
        if self.blocked || live.protocol.is_finished() || session.is_closed() {
            return Err(Error::NotAdmitted);
        }
        tokio::time::timeout(
            Duration::from_secs(10),
            model_selection::prompt(
                live,
                model_selection::PromptKind::Continuation(&ending),
                &operation_id,
                &text,
                Some(models),
            ),
        )
        .await
        .map_err(|_| Error::DeliveryUncertain)?
    }
    fn observe(&self) -> Result<NativeObservation, Error> {
        let live = self.live.as_ref().ok_or(Error::NotAdmitted)?;
        if live.protocol.is_finished() || self.blocked {
            return Err(Error::Protocol);
        }
        let mut observed = live.observations.current()?;
        observed.preparation = Some(live.preparation.clone());
        observed.authentication_id = Some(live._authentication.authentication_id.clone());
        observed.applied_supply = Some(live.applied_supply.clone());
        observed.model = Some(model_selection::observe(live)?);
        Ok(observed)
    }
    fn stop(&self, target: &NativeWorkTarget) -> Result<(), Error> {
        let live = self.live.as_ref().ok_or(Error::NotAdmitted)?;
        if self.blocked || live.protocol.is_finished() {
            return Err(Error::NotAdmitted);
        }
        live.observations.publish_stop(target, || {
            live.session
                .as_ref()
                .ok_or(Error::NotAdmitted)?
                .stop(target)
        })
    }
    fn normal_ending(&self) -> Result<Option<NativeNormalEnding>, Error> {
        let live = self.live.as_ref().ok_or(Error::NotAdmitted)?;
        if self.blocked || live.protocol.is_finished() {
            return Err(Error::NotAdmitted);
        }
        live.observations.normal_ending()
    }
    async fn start(
        &mut self,
        supply: HarnessSupply,
        context: NativeContext,
        source: crate::CaptureLog,
        authentication: Arc<dyn NativeAuthenticationProvider>,
        tools: Arc<dyn crate::NativeToolsProvider>,
        config: StartConfiguration<'_>,
    ) -> Result<NativeConversationId, Error> {
        if config.expires_at <= tokio::time::Instant::now() {
            return Err(Error::NotAdmitted);
        }
        if self.blocked {
            return Err(Error::RetirementUnknown);
        }
        check_source(&context, &source, &self.storage)?;
        if let Some(retained) = &self.retained_capture
            && retained.snapshot()? != source.snapshot()?
        {
            return Err(Error::CaptureConflict);
        }
        self.retained_capture = Some(source.clone());
        if let Some(live) = &mut self.live {
            if !config.scope.matches(&live._authentication) {
                return Err(Error::OperationConflict);
            }
            if live.capture.snapshot()? != source.snapshot()? {
                return Err(Error::CaptureConflict);
            }
            if live.protocol.is_finished()
                || live.child.try_wait().map_err(|_| Error::Process)?.is_some()
            {
                return Err(Error::Protocol);
            }
            match &context {
                NativeContext::Resume {
                    session,
                    replay: CaptureReplay::AlreadyCaptured,
                } if live
                    .session
                    .as_ref()
                    .is_some_and(|live| live.id() == session.as_str()) => {}
                _ => return Err(Error::NotAdmitted),
            }
            let native_session = NativeConversationId::parse(
                live.session
                    .as_ref()
                    .ok_or(Error::Protocol)?
                    .id()
                    .to_owned(),
            )
            .map_err(|_| Error::Protocol)?;
            if let Some(provision) = &mut live.tools {
                provision.bind_external(
                    NativeTextTarget {
                        snapshot: source.snapshot()?,
                        native_session: native_session.clone(),
                    },
                    tools.external_preparation(),
                );
            }
            if let Some(material) = tools.task_guidance() {
                live.task_guidance = Some(material.clone());
                task_guidance::apply_during_setup(live, config.expires_at).await;
            }
            if config.expires_at <= tokio::time::Instant::now() {
                return Err(Error::NotAdmitted);
            }
            live.setup_connection_id = tools.setup_connection_id().map(str::to_owned);
            return Ok(native_session);
        }
        self.scope = Some(match &self.preparer {
            RuntimePreparation::Hosted(_) => {
                ScopeEvidence::verify(&self.storage)?;
                PhysicalRuntime::Hosted
            }
            #[cfg(target_os = "macos")]
            RuntimePreparation::Mac { .. } => PhysicalRuntime::Mac(macos_scope::MacScope::new()),
        });
        // Any partially started preparation is owned by this actor. Failure must
        // retire the namespace scope before another start can be attempted.
        self.blocked = true;
        let result = self
            .launch(supply, context, source, authentication, tools, config)
            .await;
        match result {
            Ok(id) => {
                self.blocked = false;
                Ok(id)
            }
            Err(error) => {
                if let Err(cleanup) = self.retire().await {
                    return Err(Error::StartAndRetirement {
                        primary: Box::new(error),
                        cleanup: Box::new(cleanup),
                    });
                }
                Err(error)
            }
        }
    }
    async fn launch(
        &mut self,
        supply: HarnessSupply,
        context: NativeContext,
        source: crate::CaptureLog,
        authentication: Arc<dyn NativeAuthenticationProvider>,
        tools: Arc<dyn crate::NativeToolsProvider>,
        config: StartConfiguration<'_>,
    ) -> Result<NativeConversationId, Error> {
        let expires_at = config.expires_at;
        let preparation = async {
            match &mut self.preparer {
                RuntimePreparation::Hosted(preparer) => Ok::<_, Error>((
                    RuntimeInstallation::Hosted(preparer.prepare(&supply).await?),
                    supply.clone(),
                    Transport::for_supply(&supply),
                )),
                #[cfg(target_os = "macos")]
                RuntimePreparation::Mac { preparer, source } => {
                    let selected = source()?;
                    Ok((
                        RuntimeInstallation::Mac(preparer.prepare(&self.storage, &selected).await?),
                        selected,
                        Transport::CodexAppServer,
                    ))
                }
            }
        };
        let (applied, effective_supply, transport) =
            tokio::time::timeout_at(expires_at, preparation)
                .await
                .map_err(|_| Error::NotAdmitted)??;
        let mut preparation = applied.observation();
        let admitted = tokio::time::timeout_at(
            expires_at,
            authentication.acquire(chapchoo_domain::LaunchCapture {
                snapshot: source.snapshot()?,
                through: source
                    .current_boundary()?
                    .and_then(|boundary| boundary.through),
            }),
        )
        .await
        .map_err(|_| Error::NotAdmitted)??;
        tokio::time::timeout_at(expires_at, authentication.check(&admitted.binding))
            .await
            .map_err(|_| Error::NotAdmitted)??;
        let binding = admitted.binding;
        if !config.scope.matches(&binding) {
            return Err(Error::Authentication);
        }
        self.provision_for_start(tools.clone(), binding.clone(), expires_at)
            .await?;
        // Only the qualified App Server path may expose external tools.
        // The stock ACP permission path remains unchanged for built-ins.
        if matches!(transport, Transport::CodexAppServer) {
            let provision = self.pending_tools.as_mut().ok_or(Error::Process)?;
            tokio::time::timeout_at(expires_at, provision.complete_optional())
                .await
                .map_err(|_| Error::NotAdmitted)?
                .map_err(Error::ToolsProvision)?;
        }
        let storage = self.storage.clone();
        let credentials = admitted.credentials;
        // State owns physical completion beyond cancellation of this launch.
        self.credential_write = Some(tokio::task::spawn_blocking(move || {
            if credentials.initial_api_key().is_some() {
                storage.clear_credentials()?;
            } else {
                storage.publish_credentials(&credentials)?;
            }
            Ok(credentials)
        }));
        let publication = self.credential_write.as_mut().ok_or(Error::Process)?;
        let credentials = match tokio::time::timeout_at(expires_at, publication).await {
            Ok(result) => {
                self.credential_write = None;
                result.map_err(|_| Error::Storage)??
            }
            Err(_) => {
                let publication = self.credential_write.take().ok_or(Error::Storage)?;
                self.retain_expired_setup_cleanup(async move {
                    publication.await.map_err(|_| Error::Storage)?.map(|_| ())
                });
                return Err(Error::NotAdmitted);
            }
        };
        let api_key_source = credentials.initial_api_key().map(|_| binding.source);
        tokio::time::timeout_at(expires_at, authentication.check(&binding))
            .await
            .map_err(|_| Error::NotAdmitted)??;
        let launch = tempfile::Builder::new()
            .prefix("launch-")
            .tempdir_in(self.storage.temporary())
            .map_err(|_| Error::Storage)?;
        let observations = Arc::new(Observations::default());
        if let NativeContext::Resume { session, .. } = &context {
            observations.bind(source.snapshot()?, session.clone(), config.empty_scope)?;
        }
        let restore = if let Ok(hosted) = applied.hosted()
            && let Some(read) = self
                .pending_tools
                .as_ref()
                .and_then(crate::NativeToolProvision::goal_restore)
        {
            let script = launch.path().join("goal-restore.cjs");
            // Restore is optional for an otherwise valid native turn.
            fs::write(script, include_str!("runtime/goal-restore.cjs"))
                .and_then(|()| {
                    goal_restore::Listener::start(launch.path(), observations.clone(), read)
                })
                .map(|listener| (listener, &hosted.node))
                .ok()
        } else {
            None
        };
        let mut command = match transport {
            Transport::CodexAppServer => {
                let mut command = self.storage.command(applied.executable())?;
                #[cfg(target_os = "macos")]
                if matches!(self.scope, Some(PhysicalRuntime::Mac(_))) {
                    command = macos_scope::command(&self.storage, applied.executable())?;
                }
                command.args(["-c", "cli_auth_credentials_store=\"file\"", "app-server"]);
                command
            }
            Transport::Acp => {
                let applied = applied.hosted()?;
                let executable =
                    serde_json::to_string(&applied.codex).map_err(|_| Error::Integrity)?;
                let marker = serde_json::to_string(&launch.path().join("native-launch-claimed"))
                    .map_err(|_| Error::Integrity)?;
                let wrapper = include_str!("runtime/launch.js")
                    .replace("__CHAPCHOO_EXECUTABLE__", &executable)
                    .replace("__CHAPCHOO_MARKER__", &marker);
                let entrypoint = launch.path().join("codex-launch.cjs");
                fs::write(&entrypoint, wrapper).map_err(|_| Error::Storage)?;
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&entrypoint, fs::Permissions::from_mode(0o700))
                    .map_err(|_| Error::Storage)?;
                let mut command = self.storage.command(&applied.node)?;
                let declarations = self
                    .pending_tools
                    .as_ref()
                    .ok_or(Error::NotAdmitted)?
                    .local_declarations();
                command
                    .arg(&applied.adapter)
                    .env("CODEX_PATH", entrypoint)
                    .env(
                        "CODEX_CONFIG",
                        native_tool_config(&declarations).to_string(),
                    );
                command
            }
        };
        let restore = if let Some((listener, node)) = restore {
            command
                .env("CHAPCHOO_GOAL_RESTORE_NODE", node)
                .env(
                    "CHAPCHOO_GOAL_RESTORE_SCRIPT",
                    launch.path().join("goal-restore.cjs"),
                )
                .env(
                    "CHAPCHOO_GOAL_RESTORE_SOCKET",
                    launch.path().join(goal_restore::SOCKET),
                );
            Some(listener)
        } else {
            None
        };
        let search_path = applied.search_path()?;
        let (github, search_path) = if let Some(access) = self
            .pending_tools
            .as_mut()
            .and_then(crate::NativeToolProvision::take_github_access)
        {
            github_computer::Listener::start(access, &mut command, launch.path(), search_path)
                .map_err(|_| Error::Storage)?
        } else {
            (None, search_path)
        };
        command
            .env("PATH", search_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if config.expires_at <= tokio::time::Instant::now() {
            return Err(Error::NotAdmitted);
        }
        let mut child = command.spawn().map_err(|_| match transport {
            Transport::CodexAppServer => Error::CodexSpawnFailed,
            Transport::Acp => Error::Process,
        })?;
        let github =
            github.filter(|listener| child.id().is_some_and(|pid| listener.bind(pid).is_ok()));
        #[cfg(target_os = "macos")]
        if let Some(PhysicalRuntime::Mac(scope)) = &mut self.scope {
            scope
                .track(child.id().ok_or(Error::Process)?, &self.storage, expires_at)
                .await?;
        }
        let stdin = child.stdin.take().ok_or(Error::Process)?;
        let stdout = child.stdout.take().ok_or(Error::Process)?;
        let mut stderr = child.stderr.take().ok_or(Error::Process)?;
        // Drain opaque diagnostics without logging credentials, prompts or bodies.
        let stderr = tokio::spawn(async move {
            tokio::io::copy(&mut stderr, &mut tokio::io::sink())
                .await
                .map(|_| ())
        });
        let requests: Requests = Arc::default();
        let done = CancellationToken::new();
        let ended = CancellationToken::new();
        let completion = ended.clone();
        let deadline = (tokio::time::Instant::now() + Duration::from_secs(30)).min(expires_at);
        let (pending, protocol) = match transport {
            Transport::CodexAppServer => {
                let (connection, driver) = app_server::Connection::connect(
                    stdout,
                    stdin,
                    done.clone(),
                    source.clone(),
                    observations.clone(),
                );
                #[cfg(target_os = "macos")]
                let connection = if matches!(self.scope, Some(PhysicalRuntime::Mac(_))) {
                    connection.using_native_permissions()
                } else {
                    connection
                };
                (
                    PendingSession::AppServer(connection, credentials),
                    tokio::spawn(async move {
                        let result = driver.await;
                        completion.cancel();
                        result
                    }),
                )
            }
            Transport::Acp => {
                let log = source.clone();
                let observed = observations.clone();
                let record: Recorder = Arc::new(move |line| observed.record_live(&log, line));
                let incoming = FramedRead::new(stdout, LinesCodec::new_with_max_length(MAX_LINE))
                    .map(move |line| {
                        let line = line.map_err(std::io::Error::other)?;
                        capture(&line, record.as_ref()).map_err(std::io::Error::other)?;
                        Ok::<_, std::io::Error>(line)
                    });
                let outgoing = SinkExt::<String>::sink_map_err(
                    FramedWrite::new(stdin, LinesCodec::new_with_max_length(MAX_LINE)),
                    std::io::Error::other,
                );
                let (ready, ready_rx) = oneshot::channel();
                let declarations = self
                    .pending_tools
                    .as_ref()
                    .ok_or(Error::NotAdmitted)?
                    .declarations();
                let driver = protocol::connect_authenticated(
                    Lines::new(outgoing, incoming),
                    requests.clone(),
                    observations.clone(),
                    ready,
                    done.clone(),
                    self.storage.workspace(),
                    (context.clone(), Some(credentials), declarations),
                );
                (
                    PendingSession::Acp(ready_rx),
                    tokio::spawn(async move {
                        let result = driver.await.map_err(|_| Error::Protocol);
                        completion.cancel();
                        result
                    }),
                )
            }
        };
        if github.is_some()
            && let crate::NativeGitHubProfile::Enabled(revision) = config.github_profile
        {
            preparation.github_computer_revision = Some(revision.clone());
        }
        self.live = Some(Live {
            child,
            protocol,
            stderr,
            done,
            ended,
            restore,
            _github: github,
            session: None,
            requests,
            _installation: applied,
            preparation,
            requested_supply: supply,
            applied_supply: effective_supply,
            launch: Arc::new(launch),
            task_guidance: tools.task_guidance().cloned(),
            task_skill: None,
            capture: source,
            observations,
            _authentication: binding,
            api_key_source,
            tools: self.pending_tools.take(),
            setup_connection_id: tools.setup_connection_id().map(str::to_owned),
            instructions: config.instructions.clone(),
            tool_catalog: config.tool_catalog.to_vec(),
            github_profile: config.github_profile.clone(),
        });
        let session = tokio::time::timeout_at(deadline, async {
            match pending {
                PendingSession::Acp(ready) => Ok(Session::from_acp(
                    ready.await.map_err(|_| Error::Protocol)??,
                )),
                PendingSession::AppServer(connection, credentials) => {
                    let provision = self
                        .live
                        .as_ref()
                        .and_then(|live| live.tools.as_ref())
                        .ok_or(Error::NotAdmitted)?;
                    let declarations = provision.local_declarations();
                    connection
                        .open(
                            &self.storage.workspace(),
                            &context,
                            &declarations,
                            credentials.initial_api_key(),
                            config.empty_scope,
                        )
                        .await
                        .map(Session::AppServer)
                }
            }
        })
        .await
        .map_err(|_| Error::RetirementUnknown)??;
        let id =
            NativeConversationId::parse(session.id().to_owned()).map_err(|_| Error::Protocol)?;
        self.live
            .as_ref()
            .ok_or(Error::Process)?
            .capture
            .bind_native(&id)?;
        let live = self.live.as_ref().ok_or(Error::Process)?;
        let snapshot = live.capture.snapshot()?;
        live.observations
            .bind(snapshot.clone(), id.clone(), config.empty_scope)?;
        let live = self.live.as_mut().ok_or(Error::Process)?;
        live.session = Some(session);
        let provision = live.tools.as_mut().ok_or(Error::NotAdmitted)?;
        let preparation = provision.external_preparation().cloned();
        let target = NativeTextTarget {
            snapshot,
            native_session: id.clone(),
        };
        provision.bind_external(target.clone(), preparation.as_ref());
        tokio::time::timeout_at(deadline, provision.verify())
            .await
            .map_err(|_| {
                if expires_at <= tokio::time::Instant::now() {
                    Error::RetirementUnknown
                } else {
                    Error::ProtocolRejected {
                        stage: crate::ProtocolStage::ServerTools,
                        code: -32603,
                    }
                }
            })?
            .map_err(Error::ToolsVerification)?;
        if expires_at <= tokio::time::Instant::now() {
            return Err(Error::RetirementUnknown);
        }
        live.observations.enable_normal_endings()?;
        provision.bind_verified_target(target, live.capture.clone());
        task_guidance::apply_during_setup(live, deadline).await;
        if expires_at <= tokio::time::Instant::now() {
            return Err(Error::RetirementUnknown);
        }
        Ok(id)
    }
    async fn respond_to(
        &self,
        response: InteractiveResponse,
        exact: Option<&chapchoo_domain::SourcePosition>,
        expiry: bool,
    ) -> Result<(), Error> {
        if self.blocked {
            return Err(Error::NotAdmitted);
        }
        let live = self.live.as_ref().ok_or(Error::NotAdmitted)?;
        let session = live.session.as_ref().ok_or(Error::NotAdmitted)?;
        if live.protocol.is_finished() || session.is_closed() {
            return Err(Error::NotAdmitted);
        }
        session
            .answer(&live.requests, response, exact, expiry)
            .await
    }
    async fn retire(&mut self) -> Result<Retirement, Error> {
        self.retire_with_ingress_drain(false)
            .await
            .map(|(proof, _)| proof)
    }

    async fn retire_with_ingress_drain(
        &mut self,
        drain_ingress: bool,
    ) -> Result<(Retirement, bool), Error> {
        let mut ingress_drained = false;
        let project_publication = match self.project_write.as_mut() {
            Some(work) => work
                .await
                .map_err(|_| Error::Storage)
                .and_then(|result| result),
            None => Ok(()),
        };
        self.project_write = None;
        if let Err(error) = project_publication {
            self.cleanup_errors.push(error);
        }
        if let Some(preparation) = &mut self.preparing_tools {
            match preparation
                .await
                .map_err(|_| Error::Process)
                .and_then(|result| result)
            {
                Ok(provision) => self.pending_tools = Some(provision),
                Err(error) => self.cleanup_errors.push(error),
            }
            self.preparing_tools = None;
        }
        if let Some(tools) = &self.pending_tools {
            tools.close();
        }
        if let Some(tools) = self.live.as_ref().and_then(|live| live.tools.as_ref()) {
            tools.close();
        }
        let publication = match self.credential_write.as_mut() {
            Some(work) => work
                .await
                .map_err(|_| Error::Storage)
                .and_then(|result| result.map(|_| ())),
            None => Ok(()),
        };
        self.credential_write = None;
        if let Err(error) = publication {
            self.cleanup_errors.push(error);
        }
        let had_scope = self.scope.is_some();
        self.blocked = true;
        let mut ingress = None;
        if let Some(live) = &mut self.live {
            live.restore.take();
            if let Some(session) = &live.session {
                session.close().await;
                if drain_ingress && let Session::AppServer(thread) = session {
                    ingress = Some(thread.begin_ingress_drain());
                }
            }
            if ingress.is_none() {
                live.done.cancel();
            }
        }
        let outcome = match &mut self.scope {
            Some(PhysicalRuntime::Hosted) => retire_scope().await,
            #[cfg(target_os = "macos")]
            Some(PhysicalRuntime::Mac(scope)) => scope.retire().await,
            None => Ok(()),
        };
        let quiescent = outcome.is_ok();
        if let Err(error) = outcome {
            self.cleanup_errors.push(error);
        }
        if let Some(tools) = &mut self.pending_tools {
            match tools.finish().await {
                Ok(()) => self.pending_tools = None,
                Err(error) => self.cleanup_errors.push(Error::ToolsCleanup(error)),
            }
        }
        if let Some(live) = &mut self.live
            && let Some(tools) = &mut live.tools
        {
            match tools.finish().await {
                Ok(()) => live.tools = None,
                Err(error) => self.cleanup_errors.push(Error::ToolsCleanup(error)),
            }
        }
        if quiescent
            && self.live.as_ref().is_some_and(|live| live.tools.is_none())
            && let Some(live) = self.live.take()
        {
            let Live {
                mut child,
                mut protocol,
                mut stderr,
                ..
            } = live;
            let _ = child.wait().await;
            match tokio::time::timeout(Duration::from_secs(1), &mut protocol).await {
                Ok(Ok(Ok(()))) => {
                    ingress_drained = ingress.is_some_and(|proof| proof.exhausted());
                }
                Ok(_) => {}
                Err(_) => {
                    protocol.abort();
                    let _ = protocol.await;
                }
            }
            if tokio::time::timeout(Duration::from_secs(1), &mut stderr)
                .await
                .is_err()
            {
                stderr.abort();
                let _ = stderr.await;
            }
        }
        if quiescent && self.pending_tools.is_none() && self.cleanup_errors.is_empty() {
            self.blocked = false;
        }
        let mut errors = std::mem::take(&mut self.cleanup_errors).into_iter();
        if let Some(mut failure) = errors.next() {
            for secondary in errors {
                failure = Error::CleanupFailed {
                    primary: Box::new(failure),
                    secondary: Box::new(secondary),
                };
            }
            return Err(failure);
        }
        let proof = if had_scope {
            Retirement::Quiescent
        } else {
            Retirement::NoNativeStarted
        };
        Ok((proof, ingress_drained))
    }
}
fn native_tool_config(declarations: &[&crate::NativeMcpDeclaration]) -> serde_json::Value {
    let namespaces: Vec<_> = declarations
        .iter()
        .map(|declaration| format!("mcp__{}", declaration.name()))
        .collect();
    serde_json::json!({
        "code_mode": {"direct_only_tool_namespaces": namespaces},
        "features": {"code_mode_only_strict_3p_tools": false}
    })
}

fn check_source(
    context: &NativeContext,
    source: &crate::CaptureLog,
    storage: &NativeStorage,
) -> Result<(), Error> {
    if !source.belongs_to(storage) {
        return Err(Error::CaptureConflict);
    }
    let native = source.native_session()?;
    let empty = source.is_empty()?;
    match context {
        NativeContext::New if native.is_none() && empty => Ok(()),
        NativeContext::Resume {
            session,
            replay: CaptureReplay::AlreadyCaptured,
        } if native.as_ref() == Some(session) => Ok(()),
        NativeContext::Resume {
            session,
            replay: CaptureReplay::FromStart,
        } if empty && native.as_ref().is_none_or(|id| id == session) => Ok(()),
        _ => Err(Error::CaptureConflict),
    }
}
pub(crate) fn explicit_path(node: &std::path::Path) -> Result<std::ffi::OsString, Error> {
    std::env::join_paths([
        node.parent().ok_or(Error::Integrity)?,
        std::path::Path::new("/usr/bin"),
        std::path::Path::new("/bin"),
    ])
    .map_err(|_| Error::Integrity)
}
#[derive(Deserialize)]
struct IncomingEnvelope {
    method: Option<String>,
}
#[derive(Deserialize)]
struct SessionEnvelope {
    params: SessionParams,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionParams {
    session_id: Option<String>,
}
fn capture(
    line: &str,
    record: &(dyn Fn(&str) -> Result<(), Error> + Send + Sync),
) -> Result<(), Error> {
    let envelope: IncomingEnvelope = serde_json::from_str(line).map_err(|_| Error::Protocol)?;
    if let Some("session/update" | "session/request_permission" | "elicitation/create") =
        envelope.method.as_deref()
    {
        let session: SessionEnvelope = serde_json::from_str(line).map_err(|_| Error::Protocol)?;
        if session
            .params
            .session_id
            .as_ref()
            .is_none_or(String::is_empty)
        {
            if envelope.method.as_deref() == Some("elicitation/create") {
                return Ok(());
            }
            return Err(Error::Protocol);
        }
        record(line)?;
    }
    Ok(())
}
fn processes() -> Result<Vec<Pid>, Error> {
    let mut pids = Vec::new();
    for entry in fs::read_dir("/proc").map_err(|_| Error::RetirementUnknown)? {
        let entry = entry.map_err(|_| Error::RetirementUnknown)?;
        if let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|p| *p > 1)
        {
            pids.push(Pid::from_raw(pid));
        }
    }
    Ok(pids)
}
async fn retire_scope() -> Result<(), Error> {
    if getpid().as_raw() != 1 {
        return Err(Error::RetirementUnknown);
    }
    for (signal, budget) in [
        (Signal::SIGTERM, Duration::from_secs(2)),
        (Signal::SIGKILL, Duration::from_secs(3)),
    ] {
        let deadline = tokio::time::Instant::now() + budget;
        loop {
            let pids = processes()?;
            if pids.is_empty() {
                return Ok(());
            }
            for pid in pids {
                match kill(pid, signal) {
                    Ok(()) | Err(Errno::ESRCH) => {}
                    Err(_) => return Err(Error::RetirementUnknown),
                }
            }
            loop {
                match waitpid(Pid::from_raw(-1), Some(WaitPidFlag::WNOHANG)) {
                    Ok(WaitStatus::StillAlive) | Err(Errno::ECHILD) => break,
                    Ok(_) => {}
                    Err(Errno::EINTR) => continue,
                    Err(_) => return Err(Error::RetirementUnknown),
                }
            }
            if tokio::time::Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    if processes()?.is_empty() {
        Ok(())
    } else {
        Err(Error::RetirementUnknown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn native_publication_orders_ready_peers_across_observations()
    -> Result<(), Box<dyn std::error::Error>> {
        struct UnusedModels;
        impl NativeModelAuthority for UnusedModels {
            fn reserve<'a>(
                &'a self,
                _: &'a NativeModelStart,
                _: NativeModelObservation,
                _: bool,
                _: bool,
            ) -> NativeModelFuture<'a> {
                Box::pin(async { Err(Error::NotAdmitted) })
            }
            fn retain(&self, _: &NativeModelStart, _: NativeModelStartOutcome) {}
        }

        let lease = ContinuationRouteLease::open();
        let snapshot = chapchoo_domain::SnapshotId::parse("snapshot".into())?;
        let native_session = NativeConversationId::parse("native".into())?;
        let new_input = |admission_order: u64| {
            let id = admission_order.to_string();
            let binding = NativeAuthenticationBinding {
                agent_id: "agent".into(),
                conversation_id: "conversation".into(),
                operation_id: "setup".into(),
                execution_id: "execution".into(),
                authentication_id: "authentication".into(),
                source: [0; 24],
            };
            Ok::<_, Box<dyn std::error::Error>>(Command::IndependentPrompt(
                IndependentPrompt {
                    operation: NativeInputOperation {
                        operation_id: id.clone(),
                        target: NativeTextTarget {
                            snapshot: snapshot.clone(),
                            native_session: native_session.clone(),
                        },
                        text: ConversationText::parse("input".into())?,
                    },
                    publication: crate::InputPublication {
                        agent_id: binding.agent_id.clone(),
                        conversation_id: binding.conversation_id.clone(),
                        execution_id: binding.execution_id.clone(),
                        operation_id: id.clone(),
                        marker: id,
                        admission_order,
                        attachment: None,
                    },
                    owner: binding,
                    models: NativeModelDispatch {
                        authority: Arc::new(UnusedModels),
                        route: lease.route(),
                    },
                    deadline: tokio::time::Instant::now() + Duration::from_secs(5),
                    _payload: Arc::new(Semaphore::new(1)).try_acquire_owned()?,
                },
                oneshot::channel().0,
            ))
        };
        let label = |command| match command {
            Some(Command::IndependentPrompt(prompt, _)) => Some(prompt.operation.operation_id),
            Some(Command::AuthenticationBinding(_)) => Some("binding".into()),
            Some(Command::CapturedSource(_)) => Some("capture".into()),
            Some(Command::Stop(_, _)) => Some("stop".into()),
            _ => None,
        };
        let (sender, mut receiver) = mpsc::channel(32);
        let mut ready = VecDeque::new();
        let send = |command| sender.try_send(command).map_err(|_| Error::NotAdmitted);
        send(new_input(4)?)?;
        send(new_input(5)?)?;
        assert_eq!(
            label(next_native_command(&mut receiver, &mut ready).await).as_deref(),
            Some("4")
        );
        send(new_input(3)?)?;
        assert_eq!(
            label(next_native_command(&mut receiver, &mut ready).await).as_deref(),
            Some("3")
        );
        assert_eq!(
            label(next_native_command(&mut receiver, &mut ready).await).as_deref(),
            Some("5")
        );

        send(new_input(2)?)?;
        send(Command::AuthenticationBinding(oneshot::channel().0))?;
        send(Command::CapturedSource(oneshot::channel().0))?;
        send(new_input(1)?)?;
        send(Command::Stop(
            NativeWorkTarget {
                snapshot: snapshot.clone(),
                native_session: native_session.clone(),
                work_id: "work".into(),
            },
            oneshot::channel().0,
        ))?;
        send(new_input(0)?)?;
        for expected in ["1", "binding", "capture", "2", "stop", "0"] {
            assert_eq!(
                label(next_native_command(&mut receiver, &mut ready).await).as_deref(),
                Some(expected)
            );
        }
        Ok(())
    }

    #[test]
    fn expiry_uses_the_offered_decline_without_cancelling_the_turn()
    -> Result<(), Box<dyn std::error::Error>> {
        use schema::PermissionOptionKind::{AllowOnce, RejectOnce};
        let request = schema::RequestPermissionRequest::new(
            "native",
            "Allow work?",
            vec![
                schema::PermissionOption::new("cancel", "Cancel", RejectOnce),
                schema::PermissionOption::new("accept", "Allow once", AllowOnce),
                schema::PermissionOption::new("decline", "Decline and continue", RejectOnce),
            ],
        );
        let response = InteractiveResponse::expire_permission("responder".into(), &request);
        match response {
            InteractiveResponse::Permission { response, .. } => assert!(matches!(
                response.outcome,
                schema::RequestPermissionOutcome::Selected(choice)
                    if choice.option_id.0.as_ref() == "decline"
            )),
            InteractiveResponse::Form { .. } => {
                return Err("Expected a native permission response".into());
            }
        }
        Ok(())
    }

    #[test]
    fn deferred_refresh_expires_on_its_own_deadline_and_keeps_route_ownership()
    -> Result<(), Box<dyn std::error::Error>> {
        struct UnusedAuth;
        impl NativeAuthenticationProvider for UnusedAuth {
            fn acquire(
                &self,
                _: chapchoo_domain::LaunchCapture,
            ) -> crate::NativeAuthenticationFuture<'_, crate::NativeAuthentication> {
                Box::pin(async { Err(Error::NotAdmitted) })
            }
            fn check<'a>(
                &'a self,
                _: &'a NativeAuthenticationBinding,
            ) -> crate::NativeAuthenticationFuture<'a, ()> {
                Box::pin(async { Err(Error::NotAdmitted) })
            }
        }
        struct RoutedTools(ContinuationRoute);
        impl crate::NativeToolsProvider for RoutedTools {
            fn setup_route(&self) -> Option<&ContinuationRoute> {
                Some(&self.0)
            }
            fn provide<'a>(
                &'a self,
                _: &'a NativeAuthenticationBinding,
            ) -> crate::NativeToolsFuture<'a, crate::NativeToolProvision> {
                Box::pin(async { Err(crate::NativeToolsError::new(Box::new(Error::NotAdmitted))) })
            }
        }
        let first = ContinuationRouteLease::open();
        let (result, mut observer) = oneshot::channel();
        let now = tokio::time::Instant::now();
        let pending = DeferredSetup {
            operation: NativeSetupOperation {
                operation_id: "fixture-refresh".into(),
                scope: crate::NativeToolScope {
                    agent_id: "agent".into(),
                    conversation_id: "conversation".into(),
                },
                supply: HarnessSupply::Managed,
                intent: NativeSetupIntent::Existing(NativeTextTarget {
                    snapshot: chapchoo_domain::SnapshotId::parse("snapshot".into())?,
                    native_session: chapchoo_domain::NativeConversationId::parse("native".into())?,
                }),
                instructions: Default::default(),
                tool_catalog: Vec::new(),
                github_profile: Default::default(),
            },
            authentication: Arc::new(UnusedAuth),
            tools: Arc::new(RoutedTools(first.route())),
            waiter: Some(result),
            expires_at: now + Duration::from_secs(300),
            next_empty_check: None,
            empty_confirmation_pending: true,
        };
        let operation = pending.operation.clone();
        let authentication = pending.authentication.clone();
        let mut setups = SetupRegistry::default();
        let mut queue = vec![pending];
        let deadline = now + Duration::from_secs(300);
        expire_deferred_setups(&mut queue, &mut setups, deadline - Duration::from_secs(1));
        assert_eq!(queue.len(), 1);
        assert!(!queue[0].may_apply(now));
        expire_deferred_setups(&mut queue, &mut setups, deadline);
        assert!(queue.is_empty());
        assert!(matches!(
            observer.try_recv()?,
            Ok(NativeSetupObservation::Failed(
                NativeSetupFailure::NotAdmitted
            ))
        ));
        assert!(matches!(
            setups.recover(&operation)?,
            Some(NativeSetupObservation::Failed(
                NativeSetupFailure::NotAdmitted
            ))
        ));

        let (result, mut old_waiter) = oneshot::channel();
        let pending = DeferredSetup {
            operation: NativeSetupOperation {
                operation_id: "fixture-route-refresh".into(),
                ..operation
            },
            authentication,
            tools: Arc::new(RoutedTools(first.route())),
            waiter: Some(result),
            expires_at: deadline,
            next_empty_check: None,
            empty_confirmation_pending: false,
        };
        let next = ContinuationRouteLease::open();
        let successor = DeferredSetup {
            operation: pending.operation.clone(),
            authentication: pending.authentication.clone(),
            tools: Arc::new(RoutedTools(next.route())),
            waiter: None,
            expires_at: pending.expires_at,
            next_empty_check: None,
            empty_confirmation_pending: false,
        };
        let mut queue = vec![pending, successor];
        drop(first);
        discard_withdrawn_setups(&mut queue);
        assert_eq!(queue.len(), 1);
        assert!(matches!(
            old_waiter.try_recv()?,
            Err(Error::DeliveryUncertain)
        ));
        assert_eq!(queue[0].operation.operation_id, "fixture-route-refresh");
        assert!(queue[0].may_apply(now));
        assert!(!queue[0].may_apply(deadline));
        Ok(())
    }
    #[test]
    fn actual_start_policy_exposes_only_current_managed_mcp_namespaces()
    -> Result<(), Box<dyn std::error::Error>> {
        use chapchoo_crypto::BearerSecret;
        let builtin = crate::NativeMcpDeclaration::http(
            "http://127.0.0.1:4200/mcp",
            BearerSecret::generate()?,
        )?;
        let optional = crate::NativeMcpDeclaration::external_http(
            "fixture",
            4,
            "http://127.0.0.1:4200/mcp/fixture",
            BearerSecret::generate()?,
            vec!["lookup".into()],
        )?;
        for (declarations, expected) in [
            (
                vec![&builtin, &optional],
                serde_json::json!(["mcp__chapchoo", "mcp__cx4"]),
            ),
            (vec![&builtin], serde_json::json!(["mcp__chapchoo"])),
        ] {
            assert_eq!(
                native_tool_config(&declarations),
                serde_json::json!({
                    "code_mode": {"direct_only_tool_namespaces": expected},
                    "features": {"code_mode_only_strict_3p_tools": false}
                })
            );
        }
        Ok(())
    }

    #[test]
    fn context_intent_requires_the_owned_copy_and_does_not_replay_existing_capture()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let storage = NativeStorage::open(dir.path())?;
        let log = crate::CaptureLog::create(&storage)?;
        let id = NativeConversationId::parse("native".into())?;
        check_source(&NativeContext::New, &log, &storage)?;
        assert!(matches!(
            check_source(
                &NativeContext::Resume {
                    session: id.clone(),
                    replay: CaptureReplay::AlreadyCaptured
                },
                &log,
                &storage
            ),
            Err(Error::CaptureConflict)
        ));
        check_source(
            &NativeContext::Resume {
                session: id.clone(),
                replay: CaptureReplay::FromStart,
            },
            &log,
            &storage,
        )?;
        log.bind_native(&id)?;
        assert!(matches!(
            check_source(&NativeContext::New, &log, &storage),
            Err(Error::CaptureConflict)
        ));
        log.append(r#"{"method":"session/update","params":{"sessionId":"native","update":{"sessionUpdate":"_future"}}}"#,None)?;
        assert!(matches!(
            check_source(
                &NativeContext::Resume {
                    session: id.clone(),
                    replay: CaptureReplay::FromStart
                },
                &log,
                &storage
            ),
            Err(Error::CaptureConflict)
        ));
        check_source(
            &NativeContext::Resume {
                session: id,
                replay: CaptureReplay::AlreadyCaptured,
            },
            &log,
            &storage,
        )?;
        let foreign = tempfile::tempdir()?;
        assert!(matches!(
            check_source(
                &NativeContext::New,
                &log,
                &NativeStorage::open(foreign.path())?
            ),
            Err(Error::CaptureConflict)
        ));
        Ok(())
    }
    #[test]
    fn raw_events_survive_unknown_fields_but_credentials_never_enter_capture()
    -> Result<(), Box<dyn std::error::Error>> {
        let observed = std::sync::Mutex::new(Vec::new());
        let record = |line: &str| {
            observed
                .lock()
                .map_err(|_| Error::Storage)?
                .push(line.to_owned());
            Ok(())
        };
        let event = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"native","update":{"sessionUpdate":"_future","untouched":[1,2]}}}"#;
        capture(event, &record)?;
        capture(
            r#"{"jsonrpc":"2.0","method":"authenticate","params":{"token":"secret-marker"}}"#,
            &record,
        )?;
        capture(
            r#"{"jsonrpc":"2.0","id":3,"result":{"accessToken":"secret-marker"}}"#,
            &record,
        )?;
        capture(
            r#"{"jsonrpc":"2.0","id":4,"method":"elicitation/create","params":{"mode":"form","requestId":3,"message":"secret-marker"}}"#,
            &record,
        )?;
        assert_eq!(
            *observed.lock().map_err(|_| Error::Process)?,
            vec![event.to_owned()]
        );
        Ok(())
    }
    #[tokio::test]
    async fn connectivity_owner_does_not_start_native_or_require_pid1()
    -> Result<(), Box<dyn std::error::Error>> {
        let saved = tempfile::tempdir()?;
        let owner = NativeOwner::new(NativeStorage::open(saved.path())?)?;
        assert_eq!(owner.preparation().await?, None);
        let operations = owner.handle();
        assert!(owner.capture_reader().current_source().await?.is_none());
        assert!(owner.pending_requests().await?.is_empty());
        assert!(matches!(owner.observe().await, Err(Error::NotAdmitted)));
        let input = NativeInputOperation {
            operation_id: "unavailable".into(),
            target: NativeTextTarget {
                snapshot: chapchoo_domain::SnapshotId::parse("snapshot".into())?,
                native_session: NativeConversationId::parse("native".into())?,
            },
            text: ConversationText::parse("not sent".into())?,
        };
        assert!(matches!(
            owner
                .input_observation(input.operation_id.clone(), input.target.clone())
                .await?,
            NativeInputObservation::Unseen
        ));
        assert!(matches!(
            owner.prompt(input.clone()).await,
            Err(Error::NotAdmitted)
        ));
        assert!(matches!(owner.prompt(input).await, Err(Error::NotAdmitted)));
        assert_eq!(owner.finish().await?, Retirement::NoNativeStarted);
        assert!(matches!(
            operations.observe().await,
            Err(Error::NotAdmitted)
        ));
        Ok(())
    }
    #[tokio::test]
    async fn captured_source_reader_opens_retained_history_without_native_start()
    -> Result<(), Box<dyn std::error::Error>> {
        let saved = tempfile::tempdir()?;
        let storage = NativeStorage::open(saved.path())?;
        let log = crate::CaptureLog::create(&storage)?;
        log.bind_native(&NativeConversationId::parse("native".into())?)?;
        let snapshot = log.snapshot()?;
        drop(log);
        let owner = NativeOwner::new(storage)?;
        let source = owner
            .capture_reader()
            .current_source()
            .await?
            .ok_or("Missing retained source")?;
        assert_eq!(source.snapshot()?, snapshot);
        assert!(source.current_boundary()?.is_some());
        assert!(matches!(owner.observe().await, Err(Error::NotAdmitted)));
        assert_eq!(owner.finish().await?, Retirement::NoNativeStarted);
        Ok(())
    }
}
