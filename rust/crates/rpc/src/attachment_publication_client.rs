//! Connector-side derivative preparation and one-shot publication.
use chapchoo_crypto::BearerSecret;
use chapchoo_protocol::server_tools::{
    self as wire, agent_attachment_preview_client::AgentAttachmentPreviewClient, r#final::Outcome,
    invocation_control::Control, invocation_observation::Observation, preview_frame::Part,
    server_tools_client::ServerToolsClient,
};
use chapchoo_service::ServerToolFailure;
use prost::Message;
use std::{fmt, sync::Arc, time::Duration};
use tokio::{
    sync::mpsc,
    time::{Instant, timeout_at},
};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Streaming, transport::Channel};

const FRAME_BYTES: usize = 32 * 1024;
const MESSAGE_BYTES: usize = 64 * 1024;
const PREVIEW_BYTES: usize = 640 * 1024;
const DEADLINE: Duration = Duration::from_secs(40);

/// Transport envelope for an already verified derivative from the caller.
/// This does not attest the source descriptor or validate decoded pixels.
pub struct PreviewDerivative(Vec<u8>);

impl PreviewDerivative {
    pub fn from_prepared_png(bytes: Vec<u8>) -> Result<Self, AttachmentPublicationError> {
        if bytes.len() <= PREVIEW_BYTES && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Ok(Self(bytes))
        } else {
            Err(AttachmentPublicationError::InvalidPreparation)
        }
    }
}

impl fmt::Debug for PreviewDerivative {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PreviewDerivative([REDACTED])")
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AttachmentPublicationError {
    #[error("The attachment preparation is incomplete or invalid")]
    InvalidPreparation,
    #[error("The attachment publication owner is no longer current")]
    OwnerChanged,
    #[error("Attachment preparation ended before commit")]
    BeforeCommit,
    #[error("The server rejected the attachment publication")]
    Rejected,
    #[error("Attachment publication failed ({0:?}); an effect may have occurred")]
    Failed(ServerToolFailure),
}
use AttachmentPublicationError as Error;

const UNVERIFIED: Error = Error::Failed(ServerToolFailure::UnverifiedResult);

pub struct AttachmentPublicationClient {
    channel: Channel,
    key: BearerSecret,
}

/// Dropping a preparation never sends Commit. Dispatch must be fenced by
/// the caller's local authority and receipt-order owner.
pub struct PreparedAttachmentPublication {
    sender: mpsc::Sender<wire::InvocationControl>,
    outcome: AttachmentPublicationOutcome,
}

/// Losing this observer after dispatch cannot recall a possible commit.
pub struct AttachmentPublicationOutcome {
    response: Streaming<wire::InvocationObservation>,
    deadline: Instant,
    current: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl fmt::Debug for PreparedAttachmentPublication {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PreparedAttachmentPublication([REDACTED])")
    }
}

impl fmt::Debug for AttachmentPublicationOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttachmentPublicationOutcome([REDACTED])")
    }
}

impl fmt::Debug for AttachmentPublicationClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttachmentPublicationClient([REDACTED])")
    }
}

impl AttachmentPublicationClient {
    pub fn new(channel: Channel, key: BearerSecret) -> Self {
        Self { channel, key }
    }

    /// The caller supplies read-only current authority checks. This phase
    /// cannot emit a commit.
    pub async fn prepare(
        &self,
        submit: wire::SubmitAttachment,
        previews: Vec<Option<PreviewDerivative>>,
        current: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Result<PreparedAttachmentPublication, Error> {
        let scope = submit.scope.clone().ok_or(Error::InvalidPreparation)?;
        if submit.launch.is_none()
            || submit.originals.is_empty()
            || submit.originals.len() != previews.len()
            || submit
                .originals
                .iter()
                .zip(&previews)
                .any(|(item, preview)| item.needs_preview != preview.is_some())
        {
            return Err(Error::InvalidPreparation);
        }
        let opening = frame(Control::SubmitAttachment(submit));
        if opening.encoded_len() > MESSAGE_BYTES {
            return Err(Error::InvalidPreparation);
        }
        let current = Arc::new(current);
        let deadline = Instant::now() + DEADLINE;
        let (sender, receiver) = mpsc::channel(1);
        require_current(&*current)?;
        sender.try_send(opening).map_err(|_| Error::BeforeCommit)?;
        let mut control = ServerToolsClient::new(self.channel.clone())
            .max_decoding_message_size(MESSAGE_BYTES)
            .max_encoding_message_size(MESSAGE_BYTES);
        let mut response = timeout_at(
            deadline,
            control.invoke(self.request(ReceiverStream::new(receiver))?),
        )
        .await
        .map_err(|_| Error::BeforeCommit)?
        .map_err(|_| Error::BeforeCommit)?
        .into_inner();
        let token = await_start(&mut response, deadline, &*current).await?;
        let mut client = AgentAttachmentPreviewClient::new(self.channel.clone())
            .max_decoding_message_size(MESSAGE_BYTES)
            .max_encoding_message_size(MESSAGE_BYTES);
        for (ordinal, preview) in previews.into_iter().enumerate() {
            let Some(preview) = preview else { continue };
            require_current(&*current)?;
            let header = wire::PreviewHeader {
                invocation: token.expose().to_owned(),
                scope: Some(scope.clone()),
                ordinal: u32::try_from(ordinal).map_err(|_| Error::InvalidPreparation)?,
                declared_bytes: u64::try_from(preview.0.len())
                    .map_err(|_| Error::InvalidPreparation)?,
            };
            let live = current.clone();
            let mut body = preview_frames(header, preview);
            let chunks =
                tokio_stream::iter(std::iter::from_fn(
                    move || {
                        if live() { body.next() } else { None }
                    },
                ));
            timeout_at(deadline, client.upload(self.request(chunks)?))
                .await
                .map_err(|_| Error::BeforeCommit)?
                .map_err(|_| {
                    if current() {
                        Error::BeforeCommit
                    } else {
                        Error::OwnerChanged
                    }
                })?;
        }
        require_current(&*current)?;
        Ok(PreparedAttachmentPublication {
            sender,
            outcome: AttachmentPublicationOutcome {
                response,
                deadline,
                current,
            },
        })
    }

    fn request<T>(&self, body: T) -> Result<Request<T>, Error> {
        let mut request = Request::new(body);
        request.metadata_mut().insert(
            "authorization",
            format!("Bearer {}", self.key.expose())
                .parse()
                .map_err(|_| Error::InvalidPreparation)?,
        );
        Ok(request)
    }
}

impl PreparedAttachmentPublication {
    /// Enqueue one commit while the caller holds its local authority fence.
    /// No callback or I/O wait occurs under the fence.
    pub fn dispatch(self) -> Result<AttachmentPublicationOutcome, Error> {
        if Instant::now() >= self.outcome.deadline {
            return Err(Error::BeforeCommit);
        }
        self.sender
            .try_send(frame(Control::CommitAttachment(())))
            .map_err(|_| Error::BeforeCommit)?;
        Ok(self.outcome)
    }
}

impl AttachmentPublicationOutcome {
    /// Separately recheck authority for disclosure, without any retry.
    pub async fn observe(mut self) -> Result<Vec<u8>, Error> {
        let next = timeout_at(self.deadline, self.response.message())
            .await
            .map_err(|_| UNVERIFIED)?
            .map_err(|_| UNVERIFIED)?;
        if !(self.current)() {
            return Err(UNVERIFIED);
        }
        committed_result(next.and_then(|message| message.observation))
    }
}

async fn await_start(
    response: &mut Streaming<wire::InvocationObservation>,
    deadline: Instant,
    current: &(impl Fn() -> bool + Sync),
) -> Result<BearerSecret, Error> {
    let mut waiting = false;
    loop {
        require_current(current)?;
        let next = timeout_at(deadline, response.message())
            .await
            .map_err(|_| Error::BeforeCommit)?
            .map_err(|_| Error::BeforeCommit)?;
        match next.and_then(|message| message.observation) {
            Some(Observation::Waiting(())) if !waiting => waiting = true,
            Some(Observation::AttachmentStarted(preview)) => {
                return BearerSecret::parse(preview.invocation).map_err(|_| Error::BeforeCommit);
            }
            Some(Observation::Final(_)) => return Err(Error::Rejected),
            _ => return Err(Error::BeforeCommit),
        }
    }
}

fn committed_result(observation: Option<Observation>) -> Result<Vec<u8>, Error> {
    let result = match observation {
        Some(Observation::Final(wire::Final {
            outcome: Some(Outcome::ResultJson(result)),
        })) => result,
        Some(Observation::Final(wire::Final {
            outcome:
                Some(Outcome::Failed(wire::ToolFailure {
                    unsupported_result: true,
                })),
        })) => return Err(Error::Failed(ServerToolFailure::UnsupportedResult)),
        _ => return Err(UNVERIFIED),
    };
    if result.len() > chapchoo_service::MAX_TOOL_PAYLOAD {
        return Err(Error::Failed(ServerToolFailure::UnsupportedResult));
    }
    let value: serde_json::Value = serde_json::from_slice(&result).map_err(|_| UNVERIFIED)?;
    match value.get("isError").and_then(serde_json::Value::as_bool) {
        Some(true) => Err(Error::Rejected),
        Some(false)
            if value["structuredContent"]["message_id"]
                .as_str()
                .is_some_and(|id| !id.is_empty()) =>
        {
            Ok(result)
        }
        _ => Err(UNVERIFIED),
    }
}

fn require_current(current: &impl Fn() -> bool) -> Result<(), Error> {
    if current() {
        Ok(())
    } else {
        Err(Error::OwnerChanged)
    }
}

fn frame(control: Control) -> wire::InvocationControl {
    wire::InvocationControl {
        control: Some(control),
    }
}

fn preview_frames(
    header: wire::PreviewHeader,
    preview: PreviewDerivative,
) -> impl Iterator<Item = wire::PreviewFrame> {
    let mut header = Some(header);
    let mut offset = 0;
    let mut terminal = false;
    std::iter::from_fn(move || {
        let part = if let Some(header) = header.take() {
            Part::Header(header)
        } else if offset < preview.0.len() {
            let end = (offset + FRAME_BYTES).min(preview.0.len());
            let part = Part::Content(preview.0[offset..end].to_vec());
            offset = end;
            part
        } else if !terminal {
            terminal = true;
            Part::Complete(())
        } else {
            return None;
        };
        Some(wire::PreviewFrame { part: Some(part) })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_unverified_post_commit_result_is_failure() {
        assert_eq!(committed_result(None), Err(UNVERIFIED));
        let terminal = |outcome| {
            Some(Observation::Final(wire::Final {
                outcome: Some(outcome),
            }))
        };
        assert_eq!(
            committed_result(terminal(Outcome::Failed(wire::ToolFailure::default()))),
            Err(UNVERIFIED)
        );
        assert_eq!(
            committed_result(terminal(Outcome::Failed(wire::ToolFailure {
                unsupported_result: true,
            }))),
            Err(Error::Failed(ServerToolFailure::UnsupportedResult))
        );
        assert_eq!(
            committed_result(terminal(Outcome::ResultJson(
                br#"{"isError":false}"#.to_vec()
            ))),
            Err(UNVERIFIED)
        );
        assert_eq!(
            committed_result(terminal(Outcome::ResultJson(
                br#"{"isError":true}"#.to_vec()
            ))),
            Err(Error::Rejected)
        );
    }

    #[test]
    fn derivative_frames_have_exact_bounds_and_one_terminal() -> Result<(), Error> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.resize(FRAME_BYTES + 1, 0);
        let preview = PreviewDerivative::from_prepared_png(bytes)?;
        let frames = preview_frames(wire::PreviewHeader::default(), preview)
            .map(|frame| frame.part)
            .collect::<Vec<_>>();
        assert!(matches!(frames.as_slice(), [
            Some(Part::Header(_)), Some(Part::Content(first)), Some(Part::Content(last)), Some(Part::Complete(()))
        ] if first.len() == FRAME_BYTES && last.len() == 1));
        Ok(())
    }
}
