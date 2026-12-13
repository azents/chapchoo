//! Loopback provider fault with real application ownership and SQLite.
use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE};
use chapchoo_crypto::{
    BearerSecret, BootstrapProviderPermit, CredentialCipher, ExternalSecret, PasswordCost,
    PasswordHasher, RootKey,
};
use chapchoo_domain::{
    ConversationTarget, ConversationText, EmailAddress, LifecycleAction, Password,
    ProviderKeyRequestId, ProviderSubstrate,
};
use chapchoo_persistence::{
    AcceptConversationInput, AgentRemoval, AuthenticationAcceptedResult, AuthenticationScope,
    ComponentKeyDraft, ComponentKeyPolicy, CreateAgentProfile, CreateCloudAgent, CreateTeam,
    CreationOutcome, DirectoryPolicy, LifecycleRequest, NewAccount, NewSession,
    ProviderCapabilities, ProviderOwner, RegisterApiKey, SessionPolicy, prepare_sqlite,
};
use tokio::sync::oneshot;

mod multipart_cancellation;
mod rustfs;

type TestError = Box<dyn std::error::Error + Send + Sync>;

async fn seed_conversation(store: &Store) -> Result<(SecretDigest, String, String), TestError> {
    let now = crate::AcceptanceTime::System.now()?;
    let setup = BearerSecret::generate()?;
    let owner = store
        .initialize_admin(
            &setup.digest(),
            &setup,
            &NewAccount {
                email: EmailAddress::parse("late-put@example.invalid")?,
                password: PasswordHasher::new(PasswordCost::new(10)?)
                    .hash(&Password::parse("Aa1!fixture".into())?)?,
                session: NewSession {
                    token: BearerSecret::generate()?,
                },
                display: None,
            },
            now,
            SessionPolicy::default(),
        )
        .await?
        .token
        .digest();
    let team = store
        .create_team(
            &owner,
            &CreateTeam {
                name: "S3 fixture".into(),
                handle: "s3-fixture".into(),
            },
            now,
        )
        .await?;
    let AuthenticationAcceptedResult::Record { authentication_id } = store
        .register_external_api_key(
            &owner,
            &RegisterApiKey {
                scope: AuthenticationScope::Team {
                    team_id: team.id.clone(),
                },
                request_id: "fixture-auth".into(),
                name: String::new(),
                key: ExternalSecret::new(b"not-a-model-key".to_vec())?,
            },
            now,
        )
        .await?
    else {
        return Err("Fixture authentication was not created".into());
    };
    let proof = BootstrapProviderPermit::new("s3-fixture".into())?.authenticated();
    let provider = store
        .rotate_provider_key(
            ProviderOwner::Bootstrap {
                proof: &proof,
                name: "Fixture",
                substrate: &ProviderSubstrate::Kubernetes,
                capabilities: ProviderCapabilities {
                    create: true,
                    start: true,
                    stop: true,
                    restart: true,
                },
            },
            "s3-fixture",
            &ComponentKeyDraft {
                request_id: ProviderKeyRequestId::new(now, "fixture-key")?
                    .as_str()
                    .to_owned(),
                token: BearerSecret::generate()?,
            },
            ComponentKeyPolicy::default(),
            now,
        )
        .await?;
    let control = store
        .register_control("http://127.0.0.1:1", DirectoryPolicy::default())
        .await?;
    let provider_key = provider.key.token.digest();
    let prepared = store
        .prepare_provider_connection(&provider.provider_id, &provider_key, &control.id)
        .await?;
    store
        .admit_provider_connection(
            &provider.provider_id,
            &provider_key,
            prepared.expected.as_ref(),
            &prepared.owner,
            DirectoryPolicy::default(),
        )
        .await?;
    let image = store
        .agent_profile_images(&owner, None, 1, now)
        .await?
        .pop()
        .ok_or("Missing profile image")?;
    let CreationOutcome::Present(agent) = store
        .create_cloud_agent(
            &owner,
            &CreateCloudAgent {
                team_id: team.id,
                request_id: "create".into(),
                provider_id: provider.provider_id,
                name: "Late PUT fixture".into(),
                authentication_id,
                profile: CreateAgentProfile {
                    handle: "s3-fixture".into(),
                    image_id: image.id,
                    palette_key: "sage".into(),
                },
            },
            now,
        )
        .await?
    else {
        return Err("Fixture Agent was not created".into());
    };
    let input = store
        .accept_conversation_input(
            &owner,
            &AcceptConversationInput {
                agent_id: agent.id.clone(),
                conversation_id: None,
                request_id: "fixture-input".into(),
                target: ConversationTarget::NotStarted,
                text: ConversationText::parse("Fixture text".into())?,
            },
            now,
        )
        .await?;
    Ok((owner, agent.id, input.conversation_id))
}

#[tokio::test]
async fn hosted_user_preview_is_verified_and_committed_with_the_upload() -> Result<(), TestError> {
    use base64::engine::general_purpose::STANDARD;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("user-preview.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([17; 32]),
    )?)?);
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let store = Store::connect_sqlite(path, cipher).await?;
    let (owner, agent_id, conversation_id) = seed_conversation(&store).await?;
    let scope = ChatUploadScope {
        agent_id: &agent_id,
        conversation_id: &conversation_id,
    };
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let runtime = S3UploadRuntime::new(
        store.clone(),
        num::NonZeroUsize::MIN,
        num::NonZeroU64::new(4096).ok_or("Invalid fixture ceiling")?,
        Duration::from_secs(10),
    )?;
    let endpoint = format!("http://{}", listener.local_addr()?);
    let adapter = runtime.connect(
        loopback_client(endpoint.clone()),
        "fixture-bucket".into(),
        "fixture".into(),
    )?;
    let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAAD0lEQVR4nGNgEnzw1IUNAAclAiP4mmERAAAAAElFTkSuQmCC")?;
    let damaged = b"\x89PNG\r\n\x1a\n";
    let server = async {
        let (pending, body, mut socket) = user_preview_request(&listener, "PUT").await?;
        assert!(pending.starts_with("/fixture-bucket/fixture/pending/"));
        assert_eq!(body, png);
        fixture_reply(&mut socket, "original-version", &[]).await?;
        let (key, _, mut socket) = user_preview_request(&listener, "GET").await?;
        expect_exact_read(&key, &pending, "original-version");
        fixture_reply(&mut socket, "original-version", &png).await?;
        let (preview, derivative, mut socket) = user_preview_request(&listener, "PUT").await?;
        assert!(preview.starts_with("/fixture-bucket/fixture/previews/"));
        assert_eq!(
            chapchoo_attachment_raster::classify(&derivative),
            Some(chapchoo_attachment_raster::AttachmentRasterFormat::Png)
        );
        assert_ne!(derivative, png);
        fixture_reply(&mut socket, "preview-version", &[]).await?;
        let (key, _, mut socket) = user_preview_request(&listener, "GET").await?;
        expect_exact_read(&key, &preview, "preview-version");
        fixture_reply(&mut socket, "preview-version", &derivative).await?;
        let (key, _, mut socket) = user_preview_request(&listener, "GET").await?;
        expect_exact_read(&key, &preview, "preview-version");
        fixture_reply(&mut socket, "preview-version", &derivative).await?;
        let (bad, body, mut socket) = user_preview_request(&listener, "PUT").await?;
        assert_eq!(body, damaged);
        fixture_reply(&mut socket, "bad-version", &[]).await?;
        let (key, _, mut socket) = user_preview_request(&listener, "GET").await?;
        expect_exact_read(&key, &bad, "bad-version");
        fixture_reply(&mut socket, "bad-version", damaged).await?;
        Ok::<_, TestError>((pending, preview, bad))
    };
    let client = async {
        let finalized = adapter
            .upload(
                &owner,
                &scope,
                "not-an-image.txt",
                Some(png.len() as u64),
                png.as_slice(),
            )
            .await?;
        let preview = ChatPreviewScope {
            conversation: chapchoo_persistence::ConversationMessageScope {
                agent_id: &agent_id,
                conversation_id: &conversation_id,
            },
            attachment_id: &finalized.upload_id,
            message_id: None,
            input_id: None,
        };
        let untrusted = BearerSecret::generate()?.digest();
        assert!(matches!(
            runtime
                .read_preview_using(&untrusted, &preview, || async {
                    Err(S3UploadError::Configuration)
                })
                .await,
            Err(S3UploadError::Metadata(StoreError::Unauthenticated))
        ));
        let received = runtime
            .read_preview_using(&owner, &preview, || async {
                runtime.connect(
                    loopback_client(endpoint.clone()),
                    "fixture-bucket".into(),
                    "fixture".into(),
                )
            })
            .await?;
        assert_eq!(
            chapchoo_attachment_raster::classify(&received),
            Some(chapchoo_attachment_raster::AttachmentRasterFormat::Png)
        );
        assert!(store.chat_object_retirements(10).await?.is_empty());
        let error = adapter
            .upload(&owner, &scope, "damaged", None, damaged.as_slice())
            .await;
        assert!(matches!(
            error,
            Err(S3UploadError::RasterPreview(
                chapchoo_attachment_raster::RasterError::InvalidRaster
            ))
        ));
        Ok::<_, TestError>(())
    };
    let ((pending, preview, bad), ()) = timeout(Duration::from_secs(10), async {
        tokio::try_join!(server, client)
    })
    .await??;
    assert!(
        matches!(store.chat_object_retirements(10).await?.as_slice(), [record] if
        bad.ends_with(&record.object_key()) && record.namespace() == ChatObjectNamespace::Pending)
    );
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    let now = crate::AcceptanceTime::System.now()?;
    store
        .request_lifecycle(
            &owner,
            &agent_id,
            &LifecycleRequest {
                request_id: "remove-preview".into(),
                expected_request_id: "create".into(),
                action: LifecycleAction::Delete,
            },
            now,
        )
        .await?;
    assert_eq!(
        store
            .force_remove_agent(&owner, &agent_id, "remove-preview", now)
            .await?,
        AgentRemoval::Removed
    );
    let states = store.chat_object_retirements(10).await?;
    for (path, namespace, expected) in [
        (pending, ChatObjectNamespace::Pending, "original-version"),
        (preview, ChatObjectNamespace::Preview, "preview-version"),
    ] {
        assert!(states.iter().any(|row| row.namespace() == namespace
            && path.ends_with(&row.object_key())
            && matches!(row.s3_write(), Some(PendingS3Write::Published { version_id: Some(version) }) if version == expected)));
    }
    Ok(())
}

fn expect_exact_read(target: &str, path: &str, version: &str) {
    let (actual, query) = target.split_once('?').unwrap_or((target, ""));
    assert_eq!(actual, path);
    let versions = query
        .split('&')
        .filter_map(|field| field.strip_prefix("versionId="))
        .collect::<Vec<_>>();
    assert_eq!(versions, [version]);
}

async fn user_preview_request(
    listener: &TcpListener,
    method: &str,
) -> Result<(String, Vec<u8>, tokio::net::TcpStream), TestError> {
    let (socket, _) = listener.accept().await?;
    let mut socket = BufReader::new(socket);
    let mut line = String::new();
    socket.read_line(&mut line).await?;
    let mut parts = line.split_ascii_whitespace();
    assert_eq!(parts.next(), Some(method));
    let key = parts
        .next()
        .ok_or("Missing fixture request target")?
        .to_owned();
    let mut length = 0;
    let mut conditional = false;
    loop {
        line.clear();
        if socket.read_line(&mut line).await? == 0 {
            return Err("Missing fixture request headers".into());
        }
        let value = line.trim().to_ascii_lowercase();
        if value.is_empty() {
            break;
        }
        if let Some(value) = value.strip_prefix("content-length:") {
            length = value.trim().parse()?;
        }
        if value == "if-none-match: *" {
            conditional = true;
        }
    }
    if method == "PUT" {
        assert!(conditional);
    }
    assert!(length <= 4096);
    let mut body = vec![0; length];
    socket.read_exact(&mut body).await?;
    // The SDK may add a checksum query to a mutation; GET version is exact.
    let key = if method == "PUT" {
        key.split('?').next().ok_or("Missing PUT key")?.to_owned()
    } else {
        key
    };
    Ok((key, body, socket.into_inner()))
}

async fn fixture_reply(
    socket: &mut tokio::net::TcpStream,
    version: &str,
    body: &[u8],
) -> io::Result<()> {
    socket.write_all(format!("HTTP/1.1 200 OK\r\nx-amz-version-id: {version}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes()).await?;
    socket.write_all(body).await?;
    socket.shutdown().await
}

// Cancelling an in-flight SQLite operation can call Diesel's block_in_place.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelled_user_upload_retires_only_its_settled_original() -> Result<(), TestError> {
    for during_readback in [false, true] {
        timeout(
            Duration::from_secs(15),
            abandon_user_upload(during_readback),
        )
        .await??;
    }
    Ok(())
}

async fn abandon_user_upload(during_readback: bool) -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("abandoned.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([30; 32]),
    )?)?);
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let store = Store::connect_sqlite(path.clone(), cipher.clone()).await?;
    let (owner, agent_id, conversation_id) = seed_conversation(&store).await?;
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let adapter = S3ChatUploads::new(
        store.clone(),
        loopback_client(format!("http://{}", listener.local_addr()?)),
        "fixture-bucket".into(),
        "fixture".into(),
        num::NonZeroUsize::MIN,
        num::NonZeroU64::new(4096).ok_or("Invalid fixture ceiling")?,
        Duration::from_secs(10),
    )?;
    let upload = tokio::spawn({
        let adapter = adapter.clone();
        async move {
            adapter
                .upload(
                    &owner,
                    &ChatUploadScope {
                        agent_id: &agent_id,
                        conversation_id: &conversation_id,
                    },
                    "abandoned.txt",
                    Some(4),
                    b"body".as_slice(),
                )
                .await
        }
    });
    let (target, bytes, mut socket) = user_preview_request(&listener, "PUT").await?;
    assert_eq!(bytes, b"body");
    if during_readback {
        fixture_reply(&mut socket, "abandoned-version", b"").await?;
        let (get, _, readback) = user_preview_request(&listener, "GET").await?;
        expect_exact_read(&get, &target, "abandoned-version");
        socket = readback;
    }
    assert!(store.chat_object_retirements(10).await?.is_empty());
    upload.abort();
    assert!(matches!(upload.await, Err(join) if join.is_cancelled()));
    if !during_readback {
        fixture_reply(&mut socket, "abandoned-version", b"").await?;
    }
    drop(socket);
    adapter.drain_uploads().await?;
    let reopened = Store::connect_sqlite(path, cipher).await?;
    let retired = reopened.chat_object_retirements(10).await?;
    assert!(matches!(retired.as_slice(), [item] if
        target.ends_with(&item.object_key()) && item.namespace() == ChatObjectNamespace::Pending
        && matches!(item.s3_write(), Some(PendingS3Write::Published { version_id: Some(version) })
          if version == "abandoned-version")));
    // Metadata retirement did not issue a DELETE, a second PUT or a GET retry.
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn late_multipart_create_records_upload_id_without_continuing_after_removal()
-> Result<(), TestError> {
    for cancel_waiter in [true, false] {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("multipart.sqlite");
        let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
            URL_SAFE.encode([29; 32]),
        )?)?);
        prepare_sqlite(
            &path,
            &cipher,
            chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
        )?;
        let store = Store::connect_sqlite(path.clone(), cipher.clone()).await?;
        let (owner, agent_id, conversation_id) = seed_conversation(&store).await?;
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let adapter = S3ChatUploads::new(
            store.clone(),
            loopback_client(format!("http://{}", listener.local_addr()?)),
            "fixture-bucket".into(),
            "fixture".into(),
            num::NonZeroUsize::MIN,
            num::NonZeroU64::new(PART_BYTES as u64).ok_or("Invalid fixture ceiling")?,
            Duration::from_secs(20),
        )?;
        let upload = tokio::spawn({
            let (adapter, owner, agent_id) = (adapter.clone(), owner.clone(), agent_id.clone());
            async move {
                let original = vec![0_u8; PART_BYTES];
                adapter
                    .upload(
                        &owner,
                        &ChatUploadScope {
                            agent_id: &agent_id,
                            conversation_id: &conversation_id,
                        },
                        "multipart.bin",
                        Some(PART_BYTES as u64),
                        original.as_slice(),
                    )
                    .await
            }
        });
        let (target, body, mut socket) = timeout(
            Duration::from_secs(5),
            user_preview_request(&listener, "POST"),
        )
        .await??;
        assert!(body.is_empty());
        let (object_path, query) = target.split_once('?').ok_or("Expected multipart query")?;
        assert!(
            query
                .split('&')
                .any(|field| matches!(field, "uploads" | "uploads="))
        );
        let key = object_path
            .strip_prefix("/fixture-bucket/fixture/pending/")
            .ok_or("Expected exact pending key")?;
        if cancel_waiter {
            upload.abort();
        }
        assert_eq!(adapter.effects.permits.available_permits(), 0);

        let now = crate::AcceptanceTime::System.now()?;
        store
            .request_lifecycle(
                &owner,
                &agent_id,
                &LifecycleRequest {
                    request_id: "remove-multipart".into(),
                    expected_request_id: "create".into(),
                    action: LifecycleAction::Delete,
                },
                now,
            )
            .await?;
        assert_eq!(
            store
                .force_remove_agent(&owner, &agent_id, "remove-multipart", now)
                .await?,
            AgentRemoval::Removed
        );
        assert!(
            matches!(store.chat_object_retirements(10).await?.as_slice(), [record] if
            record.object_key() == key
            && matches!(record.s3_write(), Some(PendingS3Write::CreateMayRun)))
        );

        let result = b"<InitiateMultipartUploadResult><UploadId>fixture-multipart-id</UploadId></InitiateMultipartUploadResult>";
        socket.write_all(format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            result.len(),
        ).as_bytes()).await?;
        socket.write_all(result).await?;
        socket.shutdown().await?;
        let outcome = timeout(Duration::from_secs(5), upload).await?;
        if cancel_waiter {
            assert!(matches!(outcome, Err(join) if join.is_cancelled()));
        } else {
            assert!(matches!(
                outcome,
                Ok(Err(S3UploadError::Metadata(StoreError::NotFound)))
            ));
        }
        // Capacity returns only after the detached observer finishes the DB write.
        let permit = timeout(Duration::from_secs(5), adapter.effects.permits.acquire()).await??;
        drop(permit);
        let reopened = Store::connect_sqlite(path, cipher).await?;
        let records = reopened.chat_object_retirements(10).await?;
        assert!(
            matches!(records.as_slice(), [record] if record.object_key() == key
            && record.namespace() == ChatObjectNamespace::Pending
            && matches!(record.s3_write(), Some(PendingS3Write::Parts { upload_id }) if upload_id == "fixture-multipart-id"))
        );
        assert!(matches!(
            reopened
                .acknowledge_chat_object_retirement(&records[0])
                .await,
            Err(StoreError::InvalidTransition)
        ));
        assert_eq!(adapter.retire_settled_batch(10).await?, 0);
        assert!(
            timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
    }
    Ok(())
}

#[tokio::test]
async fn late_put_settles_and_reopened_worker_retires_only_the_exact_version()
-> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("settlement.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([52; 32]),
    )?)?);
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let store = Store::connect_sqlite(path.clone(), cipher.clone()).await?;
    let (owner, agent_id, conversation_id) = seed_conversation(&store).await?;

    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let endpoint = format!("http://{}", listener.local_addr()?);
    let (arrived, arrival) = oneshot::channel();
    let (resume, resumed) = oneshot::channel();
    let adapter = S3ChatUploads::new(
        store.clone(),
        loopback_client(endpoint.clone()),
        "fixture-bucket".into(),
        "fixture".into(),
        num::NonZeroUsize::MIN,
        num::NonZeroU64::new(1024).ok_or("Missing upload ceiling")?,
        Duration::from_secs(20),
    )?;
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await?;
        let mut socket = BufReader::new(socket);
        let mut line = String::new();
        socket.read_line(&mut line).await?;
        arrived
            .send(line)
            .map_err(|_| io::Error::other("Request observer ended"))?;
        resumed.await.map_err(io::Error::other)?;
        socket.get_mut().write_all(
            b"HTTP/1.1 200 OK\r\nx-amz-version-id: fixture-late-version\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ).await?;
        Ok::<_, io::Error>(listener)
    });
    let upload = tokio::spawn({
        let (adapter, owner, agent_id) = (adapter.clone(), owner.clone(), agent_id.clone());
        async move {
            adapter
                .upload(
                    &owner,
                    &ChatUploadScope {
                        agent_id: &agent_id,
                        conversation_id: &conversation_id,
                    },
                    "late.bin",
                    Some(4),
                    b"test".as_slice(),
                )
                .await
        }
    });
    let request = timeout(Duration::from_secs(5), arrival).await??;
    let target = request
        .strip_prefix("PUT ")
        .and_then(|line| line.split_ascii_whitespace().next())
        .ok_or("Expected a PUT request")?;
    let key = target
        .split('?')
        .next()
        .and_then(|key| key.strip_prefix("/fixture-bucket/fixture/pending/"))
        .ok_or("Expected privately generated pending key")?;
    upload.abort();
    assert!(matches!(upload.await, Err(error) if error.is_cancelled()));
    assert_eq!(adapter.effects.permits.available_permits(), 0);

    let now = crate::AcceptanceTime::System.now()?;
    store
        .request_lifecycle(
            &owner,
            &agent_id,
            &LifecycleRequest {
                request_id: "delete".into(),
                expected_request_id: "create".into(),
                action: LifecycleAction::Delete,
            },
            now,
        )
        .await?;
    assert_eq!(
        store
            .force_remove_agent(&owner, &agent_id, "delete", now)
            .await?,
        AgentRemoval::Removed
    );
    let retirements = store.chat_object_retirements(10).await?;
    assert!(matches!(retirements.as_slice(), [record] if
        record.object_key() == key
        && record.namespace() == ChatObjectNamespace::Pending
        && matches!(record.s3_write(), Some(PendingS3Write::PutMayRun))));
    resume
        .send(())
        .map_err(|()| "Provider response was abandoned")?;
    let listener = timeout(Duration::from_secs(5), server).await???;
    // Capacity is returned only after the actual task has recorded its result.
    let _permit = timeout(Duration::from_secs(5), adapter.effects.permits.acquire()).await??;
    let reopened = Store::connect_sqlite(path, cipher).await?;
    let retirements = reopened.chat_object_retirements(10).await?;
    assert!(matches!(retirements.as_slice(), [record] if
        record.object_key() == key
        && record.namespace() == ChatObjectNamespace::Pending
        && matches!(record.s3_write(), Some(PendingS3Write::Published { version_id: Some(version) })
            if version == "fixture-late-version")));
    // No independent readback (or replay) can continue after the caller ends.
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );

    let (observed, observation) = oneshot::channel();
    let (confirm, confirmation) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await?;
        let mut delete = BufReader::new(socket);
        let mut delete_line = String::new();
        delete.read_line(&mut delete_line).await?;
        delete
            .get_mut()
            .write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await?;
        drop(delete);

        let (socket, _) = listener.accept().await?;
        let mut head = BufReader::new(socket);
        let mut head_line = String::new();
        head.read_line(&mut head_line).await?;
        observed
            .send([delete_line, head_line])
            .map_err(|_| io::Error::other("Retirement observer ended"))?;
        confirmation.await.map_err(io::Error::other)?;
        head.get_mut()
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await?;
        Ok::<_, io::Error>(listener)
    });
    let worker = S3ChatUploads::new(
        reopened.clone(),
        loopback_client(endpoint),
        "fixture-bucket".into(),
        "fixture".into(),
        num::NonZeroUsize::MIN,
        num::NonZeroU64::new(1024).ok_or("Missing retirement ceiling")?,
        Duration::from_secs(10),
    )?;
    let batch = tokio::spawn(async move { worker.retire_settled_batch(10).await });
    let requests = timeout(Duration::from_secs(5), observation).await??;
    let expected_path = format!("/fixture-bucket/fixture/pending/{key}");
    for (request, method) in requests.iter().zip(["DELETE", "HEAD"]) {
        let mut fields = request.split_ascii_whitespace();
        assert_eq!(fields.next(), Some(method));
        let (path, query) = fields
            .next()
            .and_then(|target| target.split_once('?'))
            .ok_or("Missing retirement version query")?;
        assert_eq!(path, expected_path);
        let versions = url::form_urlencoded::parse(query.as_bytes())
            .filter(|(name, _)| name == "versionId")
            .map(|(_, version)| version)
            .collect::<Vec<_>>();
        assert_eq!(versions, ["fixture-late-version"]);
    }
    assert!(
        matches!(reopened.chat_object_retirements(10).await?.as_slice(), [record]
        if record.object_key() == key)
    );
    confirm
        .send(())
        .map_err(|()| "HEAD confirmation was abandoned")?;
    assert_eq!(timeout(Duration::from_secs(5), batch).await???, 1);
    assert!(reopened.chat_object_retirements(10).await?.is_empty());
    let listener = timeout(Duration::from_secs(5), server).await???;
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    Ok(())
}
