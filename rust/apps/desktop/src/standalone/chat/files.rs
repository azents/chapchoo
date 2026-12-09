//! Local attachment composition owns the private installation byte store.
use super::{DesktopError, DesktopResult, Host, MessageScope};
use crate::standalone::execution::request_id;
use chapchoo::connector::LocalAttachmentIdentity;
use chapchoo_persistence::{
    ChatOriginalScope, ChatPreviewScope, ChatUploadScope, FinalizedPendingUpload, Store,
};
use chapchoo_service::{AttachmentByteStore, FilesystemChatUploads, FilesystemUploadError};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::{self, Write},
    num::{NonZeroU64, NonZeroUsize},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncWriteExt, DuplexStream},
    sync::{Mutex, Semaphore, oneshot},
    task::JoinHandle,
};

pub(in crate::standalone) const CAPACITY: NonZeroUsize = NonZeroUsize::new(4).unwrap();
pub(in crate::standalone) const OBJECT_BYTES: NonZeroU64 =
    NonZeroU64::new(25 * 1024 * 1024).unwrap();
pub(in crate::standalone) const PREVIEW_BYTES: NonZeroU64 = NonZeroU64::new(640 * 1024).unwrap();
pub(in crate::standalone) const DEADLINE: Duration = Duration::from_secs(120);

pub(in crate::standalone) struct LocalChatFiles {
    pub identity: LocalAttachmentIdentity,
    storage: FilesystemChatUploads,
    uploads: Mutex<HashMap<String, Arc<Mutex<Upload>>>>,
    readers: Arc<Semaphore>,
    opened: Mutex<Vec<(Instant, tempfile::TempDir)>>,
}

impl LocalChatFiles {
    pub fn open(store: Store, root: &Path) -> io::Result<Self> {
        let path = std::env::current_exe()?;
        let directory = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing macOS executable directory"))?;
        #[cfg(test)]
        let directory = directory
            .parent()
            .ok_or_else(|| io::Error::other("Missing macOS test executable directory"))?;
        let identity =
            LocalAttachmentIdentity::open(directory.join("chapchoo-attachment-identity"), root)?;
        let storage = FilesystemChatUploads::open(store, root, CAPACITY, OBJECT_BYTES, DEADLINE)?;
        Ok(Self {
            identity,
            storage,
            uploads: Mutex::new(HashMap::new()),
            readers: Arc::new(Semaphore::new(CAPACITY.get())),
            opened: Mutex::new(Vec::new()),
        })
    }

    pub fn bytes(&self) -> AttachmentByteStore {
        AttachmentByteStore::Filesystem(self.storage.clone())
    }

    pub async fn close(&self) {
        self.uploads.lock().await.clear();
    }
}

struct Upload {
    writer: DuplexStream,
    confirm: Option<oneshot::Sender<()>>,
    task: JoinHandle<Result<FinalizedPendingUpload, FilesystemUploadError>>,
    offset: u64,
    length: u64,
    expires: Instant,
}

fn files(host: &Host) -> DesktopResult<&LocalChatFiles> {
    host.attachments.as_ref().ok_or(DesktopError::Unavailable)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct UploadDraft {
    agent_id: String,
    conversation_id: Option<String>,
    display_name: String,
    size_bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct UploadSession {
    transfer_id: String,
    conversation_id: String,
}

pub(in crate::standalone) async fn chat_begin_upload(
    host: &Host,
    draft: UploadDraft,
) -> DesktopResult<UploadSession> {
    let files = files(host)?;
    if draft.size_bytes > OBJECT_BYTES.get() {
        return Err(DesktopError::AttachmentFileBytes);
    }
    let conversation = host
        .store
        .ensure_chat_upload_conversation(&host.owner, &draft.agent_id)
        .await?;
    if draft
        .conversation_id
        .as_ref()
        .is_some_and(|value| value != &conversation)
    {
        return Err(DesktopError::Conflict);
    }
    let mut transfers = files.uploads.lock().await;
    host.check()?;
    transfers.retain(|_, upload| {
        upload
            .try_lock()
            .map_or(true, |state| state.expires > Instant::now())
    });
    if transfers.len() >= CAPACITY.get() {
        return Err(DesktopError::Unavailable);
    }
    let transfer_id = request_id()?;
    let (writer, reader) = tokio::io::duplex(PIECE);
    let (confirm, confirmed) = oneshot::channel();
    let storage = files.storage.clone();
    let owner = host.owner.clone();
    let scoped = conversation.clone();
    let task = tokio::spawn(async move {
        storage
            .upload_local_confirmed(
                &owner,
                &ChatUploadScope {
                    agent_id: &draft.agent_id,
                    conversation_id: &scoped,
                },
                &draft.display_name,
                draft.size_bytes,
                reader,
                confirmed,
            )
            .await
    });
    transfers.insert(
        transfer_id.clone(),
        Arc::new(Mutex::new(Upload {
            writer,
            confirm: Some(confirm),
            task,
            offset: 0,
            length: draft.size_bytes,
            expires: Instant::now() + DEADLINE,
        })),
    );
    Ok(UploadSession {
        transfer_id,
        conversation_id: conversation,
    })
}

pub(in crate::standalone) async fn chat_upload_piece(
    host: &Host,
    transfer_id: String,
    offset: u64,
    content: Vec<u8>,
) -> DesktopResult<u64> {
    let transfer = files(host)?
        .uploads
        .lock()
        .await
        .get(&transfer_id)
        .cloned()
        .ok_or(DesktopError::NotFound)?;
    let mut upload = transfer.lock().await;
    let end = offset
        .checked_add(u64::try_from(content.len()).map_err(|_| DesktopError::InvalidInput)?)
        .ok_or(DesktopError::InvalidInput)?;
    if content.is_empty()
        || content.len() > PIECE
        || offset != upload.offset
        || end > upload.length
        || Instant::now() >= upload.expires
    {
        return Err(DesktopError::InvalidInput);
    }
    upload
        .writer
        .write_all(&content)
        .await
        .map_err(|_| DesktopError::Unavailable)?;
    upload.offset = end;
    Ok(end)
}

pub(in crate::standalone) async fn chat_finish_upload(
    host: &Host,
    transfer_id: String,
) -> DesktopResult<String> {
    let transfer = files(host)?
        .uploads
        .lock()
        .await
        .remove(&transfer_id)
        .ok_or(DesktopError::NotFound)?;
    let mut upload = transfer.lock().await;
    if upload.offset != upload.length {
        return Err(DesktopError::InvalidInput);
    }
    upload
        .confirm
        .take()
        .ok_or(DesktopError::Unavailable)?
        .send(())
        .map_err(|()| DesktopError::Unavailable)?;
    upload
        .writer
        .shutdown()
        .await
        .map_err(|_| DesktopError::Unavailable)?;
    let accepted = (&mut upload.task)
        .await
        .map_err(|_| DesktopError::Unavailable)?
        .map_err(|error| match error {
            FilesystemUploadError::Metadata(source) => DesktopError::from(source),
            FilesystemUploadError::TooLarge => DesktopError::AttachmentFileBytes,
            FilesystemUploadError::LengthMismatch => DesktopError::InvalidInput,
            _ => DesktopError::Unavailable,
        })?;
    Ok(accepted.upload_id)
}

pub(in crate::standalone) async fn chat_cancel_upload(
    host: &Host,
    transfer_id: String,
) -> DesktopResult<()> {
    files(host)?.uploads.lock().await.remove(&transfer_id);
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct FilePreviewScope {
    conversation: MessageScope,
    attachment_id: String,
    message_id: Option<String>,
    input_id: Option<String>,
}

pub(in crate::standalone) async fn chat_preview_file(
    host: &Host,
    scope: FilePreviewScope,
) -> DesktopResult<tauri::ipc::Response> {
    let bytes = files(host)?
        .storage
        .read_local_preview(
            &host.owner,
            &ChatPreviewScope {
                conversation: scope.conversation.read(),
                attachment_id: &scope.attachment_id,
                message_id: scope.message_id.as_deref(),
                input_id: scope.input_id.as_deref(),
            },
        )
        .await
        .map_err(|failure| match failure {
            FilesystemUploadError::Metadata(error) => DesktopError::from(error),
            FilesystemUploadError::Io(error) if error.kind() == io::ErrorKind::NotFound => {
                DesktopError::NotFound
            }
            _ => DesktopError::Unavailable,
        })?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct OriginalScope {
    conversation: MessageScope,
    message_id: String,
    attachment_id: String,
}

impl OriginalScope {
    fn read(&self) -> ChatOriginalScope<'_> {
        ChatOriginalScope {
            conversation: self.conversation.read(),
            message_id: &self.message_id,
            attachment_id: &self.attachment_id,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub(in crate::standalone) enum OriginalStatus {
    Image { bytes: u64 },
    File { bytes: u64 },
    Missing,
    Unavailable,
}

pub(in crate::standalone) async fn chat_probe_original(
    host: &Host,
    scope: OriginalScope,
) -> DesktopResult<OriginalStatus> {
    let files = files(host)?;
    let Some(original) = authorized_original(host, &scope).await? else {
        return Ok(OriginalStatus::Missing);
    };
    let identity = files.identity.clone();
    let root = host.root.clone();
    let agent = scope.conversation.agent_id;
    let permit = files
        .readers
        .clone()
        .try_acquire_owned()
        .map_err(|_| DesktopError::Unavailable)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        match identity.open_original(&root, &agent, &original) {
            Ok(file) => match file.raster_format() {
                Ok(Some(_)) => OriginalStatus::Image {
                    bytes: file.size_bytes(),
                },
                Ok(None) => OriginalStatus::File {
                    bytes: file.size_bytes(),
                },
                Err(_) => OriginalStatus::Unavailable,
            },
            Err(failure) if failure.kind() == io::ErrorKind::NotFound => OriginalStatus::Missing,
            Err(_) => OriginalStatus::Unavailable,
        }
    })
    .await
    .map_err(|_| DesktopError::Unavailable)
}

async fn authorized_original(
    host: &Host,
    scope: &OriginalScope,
) -> DesktopResult<Option<chapchoo_persistence::OwnedChatOriginal>> {
    match host.store.chat_original(&host.owner, &scope.read()).await {
        Ok(value) => Ok(Some(value)),
        Err(chapchoo_persistence::StoreError::NotFound) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

const OPEN_LIFETIME: Duration = Duration::from_secs(10 * 60);
const MAX_OPENED: usize = 32;
const PIECE: usize = 32 * 1024;

pub(in crate::standalone) async fn chat_open_original(
    host: &Host,
    scope: OriginalScope,
) -> DesktopResult<()> {
    let files = files(host)?;
    let (file, display_name, permit) = original_reader(host, scope).await?;
    let (directory, path) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let extension = match file.raster_format().map_err(original_error)? {
            Some(chapchoo_harness::AttachmentRasterFormat::Png) => "png",
            Some(chapchoo_harness::AttachmentRasterFormat::Jpeg) => "jpg",
            Some(chapchoo_harness::AttachmentRasterFormat::Gif) => "gif",
            Some(chapchoo_harness::AttachmentRasterFormat::WebP) => "webp",
            None => return Err(DesktopError::Unavailable),
        };
        let directory = tempfile::Builder::new()
            .prefix("chapchoo-preview-")
            .tempdir()
            .map_err(original_error)?;
        let name = safe_filename(&display_name);
        let base = Path::new(&name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Attachment");
        let path = directory.path().join(format!("{base}.{extension}"));
        let output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(original_error)?;
        copy_original(&file, output).map_err(original_error)?;
        Ok((directory, path))
    })
    .await
    .map_err(|_| DesktopError::Unavailable)??;

    host.check()?;
    let mut opened = files.opened.lock().await;
    opened.retain(|(until, _)| *until > Instant::now());
    if opened.len() >= MAX_OPENED {
        return Err(DesktopError::Unavailable);
    }
    let status = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::process::Command::new("/usr/bin/open")
            .kill_on_drop(true)
            .arg(path)
            .status(),
    )
    .await
    .map_err(|_| DesktopError::Unavailable)?
    .map_err(original_error)?;
    if !status.success() {
        return Err(DesktopError::Unavailable);
    }
    opened.push((Instant::now() + OPEN_LIFETIME, directory));
    Ok(())
}

pub(in crate::standalone) async fn chat_save_original(
    host: &Host,
    app: tauri::AppHandle,
    scope: OriginalScope,
) -> DesktopResult<()> {
    let original = authorized_original(host, &scope)
        .await?
        .ok_or(DesktopError::NotFound)?;
    let Some(destination) = choose_destination(app, safe_filename(&original.display_name)).await?
    else {
        return Ok(());
    };
    host.check()?;
    let (file, _, permit) = original_reader(host, scope).await?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let parent = destination.parent().ok_or(DesktopError::InvalidInput)?;
        let mut output =
            tempfile::NamedTempFile::new_in(parent).map_err(|_| DesktopError::Unavailable)?;
        copy_original(&file, output.as_file_mut()).map_err(original_error)?;
        output
            .as_file()
            .sync_all()
            .map_err(|_| DesktopError::Unavailable)?;
        output
            .persist(destination)
            .map_err(|_| DesktopError::Unavailable)?;
        Ok(())
    })
    .await
    .map_err(|_| DesktopError::Unavailable)?
}

async fn original_reader(
    host: &Host,
    scope: OriginalScope,
) -> DesktopResult<(
    chapchoo_harness::OpenAttachmentFile,
    String,
    tokio::sync::OwnedSemaphorePermit,
)> {
    let files = files(host)?;
    let original = authorized_original(host, &scope)
        .await?
        .ok_or(DesktopError::NotFound)?;
    let permit = files
        .readers
        .clone()
        .try_acquire_owned()
        .map_err(|_| DesktopError::Unavailable)?;
    let identity = files.identity.clone();
    let root = host.root.clone();
    let agent = scope.conversation.agent_id;
    tokio::task::spawn_blocking(move || {
        let file = identity
            .open_original(&root, &agent, &original)
            .map_err(original_error)?;
        Ok((file, original.display_name, permit))
    })
    .await
    .map_err(|_| DesktopError::Unavailable)?
}

fn original_error(error: io::Error) -> DesktopError {
    match error.kind() {
        io::ErrorKind::NotFound => DesktopError::NotFound,
        _ => DesktopError::Unavailable,
    }
}

fn copy_original(
    file: &chapchoo_harness::OpenAttachmentFile,
    mut output: impl Write,
) -> io::Result<()> {
    let expires = Instant::now() + DEADLINE;
    let mut position = 0;
    while position < file.size_bytes() {
        if Instant::now() >= expires {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let size = usize::try_from((file.size_bytes() - position).min(PIECE as u64))
            .map_err(|_| io::ErrorKind::InvalidData)?;
        let bytes = file.read_chunk(position, size)?;
        output.write_all(&bytes)?;
        position += size as u64;
    }
    file.check_unchanged()?;
    output.flush()
}

pub(crate) fn safe_filename(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|character| {
            if character.is_control() || matches!(character, '/' | ':' | '\\') {
                '_'
            } else {
                character
            }
        })
        .take(60)
        .collect();
    let name = name.trim_matches([' ', '.']);
    if name.is_empty() {
        "Attachment".into()
    } else {
        name.into()
    }
}

pub(crate) async fn choose_destination(
    app: tauri::AppHandle,
    name: String,
) -> DesktopResult<Option<PathBuf>> {
    let (send, receive) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = send.send(save_panel(&name));
    })
    .map_err(|_| DesktopError::Unavailable)?;
    receive.await.map_err(|_| DesktopError::Unavailable)?
}

fn save_panel(name: &str) -> DesktopResult<Option<PathBuf>> {
    let marker = objc2::MainThreadMarker::new().ok_or(DesktopError::Unavailable)?;
    let panel = objc2_app_kit::NSSavePanel::savePanel(marker);
    panel.setNameFieldStringValue(&objc2_foundation::NSString::from_str(name));
    if panel.runModal() != objc2_app_kit::NSModalResponseOK {
        return Ok(None);
    }
    let url = panel.URL().ok_or(DesktopError::Unavailable)?;
    let path = url.path().ok_or(DesktopError::Unavailable)?;
    Ok(Some(PathBuf::from(path.to_string())))
}
