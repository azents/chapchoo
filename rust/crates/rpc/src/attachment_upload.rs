//! Private bounded binary ingress, never a Send or a Computer operation.
use crate::{ingress::actor, status::status};
use chapchoo_protocol::conversations::{
    self as wire,
    chat_attachment_upload_server::{ChatAttachmentUpload, ChatAttachmentUploadServer},
    chat_upload_frame::Part,
};
use chapchoo_service::{
    AttachmentByteStore, AttachmentUploadError, ChatPreviewScope, ChatUploadScope,
    ConversationMessageScope, FilesystemUploadError, S3ChatUploads, S3UploadError,
};
use prost::bytes::Bytes;
use std::{
    io,
    num::NonZeroUsize,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::{sync::Semaphore, time::timeout};
use tokio_stream::Stream;
use tokio_util::io::StreamReader;
use tonic::{Request, Response, Status, Streaming};

const MAX_MESSAGE: usize = 64 * 1024;
const MAX_CONTENT: usize = 32 * 1024;

#[derive(Debug, Clone)]
pub struct ChatAttachmentUploadServices {
    bytes: AttachmentByteStore,
    admission: Arc<AtomicBool>,
    sessions: Arc<Semaphore>,
    deadline: Duration,
    originals: Option<crate::attachment_original::OriginalReader>,
    hosted: Option<(bool, Arc<chapchoo_service::ComputersService>)>,
}
impl ChatAttachmentUploadServices {
    pub fn new(
        bytes: AttachmentByteStore,
        admission: Arc<AtomicBool>,
        sessions: NonZeroUsize,
        deadline: Duration,
    ) -> Self {
        Self {
            bytes,
            admission,
            sessions: Arc::new(Semaphore::new(sessions.get())),
            deadline,
            originals: None,
            hosted: None,
        }
    }
    pub fn with_hosted_admission(
        mut self,
        enabled: bool,
        computers: Arc<chapchoo_service::ComputersService>,
    ) -> Self {
        self.hosted = Some((enabled, computers));
        self
    }
    pub(crate) async fn upload_available(
        &self,
        actor: &chapchoo_service::SecretDigest,
        agent_id: &str,
    ) -> Result<bool, Status> {
        match &self.hosted {
            Some((true, service)) => service
                .hosted_chat_attachment_target(actor, agent_id)
                .await
                .map_err(status),
            Some((false, _)) => Ok(false),
            None => Ok(true),
        }
    }
    pub fn with_originals(
        mut self,
        computers: Arc<chapchoo_service::ComputersService>,
        delivery: crate::PeerDelivery,
    ) -> Self {
        self.originals = Some(crate::attachment_original::OriginalReader::new(
            computers, delivery,
        ));
        self
    }
    pub fn server(&self) -> ChatAttachmentUploadServer<Self> {
        ChatAttachmentUploadServer::new(self.clone())
            .max_decoding_message_size(MAX_MESSAGE)
            .max_encoding_message_size(S3ChatUploads::PREVIEW_BYTE_LIMIT + MAX_MESSAGE)
    }
}

#[tonic::async_trait]
impl ChatAttachmentUpload for ChatAttachmentUploadServices {
    type ReadOriginalStream = crate::attachment_original::OriginalStream;

    async fn read_original(
        &self,
        request: Request<wire::ChatOriginalRequest>,
    ) -> Result<Response<Self::ReadOriginalStream>, Status> {
        let credential = actor(&request)?;
        let originals = self
            .originals
            .as_ref()
            .ok_or_else(|| Status::unimplemented("Original reads are unavailable"))?;
        originals
            .start(credential, request.into_inner())
            .await
            .map(Response::new)
    }

    async fn read_preview(
        &self,
        request: Request<wire::ChatPreviewRequest>,
    ) -> Result<Response<wire::ChatPreview>, Status> {
        let credential = actor(&request)?;
        let query = request.into_inner();
        let scope = query
            .scope
            .ok_or_else(|| Status::invalid_argument("Message scope is required"))?;
        let AttachmentByteStore::S3(store) = &self.bytes else {
            return Err(Status::unimplemented("Preview storage is unavailable"));
        };
        let _permit = self
            .sessions
            .try_acquire()
            .map_err(|_| Status::resource_exhausted("Attachment reader is busy"))?;
        let png = timeout(
            self.deadline,
            store.read_preview(
                &credential,
                &ChatPreviewScope {
                    conversation: ConversationMessageScope {
                        agent_id: &scope.agent_id,
                        conversation_id: &scope.conversation_id,
                    },
                    attachment_id: &query.attachment_id,
                    message_id: query.message_id.as_deref(),
                },
            ),
        )
        .await
        .map_err(|_| Status::deadline_exceeded("Preview read timed out"))?
        .map_err(|error| match error {
            S3UploadError::Metadata(error) => status(error.into()),
            S3UploadError::Missing => Status::not_found("Saved preview is absent"),
            _ => Status::unavailable("Saved preview could not be verified"),
        })?;
        Ok(Response::new(wire::ChatPreview { png }))
    }

    async fn upload(
        &self,
        request: Request<Streaming<wire::ChatUploadFrame>>,
    ) -> Result<Response<wire::ChatUploadReceipt>, Status> {
        if !self.admission.load(Ordering::Acquire) {
            return Err(Status::unavailable("Client admission is closed"));
        }
        let credential = actor(&request)?;
        let _permit = self
            .sessions
            .try_acquire()
            .map_err(|_| Status::resource_exhausted("Attachment ingress is busy"))?;
        let mut stream = request.into_inner();
        timeout(self.deadline, async {
            let header = match stream.message().await?.and_then(|frame| frame.part) {
                Some(Part::Header(header)) => header,
                _ => return Err(Status::invalid_argument("Upload header must come first")),
            };
            if !self.admission.load(Ordering::Acquire) {
                return Err(Status::unavailable("Client admission is closed"));
            }
            let scope = ChatUploadScope {
                agent_id: &header.agent_id,
                conversation_id: &header.conversation_id,
            };
            if !self.upload_available(&credential, scope.agent_id).await? {
                return Err(Status::failed_precondition(
                    "New attachments are unavailable for this Computer",
                ));
            }
            let body = StreamReader::new(UploadFrames::new(stream));
            let result = self
                .bytes
                .upload(
                    &credential,
                    &scope,
                    &header.display_name,
                    header.declared_bytes,
                    body,
                )
                .await
                .map_err(upload_error)?;
            Ok(Response::new(wire::ChatUploadReceipt {
                upload_id: result.upload_id,
            }))
        })
        .await
        .map_err(|_| Status::deadline_exceeded("Attachment upload timed out"))?
    }
}

/// Each poll advances at most one data frame; no detached producer or
/// unbounded channel. EOF is positive only after the explicit terminal.
pub(crate) struct UploadFrames<S> {
    stream: S,
    terminal: bool,
    finished: bool,
}
impl<S> UploadFrames<S> {
    pub(crate) fn new(stream: S) -> Self {
        Self {
            stream,
            terminal: false,
            finished: false,
        }
    }
}
impl<S: Stream<Item = Result<wire::ChatUploadFrame, Status>> + Unpin> Stream for UploadFrames<S> {
    type Item = io::Result<Bytes>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.finished {
            return Poll::Ready(None);
        }
        // At most a terminal and the following EOF/frame are needed here.
        loop {
            let value = match Pin::new(&mut self.stream).poll_next(cx) {
                Poll::Ready(value) => value,
                Poll::Pending => return Poll::Pending,
            };
            match value {
                Some(Ok(frame)) if !self.terminal => match frame.part {
                    Some(Part::Content(bytes))
                        if !bytes.is_empty() && bytes.len() <= MAX_CONTENT =>
                    {
                        return Poll::Ready(Some(Ok(bytes.into())));
                    }
                    Some(Part::Complete(())) => self.terminal = true,
                    _ => break,
                },
                None if self.terminal => {
                    self.finished = true;
                    return Poll::Ready(None);
                }
                _ => break,
            }
        }
        self.finished = true;
        Poll::Ready(Some(Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Incomplete or malformed attachment upload",
        ))))
    }
}

fn upload_error(error: AttachmentUploadError) -> Status {
    use AttachmentUploadError::{Filesystem, Hosted};
    match error {
        Filesystem(FilesystemUploadError::Metadata(error))
        | Hosted(S3UploadError::Metadata(error)) => status(error.into()),
        Filesystem(FilesystemUploadError::TooLarge) | Hosted(S3UploadError::TooLarge) => {
            Status::resource_exhausted("Attachment byte limit exceeded")
        }
        Filesystem(FilesystemUploadError::Busy) | Hosted(S3UploadError::Busy) => {
            Status::resource_exhausted("Attachment storage is busy")
        }
        Filesystem(FilesystemUploadError::Deadline) | Hosted(S3UploadError::Deadline) => {
            Status::deadline_exceeded("Attachment upload timed out")
        }
        Filesystem(FilesystemUploadError::LengthMismatch)
        | Hosted(S3UploadError::LengthMismatch) => {
            Status::invalid_argument("Attachment length differs from declared length")
        }
        Filesystem(FilesystemUploadError::Io(error)) | Hosted(S3UploadError::Stream(error))
            if error.kind() == io::ErrorKind::InvalidData =>
        {
            Status::invalid_argument("Malformed attachment upload")
        }
        _ => Status::unavailable("Attachment write not confirmed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    async fn read(parts: Vec<Part>) -> io::Result<Vec<u8>> {
        let frames = parts
            .into_iter()
            .map(|part| Ok(wire::ChatUploadFrame { part: Some(part) }));
        let mut reader = StreamReader::new(UploadFrames {
            stream: tokio_stream::iter(frames),
            terminal: false,
            finished: false,
        });
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(bytes)
    }

    #[tokio::test]
    async fn only_exact_terminal_then_eof_exposes_end_of_body() -> io::Result<()> {
        let data = || Part::Content(b"body".to_vec());
        assert_eq!(read(vec![data(), Part::Complete(())]).await?, b"body");
        assert!(read(vec![data()]).await.is_err());
        assert!(read(vec![Part::Complete(()), data()]).await.is_err());
        assert!(
            read(vec![Part::Complete(()), Part::Complete(())])
                .await
                .is_err()
        );
        assert!(
            read(vec![
                Part::Content(vec![0; MAX_CONTENT + 1]),
                Part::Complete(())
            ])
            .await
            .is_err()
        );
        Ok(())
    }
}
