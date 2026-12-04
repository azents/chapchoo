//! One private Hosted byte plane per process; logical roles share its adapter.
use super::*;
use chapchoo_persistence::Store;
use chapchoo_service::{
    AttachmentByteStore, AttachmentRetirementWorker, AttachmentRetryVerifier,
    ConnectorAttachmentData,
};
use std::num::{NonZeroU64, NonZeroUsize};

const CAPACITY: NonZeroUsize = NonZeroUsize::new(4).unwrap();
const MAX_OBJECT_BYTES: NonZeroU64 = NonZeroU64::new(25 * 1024 * 1024).unwrap();
const MAX_PREVIEW_BYTES: NonZeroU64 = NonZeroU64::new(640 * 1024).unwrap();
const TRANSFER_DEADLINE: Duration = Duration::from_secs(120);

pub(super) struct Hosted {
    store: Store,
    bytes: AttachmentByteStore,
    enabled: bool,
}

impl Hosted {
    pub(super) fn start(
        store: &Store,
        options: &ServeOptions,
        groups: ServiceGroups,
        stop: &CancellationToken,
        tasks: &mut BackendTasks,
    ) -> Result<Option<Self>, AppError> {
        if options.standalone_docker
            || !(groups.contains(ServiceGroup::Client) || groups.contains(ServiceGroup::Control))
        {
            return Ok(None);
        }
        let Some(storage) = crate::config::attachment_s3(
            store.clone(),
            CAPACITY,
            MAX_OBJECT_BYTES,
            TRANSFER_DEADLINE,
        )?
        else {
            return Ok(None);
        };
        let draining = storage.clone();
        let shutdown = stop.clone();
        tasks.spawn(async move {
            shutdown.cancelled().await;
            draining.drain_uploads().await?;
            Ok(())
        });
        let bytes = AttachmentByteStore::S3(storage);
        // Client owns pending expiry and retirement. A co-selected Control
        // shares the same adapter, not another worker.
        if groups.contains(ServiceGroup::Client) {
            let mut worker = AttachmentRetirementWorker::start(bytes.clone())?;
            let stop = stop.clone();
            tasks.spawn(async move {
                stop.cancelled().await;
                worker.finish().await?;
                Ok(())
            });
        }
        Ok(Some(Self {
            store: store.clone(),
            bytes,
            enabled: crate::config::attachment_admission()?,
        }))
    }

    pub(super) fn processor(
        &self,
        processor: chapchoo_rpc::ConversationControlProcessor,
    ) -> chapchoo_rpc::ConversationControlProcessor {
        // This composition supplies the private store. The pinned live
        // Connector must still opt in to staging and affirm original identity
        // on the exact observation before the processor can request a grant.
        processor
            .with_attachment_staging(|_, _| true)
            .with_attachment_forwarding(|_, _| true)
    }

    pub(super) fn input(
        &self,
        input: chapchoo_service::ConversationInputService,
    ) -> Result<chapchoo_service::ConversationInputService, AppError> {
        let retry = AttachmentRetryVerifier::new(self.bytes.clone(), CAPACITY, TRANSFER_DEADLINE)
            .ok_or("Invalid attachment Retry resource bounds")?;
        Ok(input
            .with_attachment_retry(retry)
            .with_hosted_attachment_admission(self.enabled))
    }

    pub(super) fn conversations(
        &self,
        services: chapchoo_rpc::ConversationServices,
        admission: Arc<AtomicBool>,
        computers: Arc<chapchoo_service::ComputersService>,
        delivery: chapchoo_rpc::PeerDelivery,
    ) -> chapchoo_rpc::ConversationServices {
        services.with_attachment_uploads(
            chapchoo_rpc::ChatAttachmentUploadServices::new(
                self.bytes.clone(),
                admission,
                CAPACITY,
                TRANSFER_DEADLINE,
            )
            .with_hosted_admission(self.enabled, computers.clone())
            .with_originals(computers, delivery),
        )
    }

    pub(super) fn capture(
        &self,
        services: chapchoo_rpc::ConversationCaptureServices,
    ) -> Result<chapchoo_rpc::ConversationCaptureServices, AppError> {
        let data = ConnectorAttachmentData::new(
            self.store.clone(),
            self.bytes.clone(),
            CAPACITY,
            TRANSFER_DEADLINE,
        )
        .ok_or("Invalid attachment transfer resource bounds")?;
        Ok(services.with_attachment_data(data).with_attachment_pickup())
    }

    pub(super) fn tools(
        &self,
        owner: chapchoo_service::ServerTools,
        admission: Arc<AtomicBool>,
    ) -> chapchoo_rpc::ServerToolServices {
        if !self.enabled {
            return chapchoo_rpc::ServerToolServices::new(owner, admission);
        }
        chapchoo_rpc::ServerToolServices::new(
            owner.with_attachment_publication(self.bytes.clone(), MAX_PREVIEW_BYTES),
            admission,
        )
        .with_attachment_ingress()
        .0
    }
}
