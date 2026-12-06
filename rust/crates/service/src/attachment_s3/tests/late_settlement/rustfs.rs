//! Provider-level verification against a disposable RustFS instance, not a stub.
use super::*;
use aws_sdk_s3::config::{
    ConfigBag, Intercept, RuntimeComponents,
    interceptors::{
        BeforeDeserializationInterceptorContextRef, BeforeTransmitInterceptorContextRef,
    },
};
use aws_sdk_s3::types::{BucketVersioningStatus, VersioningConfiguration};
use std::{
    io::Write as _,
    os::unix::process::ExitStatusExt,
    path::Path,
    process::Stdio,
    sync::{OnceLock, atomic::AtomicUsize},
};
use tokio::process::Command;

const BUCKET: &str = "chapchoo-attachment-fixture";
const UNACKNOWLEDGED: &[u8] = b"Committed without an application receipt";
const CRASH_BYTES: &[u8] = b"Committed just before the uploader process died";
const COMMIT_MARKER: &str = "fixture-committed-put:";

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

fn disposable_client() -> Result<Client, TestError> {
    assert_eq!(
        std::env::var("CHAPCHOO_TEST_RUSTFS_AUTHORIZED").as_deref(),
        Ok("disposable")
    );
    Ok(Client::from_conf(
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
    ))
}

fn fixture_cipher() -> Result<Arc<CredentialCipher>, TestError> {
    Ok(Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([67; 32]),
    )?)?))
}

#[tokio::test]
#[ignore = "requires testenv/chapchoo/run-rustfs-attachments.sh and disposable Docker storage"]
async fn rustfs_uploader_child() -> Result<(), TestError> {
    let s3 = disposable_client()?;
    let store = Store::connect_sqlite(
        std::env::var_os("CHAPCHOO_TEST_CRASH_DB")
            .ok_or("Missing test-owned database")?
            .into(),
        fixture_cipher()?,
    )
    .await?;
    let owner = SecretDigest::from_bytes(
        URL_SAFE
            .decode(std::env::var("CHAPCHOO_TEST_CRASH_ACTOR")?)?
            .try_into()
            .map_err(|_| "Invalid fixture digest")?,
    );
    let agent = std::env::var("CHAPCHOO_TEST_CRASH_AGENT")?;
    let conversation = std::env::var("CHAPCHOO_TEST_CRASH_CONVERSATION")?;
    let adapter = S3ChatUploads::new(
        store,
        Client::from_conf(
            s3.config()
                .to_builder()
                .interceptor(HoldCommittedPut::default())
                .build(),
        ),
        BUCKET.into(),
        "fixture".into(),
        num::NonZeroUsize::MIN,
        num::NonZeroU64::new(1024).ok_or("Invalid crash fixture ceiling")?,
        Duration::from_secs(20),
    )?;
    let result = adapter
        .upload(
            &owner,
            &ChatUploadScope {
                agent_id: &agent,
                conversation_id: &conversation,
            },
            "interrupted.bin",
            None,
            CRASH_BYTES,
        )
        .await;
    Err(format!("Disposable uploader returned instead of being killed: {result:?}").into())
}

#[derive(Debug, Default)]
struct HoldCommittedPut(OnceLock<String>);

impl Intercept for HoldCommittedPut {
    fn name(&self) -> &'static str {
        "HoldCommittedPut"
    }

    fn read_before_transmit(
        &self,
        context: &BeforeTransmitInterceptorContextRef<'_>,
        _: &RuntimeComponents,
        _: &mut ConfigBag,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let request = context.request();
        let path = url::Url::parse(request.uri())?;
        if request.method() == "PUT"
            && let Some(key) = path.path().strip_prefix(&format!("/{BUCKET}/"))
            && key.starts_with("fixture/pending/")
            && self.0.set(key.into()).is_ok()
        {
            return Ok(());
        }
        Err(io::Error::other("Expected one exact fixture PUT").into())
    }

    fn read_before_deserialization(
        &self,
        context: &BeforeDeserializationInterceptorContextRef<'_>,
        _: &RuntimeComponents,
        _: &mut ConfigBag,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let response = context.response();
        if let Some((key, version)) = self.0.get().zip(response.headers().get("x-amz-version-id"))
            && response.status().is_success()
            && !version.is_empty()
            && version != "null"
        {
            {
                let mut signal = io::stdout().lock();
                writeln!(signal, "{COMMIT_MARKER}{key} {version}")?;
                signal.flush()?;
            }
            // Do not return the successful response to the SDK or adapter.
            // Give the parent a bounded window to kill and reap this child.
            std::thread::sleep(Duration::from_secs(25));
        }
        Err(io::Error::other("Disposable uploader did not stop at a versioned PUT").into())
    }
}

async fn kill_after_committed_put(
    path: &Path,
    owner: &SecretDigest,
    scope: &ChatUploadScope<'_>,
) -> Result<(String, String), TestError> {
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            concat!(module_path!(), "::rustfs_uploader_child")
                .split_once("::")
                .ok_or("Missing test module")?
                .1,
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .env("CHAPCHOO_TEST_CRASH_DB", path)
        .env(
            "CHAPCHOO_TEST_CRASH_ACTOR",
            URL_SAFE.encode(owner.as_bytes()),
        )
        .env("CHAPCHOO_TEST_CRASH_AGENT", scope.agent_id)
        .env("CHAPCHOO_TEST_CRASH_CONVERSATION", scope.conversation_id)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let evidence = async {
        let output = child.stdout.take().ok_or("Missing uploader output")?;
        timeout(Duration::from_secs(15), committed_put_marker(output)).await?
    }
    .await;
    let reaped = async {
        if child.try_wait()?.is_some() {
            return Err("Uploader exited before the kill".into());
        }
        let signalled = child.start_kill();
        // Do not cancel waiting for the child. The isolated runner's outer
        // watchdog bounds the entire container if the OS fails to reap it.
        let status = child.wait().await?;
        signalled?;
        if status.signal() != Some(9) {
            return Err("Uploader was not killed by SIGKILL".into());
        }
        Ok::<_, TestError>(())
    }
    .await;
    match (evidence, reaped) {
        (Ok(marker), Ok(())) => Ok(marker),
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(primary), Err(cleanup)) => {
            Err(format!("PUT signal failed: {primary}; uploader cleanup failed: {cleanup}").into())
        }
    }
}

async fn committed_put_marker(
    output: tokio::process::ChildStdout,
) -> Result<(String, String), TestError> {
    let mut lines = BufReader::new(output.take(8192)).lines();
    while let Some(line) = lines.next_line().await? {
        if let Some((key, version)) = line
            .strip_prefix(COMMIT_MARKER)
            .and_then(|data| data.split_once(' '))
        {
            return Ok::<_, TestError>((key.to_owned(), version.to_owned()));
        }
    }
    Err("Uploader exited or exceeded its output bound before a committed PUT".into())
}

#[tokio::test]
#[ignore = "requires testenv/chapchoo/run-rustfs-attachments.sh and disposable Docker storage"]
async fn actual_rustfs_keeps_verified_uploads_and_retires_exact_versions() -> Result<(), TestError>
{
    let s3 = disposable_client()?;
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
    exercise(s3).await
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
    let cipher = fixture_cipher()?;
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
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
    // Close every connection before launching the uploader. Recovery below
    // opens the same durable database from outside the dead uploader process.
    drop(faulted_adapter);
    drop(adapter);
    drop(store);
    let (crash_key, crash_version) = kill_after_committed_put(&path, &owner, &scope).await?;
    let reopened = Store::connect_sqlite(path, cipher).await?;
    assert!(reopened.chat_object_retirements(10).await?.is_empty());
    let now = crate::AcceptanceTime::System.now()?;
    reopened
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
        reopened
            .force_remove_agent(&owner, &agent_id, "remove-rustfs-fixture", now)
            .await?,
        AgentRemoval::Removed
    );
    let records = reopened.chat_object_retirements(10).await?;
    assert_eq!(records.len(), 5);
    let worker = S3ChatUploads::new(
        reopened.clone(),
        s3.clone(),
        BUCKET.into(),
        "fixture".into(),
        num::NonZeroUsize::MIN,
        num::NonZeroU64::new(2 * PART_BYTES as u64).ok_or("Invalid ceiling")?,
        Duration::from_secs(20),
    )?;
    let mut verified = [false; 3];
    let mut uncertain_objects = Vec::new();
    for record in &records {
        let Some(PendingS3Write::Published {
            version_id: Some(version),
        }) = record.s3_write()
        else {
            assert!(matches!(record.s3_write(), Some(PendingS3Write::PutMayRun)));
            assert_eq!(record.namespace(), ChatObjectNamespace::Pending);
            uncertain_objects.push(record.object_key());
            continue;
        };
        let key = worker.storage_key(record.namespace(), &record.object_key());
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
    let crash_object = crash_key
        .strip_prefix("fixture/pending/")
        .ok_or("Unexpected uploader key")?;
    assert_eq!(uncertain_objects.len(), 2);
    let lost = uncertain_objects
        .iter()
        .find(|key| key.as_str() != crash_object)
        .ok_or("Lost-response PUT metadata was not retained")?;
    let lost_key = worker.storage_key(ChatObjectNamespace::Pending, lost);
    assert_eq!(worker.retire_settled_batch(10).await?, 3);
    let remaining = reopened.chat_object_retirements(10).await?;
    assert_eq!(remaining.len(), 2);
    assert!(
        remaining
            .iter()
            .all(|item| matches!(item.s3_write(), Some(PendingS3Write::PutMayRun)))
    );
    assert!(
        remaining
            .iter()
            .any(|item| item.object_key() == crash_object)
    );
    assert!(remaining.iter().any(|item| item.object_key() == *lost));
    let versions = s3
        .list_object_versions()
        .bucket(BUCKET)
        .prefix("fixture/")
        .max_keys(3)
        .send()
        .await?;
    assert_ne!(versions.is_truncated(), Some(true));
    assert!(versions.delete_markers().is_empty());
    assert_eq!(versions.versions().len(), 2);
    for (key, version, bytes) in [
        (
            lost_key.as_str(),
            committed_version.as_str(),
            UNACKNOWLEDGED,
        ),
        (crash_key.as_str(), crash_version.as_str(), CRASH_BYTES),
    ] {
        assert!(
            versions
                .versions()
                .iter()
                .any(|entry| entry.key() == Some(key) && entry.version_id() == Some(version))
        );
        let preserved = s3
            .get_object()
            .bucket(BUCKET)
            .key(key)
            .version_id(version)
            .send()
            .await
            .map_err(|_| "The retirement worker removed an unacknowledged object")?;
        assert_eq!(preserved.version_id(), Some(version));
        assert_eq!(preserved.body.collect().await?.into_bytes().as_ref(), bytes);
    }
    Ok(())
}
