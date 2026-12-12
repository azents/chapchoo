//! The paired transport uses the same receipt and byte-store checks as local Chat.
use super::*;
use crate::standalone::remote::client::{Client, error, invalid, unavailable};
use chapchoo_protocol::conversations::{
    self as wire, chat_attachment_upload_server::ChatAttachmentUpload, chat_upload_frame::Part,
};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status, Streaming};

struct Pending(Arc<Host>, String);
impl Drop for Pending {
    fn drop(&mut self) {
        let host = self.0.clone();
        let id = std::mem::take(&mut self.1);
        tokio::spawn(async move {
            let _ = chat_cancel_upload(&host, id).await;
        });
    }
}

fn scope(value: Option<wire::MessageScope>) -> Result<MessageScope, Status> {
    let scope = value.ok_or_else(invalid)?;
    Ok(MessageScope {
        agent_id: scope.agent_id,
        conversation_id: scope.conversation_id,
    })
}

#[tonic::async_trait]
impl ChatAttachmentUpload for Client {
    type ReadOriginalStream = ReceiverStream<Result<wire::ChatOriginalChunk, Status>>;
    async fn upload(
        &self,
        request: Request<Streaming<wire::ChatUploadFrame>>,
    ) -> Result<Response<wire::ChatUploadReceipt>, Status> {
        tokio::time::timeout(DEADLINE, async {
            let mut stream = request.into_inner();
            let Some(Part::Header(h)) = stream.message().await?.and_then(|f| f.part) else {
                return Err(invalid());
            };
            let session = chat_begin_upload(
                &self.0,
                UploadDraft {
                    agent_id: h.agent_id,
                    conversation_id: (!h.conversation_id.is_empty()).then_some(h.conversation_id),
                    display_name: h.display_name,
                    size_bytes: h.declared_bytes.ok_or_else(invalid)?,
                },
            )
            .await
            .map_err(error)?;
            let pending = Pending(self.0.clone(), session.transfer_id);
            let mut offset = 0;
            loop {
                match stream.message().await?.and_then(|f| f.part) {
                    Some(Part::Content(bytes)) => {
                        offset = chat_upload_piece(&self.0, pending.1.clone(), offset, bytes)
                            .await
                            .map_err(error)?
                    }
                    Some(Part::Complete(())) if stream.message().await?.is_none() => break,
                    _ => return Err(invalid()),
                }
            }
            let upload_id = chat_finish_upload(&self.0, pending.1.clone())
                .await
                .map_err(error)?;
            Ok(Response::new(wire::ChatUploadReceipt {
                upload_id,
                conversation_id: Some(session.conversation_id),
            }))
        })
        .await
        .map_err(|_| unavailable())?
    }
    async fn read_preview(
        &self,
        request: Request<wire::ChatPreviewRequest>,
    ) -> Result<Response<wire::ChatPreview>, Status> {
        let q = request.into_inner();
        let result = preview_bytes(
            &self.0,
            FilePreviewScope {
                conversation: scope(q.scope)?,
                attachment_id: q.attachment_id,
                message_id: q.message_id,
                input_id: q.input_id,
            },
        )
        .await;
        match result {
            Ok(png) => Ok(Response::new(wire::ChatPreview {
                png,
                confirmed_missing: None,
            })),
            Err(DesktopError::NotFound) => Ok(Response::new(wire::ChatPreview {
                confirmed_missing: Some(true),
                ..Default::default()
            })),
            Err(e) => Err(error(e)),
        }
    }
    async fn read_original(
        &self,
        request: Request<wire::ChatOriginalRequest>,
    ) -> Result<Response<Self::ReadOriginalStream>, Status> {
        let q = request.into_inner();
        let scope = OriginalScope {
            conversation: scope(q.scope)?,
            attachment_id: q.attachment_id,
            message_id: q.message_id,
        };
        let (tx, rx) = tokio::sync::mpsc::channel(2);
        let original = authorized_original(&self.0, &scope)
            .await
            .map_err(error)?
            .ok_or_else(|| Status::not_found("Unknown receipt"))?;
        let (file, permit) = match original_reader(&self.0, scope).await {
            Ok(pair) => pair,
            Err(DesktopError::NotFound) => {
                tx.try_send(Ok(wire::ChatOriginalChunk {
                    confirmed_missing: Some(true),
                    ..Default::default()
                }))
                .map_err(|_| unavailable())?;
                return Ok(Response::new(ReceiverStream::new(rx)));
            }
            Err(e) => return Err(error(e)),
        };
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            if send(&file, original.display_name, q.probe, &tx).is_err() {
                let _ = tx.blocking_send(Err(unavailable()));
            }
        });
        Ok(Response::new(ReceiverStream::new(rx)))
    }
}
fn send(
    file: &chapchoo_harness::OpenAttachmentFile,
    mut display_name: String,
    probe: bool,
    tx: &tokio::sync::mpsc::Sender<Result<wire::ChatOriginalChunk, Status>>,
) -> io::Result<()> {
    use chapchoo_harness::AttachmentRasterFormat as Format;
    let mut raster_content_type = match file.raster_format()? {
        Some(Format::Jpeg) => "image/jpeg",
        Some(Format::Png) => "image/png",
        Some(Format::Gif) => "image/gif",
        Some(Format::WebP) => "image/webp",
        None => "",
    }
    .to_owned();
    let size_bytes = file.size_bytes();
    let mut offset = 0;
    loop {
        let length = if probe {
            0
        } else {
            usize::try_from((size_bytes - offset).min(PIECE as u64)).map_err(io::Error::other)?
        };
        let content = if length == 0 {
            vec![]
        } else {
            file.read_chunk(offset, length)?
        };
        if content.len() != length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        file.check_unchanged()?;
        if tx
            .blocking_send(Ok(wire::ChatOriginalChunk {
                size_bytes,
                offset,
                content,
                display_name: std::mem::take(&mut display_name),
                raster_content_type: std::mem::take(&mut raster_content_type),
                confirmed_missing: None,
            }))
            .is_err()
        {
            break;
        }
        offset += length as u64;
        if probe || offset >= size_bytes {
            break;
        }
    }
    Ok(())
}
