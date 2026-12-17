//! Optional Connector attachment control and derivative-only ingress over gRPC.
use super::*;
use chapchoo_harness::{AttachmentDirectory, AttachmentPreviewWorkers};
use chapchoo_persistence::{
    ConversationDeliveryTarget, ConversationMessageScope, ConversationMessageWindow,
};
use chapchoo_protocol::conversations::{ExecutionAuthenticationReference, NativeTarget};
use chapchoo_protocol::server_tools::{
    self as wire, agent_attachment_preview_client::AgentAttachmentPreviewClient, r#final::Outcome,
    invocation_control::Control, invocation_observation::Observation, preview_frame::Part,
    server_tools_client::ServerToolsClient,
};
use chapchoo_rpc::{
    AgentAttachmentPreviewServices, AttachmentPublicationClient, AttachmentPublicationError,
    PreviewDerivative, ServerToolServices,
};
use chapchoo_service::{
    AttachmentByteStore, ConversationService, ConversationToolBackend, FilesystemChatUploads,
    ServerTools,
};
use std::{fs, num::NonZeroU64, path::Path, sync::atomic::AtomicUsize};
use tonic::Streaming;

const PREVIEW_FIXTURE_BYTES: u64 = 16 * 1024;

pub(super) fn services(
    store: Store,
    storage: FilesystemChatUploads,
    admission: Arc<AtomicBool>,
) -> Result<(ServerToolServices, AgentAttachmentPreviewServices), TestError> {
    let tools = ServerTools::new(Arc::new(ConversationToolBackend::new(Arc::new(
        ConversationService::new(store),
    ))))
    .with_attachment_publication(
        AttachmentByteStore::Filesystem(storage),
        NonZeroU64::new(PREVIEW_FIXTURE_BYTES).ok_or("Missing test preview ceiling")?,
    );
    Ok(ServerToolServices::new(tools, admission).with_attachment_ingress())
}

type Client = ServerToolsClient<tonic::transport::Channel>;
type ControlStream = Streaming<wire::InvocationObservation>;

async fn open(
    client: &mut Client,
    submit: wire::SubmitAttachment,
    key: &str,
) -> Result<(mpsc::Sender<wire::InvocationControl>, ControlStream, String), TestError> {
    let (sender, receiver) = mpsc::channel(2);
    sender
        .send(frame(Control::SubmitAttachment(submit)))
        .await?;
    let mut stream = client
        .invoke(authenticated(ReceiverStream::new(receiver), key)?)
        .await?
        .into_inner();
    loop {
        match stream.message().await?.and_then(|event| event.observation) {
            Some(Observation::Waiting(())) => (),
            Some(Observation::AttachmentStarted(ready)) => {
                return Ok((sender, stream, ready.invocation));
            }
            other => return Err(format!("Unexpected attachment opening: {other:?}").into()),
        }
    }
}

fn frame(control: Control) -> wire::InvocationControl {
    wire::InvocationControl {
        control: Some(control),
    }
}

async fn outcome(stream: &mut ControlStream) -> Result<serde_json::Value, TestError> {
    let Some(Observation::Final(wire::Final {
        outcome: Some(Outcome::ResultJson(bytes)),
    })) = stream.message().await?.and_then(|event| event.observation)
    else {
        return Err("Expected ordinary tool result".into());
    };
    assert!(stream.message().await?.is_none());
    Ok(serde_json::from_slice(&bytes)?)
}

fn body(
    header: wire::PreviewHeader,
    chunks: impl IntoIterator<Item = Part>,
) -> impl Iterator<Item = wire::PreviewFrame> {
    std::iter::once(Part::Header(header))
        .chain(chunks)
        .map(|part| wire::PreviewFrame { part: Some(part) })
}

pub(super) async fn exercise(
    context: &capture::Context<'_>,
    execution: &str,
    launch: &ExecutionAuthenticationReference,
    target: &ConversationDeliveryTarget,
    previews: &Path,
) -> Result<(), TestError> {
    // A single-pixel GIF differs from the PNG retained at the backend.
    let gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x44\x01\x00\x3b";
    let computer = tempfile::tempdir()?;
    let original_path = computer.path().join("source.gif");
    fs::write(&original_path, gif)?;
    let root = AttachmentDirectory::from_authorized_directory(fs::File::open(computer.path())?)?;
    let (original, derivative) = AttachmentPreviewWorkers::default()
        .prepare(root.open_regular("source.gif")?)
        .await
        .map_err(|error| format!("Derive PNG from GIF fixture: {error}"))?;
    let png = derivative
        .ok_or("GIF did not produce a preview")?
        .into_png();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(u64::try_from(png.len())? <= PREVIEW_FIXTURE_BYTES);
    let count_png = || -> Result<usize, TestError> {
        let mut count = 0;
        for file in fs::read_dir(previews)? {
            let entry = file?;
            let stored = fs::read(entry.path())?;
            assert_ne!(stored.as_slice(), gif);
            if stored == png {
                count += 1;
            }
        }
        Ok(count)
    };
    let png_before = count_png()?;
    let mut client = ServerToolsClient::connect(context.endpoint.to_owned()).await?;
    let mut preview = AgentAttachmentPreviewClient::connect(context.endpoint.to_owned()).await?;
    let scope = wire::CallerScope {
        source: Some(context.source.clone()),
        agent_id: context.agent.id.clone(),
        conversation_id: launch.conversation_id.clone(),
    };
    let submit = |name: &str| wire::SubmitAttachment {
        scope: Some(scope.clone()),
        launch: Some(wire::AttachmentLaunch {
            execution_id: execution.into(),
            operation_id: launch.operation_id.clone(),
            target: Some(NativeTarget {
                snapshot_id: target.snapshot.as_str().into(),
                native_session_id: target.native_session.as_str().into(),
            }),
        }),
        send_arguments_json:
            br#"{"action":"request_input","message":"Only complete attachment set"}"#.to_vec(),
        originals: vec![wire::AttachmentOriginal {
            mac_reference: None,
            display_name: name.into(),
            original_path: format!("/preview-wire-fixture/{name}"),
            size_bytes: 100,
            identity_kind: "fixture-only".into(),
            volume_identity: b"volume-fixture".to_vec(),
            file_identity: name.as_bytes().to_vec(),
            needs_preview: true,
        }],
    };
    let messages = || async {
        context
            .store
            .conversation_messages(
                context.owner,
                &ConversationMessageScope {
                    agent_id: &scope.agent_id,
                    conversation_id: &scope.conversation_id,
                },
                ConversationMessageWindow::Latest,
                25,
                AcceptanceTime::System
                    .now()
                    .map_err(|_| chapchoo_persistence::StoreError::InvalidInput)?,
            )
            .await
    };
    let before = messages().await?.through;
    let bytes = png.as_slice();
    let header = |invocation: String| wire::PreviewHeader {
        invocation,
        scope: Some(scope.clone()),
        ordinal: 0,
        declared_bytes: bytes.len() as u64,
    };
    let complete = || [Part::Content(bytes.to_vec()), Part::Complete(())];

    let (sender, mut stream, correlation) =
        open(&mut client, submit("wire-kept.png"), context.key).await?;
    let start = header(correlation);
    let mut wrong = start.clone();
    wrong
        .scope
        .as_mut()
        .ok_or("Missing test scope")?
        .conversation_id = "other".into();
    for (candidate, key) in [(wrong, context.key), (start.clone(), context.user_key)] {
        let denied = preview
            .upload(authenticated(
                tokio_stream::iter(body(candidate, complete())),
                key,
            )?)
            .await
            .err()
            .ok_or("Wrong preview scope accepted")?;
        assert_eq!(denied.code(), Code::PermissionDenied);
    }
    preview
        .upload(authenticated(
            tokio_stream::iter(body(start.clone(), complete())),
            context.key,
        )?)
        .await
        .map_err(|error| format!("Upload real derivative before commit: {error}"))?;
    assert_eq!(messages().await?.through, before);
    sender.send(frame(Control::CommitAttachment(()))).await?;
    let accepted = outcome(&mut stream).await?;
    assert_eq!(accepted["isError"], false);
    assert!(accepted["structuredContent"]["message_id"].is_string());
    let late = preview
        .upload(authenticated(
            tokio_stream::iter(body(start, complete())),
            context.key,
        )?)
        .await
        .err()
        .ok_or("Consumed preview scope accepted")?;
    assert_eq!(late.code(), Code::PermissionDenied);
    assert_eq!(messages().await?.through, before + 1);
    assert_eq!(count_png()?, png_before + 1);

    for malformed in [
        vec![Part::Content(bytes.to_vec())],
        vec![
            Part::Content(bytes.to_vec()),
            Part::Complete(()),
            Part::Content(vec![1]),
        ],
        vec![Part::Content(vec![1; 32 * 1024 + 1]), Part::Complete(())],
    ] {
        let (sender, mut stream, correlation) =
            open(&mut client, submit("wire-malformed.png"), context.key).await?;
        let result = preview
            .upload(authenticated(
                tokio_stream::iter(body(header(correlation), malformed)),
                context.key,
            )?)
            .await;
        assert!(result.is_err(), "Malformed preview was finalized");
        sender.send(frame(Control::CommitAttachment(()))).await?;
        assert_eq!(outcome(&mut stream).await?["isError"], true);
    }

    let (sender, mut stream, correlation) =
        open(&mut client, submit("wire-eof.png"), context.key).await?;
    let start = header(correlation);
    preview
        .upload(authenticated(
            tokio_stream::iter(body(start.clone(), complete())),
            context.key,
        )?)
        .await
        .map_err(|error| format!("Upload real derivative before EOF: {error}"))?;
    drop(sender);
    assert_eq!(outcome(&mut stream).await?["isError"], true);
    let stale = preview
        .upload(authenticated(
            tokio_stream::iter(body(start, complete())),
            context.key,
        )?)
        .await
        .err()
        .ok_or("Closed invocation accepted a preview")?;
    assert_eq!(stale.code(), Code::PermissionDenied);
    assert_eq!(messages().await?.through, before + 1);

    let channel = tonic::transport::Endpoint::from_shared(context.endpoint.to_owned())?
        .connect()
        .await?;
    let publication =
        AttachmentPublicationClient::new(channel, BearerSecret::parse(context.key.to_owned())?);
    let derivative = || PreviewDerivative::from_prepared_png(png.clone());
    let checks = AtomicUsize::new(0);
    let withdrawn = publication
        .prepare(
            submit("client-withdrawn.png"),
            vec![Some(derivative()?)],
            move || {
                // Withdraw during stream polling, after Submit was authorized.
                checks.fetch_add(1, Ordering::SeqCst) < 4
            },
        )
        .await;
    assert!(matches!(
        withdrawn,
        Err(AttachmentPublicationError::OwnerChanged)
    ));
    assert_eq!(messages().await?.through, before + 1);

    let before_client_png = count_png()?;
    let staged = publication
        .prepare(submit("client-kept.png"), vec![Some(derivative()?)], || {
            true
        })
        .await?;
    assert_eq!(messages().await?.through, before + 1);
    let accepted = staged.dispatch()?.observe().await?;
    let result = serde_json::from_slice::<serde_json::Value>(&accepted)?;
    assert!(result["structuredContent"]["message_id"].is_string());
    assert_eq!(messages().await?.through, before + 2);
    assert_eq!(count_png()?, before_client_png + 1);

    let discarded = publication
        .prepare(
            submit("client-discarded.png"),
            vec![Some(derivative()?)],
            || true,
        )
        .await?;
    drop(discarded);
    assert_eq!(messages().await?.through, before + 2);

    let current = Arc::new(AtomicBool::new(true));
    let observer = current.clone();
    let prepared = publication
        .prepare(
            submit("client-hidden-outcome.png"),
            vec![Some(derivative()?)],
            move || observer.load(Ordering::Acquire),
        )
        .await?;
    let dispatched = prepared.dispatch()?;
    current.store(false, Ordering::Release);
    assert_eq!(
        dispatched.observe().await,
        Err(AttachmentPublicationError::Failed(
            chapchoo_service::ServerToolFailure::UnverifiedResult
        ))
    );
    assert_eq!(messages().await?.through, before + 3);
    original.check_unchanged()?;
    assert_eq!(fs::read(original_path)?.as_slice(), gif);
    Ok(())
}
