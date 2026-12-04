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
async fn late_put_settles_and_reopened_worker_retires_only_the_exact_version()
-> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("settlement.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([52; 32]),
    )?)?);
    prepare_sqlite(&path, &cipher)?;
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
    assert_eq!(adapter.permits.available_permits(), 0);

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
    let _permit = timeout(Duration::from_secs(5), adapter.permits.acquire()).await??;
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
