//! Derivative-only ingress into one owned `send` invocation.
use super::*;
use crate::{
    AttachmentByteStore, ConversationDeliveryTarget, ConversationMessageScope, DomainReason,
    S3ConnectionSource,
};
use chapchoo_persistence::{
    AgentAttachmentFile, AttachmentPublicationScope, ConversationMessageReceipt,
    PreparedAgentAttachmentSend, Store,
};
use std::num::NonZeroU64;
use tokio::{
    io::AsyncRead,
    sync::{mpsc, oneshot},
};

#[derive(Clone)]
pub struct AgentAttachmentLaunch {
    pub execution_id: String,
    pub operation_id: String,
    pub target: ConversationDeliveryTarget,
}

impl AgentAttachmentLaunch {
    fn scope<'a>(&'a self, caller: &'a ServerToolScope) -> AttachmentPublicationScope<'a> {
        AttachmentPublicationScope {
            recipient: ConversationMessageScope {
                agent_id: &caller.agent_id,
                conversation_id: &caller.conversation_id,
            },
            launch_operation_id: &self.operation_id,
            execution_id: &self.execution_id,
            target: &self.target,
        }
    }
}

pub struct AgentAttachmentCall {
    pub invocation: ToolInvocation,
    pub preview: AgentPreviewIngress,
    pub commit: AgentAttachmentCommit,
}

/// Only the invocation control receives this single-use signal.
pub struct AgentAttachmentCommit(oneshot::Sender<()>);

impl AgentAttachmentCommit {
    /// Submit a commit request after local launch and receipt-order checks.
    /// A successful submission is not a receipt or durable settlement.
    pub fn request(self) -> Result<(), ServiceError> {
        self.0.send(()).map_err(|()| closed())
    }
}

/// This handle has no operation that can request publication.
#[derive(Clone)]
pub struct AgentPreviewIngress(mpsc::Sender<PreviewWrite>);

impl AgentPreviewIngress {
    /// The ingress transfers a bounded derivative reader, not the original.
    /// The ServerTools invocation owns an admitted write past waiter loss.
    pub async fn write(
        &self,
        caller: ServerToolScope,
        launch: AgentAttachmentLaunch,
        ordinal: usize,
        declared_bytes: NonZeroU64,
        derivative: impl AsyncRead + Send + Unpin + 'static,
    ) -> Result<(), ServiceError> {
        let (reply, result) = oneshot::channel();
        self.0
            .try_send(PreviewWrite {
                caller,
                launch,
                ordinal,
                declared_bytes,
                reader: Box::new(derivative),
                reply,
            })
            .map_err(|error| match error {
                mpsc::error::TrySendError::Closed(_) => closed(),
                mpsc::error::TrySendError::Full(_) => {
                    ServiceError::domain(DomainReason::CapacityExhausted)
                }
            })?;
        result.await.map_err(|_| closed())?
    }
}

struct PreviewWrite {
    caller: ServerToolScope,
    launch: AgentAttachmentLaunch,
    ordinal: usize,
    declared_bytes: NonZeroU64,
    reader: Box<dyn AsyncRead + Send + Unpin>,
    reply: oneshot::Sender<Result<(), ServiceError>>,
}

#[derive(Clone)]
pub(super) struct Publication {
    pub(super) storage: PublicationStorage,
    pub(super) preview_ceiling: NonZeroU64,
}

#[derive(Clone)]
pub(super) enum PublicationStorage {
    Fixed(AttachmentByteStore),
    Hosted(S3ConnectionSource),
}

pub(super) struct Work {
    publication: Publication,
    launch: AgentAttachmentLaunch,
    files: Vec<AgentAttachmentFile>,
    previews: mpsc::Receiver<PreviewWrite>,
    commit: oneshot::Receiver<()>,
}

redacted!(
    AgentAttachmentLaunch,
    AgentAttachmentCall,
    AgentAttachmentCommit,
    AgentPreviewIngress
);

fn closed() -> ServiceError {
    ServiceError::domain(DomainReason::InvalidTransition)
}

impl Work {
    pub(super) fn new(
        publication: Publication,
        launch: AgentAttachmentLaunch,
        files: Vec<AgentAttachmentFile>,
    ) -> (Self, AgentPreviewIngress, AgentAttachmentCommit) {
        let (preview, previews) = mpsc::channel(1);
        let (finish, commit) = oneshot::channel();
        (
            Self {
                publication,
                launch,
                files,
                previews,
                commit,
            },
            AgentPreviewIngress(preview),
            AgentAttachmentCommit(finish),
        )
    }

    pub(super) fn metadata_bytes(&self) -> usize {
        self.files.iter().fold(
            self.launch
                .execution_id
                .len()
                .saturating_add(self.launch.operation_id.len())
                .saturating_add(self.launch.target.snapshot.as_str().len())
                .saturating_add(self.launch.target.native_session.as_str().len()),
            |total, file| {
                [
                    std::mem::size_of::<AgentAttachmentFile>(),
                    file.display_name.len(),
                    file.original_path.len(),
                    file.identity_kind.len(),
                    file.volume_identity.len(),
                    file.file_identity.len(),
                ]
                .into_iter()
                .fold(total, usize::saturating_add)
            },
        )
    }

    pub(super) async fn authorize(&self, caller: &ServerToolScope) -> Result<(), ServiceError> {
        Ok(self
            .publication
            .store()
            .check_attachment_publication_scope_for_storage(
                &caller.source(),
                &self.launch.scope(caller),
                matches!(self.publication.storage, PublicationStorage::Hosted(_)),
            )
            .await?)
    }

    pub(super) async fn execute(
        &mut self,
        request: &ServerToolRequest,
        cancellation: ToolCancellation,
    ) -> Result<Vec<u8>, ServiceError> {
        let action = backend::action(&request.name, &request.arguments)
            .map_err(|_| ServiceError::domain(DomainReason::InvalidInput))?;
        if cancellation.is_cancelled() {
            return Err(closed());
        }
        let caller = &request.scope;
        let store = self.publication.store();
        let files = std::mem::take(&mut self.files);
        let route = caller.source();
        let scope = self.launch.scope(caller);
        let (prepared, bytes) = match &self.publication.storage {
            PublicationStorage::Fixed(bytes) => (
                store
                    .reserve_agent_attachment_send(&route, scope, action, files)
                    .await?,
                bytes.clone(),
            ),
            PublicationStorage::Hosted(source) => {
                self.authorize(caller).await?;
                let storage = tokio::select! {
                    biased;
                    _ = cancellation.cancelled() => return Err(closed()),
                    storage = source.resolve() => storage.map_err(ServiceError::infrastructure)?,
                };
                if cancellation.is_cancelled() {
                    return Err(closed());
                }
                let admission = storage.blob_admission().ok_or_else(closed)?;
                let prepared = store
                    .reserve_checked_agent_attachment_send(
                        &route, scope, action, files, &admission, true,
                    )
                    .await?;
                (prepared, AttachmentByteStore::S3(storage))
            }
        };
        let result = self
            .await_commit(caller, &prepared, &bytes, cancellation)
            .await;
        match result {
            Ok(receipt) => backend::send_result(Some(receipt)),
            Err(primary) => {
                // Exact abandonment also safely handles a lost commit
                // response: it cannot delete a receipt that won the race.
                if let Err(cleanup) = self
                    .publication
                    .store()
                    .abandon_agent_attachment_send(&prepared)
                    .await
                {
                    return Err(ServiceError::infrastructure(CleanupFailure {
                        _primary: primary,
                        cleanup,
                    }));
                }
                Err(primary)
            }
        }
    }

    async fn await_commit(
        &mut self,
        caller: &ServerToolScope,
        prepared: &PreparedAgentAttachmentSend,
        bytes: &AttachmentByteStore,
        cancellation: ToolCancellation,
    ) -> Result<ConversationMessageReceipt, ServiceError> {
        let mut previews_open = true;
        loop {
            tokio::select! {
                biased;
                _ = cancellation.cancelled() => return Err(closed()),
                signal = &mut self.commit => {
                    self.previews.close();
                    signal.map_err(|_| closed())?;
                    // This is the local cutoff. Once dispatched, the DB
                    // transaction owns settlement and rechecks the live launch.
                    if cancellation.is_cancelled() {
                        return Err(closed());
                    }
                    return Ok(self.publication.store()
                        .commit_agent_attachment_send(&caller.source(), prepared).await?);
                }
                write = self.previews.recv(), if previews_open => {
                    if let Some(write) = write {
                        self.publication.write(bytes, prepared, write, &cancellation).await;
                    } else {
                        previews_open = false;
                    }
                }
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("Agent attachment publication and exact abandonment both failed")]
struct CleanupFailure {
    _primary: ServiceError,
    #[source]
    cleanup: chapchoo_persistence::StoreError,
}

impl Publication {
    fn store(&self) -> &Store {
        match &self.storage {
            PublicationStorage::Fixed(AttachmentByteStore::Filesystem(store)) => store.metadata(),
            PublicationStorage::Fixed(AttachmentByteStore::S3(store)) => store.metadata(),
            PublicationStorage::Hosted(source) => source.metadata(),
        }
    }
    async fn write(
        &self,
        bytes: &AttachmentByteStore,
        prepared: &PreparedAgentAttachmentSend,
        write: PreviewWrite,
        stop: &ToolCancellation,
    ) {
        let PreviewWrite {
            caller,
            launch,
            ordinal,
            declared_bytes,
            reader,
            reply,
        } = write;
        let source = caller.source();
        let result = async {
            self.store()
                .check_agent_attachment_preparation(&source, &launch.scope(&caller), prepared)
                .await?;
            if stop.is_cancelled() {
                return Err(closed());
            }
            match bytes {
                AttachmentByteStore::Filesystem(store) => store
                    .write_agent_preview(
                        &source,
                        prepared,
                        ordinal,
                        declared_bytes,
                        self.preview_ceiling,
                        reader,
                    )
                    .await
                    .map_err(ServiceError::infrastructure),
                AttachmentByteStore::S3(store) => store
                    .write_agent_preview(
                        &source,
                        prepared,
                        ordinal,
                        declared_bytes,
                        self.preview_ceiling,
                        reader,
                    )
                    .await
                    .map_err(ServiceError::infrastructure),
            }
        }
        .await;
        let _ = reply.send(result);
    }
}
