//! Component-scoped correlation for the separate derivative stream.
use super::*;
use crate::attachment_upload::UploadFrames;
use chapchoo_crypto::BearerSecret;
use chapchoo_domain::{NativeConversationId, SnapshotId};
use chapchoo_protocol::conversations::{ChatUploadFrame, chat_upload_frame};
use chapchoo_service::{
    AgentAttachmentCall, AgentAttachmentCommit, AgentAttachmentFile, AgentAttachmentLaunch,
    AgentPreviewIngress, ConversationDeliveryTarget, ToolInvocation, ToolInvocationControl,
};
use std::{collections::HashMap, num::NonZeroU64, sync::Mutex as SyncMutex};
use tokio_stream::StreamExt;
use tokio_util::io::StreamReader;
use wire::{
    agent_attachment_preview_server::{AgentAttachmentPreview, AgentAttachmentPreviewServer},
    preview_frame::Part,
};

const MAX_MESSAGE: usize = 64 * 1024;
const PREVIEW_DEADLINE: Duration = Duration::from_secs(20);

#[derive(Clone)]
pub struct AgentAttachmentPreviewServices {
    admission: Arc<AtomicBool>,
    entries: Arc<Entries>,
    streams: Arc<Semaphore>,
}

type Entries = SyncMutex<HashMap<[u8; 32], Entry>>;

#[derive(Clone)]
struct Entry {
    scope: ServerToolScope,
    launch: AgentAttachmentLaunch,
    ingress: AgentPreviewIngress,
}

impl fmt::Debug for AgentAttachmentPreviewServices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AgentAttachmentPreviewServices([REDACTED])")
    }
}

impl AgentAttachmentPreviewServices {
    pub(super) fn new(admission: Arc<AtomicBool>) -> Self {
        Self {
            admission,
            entries: Arc::new(SyncMutex::new(HashMap::new())),
            streams: Arc::new(Semaphore::new(16)),
        }
    }

    pub fn server(&self) -> AgentAttachmentPreviewServer<Self> {
        AgentAttachmentPreviewServer::new(self.clone())
            .max_decoding_message_size(MAX_MESSAGE)
            .max_encoding_message_size(MAX_MESSAGE)
    }

    pub(super) fn submit(
        &self,
        tools: &ServerTools,
        submit: wire::SubmitAttachment,
        credential: SecretDigest,
    ) -> Result<(ToolInvocation, AttachedInvocation), Status> {
        use wire::Rejection as R;
        let invalid = |error| not_executed(error, R::InvalidEnvelope);
        let scope = scope(submit.scope, credential).map_err(invalid)?;
        let launch = parse_launch(submit.launch).map_err(invalid)?;
        let secret = BearerSecret::generate().map_err(|_| {
            not_executed(
                Status::unavailable("Cannot open attachment invocation"),
                R::Closing,
            )
        })?;
        let AgentAttachmentCall {
            invocation,
            preview,
            commit,
        } = tools
            .submit_agent_attachment_send(
                ServerToolRequest {
                    scope: scope.clone(),
                    name: "send".into(),
                    arguments: submit.send_arguments_json,
                    voice_launch_operation_id: None,
                },
                launch.clone(),
                submit
                    .originals
                    .into_iter()
                    .map(|file| file.decode_location().map(original))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| Status::invalid_argument("Invalid original reference"))?,
            )
            .map_err(submit_error)?;
        let attachment = AttachedInvocation {
            control: invocation.control(),
            commit: Some(commit),
            pending: Some((
                secret,
                Entry {
                    scope,
                    launch,
                    ingress: preview,
                },
            )),
            entries: self.entries.clone(),
            registered: None,
        };
        Ok((invocation, attachment))
    }

    fn lookup(&self, invocation: String, scope: &ServerToolScope) -> Result<Entry, Status> {
        let unavailable = || Status::permission_denied("No live attachment preview scope");
        let secret = BearerSecret::parse(invocation).map_err(|_| unavailable())?;
        lock(&self.entries)
            .get(secret.digest().as_bytes())
            .filter(|entry| {
                let expected = &entry.scope;
                expected.session_id == scope.session_id
                    && expected.control_id == scope.control_id
                    && expected.connection_id == scope.connection_id
                    && expected.agent_id == scope.agent_id
                    && expected.conversation_id == scope.conversation_id
                    && expected.credential.matches_digest(&scope.credential)
            })
            .cloned()
            .ok_or_else(unavailable)
    }
}

fn lock(entries: &Entries) -> std::sync::MutexGuard<'_, HashMap<[u8; 32], Entry>> {
    entries
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) struct AttachedInvocation {
    control: ToolInvocationControl,
    commit: Option<AgentAttachmentCommit>,
    pending: Option<(BearerSecret, Entry)>,
    entries: Arc<Entries>,
    registered: Option<[u8; 32]>,
}

impl AttachedInvocation {
    pub(super) fn start(&mut self) -> Result<wire::InvocationObservation, Status> {
        let (secret, entry) = self
            .pending
            .take()
            .ok_or_else(|| Status::internal("Attachment invocation already started"))?;
        let key = *secret.digest().as_bytes();
        let mut entries = lock(&self.entries);
        if let std::collections::hash_map::Entry::Vacant(slot) = entries.entry(key) {
            slot.insert(entry);
        } else {
            return Err(Status::unavailable("Cannot open attachment preview scope"));
        }
        self.registered = Some(key);
        Ok(wire::InvocationObservation {
            observation: Some(
                wire::invocation_observation::Observation::AttachmentStarted(
                    wire::PreviewIngress {
                        invocation: secret.expose().to_owned(),
                    },
                ),
            ),
        })
    }

    fn withdraw(&mut self) {
        if let Some(key) = self.registered.take() {
            lock(&self.entries).remove(&key);
        }
    }

    pub(super) fn commit(&mut self) -> Result<(), Status> {
        if self.registered.is_none() {
            return Err(Status::invalid_argument(
                "No open attachment preparation to commit",
            ));
        }
        self.withdraw();
        self.commit
            .take()
            .ok_or_else(|| Status::invalid_argument("Attachment commit was already requested"))?
            .request()
            .map_err(status)
    }

    pub(super) fn cancel(&mut self) {
        self.control.cancel();
        self.withdraw();
        self.commit = None;
        self.pending = None;
    }

    pub(super) fn input_closed(&mut self) {
        if self.commit.is_some() {
            self.cancel();
        }
    }
}

impl Drop for AttachedInvocation {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn parse_launch(value: Option<wire::AttachmentLaunch>) -> Result<AgentAttachmentLaunch, Status> {
    let value = value.ok_or_else(|| Status::invalid_argument("Attachment launch is required"))?;
    ingress::id(&value.execution_id)?;
    ingress::id(&value.operation_id)?;
    let target = value
        .target
        .ok_or_else(|| Status::invalid_argument("Attachment target is required"))?;
    let snapshot = SnapshotId::parse(target.snapshot_id)
        .map_err(|_| Status::invalid_argument("Invalid attachment snapshot"))?;
    let native_session = NativeConversationId::parse(target.native_session_id)
        .map_err(|_| Status::invalid_argument("Invalid attachment native session"))?;
    Ok(AgentAttachmentLaunch {
        execution_id: value.execution_id,
        operation_id: value.operation_id,
        target: ConversationDeliveryTarget {
            snapshot,
            native_session,
        },
    })
}

fn original(value: wire::AttachmentOriginal) -> AgentAttachmentFile {
    AgentAttachmentFile {
        display_name: value.display_name,
        original_path: value.original_path,
        size_bytes: value.size_bytes,
        identity_kind: value.identity_kind,
        volume_identity: value.volume_identity,
        file_identity: value.file_identity,
        needs_preview: value.needs_preview,
    }
}

#[tonic::async_trait]
impl AgentAttachmentPreview for AgentAttachmentPreviewServices {
    async fn upload(
        &self,
        request: Request<Streaming<wire::PreviewFrame>>,
    ) -> Result<Response<()>, Status> {
        if !self.admission.load(Ordering::Acquire) {
            return Err(Status::unavailable("Server tools are draining"));
        }
        let credential = ingress::actor(&request)?;
        let permit = self
            .streams
            .clone()
            .try_acquire_owned()
            .map_err(|_| Status::resource_exhausted("Preview ingress is full"))?;
        let mut input = request.into_inner();
        tokio::time::timeout(PREVIEW_DEADLINE, async {
            let Some(Part::Header(header)) = input.message().await?.and_then(|frame| frame.part)
            else {
                return Err(Status::invalid_argument("Preview header must come first"));
            };
            if !self.admission.load(Ordering::Acquire) {
                return Err(Status::unavailable("Server tools are draining"));
            }
            let caller = scope(header.scope, credential)?;
            let entry = self.lookup(header.invocation, &caller)?;
            let length = NonZeroU64::new(header.declared_bytes)
                .ok_or_else(|| Status::invalid_argument("Expected a nonzero preview length"))?;
            let ordinal = usize::try_from(header.ordinal)
                .map_err(|_| Status::invalid_argument("Invalid preview ordinal"))?;
            let body = StreamReader::new(UploadFrames::new(input.map(move |frame| {
                // The intake slot follows the reader, not the RPC waiter.
                let _permit = &permit;
                frame.map(|value| ChatUploadFrame {
                    part: match value.part {
                        Some(Part::Content(bytes)) => Some(chat_upload_frame::Part::Content(bytes)),
                        Some(Part::Complete(())) => Some(chat_upload_frame::Part::Complete(())),
                        _ => None,
                    },
                })
            })));
            entry
                .ingress
                .write(caller, entry.launch, ordinal, length, body)
                .await
                .map_err(status)?;
            Ok(Response::new(()))
        })
        .await
        .map_err(|_| Status::deadline_exceeded("Preview ingress timed out"))?
    }
}
