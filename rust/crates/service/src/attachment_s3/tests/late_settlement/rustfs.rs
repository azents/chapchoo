//! Provider-level verification against a disposable RustFS instance, not a stub.
use super::*;
use aws_sdk_s3::config::{
    ConfigBag, Intercept, RuntimeComponents,
    interceptors::BeforeDeserializationInterceptorContextRef,
};
use aws_sdk_s3::types::{BucketVersioningStatus, VersioningConfiguration};
use std::sync::{OnceLock, atomic::AtomicUsize};

const BUCKET: &str = "chapchoo-attachment-fixture";
const UNACKNOWLEDGED: &[u8] = b"Committed without an application receipt";

#[derive(Debug, Default)]
struct LosePutAcknowledgement {
    attempts: AtomicUsize,
    committed_version: OnceLock<String>,
}

#[derive(Debug)]
struct LosePutResponse(Arc<LosePutAcknowledgement>);

impl Intercept for LosePutResponse {
    fn name(&self) -> &'static str {
        "LosePutResponse"
    }

    fn read_before_deserialization(
        &self,
        context: &BeforeDeserializationInterceptorContextRef<'_>,
        _: &RuntimeComponents,
        _: &mut ConfigBag,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.0.attempts.fetch_add(1, Ordering::Relaxed);
        let response = context.response();
        if response.status().is_success()
            && let Some(version) = response.headers().get("x-amz-version-id")
        {
            let _ = self.0.committed_version.set(version.to_owned());
        }
        // The test sees the real response; the production adapter must not.
        Err(io::Error::new(io::ErrorKind::TimedOut, "Fixture dropped the PUT response").into())
    }
}

#[tokio::test]
#[ignore = "requires testenv/chapchoo/run-rustfs-attachments.sh and disposable Docker storage"]
async fn actual_rustfs_keeps_verified_uploads_and_retires_exact_versions() -> Result<(), TestError>
{
    assert_eq!(
        std::env::var("CHAPCHOO_TEST_RUSTFS_AUTHORIZED").as_deref(),
        Ok("disposable")
    );
    let s3 = Client::from_conf(
        S3Config::new()
            .behavior_version(BehaviorVersion::latest())
            .region(Region::new("us-east-1"))
            .credentials_provider(Credentials::new(
                std::env::var("RUSTFS_ACCESS_KEY")?,
                std::env::var("RUSTFS_SECRET_KEY")?,
                None,
                None,
                "disposable-rustfs",
            ))
            .endpoint_url("https://127.0.0.1:9000")
            .force_path_style(true)
            .build(),
    );
    timeout(Duration::from_secs(30), async {
        loop {
            if s3.list_buckets().send().await.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .map_err(|_| "Disposable RustFS did not answer")?;
    timeout(Duration::from_secs(60), exercise(s3)).await?
}

async fn exercise(s3: Client) -> Result<(), TestError> {
    s3.create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .map_err(|_| "Disposable bucket creation failed")?;
    s3.put_bucket_versioning()
        .bucket(BUCKET)
        .versioning_configuration(
            VersioningConfiguration::builder()
                .status(BucketVersioningStatus::Enabled)
                .build(),
        )
        .send()
        .await
        .map_err(|_| "Disposable bucket versioning failed")?;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("rustfs.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([67; 32]),
    )?)?);
    prepare_sqlite(&path, &cipher)?;
    let store = Store::connect_sqlite(path.clone(), cipher.clone()).await?;
    let (owner, agent_id, conversation_id) = seed_conversation(&store).await?;
    let scope = ChatUploadScope {
        agent_id: &agent_id,
        conversation_id: &conversation_id,
    };
    let adapter = S3ChatUploads::new(
        store.clone(),
        s3.clone(),
        BUCKET.into(),
        "fixture".into(),
        num::NonZeroUsize::MIN,
        num::NonZeroU64::new(2 * PART_BYTES as u64).ok_or("Invalid ceiling")?,
        Duration::from_secs(20),
    )?;
    let png = base64::engine::general_purpose::STANDARD.decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAAD0lEQVR4nGNgEnzw1IUNAAclAiP4mmERAAAAAElFTkSuQmCC",
    )?;
    let large = vec![b'x'; PART_BYTES + 17];
    let image = adapter
        .upload(&owner, &scope, "fixture.png", None, png.as_slice())
        .await?;
    let multipart = adapter
        .upload(&owner, &scope, "large.bin", None, large.as_slice())
        .await?;
    assert_ne!(image.upload_id, multipart.upload_id);
    let fault = Arc::new(LosePutAcknowledgement::default());
    let faulted_adapter = S3ChatUploads {
        s3: Client::from_conf(
            s3.config()
                .to_builder()
                .interceptor(LosePutResponse(fault.clone()))
                .build(),
        ),
        ..adapter.clone()
    };
    assert!(matches!(
        faulted_adapter
            .upload(&owner, &scope, "lost-response.bin", None, UNACKNOWLEDGED)
            .await,
        Err(S3UploadError::Unconfirmed)
    ));
    assert_eq!(fault.attempts.load(Ordering::Relaxed), 1);
    let committed_version = fault
        .committed_version
        .get()
        .ok_or("Versioned RustFS did not acknowledge the actual PUT")?;
    assert!(store.chat_object_retirements(10).await?.is_empty());
    let now = crate::AcceptanceTime::System.now()?;
    store
        .request_lifecycle(
            &owner,
            &agent_id,
            &LifecycleRequest {
                request_id: "remove-rustfs-fixture".into(),
                expected_request_id: "create".into(),
                action: LifecycleAction::Delete,
            },
            now,
        )
        .await?;
    assert_eq!(
        store
            .force_remove_agent(&owner, &agent_id, "remove-rustfs-fixture", now)
            .await?,
        AgentRemoval::Removed
    );
    let reopened = Store::connect_sqlite(path, cipher).await?;
    let records = reopened.chat_object_retirements(10).await?;
    assert_eq!(records.len(), 4);
    let mut verified = [false; 3];
    let mut uncertain_key = None;
    for record in &records {
        let Some(PendingS3Write::Published {
            version_id: Some(version),
        }) = record.s3_write()
        else {
            assert!(matches!(record.s3_write(), Some(PendingS3Write::PutMayRun)));
            assert_eq!(record.namespace(), ChatObjectNamespace::Pending);
            assert!(uncertain_key.is_none());
            uncertain_key = Some(adapter.storage_key(record.namespace(), &record.object_key()));
            continue;
        };
        let key = adapter.storage_key(record.namespace(), &record.object_key());
        let object = s3
            .get_object()
            .bucket(BUCKET)
            .key(&key)
            .version_id(version)
            .send()
            .await
            .map_err(|_| "Exact version GET failed")?;
        assert_eq!(object.version_id(), Some(version.as_str()));
        let bytes = object
            .body
            .collect()
            .await
            .map_err(|_| "Version body unavailable")?
            .into_bytes();
        match record.namespace() {
            ChatObjectNamespace::Preview => {
                assert!(
                    bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.as_ref() != png.as_slice()
                );
                verified[0] = true;
            }
            ChatObjectNamespace::Pending if bytes.len() == large.len() => {
                assert_eq!(bytes.as_ref(), large.as_slice());
                verified[1] = true;
            }
            ChatObjectNamespace::Pending => {
                assert_eq!(bytes.as_ref(), png.as_slice());
                verified[2] = true;
            }
        }
    }
    assert_eq!(verified, [true; 3]);
    let key = uncertain_key.ok_or("Unacknowledged PUT was not retained")?;
    let worker = S3ChatUploads {
        metadata: reopened.clone(),
        ..adapter
    };
    assert_eq!(worker.retire_settled_batch(10).await?, 3);
    let remaining = reopened.chat_object_retirements(10).await?;
    assert_eq!(remaining.len(), 1);
    assert!(matches!(
        remaining[0].s3_write(),
        Some(PendingS3Write::PutMayRun)
    ));
    let preserved = s3
        .get_object()
        .bucket(BUCKET)
        .key(key)
        .version_id(committed_version)
        .send()
        .await
        .map_err(|_| "The retirement worker removed the unacknowledged object")?;
    assert_eq!(preserved.version_id(), Some(committed_version.as_str()));
    assert_eq!(
        preserved.body.collect().await?.into_bytes().as_ref(),
        UNACKNOWLEDGED
    );
    Ok(())
}
