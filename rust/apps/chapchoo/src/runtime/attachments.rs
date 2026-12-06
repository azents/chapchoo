//! One private Hosted byte plane per process; logical roles share its adapter.
use super::*;
use chapchoo_persistence::{BlobOverrides, ChatBlobConnection, Store};
use chapchoo_service::{
    AttachmentRetirementWorker, AttachmentRetryVerifier, ConnectorAttachmentData, S3ChatUploads,
    S3ConnectionSource, S3UploadError, S3UploadRuntime,
};
use std::num::{NonZeroU64, NonZeroUsize};

const CAPACITY: NonZeroUsize = NonZeroUsize::new(4).unwrap();
const MAX_OBJECT_BYTES: NonZeroU64 = NonZeroU64::new(25 * 1024 * 1024).unwrap();
const MAX_PREVIEW_BYTES: NonZeroU64 = NonZeroU64::new(640 * 1024).unwrap();
const TRANSFER_DEADLINE: Duration = Duration::from_secs(120);

pub(super) struct Hosted {
    store: Store,
    overrides: Arc<BlobOverrides>,
    bound: S3ConnectionSource,
}

impl Hosted {
    pub(super) fn start(
        store: &Store,
        overrides: Arc<BlobOverrides>,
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
        let upload_runtime =
            S3UploadRuntime::new(store.clone(), CAPACITY, MAX_OBJECT_BYTES, TRANSFER_DEADLINE)?;
        let draining = upload_runtime.clone();
        let shutdown = stop.clone();
        tasks.spawn(async move {
            shutdown.cancelled().await;
            draining.drain_uploads().await?;
            Ok(())
        });
        let bound = S3ConnectionSource::new(upload_runtime.clone(), overrides.clone(), {
            let store = store.clone();
            let overrides = overrides.clone();
            let upload_runtime = upload_runtime.clone();
            move || {
                let (store, overrides, runtime) =
                    (store.clone(), overrides.clone(), upload_runtime.clone());
                async move { bound_storage(&store, overrides, &runtime).await }
            }
        });
        // Client owns pending expiry and retirement. A co-selected Control
        // shares the same adapter, not another worker.
        if groups.contains(ServiceGroup::Client) {
            let mut worker = AttachmentRetirementWorker::start_hosted({
                let store = store.clone();
                let overrides = overrides.clone();
                move || {
                    let (store, overrides, runtime) =
                        (store.clone(), overrides.clone(), upload_runtime.clone());
                    async move { maintenance_storage(&store, overrides, &runtime).await }
                }
            })?;
            let stop = stop.clone();
            tasks.spawn(async move {
                stop.cancelled().await;
                worker.finish().await?;
                Ok(())
            });
        }
        Ok(Some(Self {
            store: store.clone(),
            overrides,
            bound,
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
            .with_live_hosted_mount()
            .with_attachment_staging(|_, _| true)
            .with_attachment_forwarding(|_, _| true)
    }

    pub(super) fn input(
        &self,
        input: chapchoo_service::ConversationInputService,
    ) -> Result<chapchoo_service::ConversationInputService, AppError> {
        let retry = AttachmentRetryVerifier::new(self.bound.clone(), CAPACITY, TRANSFER_DEADLINE)
            .ok_or("Invalid attachment Retry resource bounds")?;
        Ok(input
            .with_attachment_retry(retry)
            .with_live_blob_admission(self.overrides.clone()))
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
                self.bound.clone(),
                admission,
                CAPACITY,
                TRANSFER_DEADLINE,
            )
            .with_hosted_admission(computers.clone())
            .with_originals(computers, delivery),
        )
    }

    pub(super) fn capture(
        &self,
        services: chapchoo_rpc::ConversationCaptureServices,
    ) -> Result<chapchoo_rpc::ConversationCaptureServices, AppError> {
        let data = ConnectorAttachmentData::new(
            self.store.clone(),
            self.bound.clone(),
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
        chapchoo_rpc::ServerToolServices::new(
            owner.with_hosted_attachment_publication(self.bound.clone(), MAX_PREVIEW_BYTES),
            admission,
        )
        .with_attachment_ingress()
        .0
    }
}

async fn bound_storage(
    store: &Store,
    overrides: Arc<BlobOverrides>,
    runtime: &S3UploadRuntime,
) -> Result<S3ChatUploads, S3UploadError> {
    let endpoint = overrides
        .deployment_endpoint()?
        .ok_or(S3UploadError::Configuration)?;
    let effective = store
        .resolve_bound_chat_blob_connection(&overrides)
        .await?
        .filter(|effective| effective.endpoint == endpoint)
        .ok_or(S3UploadError::Configuration)?;
    let client = sdk_client(&effective);
    runtime.connect_blob(client, overrides, effective)
}

async fn maintenance_storage(
    store: &Store,
    overrides: Arc<BlobOverrides>,
    runtime: &S3UploadRuntime,
) -> Result<S3ChatUploads, S3UploadError> {
    if let Some(candidate) = store
        .initial_deployment_chat_blob_connection(&overrides)
        .await?
    {
        let endpoint = overrides.deployment_endpoint()?;
        if endpoint.as_ref() != Some(&candidate.endpoint) {
            return Err(S3UploadError::Configuration);
        }
        let client = sdk_client(&candidate);
        check_initial_connection(&client, &candidate).await?;
        let effective = store
            .bind_checked_chat_blob_connection(&overrides, &candidate)
            .await?;
        return runtime.connect_blob(client, overrides, effective);
    }
    bound_storage(store, overrides, runtime).await
}

async fn check_initial_connection(
    client: &aws_sdk_s3::Client,
    candidate: &ChatBlobConnection,
) -> Result<(), S3UploadError> {
    use aws_sdk_s3::error::ProvideErrorMetadata;

    for namespace in ["pending", "previews"] {
        // Request one narrow page, never a bucket-wide list or a write.
        // The response carries no proof about permissions other than listing.
        client
            .list_objects_v2()
            .bucket(&candidate.bucket)
            .prefix(format!(
                "{}/{namespace}/connection-check/",
                candidate.prefix
            ))
            .max_keys(1)
            .send()
            .await
            .map_err(|failure| {
                let reason = match failure
                    .as_service_error()
                    .and_then(ProvideErrorMetadata::code)
                {
                    Some(
                        "AccessDenied"
                        | "InvalidAccessKeyId"
                        | "SignatureDoesNotMatch"
                        | "InvalidToken"
                        | "ExpiredToken",
                    ) => "access_denied",
                    Some("NoSuchBucket") => "bucket_not_found",
                    _ => "request_unconfirmed",
                };
                tracing::warn!(reason, "Hosted attachment initial connection check failed");
                S3UploadError::Unconfirmed
            })?;
    }
    Ok(())
}

fn sdk_client(effective: &ChatBlobConnection) -> aws_sdk_s3::Client {
    crate::config::attachment_s3_client(
        &effective.endpoint,
        effective.region.clone(),
        effective.access_key_id.to_string(),
        effective.secret_access_key.to_string(),
        effective
            .session_token
            .as_ref()
            .map(|token| token.as_str().to_owned()),
    )
}
