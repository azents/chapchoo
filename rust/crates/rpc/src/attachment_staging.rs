//! Connector-side exact, verified and disposable native pickup preparation.

use crate::attachment_transfer::{MAX_ATTACHMENT_MANIFEST_BYTES, MAX_ATTACHMENT_RPC_BYTES};
use chapchoo_crypto::BearerSecret;
use chapchoo_domain::{
    ATTACHMENT_CONTEXT_CLOSE, ATTACHMENT_CONTEXT_OPEN, MAX_STAGED_ATTACHMENT_PATH_BYTES,
};
use chapchoo_protocol::conversations::{
    AttachmentPickupRequest, InputAttachmentFrame, InputAttachmentMember,
    PullInputAttachmentRequest, StagedInputAttachment, VerifyInputAttachmentStaging,
    connector_attachment_transfer_client::ConnectorAttachmentTransferClient,
};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::{
    collections::BTreeSet,
    fmt,
    fs::Metadata,
    io,
    os::fd::{AsFd, BorrowedFd},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    time::Instant,
};
use tokio_stream::{Stream, StreamExt};
use tokio_util::sync::CancellationToken;
use tonic::{Request, Status, transport::Channel};

const FRAME_BYTES: usize = 32 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum StagingError {
    #[error("Attachment staging budget exceeded")]
    Budget,
    #[error("Invalid attachment manifest")]
    Manifest,
    #[error("Attachment stream has invalid length or digest")]
    Integrity,
    #[error("Attachment staging deadline exceeded")]
    Deadline,
    #[error("Attachment staging connection withdrawn")]
    Withdrawn,
    #[error("Attachment staging connection rejected")]
    Authorization,
    #[error("Attachment staging transport failure")]
    Transport(#[from] Status),
    #[error("Attachment staging I/O failure")]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone)]
pub struct AttachmentStagingClient {
    rpc: ConnectorAttachmentTransferClient<Channel>,
}

struct StagedMember {
    attachment_id: String,
    display_name: String,
    path: PathBuf,
    size_bytes: u64,
    sha256: [u8; 32],
    opened: tokio::fs::File,
    measured: Metadata,
}

/// No paths are exposed until the full ordered set has verified. This provisional
/// owner removes its managed directory on drop. A native effect needs a
/// separate durable owner of the exact originals before dispatch.
pub struct StagedInput {
    directory: tempfile::TempDir,
    members: Vec<StagedMember>,
}

/// Attachment context plus the unchanged Chat body, charged to the Connector
/// input budget until the rendered string is dropped. Not authority to send.
pub struct StagedNativePrompt {
    text: String,
    _permit: OwnedSemaphorePermit,
}

/// Verified and synced, but still disposable until native submission.
#[derive(Debug)]
pub struct PreparedStagedOriginals {
    stage: StagedInput,
    originals: Vec<chapchoo_protocol::conversations::PickedUpOriginal>,
}

impl PreparedStagedOriginals {
    /// Transfer custody to the saved workspace before a possible effect.
    pub fn preserve(self) -> Vec<chapchoo_protocol::conversations::PickedUpOriginal> {
        let _retained_path = self.stage.directory.keep();
        self.originals
    }
}

/// Deployment-qualified evidence for an ordinarily opened original.
pub struct StagedOriginalIdentity {
    pub kind: String,
    pub volume: Vec<u8>,
    pub file: Vec<u8>,
}

impl fmt::Debug for StagedOriginalIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StagedOriginalIdentity([REDACTED])")
    }
}

pub type StagedOriginalIdentifier =
    dyn Fn(BorrowedFd<'_>, &std::path::Path) -> io::Result<StagedOriginalIdentity> + Send + Sync;

impl fmt::Debug for StagedNativePrompt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StagedNativePrompt([REDACTED])")
    }
}

impl StagedNativePrompt {
    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn into_text_and_budget(self) -> (String, OwnedSemaphorePermit) {
        (self.text, self._permit)
    }
}

impl fmt::Debug for StagedInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StagedInput([REDACTED])")
    }
}

impl StagedInput {
    /// Recheck each generated location against the still-open measured file.
    /// This is a provisional same-process check, not durable original identity.
    pub async fn revalidate(
        &self,
        deadline: Instant,
        withdrawn: &CancellationToken,
    ) -> Result<(), StagingError> {
        let window = TransferWindow {
            deadline,
            withdrawn,
        };
        window.check()?;
        if !tokio::fs::symlink_metadata(self.directory.path())
            .await?
            .is_dir()
        {
            return Err(StagingError::Integrity);
        }
        for member in &self.members {
            window.check()?;
            let descriptor = member.opened.metadata().await?;
            let location = tokio::fs::symlink_metadata(&member.path).await?;
            if !same_staged_file(&member.measured, &descriptor)
                || !same_staged_file(&member.measured, &location)
            {
                return Err(StagingError::Integrity);
            }
        }
        window.check()
    }

    fn prompt_parts(
        &self,
        original: &str,
        mut append: impl FnMut(&str) -> Result<(), StagingError>,
    ) -> Result<(), StagingError> {
        if self.members.is_empty() {
            return Err(StagingError::Manifest);
        }
        append(original)?;
        append(ATTACHMENT_CONTEXT_OPEN)?;
        for (index, member) in self.members.iter().enumerate() {
            let path = member.path.to_str().ok_or(StagingError::Manifest)?;
            if path.len() > MAX_STAGED_ATTACHMENT_PATH_BYTES
                || member.path.parent() != Some(self.directory.path())
            {
                return Err(StagingError::Manifest);
            }
            let description = serde_json::to_string(&serde_json::json!({
                "display_name": member.display_name,
                "path": path,
            }))
            .map_err(|_| StagingError::Manifest)?;
            if index != 0 {
                append(",")?;
            }
            // Keep filenames containing an apparent closing tag inside the
            // JSON value. A label must never alter the outer delimiter.
            let description = description.replace('<', "\\u003c").replace('>', "\\u003e");
            append(&description)?;
        }
        append(ATTACHMENT_CONTEXT_CLOSE)
    }

    /// Check the text ceiling and charge the new allocation before copying the
    /// original. The caller still checks the full encoded native frame.
    pub fn native_prompt(
        &self,
        original: &str,
        budget: usize,
        capacity: Arc<Semaphore>,
    ) -> Result<StagedNativePrompt, StagingError> {
        let mut length = 0usize;
        self.prompt_parts(original, |part| {
            length = length
                .checked_add(part.len())
                .filter(|length| *length <= budget)
                .ok_or(StagingError::Budget)?;
            Ok(())
        })?;
        let permits = u32::try_from(length).map_err(|_| StagingError::Budget)?;
        let permit = capacity
            .try_acquire_many_owned(permits)
            .map_err(|_| StagingError::Budget)?;
        let mut text = String::new();
        text.try_reserve_exact(length)
            .map_err(|_| StagingError::Budget)?;
        self.prompt_parts(original, |part| {
            text.push_str(part);
            Ok(())
        })?;
        Ok(StagedNativePrompt {
            text,
            _permit: permit,
        })
    }

    pub fn attachments(
        &self,
    ) -> impl ExactSizeIterator<Item = (&str, &str, &Path, u64, &[u8; 32])> {
        self.members.iter().map(|member| {
            (
                member.attachment_id.as_str(),
                member.display_name.as_str(),
                member.path.as_path(),
                member.size_bytes,
                &member.sha256,
            )
        })
    }

    pub fn discard(self) -> io::Result<()> {
        self.directory.close()
    }

    /// Keep the complete stage owned while blocking descriptor inspection runs.
    /// No verified observation is available until every file has evidence.
    pub async fn inspect_originals(
        self,
        identify: Arc<StagedOriginalIdentifier>,
        deadline: Instant,
        withdrawn: &CancellationToken,
    ) -> Result<
        (
            Self,
            Vec<chapchoo_protocol::conversations::PickedUpOriginal>,
        ),
        StagingError,
    > {
        self.revalidate(deadline, withdrawn).await?;
        let effect = withdrawn.clone();
        let (stage, originals) = tokio::task::spawn_blocking(move || {
            let window = TransferWindow {
                deadline,
                withdrawn: &effect,
            };
            let mut originals = Vec::with_capacity(self.members.len());
            for member in &self.members {
                window.check()?;
                let identity = identify(member.opened.as_fd(), &member.path)?;
                if identity.kind.is_empty()
                    || identity.kind.len() > 64
                    || identity.kind.contains('\0')
                    || !(1..=1024).contains(&identity.volume.len())
                    || !(1..=1024).contains(&identity.file.len())
                {
                    return Err(StagingError::Integrity);
                }
                originals.push(
                    chapchoo_protocol::conversations::PickedUpOriginal {
                        attachment_id: member.attachment_id.clone(),
                        path: if identity.kind == "macos-token-v2" {
                            String::new()
                        } else {
                            member.path.to_str().ok_or(StagingError::Manifest)?.into()
                        },
                        identity_kind: identity.kind,
                        volume_identity: identity.volume,
                        file_identity: identity.file,
                        mac_reference: None,
                    }
                    .encode_location(),
                );
            }
            Ok::<_, StagingError>((self, originals))
        })
        .await
        .map_err(io::Error::other)??;
        stage.revalidate(deadline, withdrawn).await?;
        Ok((stage, originals))
    }

    /// Prepare the saved workspace for native publication while retaining
    /// cleanup ownership. A qualified reader supplies descriptor evidence.
    pub async fn prepare_delivery(
        self,
        identify: Arc<StagedOriginalIdentifier>,
        deadline: Instant,
        withdrawn: &CancellationToken,
    ) -> Result<PreparedStagedOriginals, StagingError> {
        let (stage, originals) = self
            .inspect_originals(identify, deadline, withdrawn)
            .await?;
        let directory = stage.directory.path();
        let parent = directory.parent().ok_or(StagingError::Manifest)?;
        tokio::fs::File::open(directory).await?.sync_all().await?;
        tokio::fs::File::open(parent).await?.sync_all().await?;
        stage.revalidate(deadline, withdrawn).await?;
        Ok(PreparedStagedOriginals { stage, originals })
    }
}

impl AttachmentStagingClient {
    pub fn new(channel: Channel) -> Self {
        Self {
            rpc: ConnectorAttachmentTransferClient::new(channel)
                .max_decoding_message_size(MAX_ATTACHMENT_RPC_BYTES)
                .max_encoding_message_size(MAX_ATTACHMENT_RPC_BYTES),
        }
    }

    /// Interrupt only network waits. The caller still owns started file work
    /// and must drain it before releasing the provisional stage's capacity.
    /// The caller supplies the original transfer deadline and an owned,
    /// harness-readable parent, never a path from an attachment payload.
    pub async fn stage_on_route(
        &mut self,
        pickup: AttachmentPickupRequest,
        credential: &BearerSecret,
        managed_parent: &Path,
        deadline: Instant,
        withdrawn: &CancellationToken,
    ) -> Result<StagedInput, StagingError> {
        if !managed_parent.is_absolute() {
            return Err(StagingError::Manifest);
        }
        let window = TransferWindow {
            deadline,
            withdrawn,
        };
        let mut manifest_rpc = self
            .rpc
            .clone()
            .max_decoding_message_size(MAX_ATTACHMENT_MANIFEST_BYTES);
        let manifest = window
            .wait(manifest_rpc.manifest(request(pickup.clone(), credential, window.remaining()?)?))
            .await??
            .into_inner();
        if manifest.members.is_empty() {
            return Err(StagingError::Manifest);
        }
        // The authorized manifest describes the already-admitted set, not a
        // request to apply present installation limits. Pull bounds every file
        // by its exact declared length; final approval rechecks the whole set.
        validate_manifest(&manifest.members)?;
        window.check()?;
        let directory = tempfile::Builder::new()
            .prefix("chat-input-")
            .tempdir_in(managed_parent)?;
        let mut members = Vec::with_capacity(manifest.members.len());
        for (ordinal, member) in manifest.members.into_iter().enumerate() {
            // Display names are data, never path components.
            let path = directory.path().join(ordinal.to_string());
            let stream = window
                .wait(self.rpc.pull(request(
                    PullInputAttachmentRequest {
                        pickup: Some(pickup.clone()),
                        attachment_id: member.attachment_id.clone(),
                    },
                    credential,
                    window.remaining()?,
                )?))
                .await??
                .into_inner();
            members.push(write_member(path, member, stream, &window).await?);
        }
        window
            .wait(
                self.rpc.verify_staging(request(
                    VerifyInputAttachmentStaging {
                        pickup: Some(pickup),
                        members: members
                            .iter()
                            .map(|member| StagedInputAttachment {
                                attachment_id: member.attachment_id.clone(),
                                size_bytes: member.size_bytes,
                                sha256: member.sha256.to_vec(),
                            })
                            .collect(),
                    },
                    credential,
                    window.remaining()?,
                )?),
            )
            .await??;
        let set = StagedInput { directory, members };
        set.revalidate(window.deadline, withdrawn).await?;
        Ok(set)
    }
}

struct TransferWindow<'a> {
    deadline: Instant,
    withdrawn: &'a CancellationToken,
}
impl TransferWindow<'_> {
    fn remaining(&self) -> Result<Duration, StagingError> {
        if self.withdrawn.is_cancelled() {
            return Err(StagingError::Withdrawn);
        }
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(StagingError::Deadline);
        }
        Ok(remaining)
    }

    fn check(&self) -> Result<(), StagingError> {
        self.remaining().map(|_| ())
    }

    async fn wait<T>(&self, operation: impl Future<Output = T>) -> Result<T, StagingError> {
        tokio::select! {
            biased;
            () = self.withdrawn.cancelled() => Err(StagingError::Withdrawn),
            () = tokio::time::sleep_until(self.deadline) => Err(StagingError::Deadline),
            result = operation => Ok(result),
        }
    }
}

fn request<T>(
    value: T,
    credential: &BearerSecret,
    deadline: Duration,
) -> Result<Request<T>, StagingError> {
    let mut request = Request::new(value);
    request.metadata_mut().insert(
        "authorization",
        format!("Bearer {}", credential.expose())
            .parse()
            .map_err(|_| StagingError::Authorization)?,
    );
    request.set_timeout(deadline);
    Ok(request)
}

fn validate_manifest(members: &[InputAttachmentMember]) -> Result<(), StagingError> {
    let mut identifiers = BTreeSet::new();
    let mut total = 0_u64;
    for member in members {
        if member.sha256.len() != 32
            || member.display_name.trim().is_empty()
            || member.display_name.len() > 1024
            || member.display_name.chars().any(char::is_control)
            || member.attachment_id.len() != 24
            || !member.attachment_id.starts_with("CA")
            || !member
                .attachment_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            || !identifiers.insert(&member.attachment_id)
        {
            return Err(StagingError::Manifest);
        }
        total = total
            .checked_add(member.size_bytes)
            .ok_or(StagingError::Budget)?;
    }
    Ok(())
}

fn same_staged_file(initial: &Metadata, current: &Metadata) -> bool {
    current.is_file()
        && current.nlink() == 1
        && initial.dev() == current.dev()
        && initial.ino() == current.ino()
        && initial.mode() == current.mode()
        && initial.len() == current.len()
        && initial.mtime() == current.mtime()
        && initial.mtime_nsec() == current.mtime_nsec()
        && initial.ctime() == current.ctime()
        && initial.ctime_nsec() == current.ctime_nsec()
}

async fn write_member(
    path: PathBuf,
    member: InputAttachmentMember,
    mut frames: impl Stream<Item = Result<InputAttachmentFrame, Status>> + Unpin,
    window: &TransferWindow<'_>,
) -> Result<StagedMember, StagingError> {
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .read(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .await?;
    let mut written = 0_u64;
    let mut complete = false;
    while let Some(frame) = window.wait(frames.next()).await? {
        let frame = frame?;
        if complete {
            return Err(StagingError::Integrity);
        }
        if frame.complete {
            if !frame.content.is_empty() {
                return Err(StagingError::Integrity);
            }
            complete = true;
            continue;
        }
        if frame.content.is_empty() || frame.content.len() > FRAME_BYTES {
            return Err(StagingError::Integrity);
        }
        written = written
            .checked_add(frame.content.len() as u64)
            .filter(|value| *value <= member.size_bytes)
            .ok_or(StagingError::Integrity)?;
        file.write_all(&frame.content).await?;
        // Tokio may buffer writes even after write_all returns. Drain the
        // issued write before polling the next interruptible network wait.
        file.flush().await?;
    }
    if !complete || written != member.size_bytes {
        return Err(StagingError::Integrity);
    }
    file.flush().await?;
    let mut permissions = file.metadata().await?.permissions();
    permissions.set_readonly(true);
    file.set_permissions(permissions).await?;
    file.sync_all().await?;
    let observation = file.metadata().await?;
    file.rewind().await?;
    let mut reader = (&mut file).take(written.checked_add(1).ok_or(StagingError::Integrity)?);
    let mut buffer = vec![0; FRAME_BYTES];
    let mut digest = Sha256::new();
    let mut measured = 0_u64;
    loop {
        window.check()?;
        let count = reader.read(&mut buffer).await?;
        if count == 0 {
            break;
        }
        measured += count as u64;
        digest.update(&buffer[..count]);
    }
    let sha256: [u8; 32] = digest.finalize().into();
    if measured != written
        || sha256.as_slice() != member.sha256
        || !same_staged_file(&observation, &file.metadata().await?)
    {
        return Err(StagingError::Integrity);
    }
    Ok(StagedMember {
        attachment_id: member.attachment_id,
        display_name: member.display_name,
        path,
        size_bytes: written,
        sha256,
        opened: file,
        measured: observation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chapchoo_protocol::conversations::{
        InputAttachmentManifest,
        connector_attachment_transfer_server::{
            ConnectorAttachmentTransfer, ConnectorAttachmentTransferServer,
        },
    };
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use tokio_stream::wrappers::TcpListenerStream;
    use tonic::{Response, transport::Server};

    struct TransferFixture {
        accept_proof: Arc<AtomicBool>,
        manifest: InputAttachmentManifest,
    }

    #[tonic::async_trait]
    impl ConnectorAttachmentTransfer for TransferFixture {
        async fn manifest(
            &self,
            _: Request<AttachmentPickupRequest>,
        ) -> Result<Response<InputAttachmentManifest>, Status> {
            Ok(Response::new(self.manifest.clone()))
        }

        type PullStream =
            tokio_stream::Iter<std::array::IntoIter<Result<InputAttachmentFrame, Status>, 2>>;

        async fn pull(
            &self,
            request: Request<PullInputAttachmentRequest>,
        ) -> Result<Response<Self::PullStream>, Status> {
            let id = request.into_inner().attachment_id;
            if !self
                .manifest
                .members
                .iter()
                .any(|member| member.attachment_id == id)
            {
                return Err(Status::not_found("Fixture file not found"));
            }
            Ok(Response::new(tokio_stream::iter([
                data(b"test"),
                complete(),
            ])))
        }

        async fn verify_staging(
            &self,
            request: Request<VerifyInputAttachmentStaging>,
        ) -> Result<Response<()>, Status> {
            let value = request.into_inner();
            if !self.accept_proof.load(Ordering::Acquire)
                || value.pickup.map(|pickup| pickup.claim_id).as_deref() != Some("fixture-claim")
                || value.members.len() != self.manifest.members.len()
                || !value
                    .members
                    .iter()
                    .zip(&self.manifest.members)
                    .all(|(actual, expected)| {
                        actual.attachment_id == expected.attachment_id
                            && actual.size_bytes == expected.size_bytes
                            && actual.sha256 == expected.sha256
                    })
            {
                return Err(Status::failed_precondition("No current fixture proof"));
            }
            Ok(Response::new(()))
        }
    }

    #[tokio::test]
    async fn stage_requires_positive_set_acknowledgement_and_discards_rejection()
    -> Result<(), Box<dyn std::error::Error>> {
        let parent = tempfile::tempdir()?;
        let socket = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let endpoint = format!("http://{}", socket.local_addr()?);
        let accept_proof = Arc::new(AtomicBool::new(false));
        let fixture = TransferFixture {
            accept_proof: accept_proof.clone(),
            manifest: InputAttachmentManifest {
                members: vec![member(b"test")],
            },
        };
        let (shutdown, closing) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            Server::builder()
                .add_service(ConnectorAttachmentTransferServer::new(fixture))
                .serve_with_incoming_shutdown(TcpListenerStream::new(socket), async move {
                    let _ = closing.await;
                })
                .await
        });

        let channel = tonic::transport::Endpoint::from_shared(endpoint)?
            .connect()
            .await?;
        let key = BearerSecret::generate()?;
        let mut client = AttachmentStagingClient::new(channel);
        let token = CancellationToken::new();
        let scope = AttachmentPickupRequest {
            source: None,
            operation: None,
            claim_id: "fixture-claim".to_owned(),
        };
        assert!(matches!(
            client
                .stage_on_route(scope.clone(), &key, parent.path(), Instant::now(), &token)
                .await,
            Err(StagingError::Deadline)
        ));
        assert!(matches!(
            client.stage_on_route(scope.clone(), &key, parent.path(), Instant::now() + Duration::from_secs(5), &token).await,
            Err(StagingError::Transport(ref status)) if status.code() == tonic::Code::FailedPrecondition
        ));
        assert!(parent.path().read_dir()?.next().is_none());
        accept_proof.store(true, Ordering::Release);
        let staged = client
            .stage_on_route(
                scope,
                &key,
                parent.path(),
                Instant::now() + Duration::from_secs(5),
                &token,
            )
            .await?;
        let (_, name, generated, size, _) =
            staged.attachments().next().ok_or(StagingError::Manifest)?;
        assert_eq!(name, "../../display-only.txt");
        assert_eq!(generated.file_name(), Some(std::ffi::OsStr::new("0")));
        assert_eq!(size, 4);
        staged.discard()?;
        assert!(parent.path().read_dir()?.next().is_none());
        drop(client);
        let _ = shutdown.send(());
        server.await??;
        Ok(())
    }

    #[tokio::test]
    async fn stages_an_admissible_manifest_larger_than_the_small_rpc_limit()
    -> Result<(), Box<dyn std::error::Error>> {
        use prost::Message;
        let parent = tempfile::tempdir()?;
        let socket = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let endpoint = format!("http://{}", socket.local_addr()?);
        let members = (0..64)
            .map(|ordinal| InputAttachmentMember {
                attachment_id: format!("CA{ordinal:022}"),
                display_name: "n".repeat(1024),
                ..member(b"test")
            })
            .collect::<Vec<_>>();
        chapchoo_domain::check_attachment_input_budget(
            "body",
            members.iter().map(|m| m.display_name.as_str()),
        )?;
        let manifest = InputAttachmentManifest { members };
        assert!(manifest.encoded_len() > MAX_ATTACHMENT_RPC_BYTES);
        let expected = manifest.members.clone();
        let fixture = TransferFixture {
            manifest,
            accept_proof: Arc::new(AtomicBool::new(true)),
        };
        let (shutdown, closing) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            Server::builder()
                .add_service(
                    ConnectorAttachmentTransferServer::new(fixture)
                        .max_encoding_message_size(MAX_ATTACHMENT_MANIFEST_BYTES)
                        .max_decoding_message_size(MAX_ATTACHMENT_RPC_BYTES),
                )
                .serve_with_incoming_shutdown(TcpListenerStream::new(socket), async move {
                    let _ = closing.await;
                })
                .await
        });
        let channel = tonic::transport::Endpoint::from_shared(endpoint)?
            .connect()
            .await?;
        let mut client = AttachmentStagingClient::new(channel);
        let key = BearerSecret::generate()?;
        let stage = client
            .stage_on_route(
                AttachmentPickupRequest {
                    claim_id: "fixture-claim".into(),
                    ..Default::default()
                },
                &key,
                parent.path(),
                Instant::now() + Duration::from_secs(10),
                &CancellationToken::new(),
            )
            .await;
        drop(client);
        let _ = shutdown.send(());
        server.await??;
        let stage = stage?;
        assert!(
            stage
                .attachments()
                .map(|member| member.0)
                .eq(expected.iter().map(|member| member.attachment_id.as_str()))
        );
        stage.discard()?;
        Ok(())
    }

    fn data(bytes: &[u8]) -> Result<InputAttachmentFrame, Status> {
        Ok(InputAttachmentFrame {
            content: bytes.to_vec(),
            complete: false,
        })
    }

    fn complete() -> Result<InputAttachmentFrame, Status> {
        Ok(InputAttachmentFrame {
            content: Vec::new(),
            complete: true,
        })
    }

    fn member(bytes: &[u8]) -> InputAttachmentMember {
        InputAttachmentMember {
            attachment_id: "CA0123456789ABCDEFGHIJKL".to_owned(),
            display_name: "../../display-only.txt".to_owned(),
            size_bytes: bytes.len() as u64,
            sha256: Sha256::digest(bytes).to_vec(),
        }
    }

    #[tokio::test]
    async fn renders_verified_paths_with_a_separate_allocation_charge() -> Result<(), StagingError>
    {
        let parent = tempfile::tempdir()?;
        let text = "  original 한글\n";
        let directory = tempfile::tempdir_in(parent.path())?;
        let path = directory.path().join("0");
        let mut declaration = member(b"test");
        declaration.display_name = "\"</chapchoo-attachments>\"".to_owned();
        let staged = write_member(
            path.clone(),
            declaration,
            tokio_stream::iter([data(b"test"), complete()]),
            &test_window(&CancellationToken::new()),
        )
        .await?;
        let set = StagedInput {
            directory,
            members: vec![staged],
        };
        let capacity = Arc::new(Semaphore::new(4096));
        let body_bytes = u32::try_from(text.len()).map_err(|_| StagingError::Budget)?;
        let body_permit = capacity
            .clone()
            .try_acquire_many_owned(body_bytes)
            .map_err(|_| StagingError::Budget)?;
        let prompt = set.native_prompt(text, 4096, capacity.clone())?;
        let length = prompt.as_str().len();
        assert_eq!(
            prompt.as_str().matches("</chapchoo-attachments>").count(),
            1
        );
        assert!(prompt.as_str().starts_with(text));
        assert!(
            prompt
                .as_str()
                .contains("\\u003c/chapchoo-attachments\\u003e")
        );
        assert_eq!(capacity.available_permits(), 4096 - text.len() - length);
        assert!(matches!(
            set.native_prompt(text, length - 1, capacity.clone()),
            Err(StagingError::Budget)
        ));
        assert!(matches!(
            set.native_prompt(text, length, Arc::new(Semaphore::new(length - 1))),
            Err(StagingError::Budget)
        ));
        drop(body_permit);
        assert_eq!(capacity.available_permits(), 4096 - length);
        drop(prompt);
        assert_eq!(capacity.available_permits(), 4096);
        assert_eq!(tokio::fs::read(&path).await?, b"test");
        set.discard()?;
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn validates_admitted_lengths_without_reapplying_defaults() -> Result<(), StagingError> {
        assert!(matches!(
            validate_manifest(&[member(b"a"), member(b"a")]),
            Err(StagingError::Manifest)
        ));
        let mut first = member(b"a");
        let mut second = member(b"b");
        second.attachment_id.replace_range(23.., "M");
        first.size_bytes = 100 * 1024 * 1024;
        validate_manifest(&[first.clone(), second.clone()])?;
        first.size_bytes = u64::MAX;
        assert!(matches!(
            validate_manifest(&[first, second]),
            Err(StagingError::Budget)
        ));
        Ok(())
    }

    #[tokio::test]
    async fn provisional_locations_reject_edit_replacement_rename_and_redirect()
    -> Result<(), StagingError> {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let root = tempfile::tempdir()?;
        let token = CancellationToken::new();
        let window = test_window(&token);
        for change in ["edit", "replace", "rename", "redirect"] {
            let directory = tempfile::tempdir_in(root.path())?;
            let path = directory.path().join("0");
            let measured = write_member(
                path.clone(),
                member(b"same"),
                tokio_stream::iter([data(b"same"), complete()]),
                &window,
            )
            .await?;
            let set = StagedInput {
                directory,
                members: vec![measured],
            };
            set.revalidate(window.deadline, &token).await?;
            match change {
                "edit" => {
                    tokio::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                        .await?;
                    tokio::fs::write(&path, b"edit").await?;
                    tokio::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400))
                        .await?;
                }
                "replace" => {
                    let replacement = path.with_file_name("replacement");
                    tokio::fs::write(&replacement, b"same").await?;
                    tokio::fs::set_permissions(
                        &replacement,
                        std::fs::Permissions::from_mode(0o400),
                    )
                    .await?;
                    tokio::fs::rename(replacement, &path).await?;
                }
                "rename" => tokio::fs::rename(&path, path.with_file_name("moved")).await?,
                _ => {
                    let moved = path.with_file_name("moved");
                    tokio::fs::rename(&path, &moved).await?;
                    symlink(moved, &path)?;
                }
            }
            assert!(
                set.revalidate(window.deadline, &token).await.is_err(),
                "{change} passed provisional revalidation",
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn only_preserved_qualified_originals_survive_owner_drop() -> Result<(), StagingError> {
        let root = tempfile::tempdir()?;
        for (qualified, submit) in [(false, false), (true, false), (true, true)] {
            let token = CancellationToken::new();
            let directory = tempfile::tempdir_in(root.path())?;
            let path = directory.path().join("0");
            let window = test_window(&token);
            let staged = write_member(
                path.clone(),
                member(b"exact"),
                tokio_stream::iter([data(b"exact"), complete()]),
                &window,
            )
            .await?;
            let result = StagedInput {
                directory,
                members: vec![staged],
            }
            .prepare_delivery(
                Arc::new(move |_: BorrowedFd<'_>, _| {
                    Ok(StagedOriginalIdentity {
                        kind: "test-only".into(),
                        volume: if qualified { vec![1] } else { vec![] },
                        file: vec![2],
                    })
                }),
                window.deadline,
                &token,
            )
            .await;
            if submit {
                let originals = result?.preserve();
                assert_eq!(originals.len(), 1);
                assert_eq!(Path::new(&originals[0].path), path);
                assert_eq!(tokio::fs::read(&path).await?, b"exact");
            } else if !qualified {
                assert!(matches!(result, Err(StagingError::Integrity)));
                assert!(!path.exists());
            } else {
                let provisional = result?;
                assert!(path.exists());
                token.cancel();
                // Dropped by any proven pre-submit exit, e.g. route withdrawal.
                drop(provisional);
                assert!(!path.exists());
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn only_matching_length_and_digest_produce_a_member() -> Result<(), StagingError> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("0");
        let expected = member(b"test");
        let token = CancellationToken::new();
        let window = test_window(&token);
        let staged = write_member(
            path.clone(),
            expected.clone(),
            tokio_stream::iter([data(b"te"), data(b"st"), complete()]),
            &window,
        )
        .await?;
        assert_eq!(staged.path, path);
        assert_eq!(tokio::fs::read(path).await?, b"test");
        for (ordinal, data) in [b"tas".as_slice(), b"fake".as_slice(), b"tests".as_slice()]
            .into_iter()
            .enumerate()
        {
            let path = root.path().join(format!("reject-{ordinal}"));
            assert!(matches!(
                write_member(
                    path,
                    expected.clone(),
                    tokio_stream::iter([self::data(data), complete()]),
                    &window,
                )
                .await,
                Err(StagingError::Integrity)
            ));
        }
        assert!(matches!(
            write_member(
                root.path().join("missing-completion"),
                expected.clone(),
                tokio_stream::iter([data(b"test")]),
                &window,
            )
            .await,
            Err(StagingError::Integrity)
        ));
        assert!(matches!(
            write_member(
                root.path().join("repeated-completion"),
                expected,
                tokio_stream::iter([data(b"test"), complete(), complete()]),
                &window,
            )
            .await,
            Err(StagingError::Integrity)
        ));
        Ok(())
    }

    fn test_window(token: &CancellationToken) -> TransferWindow<'_> {
        TransferWindow {
            deadline: Instant::now() + Duration::from_secs(5),
            withdrawn: token,
        }
    }

    #[tokio::test]
    async fn withdrawn_route_cannot_treat_a_terminal_frame_as_success() -> Result<(), StagingError>
    {
        let root = tempfile::tempdir()?;
        let token = CancellationToken::new();
        let window = test_window(&token);
        let observed = token.clone();
        let frames = tokio_stream::once(data(b"test")).chain(tokio_stream::iter([complete()]).map(
            move |frame| {
                observed.cancel();
                frame
            },
        ));
        assert!(matches!(
            write_member(
                root.path().join("withdrawn"),
                member(b"test"),
                frames,
                &window
            )
            .await,
            Err(StagingError::Withdrawn)
        ));
        Ok(())
    }
}
