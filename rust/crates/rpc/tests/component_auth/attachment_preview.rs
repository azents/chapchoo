//! Real derivative storage and tool ownership under a fixture launch.
use super::*;
use chapchoo_domain::{ConversationText, SendAction};
use chapchoo_persistence::{
    AgentAttachmentFile, AttachmentPublicationScope, ChatObjectNamespace, ConnectorSource,
    ConversationDeliveryTarget, ConversationMessageRole, ConversationMessageScope,
    ConversationMessageWindow,
};
use chapchoo_protocol::conversations::ExecutionAuthenticationReference;
use chapchoo_service::{
    AgentAttachmentLaunch, AttachmentByteStore, ConversationService, ConversationToolBackend,
    DomainReason, FilesystemChatUploads, FilesystemUploadError, ServerToolObservation,
    ServerToolOutcome, ServerToolRequest, ServerToolScope, ServerTools, ToolInvocation,
};
use std::{num::NonZeroU64, path::Path};

pub(super) async fn exercise(
    context: &capture::Context<'_>,
    storage: &FilesystemChatUploads,
    app_data: &Path,
    execution: &str,
    launch: &ExecutionAuthenticationReference,
) -> Result<(), TestError> {
    let store = context.store;
    let now = AcceptanceTime::System.now()?;
    let current = store
        .current_conversation(context.owner, &context.agent.id, now)
        .await?
        .ok_or("Missing publication fixture conversation")?;
    assert_eq!(current.id, launch.conversation_id);
    let credential = BearerSecret::parse(context.key.to_owned())?.digest();
    let source = ConnectorSource {
        session_id: &context.source.session_id,
        control_id: &context.source.control_id,
        connection_id: &context.source.connection_id,
        credential: &credential,
    };
    let target = ConversationDeliveryTarget {
        snapshot: current
            .source
            .snapshot()
            .cloned()
            .ok_or("Missing published fixture snapshot")?,
        native_session: current
            .native_session_id
            .ok_or("Missing published fixture native session")?,
    };
    store
        .complete_conversation_source(
            &source,
            &current.id,
            &target.snapshot,
            current.source.position(),
        )
        .await
        .map_err(|error| format!("Complete fixture capture for preview: {error}"))?;
    let recipient = || ConversationMessageScope {
        agent_id: &context.agent.id,
        conversation_id: &current.id,
    };
    let prepare = |name: &'static str, text: ConversationText| {
        store.reserve_agent_attachment_send(
            &source,
            AttachmentPublicationScope {
                recipient: recipient(),
                execution_id: execution,
                launch_operation_id: &launch.operation_id,
                target: &target,
            },
            SendAction::RequestInput { message: text },
            vec![AgentAttachmentFile {
                display_name: name.into(),
                original_path: format!("/preview-storage-fixture/{name}"),
                size_bytes: 500,
                identity_kind: "fixture-only".into(),
                volume_identity: b"fixture-volume".to_vec(),
                file_identity: name.as_bytes().to_vec(),
                needs_preview: true,
            }],
        )
    };
    let messages = || async {
        store
            .conversation_messages(
                context.owner,
                &recipient(),
                ConversationMessageWindow::Latest,
                25,
                now,
            )
            .await
    };
    let before = messages().await?.through;
    let prepared = prepare(
        "kept.png",
        ConversationText::parse("Publish complete set".into())?,
    )
    .await
    .map_err(|error| format!("Reserve kept preview preparation: {error}"))?;
    let derivative = b"exact retained derivative".as_slice();
    let ceiling = NonZeroU64::new(128).ok_or("Missing fixture byte ceiling")?;
    let kept_bytes =
        NonZeroU64::new(u64::try_from(derivative.len())?).ok_or("Missing fixture derivative")?;
    let previews = app_data.join("chat-attachments/previews");
    storage
        .write_agent_preview(&source, &prepared, 0, kept_bytes, ceiling, derivative)
        .await
        .map_err(|error| format!("Write kept preview: {error}"))?;
    assert_eq!(messages().await?.through, before);
    let entries = std::fs::read_dir(&previews)?.collect::<Result<Vec<_>, _>>()?;
    assert_eq!(entries.len(), 1);
    let retained = entries[0].path();
    assert_eq!(std::fs::read(&retained)?, derivative);
    let receipt = store
        .commit_agent_attachment_send(&source, &prepared)
        .await
        .map_err(|error| format!("Commit preview receipt: {error}"))?;
    assert_eq!(receipt.role, ConversationMessageRole::Agent);
    assert_eq!(receipt.receipt_order, before + 1);

    let abandoned = prepare(
        "abandoned.png",
        ConversationText::parse("Do not publish".into())?,
    )
    .await?;
    let partial = b"short partial";
    assert!(matches!(
        storage
            .write_agent_preview(
                &source,
                &abandoned,
                0,
                kept_bytes,
                ceiling,
                partial.as_slice()
            )
            .await,
        Err(FilesystemUploadError::LengthMismatch)
    ));
    assert_eq!(store.abandon_agent_attachment_send(&abandoned).await?, 1);
    let keys = store
        .chat_object_retirements(100)
        .await?
        .into_iter()
        .filter(|object| object.namespace() == ChatObjectNamespace::Preview)
        .map(|object| object.object_key())
        .collect::<Vec<_>>();
    assert_eq!(keys.len(), 1);
    let partial_path = previews.join(format!("{}.part", keys[0]));
    assert_eq!(std::fs::read(&partial_path)?, partial);
    storage.retire_batch(100).await?;
    assert!(!partial_path.exists());
    assert!(!previews.join(&keys[0]).exists());
    assert_eq!(std::fs::read(retained)?, derivative);
    assert_eq!(messages().await?.through, before + 1);
    exercise_owned(context, storage, execution, launch, &target)
        .await
        .map_err(|error| format!("Owned preview fixture: {error}"))?;
    super::attachment_preview_wire::exercise(context, execution, launch, &target, &previews)
        .await
        .map_err(|error| format!("Wire preview fixture: {error}"))?;
    Ok(())
}

async fn terminal(invocation: &mut ToolInvocation) -> Result<serde_json::Value, TestError> {
    loop {
        match invocation.next().await.ok_or("No tool outcome")? {
            ServerToolObservation::Waiting | ServerToolObservation::Started => (),
            ServerToolObservation::Final(ServerToolOutcome::Result(bytes)) => {
                return Ok(serde_json::from_slice(&bytes)?);
            }
            ServerToolObservation::Final(outcome) => {
                return Err(format!("Unexpected tool outcome: {outcome:?}").into());
            }
        }
    }
}

async fn exercise_owned(
    context: &capture::Context<'_>,
    storage: &FilesystemChatUploads,
    execution: &str,
    launch: &ExecutionAuthenticationReference,
    target: &ConversationDeliveryTarget,
) -> Result<(), TestError> {
    let store = context.store;
    let now = AcceptanceTime::System.now()?;
    let caller = ServerToolScope {
        agent_id: context.agent.id.clone(),
        conversation_id: launch.conversation_id.clone(),
        session_id: context.source.session_id.clone(),
        control_id: context.source.control_id.clone(),
        connection_id: context.source.connection_id.clone(),
        credential: BearerSecret::parse(context.key.to_owned())?.digest(),
    };
    let messages = || async {
        store
            .conversation_messages(
                context.owner,
                &ConversationMessageScope {
                    agent_id: &caller.agent_id,
                    conversation_id: &caller.conversation_id,
                },
                ConversationMessageWindow::Latest,
                25,
                now,
            )
            .await
    };
    let bytes = b"owned derivative".as_slice();
    let size = NonZeroU64::new(u64::try_from(bytes.len())?).ok_or("Missing fixture length")?;
    let tools = ServerTools::new(Arc::new(ConversationToolBackend::new(Arc::new(
        ConversationService::new(store.clone()),
    ))))
    .with_attachment_publication(AttachmentByteStore::Filesystem(storage.clone()), size);
    let attachment_launch = || AgentAttachmentLaunch {
        execution_id: execution.into(),
        operation_id: launch.operation_id.clone(),
        target: target.clone(),
    };
    let submit = |name: &str| {
        tools.submit_agent_attachment_send(
            ServerToolRequest {
                scope: caller.clone(),
                name: "send".into(),
                voice_launch_operation_id: None,
                arguments: br#"{"action":"request_input","message":"Owned fixture publication"}"#
                    .to_vec(),
            },
            attachment_launch(),
            vec![AgentAttachmentFile {
                display_name: name.into(),
                original_path: format!("/preview-storage-fixture/{name}"),
                size_bytes: 500,
                identity_kind: "fixture-only".into(),
                volume_identity: b"fixture-volume".to_vec(),
                file_identity: name.as_bytes().to_vec(),
                needs_preview: true,
            }],
        )
    };
    let before = messages().await?.through;
    let mut kept = submit("owned-kept.png")?;
    let mut wrong = attachment_launch();
    wrong.target.native_session =
        chapchoo_domain::NativeConversationId::parse("wrong-native".into())?;
    assert_eq!(
        kept.preview
            .write(caller.clone(), wrong, 0, size, bytes)
            .await
            .err()
            .map(|error| error.reason()),
        Some(DomainReason::Conflict)
    );
    kept.preview
        .write(caller.clone(), attachment_launch(), 0, size, bytes)
        .await?;
    assert_eq!(messages().await?.through, before);
    kept.commit.request()?;
    let published = terminal(&mut kept.invocation).await?;
    assert_eq!(published["isError"], false);
    assert!(published["structuredContent"]["message_id"].is_string());
    assert_eq!(messages().await?.through, before + 1);

    let mut cancelled = submit("owned-cancelled.png")?;
    cancelled
        .preview
        .write(caller.clone(), attachment_launch(), 0, size, bytes)
        .await?;
    cancelled.invocation.control().cancel();
    // The explicit cancel wins even when a commit signal is also queued.
    let _ = cancelled.commit.request();
    assert_eq!(terminal(&mut cancelled.invocation).await?["isError"], true);
    assert!(
        cancelled
            .preview
            .write(caller.clone(), attachment_launch(), 0, size, bytes)
            .await
            .is_err()
    );
    assert_eq!(messages().await?.through, before + 1);
    assert_eq!(
        store
            .chat_object_retirements(100)
            .await?
            .into_iter()
            .filter(|item| item.namespace() == ChatObjectNamespace::Preview)
            .count(),
        1
    );

    let mut incomplete = submit("owned-incomplete.png")?;
    incomplete.commit.request()?;
    assert_eq!(terminal(&mut incomplete.invocation).await?["isError"], true);
    assert_eq!(messages().await?.through, before + 1);
    tools.finish().await?;
    assert!(submit("after-close.png").is_err());
    Ok(())
}
