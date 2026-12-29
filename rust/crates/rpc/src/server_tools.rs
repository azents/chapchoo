//! Dedicated bounded component tool streams, never Control command frames.
mod attachment;
mod external;

use crate::{ingress, status::status};
pub use attachment::AgentAttachmentPreviewServices;
use chapchoo_crypto::SecretDigest;
use chapchoo_protocol::server_tools::{
    self as wire,
    server_tools_server::{ServerTools as WireTools, ServerToolsServer},
};
use chapchoo_service::{
    DomainReason, ServerToolFailure, ServerToolObservation, ServerToolOutcome, ServerToolRejection,
    ServerToolRequest, ServerToolScope, ServerTools, ServiceError,
};
use prost::Message;
use std::{
    error::Error,
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{Mutex, Semaphore, mpsc},
    task::{JoinError, JoinSet},
};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status, Streaming};

fn tool_failure(failure: ServerToolFailure) -> wire::r#final::Outcome {
    wire::r#final::Outcome::Failed(wire::ToolFailure {
        unsupported_result: failure == ServerToolFailure::UnsupportedResult,
    })
}

#[derive(Clone)]
pub struct ServerToolServices {
    owner: ServerTools,
    attachments: Option<AgentAttachmentPreviewServices>,
    external: Option<chapchoo_service::ExternalMcpRuntime>,
    external_ingress: Arc<Semaphore>,
    admission: Arc<AtomicBool>,
    ingress: Arc<Semaphore>,
    streams: Arc<Mutex<JoinSet<()>>>,
    failures: Arc<std::sync::Mutex<Vec<JoinError>>>,
}
impl fmt::Debug for ServerToolServices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ServerToolServices([REDACTED])")
    }
}
impl ServerToolServices {
    pub fn new(owner: ServerTools, admission: Arc<AtomicBool>) -> Self {
        Self {
            owner,
            attachments: None,
            external: None,
            external_ingress: Arc::new(Semaphore::new(24)),
            admission,
            ingress: Arc::new(Semaphore::new(144)),
            streams: Arc::new(Mutex::new(JoinSet::new())),
            failures: Arc::new(std::sync::Mutex::new(Vec::new())),
        }
    }
    /// Return the paired derivative-only endpoint for explicit registration.
    pub fn with_attachment_ingress(mut self) -> (Self, AgentAttachmentPreviewServices) {
        let endpoint = AgentAttachmentPreviewServices::new(self.admission.clone());
        self.attachments = Some(endpoint.clone());
        (self, endpoint)
    }
    #[cfg(feature = "server-routes")]
    pub(crate) fn attachment_previews(&self) -> Option<&AgentAttachmentPreviewServices> {
        self.attachments.as_ref()
    }
    pub fn with_external(mut self, runtime: chapchoo_service::ExternalMcpRuntime) -> Self {
        self.external = Some(runtime);
        self
    }
    pub fn server(&self) -> ServerToolsServer<Self> {
        ServerToolsServer::new(self.clone())
            .max_decoding_message_size(64 * 1024)
            .max_encoding_message_size(64 * 1024)
    }
    fn admit(&self) -> Result<(), Status> {
        if self.admission.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(Status::unavailable("Server tools are draining"))
        }
    }
    fn collect(&self, result: Result<(), JoinError>) {
        if let Err(error) = result {
            self.failures
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(error);
        }
    }
    /// Composition closes shared admission first. Stream forwarding and the
    /// effect owner drain together; cancelling this waiter retains both JoinSets.
    pub async fn finish(&self) -> Result<(), ServiceError> {
        self.owner.close();
        let forwarding = async {
            let mut streams = self.streams.lock().await;
            while let Some(result) = streams.join_next().await {
                self.collect(result);
            }
        };
        let (effect, ()) = tokio::join!(self.owner.finish(), forwarding);
        #[derive(Debug)]
        struct Failures {
            effect: Option<ServiceError>,
            streams: Vec<JoinError>,
        }
        impl fmt::Display for Failures {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(
                    f,
                    "Server tools failed to drain: effect={}, streams={}",
                    self.effect.is_some(),
                    self.streams.len()
                )
            }
        }
        impl Error for Failures {
            fn source(&self) -> Option<&(dyn Error + 'static)> {
                self.effect
                    .as_ref()
                    .map(|error| error as &(dyn Error + 'static))
                    .or_else(|| {
                        self.streams
                            .first()
                            .map(|error| error as &(dyn Error + 'static))
                    })
            }
        }
        let streams = std::mem::take(
            &mut *self
                .failures
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        if effect.is_ok() && streams.is_empty() {
            Ok(())
        } else {
            Err(ServiceError::infrastructure(Failures {
                effect: effect.err(),
                streams,
            }))
        }
    }
}
fn scope(
    value: Option<wire::CallerScope>,
    credential: SecretDigest,
) -> Result<ServerToolScope, Status> {
    let value = value.ok_or_else(|| Status::invalid_argument("Tool caller scope is required"))?;
    let source = value
        .source
        .ok_or_else(|| Status::invalid_argument("Tool component source is required"))?;
    for id in [
        &source.session_id,
        &source.control_id,
        &source.connection_id,
        &value.agent_id,
        &value.conversation_id,
    ] {
        ingress::id(id)?;
    }
    Ok(ServerToolScope {
        session_id: source.session_id,
        control_id: source.control_id,
        connection_id: source.connection_id,
        credential,
        agent_id: value.agent_id,
        conversation_id: value.conversation_id,
    })
}
fn observation(value: ServerToolObservation) -> wire::InvocationObservation {
    use wire::invocation_observation::Observation;
    let value = match value {
        ServerToolObservation::Waiting => Observation::Waiting(()),
        ServerToolObservation::Started => Observation::Started(()),
        ServerToolObservation::Final(outcome) => {
            use wire::r#final::Outcome;
            let outcome = match outcome {
                ServerToolOutcome::Result(bytes) => Outcome::ResultJson(bytes),
                ServerToolOutcome::Failed(reason) => tool_failure(reason),
                ServerToolOutcome::NotExecuted(reason) => {
                    let reason = match reason {
                        ServerToolRejection::InvalidEnvelope => wire::Rejection::InvalidEnvelope,
                        ServerToolRejection::UnknownTool => wire::Rejection::UnknownTool,
                        ServerToolRejection::Capacity => wire::Rejection::Capacity,
                        ServerToolRejection::Closing => wire::Rejection::Closing,
                        ServerToolRejection::Cancelled => wire::Rejection::Cancelled,
                        ServerToolRejection::QueueExpired => wire::Rejection::QueueExpired,
                        ServerToolRejection::ResponseExpired => wire::Rejection::ResponseExpired,
                        ServerToolRejection::Authority => wire::Rejection::Authority,
                    };
                    Outcome::NotExecuted(reason as i32)
                }
            };
            Observation::Final(wire::Final {
                outcome: Some(outcome),
            })
        }
    };
    wire::InvocationObservation {
        observation: Some(value),
    }
}

/// Only the opening boundary may assert known nonexecution. After submit
/// succeeds, ordinary status/stream loss retains possible-effect meaning.
fn not_executed(mut status: Status, reason: wire::Rejection) -> Status {
    status.metadata_mut().insert(
        wire::NOT_EXECUTED_METADATA,
        tonic::metadata::MetadataValue::from_static(reason.as_str_name()),
    );
    status
}

fn submit_error(error: ServiceError) -> Status {
    use wire::Rejection as R;
    let reason = match error.reason() {
        DomainReason::InvalidInput => R::InvalidEnvelope,
        DomainReason::CapacityExhausted => R::Capacity,
        _ => R::Closing,
    };
    not_executed(status(error), reason)
}

#[tonic::async_trait]
impl WireTools for ServerToolServices {
    type PrepareExternalStream = external::CatalogStream;

    async fn inspect_git_hub_computer(
        &self,
        request: Request<wire::GitHubComputerInspection>,
    ) -> Result<Response<wire::GitHubComputerInspectionResult>, Status> {
        self.admit()?;
        let runtime = self.external.as_ref().ok_or_else(|| {
            Status::unimplemented("GitHub Computer authentication is unavailable")
        })?;
        let credential = ingress::actor(&request)?;
        let value = request.into_inner();
        ingress::id(&value.execution_id)?;
        let caller = scope(value.caller, credential)?;
        let execution = chapchoo_service::McpExecutionScope {
            agent_id: &caller.agent_id,
            conversation_id: &caller.conversation_id,
            execution_id: &value.execution_id,
        };
        let _permit = self
            .external_ingress
            .try_acquire()
            .map_err(|_| Status::resource_exhausted("External tool ingress is full"))?;
        let actor = runtime
            .computer_github_actor(&caller.source(), &execution)
            .await
            .map_err(status)?;
        Ok(Response::new(wire::GitHubComputerInspectionResult {
            actor: actor.map(|actor| wire::GitHubComputerActor {
                id: actor.id,
                login: actor.login,
                selection_revision: actor.revision,
            }),
        }))
    }

    async fn release_git_hub_computer_credential(
        &self,
        request: Request<wire::GitHubComputerCredentialRequest>,
    ) -> Result<Response<wire::GitHubComputerCredential>, Status> {
        self.admit()?;
        let runtime = self.external.as_ref().ok_or_else(|| {
            Status::unimplemented("GitHub Computer authentication is unavailable")
        })?;
        let credential = ingress::actor(&request)?;
        let value = request.into_inner();
        if value.hostname != "github.com"
            || !matches!(
                wire::GitHubComputerProgram::try_from(value.program),
                Ok(wire::GitHubComputerProgram::GitHttps | wire::GitHubComputerProgram::Gh)
            )
        {
            return Err(Status::invalid_argument(
                "A managed GitHub Computer request is required",
            ));
        }
        ingress::id(&value.execution_id)?;
        let caller = scope(value.caller, credential)?;
        let execution = chapchoo_service::McpExecutionScope {
            agent_id: &caller.agent_id,
            conversation_id: &caller.conversation_id,
            execution_id: &value.execution_id,
        };
        let _permit = self
            .external_ingress
            .try_acquire()
            .map_err(|_| Status::resource_exhausted("External tool ingress is full"))?;
        let grant = runtime
            .computer_github_credential(&caller.source(), &execution, &value.selection_revision)
            .await
            .map_err(status)?;
        Ok(Response::new(wire::GitHubComputerCredential {
            token: grant.token.expose().to_vec(),
            actor: Some(wire::GitHubComputerActor {
                id: grant.actor.id,
                login: grant.actor.login,
                selection_revision: grant.actor.revision,
            }),
        }))
    }

    async fn prepare_external(
        &self,
        request: Request<wire::ExternalPreparation>,
    ) -> Result<Response<Self::PrepareExternalStream>, Status> {
        external::prepare(self, request).await
    }

    async fn confirm_external_reuse(
        &self,
        request: Request<wire::ExternalReuse>,
    ) -> Result<Response<wire::ExternalReuseObservation>, Status> {
        external::confirm_reuse(self, request).await
    }

    async fn invoke_external(
        &self,
        request: Request<wire::ExternalInvocation>,
    ) -> Result<Response<wire::Final>, Status> {
        external::invoke(self, request).await
    }

    async fn catalog(
        &self,
        request: Request<wire::CatalogRequest>,
    ) -> Result<Response<wire::CatalogResponse>, Status> {
        self.admit()?;
        let _permit = self
            .ingress
            .clone()
            .try_acquire_owned()
            .map_err(|_| Status::resource_exhausted("Server tool ingress is full"))?;
        let credential = ingress::actor(&request)?;
        let scope = scope(request.into_inner().scope, credential)?;
        let catalog_json = self.owner.catalog(scope).await.map_err(status)?;
        let mut response = Response::new(wire::CatalogResponse { catalog_json });
        if self.owner.supports_voice_hangup() {
            response.metadata_mut().insert(
                wire::VOICE_HANGUP_METADATA,
                tonic::metadata::MetadataValue::from_static("1"),
            );
        }
        if self.attachments.is_some() {
            response.metadata_mut().insert(
                wire::ATTACHMENT_SEND_METADATA,
                tonic::metadata::MetadataValue::from_static("1"),
            );
        }
        Ok(response)
    }
    type InvokeStream = ReceiverStream<Result<wire::InvocationObservation, Status>>;
    async fn invoke(
        &self,
        request: Request<Streaming<wire::InvocationControl>>,
    ) -> Result<Response<Self::InvokeStream>, Status> {
        use wire::Rejection as R;
        self.admit()
            .map_err(|error| not_executed(error, R::Closing))?;
        let permit = self.ingress.clone().try_acquire_owned().map_err(|_| {
            not_executed(
                Status::resource_exhausted("Server tool ingress is full"),
                R::Capacity,
            )
        })?;
        let credential =
            ingress::actor(&request).map_err(|error| not_executed(error, R::Authority))?;
        let mut input = request.into_inner();
        let first = tokio::time::timeout(Duration::from_secs(10), input.message())
            .await
            .map_err(|_| {
                not_executed(
                    Status::deadline_exceeded("Tool Submit did not arrive"),
                    R::ResponseExpired,
                )
            })?
            .map_err(|error| not_executed(error, R::InvalidEnvelope))?
            .ok_or_else(|| {
                not_executed(
                    Status::invalid_argument("Tool Submit is required"),
                    R::InvalidEnvelope,
                )
            })?;
        if first.encoded_len() > 64 * 1024 {
            return Err(not_executed(
                Status::resource_exhausted("Tool Submit is too large"),
                R::InvalidEnvelope,
            ));
        }
        use wire::invocation_control::Control;
        let Some(first @ (Control::Submit(_) | Control::SubmitAttachment(_))) = first.control
        else {
            return Err(not_executed(
                Status::invalid_argument("The first tool frame must be Submit"),
                R::InvalidEnvelope,
            ));
        };
        let mut streams = self.streams.try_lock().map_err(|_| {
            not_executed(
                Status::resource_exhausted("Server tools are busy"),
                R::Capacity,
            )
        })?;
        while let Some(result) = streams.try_join_next() {
            self.collect(result);
        }
        self.admit()
            .map_err(|error| not_executed(error, R::Closing))?;
        let (mut invocation, mut attachment) = match first {
            Control::Submit(submit) => {
                let scope = scope(submit.scope, credential)
                    .map_err(|error| not_executed(error, R::InvalidEnvelope))?;
                (
                    self.owner
                        .submit(ServerToolRequest {
                            scope,
                            name: submit.name,
                            arguments: submit.arguments_json,
                            voice_launch_operation_id: submit.voice_launch_operation_id,
                        })
                        .map_err(submit_error)?,
                    None,
                )
            }
            Control::SubmitAttachment(submit) => {
                let ingress = self.attachments.as_ref().ok_or_else(|| {
                    not_executed(
                        Status::unimplemented("Attachment tool transport is disabled"),
                        R::Closing,
                    )
                })?;
                let (invocation, attachment) = ingress.submit(&self.owner, submit, credential)?;
                (invocation, Some(attachment))
            }
            _ => {
                return Err(not_executed(
                    Status::invalid_argument("The first tool frame must be Submit"),
                    R::InvalidEnvelope,
                ));
            }
        };
        let control = invocation.control();
        let (sender, receiver) = mpsc::channel(3);
        streams.spawn(async move {
            let _permit = permit;
            let mut input_closed = false;
            let mut cancelled = false;
            loop {
                tokio::select! {
                    _ = sender.closed(), if attachment.is_some() => break,
                    next = input.message(), if !input_closed => match next {
                        Ok(None) => {
                            input_closed = true;
                            if let Some(attachment) = &mut attachment {
                                attachment.input_closed();
                            }
                        }
                        Ok(Some(wire::InvocationControl {
                            control: Some(Control::Cancel(())),
                        })) if !cancelled => {
                            cancelled = true;
                            if let Some(attachment) = &mut attachment {
                                attachment.cancel();
                            } else {
                                control.cancel();
                            }
                        }
                        Ok(Some(wire::InvocationControl {
                            control: Some(Control::CommitAttachment(())),
                        })) if !cancelled && attachment.is_some() => {
                            if let Some(attachment) = &mut attachment
                                && let Err(error) = attachment.commit()
                            {
                                attachment.cancel();
                                let _ = sender.send(Err(error)).await;
                                break;
                            }
                        }
                        _ => {
                            // A malformed later frame or transport loss cannot
                            // establish rollback/non-execution of prior Submit.
                            let _ = sender.send(Err(Status::invalid_argument(
                                "Tool control ended; an earlier effect may have occurred"
                            ))).await;
                            break;
                        }
                    },
                    event = invocation.next() => {
                        let Some(event) = event else { break; };
                        let terminal = matches!(event, ServerToolObservation::Final(_));
                        let frame = if terminal {
                            drop(attachment.take());
                            Ok(observation(event))
                        } else if let (ServerToolObservation::Started, Some(attachment)) =
                            (&event, &mut attachment)
                        {
                            if cancelled || input_closed { continue; }
                            attachment.start()
                        } else {
                            Ok(observation(event))
                        };
                        let failed = frame.is_err();
                        if sender.send(frame).await.is_err() || terminal || failed { break; }
                    }
                }
            }
        });
        Ok(Response::new(ReceiverStream::new(receiver)))
    }
}
