//! Authorized upload through the actual wire, SQLite ownership and disk adapter.
use super::*;
#[path = "retry_s3_fixture.rs"]
mod retry_s3;
use chapchoo_domain::{ConversationTarget, ConversationText};
use chapchoo_persistence::{
    AcceptConversationInput, ConversationInputPreparation, ConversationInputScope,
};
use chapchoo_protocol::conversations::{
    ChatUploadFrame, ChatUploadHeader, CompleteCaptureRequest, InputTarget, OwnerInputScope,
    OwnerRetryInput, chat_attachment_upload_client::ChatAttachmentUploadClient,
    chat_upload_frame::Part, connector_capture_client::ConnectorCaptureClient,
    conversations_client::ConversationsClient, input_target::Target,
};
use std::{
    num::{NonZeroU64, NonZeroUsize},
    path::Path,
    sync::atomic::AtomicUsize,
};

pub(super) async fn exercise(
    context: &capture::Context<'_>,
    app_data: &Path,
    storage: &chapchoo_service::FilesystemChatUploads,
    uploads: chapchoo_rpc::ChatAttachmentUploadServices,
    processor: Arc<chapchoo_rpc::ConversationControlProcessor>,
    unrelated: &str,
) -> Result<(), TestError> {
    let now = AcceptanceTime::System.now()?;
    let conversation = context
        .store
        .current_conversation(context.owner, &context.agent.id, now)
        .await?
        .ok_or("Expected fixture conversation")?;
    let scope = ConversationInputScope {
        agent_id: &context.agent.id,
        conversation_id: &conversation.id,
        target: &conversation
            .source
            .snapshot()
            .map_or(ConversationTarget::NotStarted, |target| {
                ConversationTarget::Snapshot(target.clone())
            }),
    };
    let before = context
        .store
        .conversation_inputs(context.owner, &scope, None, 25, now)
        .await?;
    let computer = context
        .store
        .agent(context.owner, &context.agent.id, now)
        .await?
        .computer;
    let mut client = ChatAttachmentUploadClient::connect(context.endpoint.to_owned()).await?;
    let header = ChatUploadHeader {
        agent_id: context.agent.id.clone(),
        conversation_id: conversation.id.clone(),
        display_name: "original.bin".into(),
        declared_bytes: Some(6),
    };
    let parts = |header: ChatUploadHeader, terminal| {
        let mut frames = vec![
            Part::Header(header),
            Part::Content(vec![0, 1, 255]),
            Part::Content(vec![3, 4, 5]),
        ];
        if terminal {
            frames.push(Part::Complete(()));
        }
        tokio_stream::iter(
            frames
                .into_iter()
                .map(|part| ChatUploadFrame { part: Some(part) }),
        )
    };
    let unknown_conversation = format!(
        "CV{}",
        context
            .agent
            .id
            .strip_prefix('A')
            .ok_or("Expected fixture Agent identifier")?
    );
    for (case, request, key, expected) in [
        (
            "Connector credential",
            header.clone(),
            context.key,
            Code::Unauthenticated,
        ),
        (
            "unknown conversation scope",
            ChatUploadHeader {
                conversation_id: unknown_conversation,
                ..header.clone()
            },
            context.user_key,
            Code::NotFound,
        ),
    ] {
        assert_eq!(
            client
                .upload(authenticated(parts(request, true), key)?)
                .await
                .err()
                .ok_or_else(|| format!("{case}: upload unexpectedly succeeded"))?
                .code(),
            expected,
            "{case}",
        );
    }
    assert_eq!(
        client
            .upload(authenticated(
                parts(header.clone(), false),
                context.user_key
            )?)
            .await
            .err()
            .ok_or("Unterminated upload succeeded")?
            .code(),
        Code::InvalidArgument,
    );
    let oversized = std::iter::once(Part::Header(ChatUploadHeader {
        declared_bytes: None,
        ..header.clone()
    }))
    .chain((0..33).map(|_| Part::Content(vec![0; 32 * 1024])))
    .chain(std::iter::once(Part::Complete(())))
    .map(|part| ChatUploadFrame { part: Some(part) });
    let rejection = client
        .upload(authenticated(
            tokio_stream::iter(oversized),
            context.user_key,
        )?)
        .await
        .err()
        .ok_or("Oversized upload succeeded")?;
    assert_eq!(rejection.code(), Code::ResourceExhausted);
    assert_eq!(
        rejection
            .metadata()
            .get("chapchoo-domain-reason")
            .and_then(|value| value.to_str().ok()),
        Some("DOMAIN_REASON_ATTACHMENT_FILE_BYTES"),
    );
    let receipt = client
        .upload(authenticated(
            parts(header.clone(), true),
            context.user_key,
        )?)
        .await
        .map_err(|status| format!("Authorized upload failed: {status}"))?
        .into_inner();
    assert!(receipt.upload_id.starts_with("CA"));
    let pending = app_data.join("chat-attachments").join("pending");
    let files = std::fs::read_dir(&pending)?.collect::<Result<Vec<_>, _>>()?;
    let published = files
        .iter()
        .filter(|file| file.path().extension().is_none())
        .collect::<Vec<_>>();
    assert_eq!(published.len(), 1, "Only one upload may publish a body");
    assert_eq!(std::fs::read(published[0].path())?, [0, 1, 255, 3, 4, 5]);
    assert_ne!(published[0].file_name(), receipt.upload_id.as_str());
    assert_eq!(context.store.chat_object_retirements(25).await?.len(), 2);
    let mut worker = chapchoo_service::AttachmentRetirementWorker::start(
        chapchoo_service::AttachmentByteStore::Filesystem(storage.clone()),
    )?;
    let mut reports = worker.reports();
    let reported =
        tokio::time::timeout(Duration::from_secs(5), reports.wait_for(Option::is_some)).await;
    worker.finish().await?;
    let report = (*reported??).ok_or("Missing retirement sweep report")?;
    assert_eq!(report.expired_uploads, Some(0));
    assert_eq!(report.expired_failed_objects, Some(0));
    assert_eq!(report.physically_deleted, Some(2));
    assert_eq!(storage.retire_batch(25).await?, 0);
    assert_eq!(std::fs::read_dir(&pending)?.count(), 1);
    assert_eq!(std::fs::read(published[0].path())?, [0, 1, 255, 3, 4, 5]);
    let upload_scope = chapchoo_persistence::ChatUploadScope {
        agent_id: &context.agent.id,
        conversation_id: &conversation.id,
    };
    for name in ["retired-first.bin", "retired-second.bin"] {
        let reserved = context
            .store
            .reserve_pending_chat_upload(context.owner, &upload_scope, name)
            .await?;
        context
            .store
            .abandon_unfinished_filesystem_upload(&reserved)
            .await?;
    }
    let retired = context.store.chat_object_retirements(25).await?;
    let [blocked, independent] = retired.as_slice() else {
        return Err("Expected two isolated retirement candidates".into());
    };
    let blocked_path = pending.join(blocked.object_key());
    let independent_path = pending.join(independent.object_key());
    // An unlink of a directory fails even when the test runs with elevated
    // permissions; no chmod, timing, or active writer can fake the outcome.
    std::fs::create_dir(&blocked_path)?;
    std::fs::write(&independent_path, b"retired fixture bytes")?;
    assert!(matches!(
        storage.retire_batch(25).await,
        Err(chapchoo_service::FilesystemUploadError::Io(_))
    ));
    let retained = context.store.chat_object_retirements(25).await?;
    assert_eq!(
        retained.len(),
        1,
        "Independent retirement must be acknowledged"
    );
    assert_eq!(retained[0].object_key(), blocked.object_key());
    assert!(
        blocked_path.is_dir(),
        "A failed unlink must not erase evidence"
    );
    assert!(
        !independent_path.exists(),
        "Independent bytes must be removed"
    );
    assert_eq!(std::fs::read(published[0].path())?, [0, 1, 255, 3, 4, 5]);
    let after = context
        .store
        .conversation_inputs(context.owner, &scope, None, 25, now)
        .await?;
    assert_eq!(
        before
            .iter()
            .map(|input| &input.reference.id)
            .collect::<Vec<_>>(),
        after
            .iter()
            .map(|input| &input.reference.id)
            .collect::<Vec<_>>(),
    );
    let observed = context
        .store
        .agent(context.owner, &context.agent.id, now)
        .await?
        .computer;
    assert_eq!(computer.current_request_id, observed.current_request_id);
    assert_eq!(computer.desired, observed.desired);
    for confirmed_loss in [true, false] {
        exercise_retry(context, &scope, processor.clone(), confirmed_loss)
            .await
            .map_err(|error| {
                format!("Hosted attachment Retry fixture (loss={confirmed_loss}): {error}")
            })?;
    }
    let limits = context
        .store
        .admin_attachment_limits(context.owner, now)
        .await?;
    let count = NonZeroU64::new(16).ok_or("Missing pickup fixture count")?;
    context
        .store
        .update_attachment_limits(
            context.owner,
            chapchoo_domain::AttachmentLimits { count, ..limits },
            now,
        )
        .await?;
    let mut pickup_uploads = Vec::new();
    for _ in 0..count.get() {
        pickup_uploads.push(
            client
                .upload(authenticated(
                    parts(header.clone(), true),
                    context.user_key,
                )?)
                .await?
                .into_inner()
                .upload_id,
        );
    }
    let reported = super::attachment_send_wire::exercise(
        context,
        &scope,
        &pickup_uploads,
        uploads,
        processor,
        unrelated,
    )
    .await;
    context
        .store
        .update_attachment_limits(context.owner, limits, now)
        .await?;
    reported.map_err(|error| format!("Attachment pickup wire fixture: {error}"))?;
    Ok(())
}

struct ObserveRetry {
    store: Store,
    dispatches: AtomicUsize,
    wakes: AtomicUsize,
    entered: tokio::sync::Semaphore,
}

impl chapchoo_service::ConversationInputProcessor for ObserveRetry {
    fn process(
        &self,
        input: chapchoo_service::AcceptedConversationInput,
    ) -> chapchoo_service::ConversationInputFuture {
        self.dispatches.fetch_add(1, Ordering::SeqCst);
        self.entered.add_permits(1);
        let store = self.store.clone();
        Box::pin(async move {
            // Close the exact synthetic attempt before releasing its claim,
            // leaving no waiting input for the neighboring authority fixture.
            store
                .fail_conversation_input(&input.receipt.conversation_id, &input.receipt.id)
                .await?;
            Ok(())
        })
    }

    fn wake(
        &self,
        _: chapchoo_service::ConversationInputWake,
    ) -> chapchoo_service::ConversationInputFuture {
        self.wakes.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }
}

async fn exercise_retry(
    context: &capture::Context<'_>,
    scope: &ConversationInputScope<'_>,
    processor: Arc<chapchoo_rpc::ConversationControlProcessor>,
    confirmed_loss: bool,
) -> Result<(), TestError> {
    use chapchoo_persistence::{
        AttachmentPickup, ConnectorSource, ConversationDeliveryTarget,
        ConversationOperationForwarding,
    };
    use chapchoo_service::{
        AttachmentByteStore, AttachmentPullError, ConnectorAttachmentData, S3UploadError,
    };
    // The preceding capture exercise leaves an empty replacement Loading.
    let snapshot = scope
        .target
        .snapshot()
        .ok_or("Missing Retry fixture snapshot")?;
    ConnectorCaptureClient::connect(context.endpoint.to_owned())
        .await?
        .complete(authenticated(
            CompleteCaptureRequest {
                source: Some(context.source.clone()),
                conversation_id: scope.conversation_id.into(),
                snapshot_id: snapshot.as_str().into(),
                boundary: None,
            },
            context.key,
        )?)
        .await?;
    let now = AcceptanceTime::System.now()?;
    // Exercise exact null-version absence in pickup and retain the versioned
    // read/verification in the Retry case.
    let remote = retry_s3::Fixture::start(context.store.clone(), confirmed_loss).await?;
    let upload = remote
        .storage
        .upload(
            context.owner,
            &chapchoo_service::ChatUploadScope {
                agent_id: scope.agent_id,
                conversation_id: scope.conversation_id,
            },
            "retry.bin",
            Some(6),
            retry_s3::BYTES.as_slice(),
        )
        .await?;
    let draft = AcceptConversationInput {
        agent_id: scope.agent_id.into(),
        conversation_id: Some(scope.conversation_id.into()),
        request_id: format!("wire-upload-before-native-loss-{confirmed_loss}"),
        target: scope.target.clone(),
        text: ConversationText::parse("Retry fixture; do not forward to a model".into())?,
    };
    let original = context
        .store
        .admit_conversation_input_with_uploads(
            context.owner,
            &draft,
            std::slice::from_ref(&upload.upload_id),
            now,
        )
        .await
        .map_err(|error| format!("Admit attachment Retry original: {error:?}"))?
        .into_receipt();
    let route = context
        .store
        .resolve_connector_route(&context.agent.computer.id)
        .await?
        .ok_or("Missing fixture Retry route")?;
    let preparation = ConversationInputPreparation {
        agent_id: scope.agent_id,
        conversation_id: scope.conversation_id,
        operation_id: &original.id,
    };
    let claim = context
        .claim_input(scope.conversation_id, &original.id)
        .await
        .map_err(|error| format!("Claim attachment Retry original: {error}"))?;
    context
        .store
        .begin_conversation_input_preparation(context.owner, &route, &preparation, now, &claim)
        .await
        .map_err(|error| format!("Prepare attachment Retry original: {error:?}"))?;
    let observed = Arc::new(ObserveRetry {
        store: context.store.clone(),
        dispatches: AtomicUsize::new(0),
        wakes: AtomicUsize::new(0),
        entered: tokio::sync::Semaphore::new(0),
    });
    let verifier = chapchoo_service::AttachmentRetryVerifier::new(
        chapchoo_service::AttachmentByteStore::S3(remote.storage.clone()),
        NonZeroUsize::MIN,
        Duration::from_secs(10),
    )
    .ok_or("Invalid Retry verifier fixture")?;
    let service = chapchoo_service::ConversationInputService::new(
        context.store.clone(),
        observed.clone(),
        2,
    )?
    .with_attachment_retry(verifier);
    let retry = OwnerRetryInput {
        scope: Some(OwnerInputScope {
            agent_id: scope.agent_id.into(),
            conversation_id: scope.conversation_id.into(),
            target: Some(InputTarget {
                target: Some(Target::SnapshotId(snapshot.as_str().into())),
            }),
        }),
        original_input_id: original.id.clone(),
        original_request_id: original.request_id,
        request_id: format!("wire-upload-retry-loss-{confirmed_loss}"),
    };
    let exercised = support::scope(async |fixture| {
        let core = Arc::new(chapchoo_service::ConversationService::new(
            context.store.clone(),
        ));
        let rpc = chapchoo_rpc::ConversationServices::new(
            core.clone(),
            Arc::new(service),
            Arc::new(chapchoo_service::ConversationStopService::new(
                context.store.clone(),
                processor.clone(),
            )?),
            Arc::new(chapchoo_service::ConversationAnswerService::new(
                core, processor,
            )?),
            Arc::new(AtomicBool::new(true)),
        );
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let endpoint = format!("http://{}", listener.local_addr()?);
        let stopped = fixture.shutdown();
        let cleanup = rpc.clone();
        fixture.server(async move {
            let _ = stopped.await;
            cleanup.finish().await
        });
        let stopped = fixture.shutdown();
        fixture.server(
            Server::builder()
                .add_service(rpc.server())
                .serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
                    let _ = stopped.await;
                }),
        );
        let mut client = ConversationsClient::connect(endpoint).await?;
        let denied = client
            .retry_input(authenticated(retry.clone(), context.key)?)
            .await
            .err()
            .ok_or("Connector credential accepted at Client Retry")?;
        assert_eq!(denied.code(), Code::Unauthenticated);

        let early = client
            .retry_input(authenticated(retry.clone(), context.user_key)?)
            .await
            .err()
            .ok_or("Retry accepted without confirmed non-delivery")?;
        assert_eq!(early.code(), Code::FailedPrecondition);
        assert_eq!(remote.reads(), 1, "upload verification is the only GET");
        let data = ConnectorAttachmentData::new(
            context.store.clone(),
            AttachmentByteStore::S3(remote.storage.clone()),
            NonZeroUsize::MIN,
            Duration::from_secs(5),
        )
        .ok_or("Missing transfer adapter")?;
        let credential = BearerSecret::parse(context.key.into())?.digest();
        let source = ConnectorSource {
            session_id: &context.source.session_id,
            control_id: &context.source.control_id,
            connection_id: &context.source.connection_id,
            credential: &credential,
        };
        let target = ConversationDeliveryTarget {
            snapshot: snapshot.clone(),
            native_session: chapchoo_domain::NativeConversationId::parse("native-fixture".into())?,
        };
        if confirmed_loss {
            // Production stages only after native preparation reaches Ready.
            // An unrelated POSSIBLE launch must never be cleared by this path.
            let core = chapchoo_service::ConversationService::new(context.store.clone());
            let instructions = core
                .project_instructions_for_owner(context.owner, scope.agent_id, now)
                .await?;
            context
                .store
                .seal_project_instructions(
                    context.owner,
                    &route,
                    &preparation,
                    &instructions,
                    br#"{"tools":[]}"#,
                    now,
                )
                .await?;
            context
                .store
                .complete_conversation_input_preparation(
                    &source,
                    &preparation,
                    &chapchoo_persistence::ConversationPreparationOutcome::SessionReady(
                        target.clone(),
                    ),
                )
                .await?;
        }
        let operation = ConversationOperationForwarding {
            agent_id: scope.agent_id,
            conversation_id: scope.conversation_id,
            operation_id: &original.id,
            target: &target,
        };
        let pickup = AttachmentPickup {
            operation: &operation,
            claim_id: &claim,
        };
        remote.reply_with(retry_s3::ReadReply::Denied);
        assert!(matches!(
            data.open(&source, &pickup, &upload.upload_id).await,
            Err(AttachmentPullError::Hosted(S3UploadError::Unconfirmed))
        ));
        assert_eq!(
            context
                .store
                .conversation_input_queue_state(scope.conversation_id, &original.id)
                .await?,
            chapchoo_persistence::ConversationInputQueueState::Pending,
        );
        if confirmed_loss {
            let retirements = context.store.chat_object_retirements(25).await?.len();
            remote.reply_with(retry_s3::ReadReply::Missing);
            let missing = data.open(&source, &pickup, &upload.upload_id).await;
            assert!(
                matches!(missing, Err(AttachmentPullError::ConfirmedMissing)),
                "{missing:?}"
            );
            assert_eq!(
                context
                    .store
                    .conversation_input_queue_state(scope.conversation_id, &original.id)
                    .await?,
                chapchoo_persistence::ConversationInputQueueState::Error,
            );
            assert_eq!(
                context.store.chat_object_retirements(25).await?.len(),
                retirements + 1
            );
            remote.reply_with(retry_s3::ReadReply::Exact);
            let retry = client
                .retry_input(authenticated(retry, context.user_key)?)
                .await
                .err()
                .ok_or("Retry accepted a set with a confirmed missing member")?;
            assert_eq!(retry.code(), Code::FailedPrecondition);
            assert_eq!(remote.reads(), 3, "Retry must not read the retired member");
            return Ok(());
        }
        assert!(
            context
                .store
                .reject_unsealed_preparation(&route, &preparation)
                .await?
        );
        for (reply, expected) in [
            (retry_s3::ReadReply::Missing, Code::FailedPrecondition),
            (retry_s3::ReadReply::Denied, Code::Internal),
            (retry_s3::ReadReply::WrongVersion, Code::FailedPrecondition),
            (retry_s3::ReadReply::WrongBytes, Code::FailedPrecondition),
        ] {
            remote.reply_with(reply);
            let denied = client
                .retry_input(authenticated(retry.clone(), context.user_key)?)
                .await
                .err()
                .ok_or("Unverified attachment was accepted")?;
            assert_eq!(denied.code(), expected);
            assert!(
                context
                    .store
                    .conversation_input_reference(
                        context.owner,
                        scope.agent_id,
                        scope.conversation_id,
                        &retry.request_id,
                        AcceptanceTime::System.now()?,
                    )
                    .await?
                    .is_none()
            );
            assert_eq!(observed.dispatches.load(Ordering::SeqCst), 0);
        }

        remote.reply_with(retry_s3::ReadReply::Exact);
        let accepted = client
            .retry_input(authenticated(retry.clone(), context.user_key)?)
            .await
            .map_err(|error| format!("Admit byte-exact Retry: {error}"))?
            .into_inner();
        tokio::time::timeout(Duration::from_secs(5), observed.entered.acquire())
            .await??
            .forget();
        // Recovery is not another measurement or admission.
        remote.reply_with(retry_s3::ReadReply::Denied);
        let recovered = client
            .retry_input(authenticated(retry, context.user_key)?)
            .await?
            .into_inner();
        assert_eq!(accepted, recovered);
        assert_eq!(remote.reads(), 7);
        Ok(())
    })
    .await;
    let provider_finished = remote.finish().await;
    exercised?;
    provider_finished?;
    assert_eq!(
        observed.dispatches.load(Ordering::SeqCst),
        usize::from(!confirmed_loss)
    );
    assert_eq!(observed.wakes.load(Ordering::SeqCst), 0);
    Ok(())
}

pub(super) fn services(
    store: Store,
    app_data: &Path,
    admission: Arc<AtomicBool>,
) -> Result<
    (
        chapchoo_rpc::ChatAttachmentUploadServices,
        chapchoo_service::FilesystemChatUploads,
    ),
    TestError,
> {
    let concurrency = NonZeroUsize::MIN;
    let deadline = Duration::from_secs(10);
    let bytes = chapchoo_service::FilesystemChatUploads::open(
        store,
        app_data,
        concurrency,
        NonZeroU64::new(1 << 20).ok_or("Missing upload ceiling")?,
        deadline,
    )?;
    Ok((
        chapchoo_rpc::ChatAttachmentUploadServices::new(
            chapchoo_service::AttachmentByteStore::Filesystem(bytes.clone()),
            admission,
            concurrency,
            deadline,
        ),
        bytes,
    ))
}
