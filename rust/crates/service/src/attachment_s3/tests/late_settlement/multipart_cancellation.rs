//! One issued multipart operation can outlive its upload waiter.
use super::*;

#[derive(Clone, Copy)]
enum Held {
    Part,
    Abort,
    Complete,
}

// Cancelling an in-flight SQLite operation can call Diesel's block_in_place.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn multipart_part_abort_and_complete_hold_capacity_without_follow_on_requests()
-> Result<(), TestError> {
    for held in [Held::Part, Held::Abort, Held::Complete] {
        timeout(Duration::from_secs(15), exercise(held)).await??;
    }
    Ok(())
}

async fn exercise(held: Held) -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("multipart.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([28; 32]),
    )?)?);
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let store = Store::connect_sqlite(path.clone(), cipher.clone()).await?;
    let (owner, agent_id, conversation_id) = seed_conversation(&store).await?;
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let runtime = S3UploadRuntime::new(
        store.clone(),
        num::NonZeroUsize::MIN,
        num::NonZeroU64::new(PART_BYTES as u64).ok_or("Invalid fixture ceiling")?,
        Duration::from_secs(20),
    )?;
    let endpoint = format!("http://{}", listener.local_addr()?);
    let adapter = runtime.connect(
        loopback_client(endpoint.clone()),
        "fixture-bucket".into(),
        "fixture".into(),
    )?;
    let upload = tokio::spawn({
        let (adapter, owner, agent_id) = (adapter.clone(), owner.clone(), agent_id.clone());
        async move {
            let original = vec![0; PART_BYTES];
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
    let (create, _, mut socket) = user_preview_request(&listener, "POST").await?;
    let (key, query) = create.split_once('?').ok_or("Missing create query")?;
    assert!(
        query
            .split('&')
            .any(|field| matches!(field, "uploads" | "uploads="))
    );
    fixture_reply(&mut socket, "ignored-create-version",
        b"<InitiateMultipartUploadResult><UploadId>owned-id</UploadId></InitiateMultipartUploadResult>").await?;
    let mut part = request(&listener, "PUT", key, true).await?;
    let mut pending = match held {
        Held::Part => part,
        Held::Abort => {
            reply(&mut part, "503 Service Unavailable", "", b"").await?;
            request(&listener, "DELETE", key, false).await?
        }
        Held::Complete => {
            reply(&mut part, "200 OK", "ETag: \"fixture-part\"\r\n", b"").await?;
            request(&listener, "POST", key, false).await?
        }
    };
    upload.abort();
    assert!(matches!(upload.await, Err(join) if join.is_cancelled()));
    let next = runtime.connect(
        loopback_client(endpoint),
        "fixture-bucket".into(),
        "fixture".into(),
    )?;
    assert!(matches!(next.admit_upload(), Err(S3UploadError::Busy)));
    {
        let mut drain = std::pin::pin!(runtime.drain_uploads());
        tokio::select! {
            biased;
            result = &mut drain => return Err(format!("Premature drain: {result:?}").into()),
            () = std::future::ready(()) => {}
        }
        // End this waiter without permitting another upload.
    }
    assert!(matches!(next.admit_upload(), Err(S3UploadError::Busy)));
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
    let before = store.chat_object_retirements(10).await?;
    assert_eq!(before.len(), 1);
    assert!(key.ends_with(&before[0].object_key()));
    match held {
        Held::Part | Held::Abort => assert!(matches!(
            before[0].s3_write(), Some(PendingS3Write::Parts { upload_id }) if upload_id == "owned-id")),
        Held::Complete => assert!(matches!(
            before[0].s3_write(), Some(PendingS3Write::CompleteMayRun { upload_id }) if upload_id == "owned-id")),
    }
    match held {
        Held::Part => reply(&mut pending, "200 OK", "ETag: \"late-part\"\r\n", b"").await?,
        Held::Abort => reply(&mut pending, "503 Service Unavailable", "", b"").await?,
        Held::Complete => reply(&mut pending, "200 OK", "x-amz-version-id: late-complete\r\n",
            b"<CompleteMultipartUploadResult><ETag>fixture-complete</ETag></CompleteMultipartUploadResult>").await?,
    }
    runtime.drain_uploads().await?;
    assert!(matches!(next.admit_upload(), Err(S3UploadError::Busy)));
    let reopened = Store::connect_sqlite(path, cipher).await?;
    let records = reopened.chat_object_retirements(10).await?;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].object_key(), before[0].object_key());
    match held {
        Held::Part | Held::Abort => {
            assert!(
                matches!(records[0].s3_write(), Some(PendingS3Write::Parts { upload_id }) if upload_id == "owned-id")
            );
            assert_eq!(adapter.retire_settled_batch(10).await?, 0);
        }
        Held::Complete => assert!(matches!(
            records[0].s3_write(), Some(PendingS3Write::Published { version_id: Some(version) }) if version == "late-complete")),
    }
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    Ok(())
}

async fn request(
    listener: &TcpListener,
    method: &str,
    key: &str,
    part: bool,
) -> Result<tokio::net::TcpStream, TestError> {
    let (socket, _) = listener.accept().await?;
    let mut socket = BufReader::new(socket);
    let mut line = String::new();
    socket.read_line(&mut line).await?;
    let mut tokens = line.split_ascii_whitespace();
    assert_eq!(tokens.next(), Some(method));
    let (observed_key, query) = tokens
        .next()
        .and_then(|target| target.split_once('?'))
        .ok_or("Missing multipart request target")?;
    assert_eq!(observed_key, key);
    assert!(query.split('&').any(|field| field == "uploadId=owned-id"));
    assert_eq!(query.split('&').any(|field| field == "partNumber=1"), part);
    let mut length = 0;
    let mut conditional = false;
    loop {
        line.clear();
        if socket.read_line(&mut line).await? == 0 {
            return Err("Missing request headers".into());
        }
        let header = line.trim().to_ascii_lowercase();
        if header.is_empty() {
            break;
        }
        if let Some(value) = header.strip_prefix("content-length:") {
            length = value.trim().parse::<u64>()?;
        }
        conditional |= header == "if-none-match: *";
    }
    if part {
        assert_eq!(length, PART_BYTES as u64);
    } else {
        assert!(length < 4096);
    }
    if method == "POST" {
        assert!(conditional);
    }
    let read = tokio::io::copy(&mut (&mut socket).take(length), &mut tokio::io::sink()).await?;
    assert_eq!(read, length);
    Ok(socket.into_inner())
}

async fn reply(
    socket: &mut tokio::net::TcpStream,
    status: &str,
    headers: &str,
    bytes: &[u8],
) -> io::Result<()> {
    socket
        .write_all(
            format!(
                "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            )
            .as_bytes(),
        )
        .await?;
    socket.write_all(bytes).await?;
    socket.shutdown().await
}
