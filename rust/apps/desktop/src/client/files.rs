//! Bounded native transport for private attachments on connected servers.

use std::{
    collections::HashMap,
    io::Write,
    sync::Arc,
    time::{Duration, Instant},
};

use chapchoo_crypto::BearerSecret;
use chapchoo_protocol::conversations::{
    ChatOriginalChunk, ChatOriginalRequest, ChatUploadFrame, ChatUploadHeader, ChatUploadReceipt,
    MessageScope, chat_attachment_upload_client::ChatAttachmentUploadClient,
    chat_upload_frame::Part,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tokio::{
    sync::{Mutex, OwnedSemaphorePermit, Semaphore, mpsc},
    task::JoinHandle,
};
use tokio_stream::wrappers::ReceiverStream;

use crate::standalone::chat::files::{choose_destination, safe_filename};

use super::{
    connections::{ClientState, Error, authorized, grpc, rpc_error},
    operations::Scope,
};

const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;
const PIECE_BYTES: usize = 32 * 1024;
const UPLOAD_IPC_BYTES: usize = 256 * 1024;
const TRANSFER_DEADLINE: Duration = Duration::from_secs(120);
const MAX_ORIGINAL_TRANSFERS: usize = 2;
const MAX_UPLOADS: usize = 4;

type UploadReply = Result<ChatUploadReceipt, Error>;

struct Upload {
    scope: Scope,
    frames: Option<mpsc::Sender<ChatUploadFrame>>,
    _permit: OwnedSemaphorePermit,
    reply: JoinHandle<UploadReply>,
    started: Instant,
    bytes: u64,
    offset: u64,
}

impl Drop for Upload {
    fn drop(&mut self) {
        self.reply.abort();
    }
}

pub(crate) struct Transfers {
    uploads: Mutex<HashMap<String, Arc<Mutex<Upload>>>>,
    upload_slots: Arc<Semaphore>,
    original_slots: Semaphore,
}

impl Default for Transfers {
    fn default() -> Self {
        Self {
            uploads: Mutex::new(HashMap::new()),
            upload_slots: Arc::new(Semaphore::new(MAX_UPLOADS)),
            original_slots: Semaphore::new(MAX_ORIGINAL_TRANSFERS),
        }
    }
}

impl Transfers {
    async fn upload(&self, id: &str) -> Result<Arc<Mutex<Upload>>, Error> {
        self.uploads
            .lock()
            .await
            .get(id)
            .cloned()
            .ok_or(Error::InvalidInput)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct UploadDraft {
    agent_id: String,
    conversation_id: Option<String>,
    display_name: String,
    size_bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Uploaded {
    conversation_id: String,
    upload_id: String,
}

#[tauri::command]
pub(crate) async fn desktop_client_begin_upload(
    client: State<'_, ClientState>,
    transfers: State<'_, Transfers>,
    scope: Scope,
    draft: UploadDraft,
) -> Result<String, Error> {
    if !scope.agent(&draft.agent_id)
        || draft.display_name.is_empty()
        || draft.display_name.len() > 1024
    {
        return Err(Error::InvalidInput);
    }
    if draft.size_bytes > MAX_FILE_BYTES {
        return Err(Error::AttachmentFileBytes);
    }
    let (channel, credential) = scope.connect(&client).await?;
    let (frames, stream) = mpsc::channel(2);
    frames
        .send(ChatUploadFrame {
            part: Some(Part::Header(ChatUploadHeader {
                agent_id: draft.agent_id,
                conversation_id: draft.conversation_id.unwrap_or_default(),
                display_name: draft.display_name,
                declared_bytes: Some(draft.size_bytes),
            })),
        })
        .await
        .map_err(|_| Error::Transport)?;
    let request = authorized(&credential, ReceiverStream::new(stream))?;
    let mut uploads = transfers.uploads.lock().await;
    uploads.retain(|_, entry| {
        entry
            .try_lock()
            .map_or(true, |upload| upload.started.elapsed() < TRANSFER_DEADLINE)
    });
    let permit = Arc::clone(&transfers.upload_slots)
        .try_acquire_owned()
        .map_err(|_| Error::Transport)?;
    let id = BearerSecret::generate()
        .map_err(|_| Error::Storage)?
        .expose()
        .to_owned();
    let reply = tokio::spawn(async move {
        tokio::time::timeout(
            TRANSFER_DEADLINE,
            ChatAttachmentUploadClient::new(channel).upload(request),
        )
        .await
        .map_err(|_| Error::Transport)?
        .map(|reply| reply.into_inner())
        .map_err(rpc_error)
    });
    uploads.insert(
        id.clone(),
        Arc::new(Mutex::new(Upload {
            scope,
            frames: Some(frames),
            _permit: permit,
            reply,
            started: Instant::now(),
            bytes: draft.size_bytes,
            offset: 0,
        })),
    );
    Ok(id)
}

#[tauri::command]
pub(crate) async fn desktop_client_upload_piece(
    transfers: State<'_, Transfers>,
    scope: Scope,
    id: String,
    offset: u64,
    content: Vec<u8>,
) -> Result<u64, Error> {
    if content.is_empty() || content.len() > UPLOAD_IPC_BYTES {
        return Err(Error::InvalidInput);
    }
    let entry = transfers.upload(&id).await?;
    let mut upload = entry.lock().await;
    if upload.scope != scope {
        return Err(Error::AccessDenied);
    }
    let next = offset
        .checked_add(content.len() as u64)
        .ok_or(Error::InvalidInput)?;
    if upload.offset != offset || next > upload.bytes {
        return Err(Error::InvalidInput);
    }
    let frames = upload.frames.clone().ok_or(Error::InvalidInput)?;
    for piece in content.chunks(PIECE_BYTES) {
        if frames
            .send(ChatUploadFrame {
                part: Some(Part::Content(piece.to_vec())),
            })
            .await
            .is_err()
        {
            transfers.uploads.lock().await.remove(&id);
            return match (&mut upload.reply).await.map_err(|_| Error::Transport)? {
                Ok(_) => Err(Error::UnexpectedResponse),
                Err(error) => Err(error),
            };
        }
        upload.offset += piece.len() as u64;
    }
    Ok(next)
}

#[tauri::command]
pub(crate) async fn desktop_client_finish_upload(
    client: State<'_, ClientState>,
    transfers: State<'_, Transfers>,
    scope: Scope,
    id: String,
) -> Result<Uploaded, Error> {
    let entry = transfers.upload(&id).await?;
    let mut upload = entry.lock().await;
    if upload.scope != scope {
        return Err(Error::AccessDenied);
    }
    if upload.offset != upload.bytes {
        return Err(Error::InvalidInput);
    }
    // A transfer begun before account removal or an origin change must not finalize.
    scope.connect(&client).await?;
    let frames = upload.frames.take().ok_or(Error::InvalidInput)?;
    transfers.uploads.lock().await.remove(&id);
    let _ = frames
        .send(ChatUploadFrame {
            part: Some(Part::Complete(())),
        })
        .await;
    drop(frames);
    let receipt = (&mut upload.reply).await.map_err(|_| Error::Transport)??;
    let conversation_id = receipt
        .conversation_id
        .filter(|id| !id.is_empty())
        .ok_or(Error::UnexpectedResponse)?;
    if receipt.upload_id.is_empty() {
        return Err(Error::UnexpectedResponse);
    }
    Ok(Uploaded {
        conversation_id,
        upload_id: receipt.upload_id,
    })
}

#[tauri::command]
pub(crate) async fn desktop_client_cancel_upload(
    transfers: State<'_, Transfers>,
    scope: Scope,
    id: String,
) -> Result<(), Error> {
    if let Ok(entry) = transfers.upload(&id).await {
        let mut upload = entry.lock().await;
        if upload.scope != scope {
            return Err(Error::AccessDenied);
        }
        upload.frames.take();
        upload.reply.abort();
        transfers.uploads.lock().await.remove(&id);
    }
    Ok(())
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum OriginalAction {
    Probe,
    Open,
    Save,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Original {
    agent_id: String,
    conversation_id: String,
    message_id: String,
    attachment_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case", tag = "result")]
pub(crate) enum OriginalView {
    Image { bytes: u64 },
    Ready { bytes: u64 },
    Missing,
    Finished,
}

async fn next_chunk(
    stream: &mut tonic::Streaming<ChatOriginalChunk>,
) -> Result<Option<ChatOriginalChunk>, Error> {
    tokio::time::timeout(Duration::from_secs(5), stream.message())
        .await
        .map_err(|_| Error::Transport)?
        .map_err(rpc_error)
}

fn original_view(view: OriginalView) -> Result<tauri::ipc::Response, Error> {
    serde_json::to_string(&view)
        .map(tauri::ipc::Response::new)
        .map_err(|_| Error::UnexpectedResponse)
}

#[tauri::command]
pub(crate) async fn desktop_client_original(
    app: AppHandle,
    client: State<'_, ClientState>,
    transfers: State<'_, Transfers>,
    scope: Scope,
    original: Original,
    action: OriginalAction,
) -> Result<tauri::ipc::Response, Error> {
    if !scope.agent(&original.agent_id) {
        return Err(Error::AccessDenied);
    }
    let _permit = transfers
        .original_slots
        .try_acquire()
        .map_err(|_| Error::Transport)?;
    let (channel, credential) = scope.connect(&client).await?;
    let mut remote = ChatAttachmentUploadClient::new(channel);
    let request = ChatOriginalRequest {
        scope: Some(MessageScope {
            agent_id: original.agent_id,
            conversation_id: original.conversation_id,
        }),
        message_id: original.message_id,
        attachment_id: original.attachment_id,
        probe: true,
    };
    let probe_request = authorized(&credential, request.clone())?;
    let mut probe = grpc(async {
        remote
            .read_original(probe_request)
            .await
            .inspect_err(|status| {
                let detail = match status.message() {
                    "Original reads are unavailable" => "reader not configured",
                    "Original Computer is not running" => "no qualified execution",
                    "Shared original is not available on the current Connector" => {
                        "connector could not verify the original"
                    }
                    "Original read timed out" => "server timed out",
                    "Invalid current transition" => {
                        "storage or execution evidence was not admitted"
                    }
                    "Connector command does not match current execution" => {
                        "connector execution changed"
                    }
                    "Original execution changed" => "execution changed",
                    _ => "server rejected the probe",
                };
                tracing::debug!(code = ?status.code(), detail, "Remote original probe failed");
            })
    })
    .await?
    .into_inner();
    let receipt = next_chunk(&mut probe)
        .await?
        .ok_or(Error::UnexpectedResponse)?;
    if receipt.confirmed_missing == Some(true) {
        return if matches!(action, OriginalAction::Open) {
            Err(Error::AccessDenied)
        } else {
            original_view(OriginalView::Missing)
        };
    }
    if receipt.size_bytes > MAX_FILE_BYTES || !receipt.content.is_empty() || receipt.offset != 0 {
        return Err(Error::UnexpectedResponse);
    }
    let raster = matches!(
        receipt.raster_content_type.as_str(),
        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
    );
    if matches!(action, OriginalAction::Probe) {
        return original_view(if raster {
            OriginalView::Image {
                bytes: receipt.size_bytes,
            }
        } else {
            OriginalView::Ready {
                bytes: receipt.size_bytes,
            }
        });
    }
    if matches!(action, OriginalAction::Open)
        && !raster
        && !receipt.display_name.to_ascii_lowercase().ends_with(".webm")
    {
        return Err(Error::InvalidInput);
    }
    let name = safe_filename(&receipt.display_name);
    let destination = if matches!(action, OriginalAction::Save) {
        let Some(path) = choose_destination(app, name.clone())
            .await
            .map_err(|_| Error::Storage)?
        else {
            return original_view(OriginalView::Finished);
        };
        Some(path)
    } else {
        None
    };
    let mut output = destination
        .as_ref()
        .map(|path| {
            tempfile::NamedTempFile::new_in(path.parent().ok_or(Error::Storage)?)
                .map_err(|_| Error::Storage)
        })
        .transpose()?;
    let mut image = Vec::new();
    let sink: &mut (dyn Write + Send) = match output.as_mut() {
        Some(file) => file.as_file_mut(),
        None => &mut image,
    };
    // The save panel may have been open while the account changed.
    let (channel, credential) = scope.connect(&client).await?;
    let mut original = grpc(
        ChatAttachmentUploadClient::new(channel).read_original(authorized(
            &credential,
            ChatOriginalRequest {
                probe: false,
                ..request
            },
        )?),
    )
    .await?
    .into_inner();
    let mut offset = 0;
    let mut admitted = false;
    while let Some(chunk) = next_chunk(&mut original).await? {
        if chunk.confirmed_missing == Some(true)
            || chunk.offset != offset
            || chunk.size_bytes != receipt.size_bytes
            || (!admitted
                && (chunk.display_name != receipt.display_name
                    || chunk.raster_content_type != receipt.raster_content_type))
            || chunk.content.len() > PIECE_BYTES
            || (chunk.content.is_empty() && receipt.size_bytes != 0)
        {
            return Err(Error::UnexpectedResponse);
        }
        admitted = true;
        offset += chunk.content.len() as u64;
        if offset > receipt.size_bytes {
            return Err(Error::UnexpectedResponse);
        }
        sink.write_all(&chunk.content).map_err(|_| Error::Storage)?;
        if offset == receipt.size_bytes {
            if next_chunk(&mut original).await?.is_some() {
                return Err(Error::UnexpectedResponse);
            }
            break;
        }
    }
    if !admitted || offset != receipt.size_bytes {
        return Err(Error::UnexpectedResponse);
    }
    if let (Some(file), Some(path)) = (output, destination) {
        file.as_file().sync_all().map_err(|_| Error::Storage)?;
        file.persist(path).map_err(|_| Error::Storage)?;
        return original_view(OriginalView::Finished);
    }
    if !raster && !crate::media::is_webm(&image) {
        return Err(Error::InvalidInput);
    }
    Ok(tauri::ipc::Response::new(image))
}
