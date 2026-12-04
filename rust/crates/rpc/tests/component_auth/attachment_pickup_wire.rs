//! Stream the admitted set through the Connector staging client and record
//! one receipt after a fixture-only positive native observation.
use super::*;
use chapchoo_domain::{ConversationText, NativeConversationId};
use chapchoo_persistence::{
    AcceptConversationInput, AttachmentForwardingStage, ConnectorSource,
    ConversationDeliveryTarget, ConversationForwardingAdmission, ConversationInputAuthority,
    ConversationInputPreparation, ConversationInputScope, ConversationMessageRead,
    ConversationMessageRole, ConversationMessageScope, ConversationMessageWindow,
    ConversationOperationForwarding, QueuedAttachmentPreparation, StagedAttachment,
};
use chapchoo_protocol::conversations::{
    self as c, connector_attachment_pickup_client::ConnectorAttachmentPickupClient,
    connector_capture_client::ConnectorCaptureClient,
};
use prost::Message;
use std::os::{fd::BorrowedFd, unix::fs::MetadataExt};
use tokio::{sync::Semaphore, time::Instant};
use tokio_util::sync::CancellationToken;

const BODY: &str = "unchanged pickup fixture body";
const BYTES: [u8; 6] = [0, 1, 255, 3, 4, 5];

pub(super) async fn exercise(
    context: &capture::Context<'_>,
    scope: &ConversationInputScope<'_>,
    upload_ids: &[String],
) -> Result<(), TestError> {
    let now = AcceptanceTime::System.now()?;
    let target = ConversationDeliveryTarget {
        snapshot: scope
            .target
            .snapshot()
            .ok_or("Missing Ready snapshot")?
            .clone(),
        native_session: NativeConversationId::parse("native-fixture".into())?,
    };
    let accepted = context
        .store
        .admit_conversation_input_with_uploads(
            context.owner,
            &AcceptConversationInput {
                agent_id: scope.agent_id.into(),
                conversation_id: Some(scope.conversation_id.into()),
                request_id: "pickup-wire".into(),
                target: scope.target.clone(),
                text: ConversationText::parse(BODY.into())?,
            },
            upload_ids,
            now,
        )
        .await?
        .into_receipt();
    let authority = ConversationInputAuthority {
        agent_id: scope.agent_id.into(),
        conversation_id: scope.conversation_id.into(),
        input_id: accepted.id.clone(),
        claim_id: context
            .claim_input(scope.conversation_id, &accepted.id)
            .await?,
    };
    let pickup = c::AttachmentPickupRequest {
        source: Some(context.source.clone()),
        operation: Some(c::InputCommand {
            agent_id: authority.agent_id.clone(),
            conversation_id: authority.conversation_id.clone(),
            operation_id: authority.input_id.clone(),
            target: Some(c::NativeTarget {
                snapshot_id: target.snapshot.as_str().into(),
                native_session_id: target.native_session.as_str().into(),
            }),
        }),
        claim_id: authority.claim_id.clone(),
    };
    let mut capture_client = ConnectorCaptureClient::connect(context.endpoint.to_owned()).await?;
    let mut client = ConnectorAttachmentPickupClient::connect(context.endpoint.to_owned())
        .await?
        .max_encoding_message_size(chapchoo_rpc::ATTACHMENT_PICKUP_REPORT_BYTES);
    let stage = "pickup-wire-stage";
    let mut report = c::AttachmentPickupReport {
        pickup: Some(pickup.clone()),
        stage_call_id: stage.into(),
        inserted_native_message_id: "wire-native-user-item".into(),
        originals: upload_ids
            .iter()
            .enumerate()
            .map(|(ordinal, id)| c::PickedUpOriginal {
                attachment_id: id.clone(),
                path: format!("/fixture/{}/{ordinal}", "p".repeat(3900)),
                identity_kind: "fixture-only".into(),
                volume_identity: vec![1; 1024],
                file_identity: vec![u8::try_from(ordinal).unwrap_or_default(); 1024],
            })
            .collect(),
    };
    assert!(report.encoded_len() > 64 * 1024);
    let original_state = context.store.chat_object_retirements(25).await?.len();
    assert_eq!(
        client
            .report_attachment_pickup(authenticated(report.clone(), context.key)?)
            .await
            .err()
            .ok_or("Pickup without a grant was accepted")?
            .code(),
        Code::FailedPrecondition
    );
    let route = context
        .store
        .resolve_connector_route(&context.agent.computer.id)
        .await?
        .ok_or("Missing pickup route")?;
    let preparation = ConversationInputPreparation {
        agent_id: scope.agent_id,
        conversation_id: scope.conversation_id,
        operation_id: &accepted.id,
    };
    let credential = BearerSecret::parse(context.key.into())?.digest();
    let source = ConnectorSource {
        session_id: &context.source.session_id,
        control_id: &context.source.control_id,
        connection_id: &context.source.connection_id,
        credential: &credential,
    };
    context
        .store
        .queued_begin_conversation_input_preparation(&authority, &route, &preparation)
        .await?;
    let core = chapchoo_service::ConversationService::new(context.store.clone());
    let instructions = core
        .project_instructions_for_owner(context.owner, scope.agent_id, now)
        .await?;
    context
        .store
        .seal_queued_project_instructions(
            &authority,
            &route,
            &preparation,
            &instructions,
            br#"{"tools":[]}"#,
        )
        .await?;
    context
        .store
        .complete_conversation_input_preparation(
            &source,
            &preparation,
            &chapchoo_persistence::ConversationPreparationOutcome::SessionReady(target.clone()),
        )
        .await?;
    let operation = ConversationOperationForwarding {
        agent_id: scope.agent_id,
        conversation_id: scope.conversation_id,
        operation_id: &accepted.id,
        target: &target,
    };
    let request = context
        .store
        .agent(context.owner, scope.agent_id, now)
        .await?
        .computer
        .current_request_id;
    let QueuedAttachmentPreparation::Stage { execution_id, .. } = context
        .store
        .queued_attachment_preparation(&authority, &route, &operation, &request)
        .await?
    else {
        return Err("Expected exact pickup preparation".into());
    };
    let directory = tempfile::tempdir()?;
    let cancelled = CancellationToken::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    let channel = tonic::transport::Endpoint::from_shared(context.endpoint.to_owned())?
        .connect()
        .await?;
    let mut staging = chapchoo_rpc::AttachmentStagingClient::new(channel);
    let files = staging
        .stage_on_route(
            pickup.clone(),
            &BearerSecret::parse(context.key.into())?,
            directory.path(),
            deadline,
            &cancelled,
        )
        .await?;
    let measured = files
        .attachments()
        .map(|(id, _, _, size_bytes, sha256)| StagedAttachment {
            attachment_id: id.into(),
            size_bytes,
            sha256: *sha256,
        })
        .collect::<Vec<_>>();
    assert!(
        measured
            .iter()
            .map(|file| &file.attachment_id)
            .eq(upload_ids.iter())
    );
    let proof = context
        .store
        .verify_queued_attachment_observation(
            &authority,
            &route,
            &execution_id,
            &operation,
            stage,
            &measured,
        )
        .await?;
    assert!(matches!(
        context
            .store
            .queued_begin_attachment_forwarding(
                &authority,
                &route,
                &operation,
                &AttachmentForwardingStage {
                    call_id: stage,
                    verification: &proof,
                    measured: &measured,
                },
            )
            .await?,
        ConversationForwardingAdmission::Granted(_)
    ));
    let budget = 1024 * 1024;
    let prompt = files.native_prompt(BODY, budget, Arc::new(Semaphore::new(budget)))?;
    report.originals = files
        .retain_for_delivery(
            Arc::new(|fd: BorrowedFd<'_>| {
                // Mock only the deployment identity mechanism, not the transfer,
                // descriptor revalidation, custody, route, or persistence.
                // The filename and ordinal assertions below bind to the real files.
                let metadata = std::fs::File::from(fd.try_clone_to_owned()?).metadata()?;
                Ok(chapchoo_rpc::StagedOriginalIdentity {
                    kind: "fixture-only".into(),
                    volume: vec![1],
                    file: metadata.ino().to_be_bytes().to_vec(),
                })
            }),
            deadline,
            &cancelled,
        )
        .await?;
    assert!(prompt.as_str().starts_with(BODY));
    for (original, id) in report.originals.iter().zip(upload_ids) {
        assert_eq!(&original.attachment_id, id);
        assert!(prompt.as_str().contains(&original.path));
        assert_eq!(tokio::fs::read(&original.path).await?, BYTES);
    }
    for (denied, token, expected) in [
        (report.clone(), context.user_key, Code::Unauthenticated),
        (
            c::AttachmentPickupReport {
                inserted_native_message_id: String::new(),
                ..report.clone()
            },
            context.key,
            Code::InvalidArgument,
        ),
        (
            c::AttachmentPickupReport {
                originals: Vec::new(),
                ..report.clone()
            },
            context.key,
            Code::InvalidArgument,
        ),
        (
            c::AttachmentPickupReport {
                stage_call_id: "other-stage".into(),
                ..report.clone()
            },
            context.key,
            Code::AlreadyExists,
        ),
    ] {
        assert_eq!(
            client
                .report_attachment_pickup(authenticated(denied, token)?)
                .await
                .err()
                .ok_or("Nonmatching pickup report was accepted")?
                .code(),
            expected,
        );
    }
    assert_eq!(
        context.store.chat_object_retirements(25).await?.len(),
        original_state
    );
    let ordinary_report = |result| c::InputReport {
        source: pickup.source.clone(),
        command: pickup.operation.clone(),
        result: Some(result),
    };
    assert_eq!(
        capture_client
            .report_input(authenticated(
                ordinary_report(c::input_report::Result::AttemptError(())),
                context.key,
            )?)
            .await
            .err()
            .ok_or("Generic failure mutated an attachment attempt")?
            .code(),
        Code::FailedPrecondition
    );
    for _ in 0..2 {
        assert!(
            client
                .report_attachment_pickup(authenticated(report.clone(), context.key)?)
                .await?
                .into_inner()
                .user_receipt_recorded
        );
    }
    assert_eq!(
        capture_client
            .report_input(authenticated(
                ordinary_report(c::input_report::Result::Steered(())),
                context.key,
            )?)
            .await
            .err()
            .ok_or("Generic result acknowledged an attachment receipt")?
            .code(),
        Code::FailedPrecondition
    );
    let messages = context
        .store
        .conversation_messages(
            context.owner,
            &ConversationMessageScope {
                agent_id: scope.agent_id,
                conversation_id: scope.conversation_id,
            },
            ConversationMessageWindow::Latest,
            25,
            now,
        )
        .await?;
    let mut receipts = messages
        .messages
        .iter()
        .filter(|message| message.receipt.source_input_id.as_deref() == Some(accepted.id.as_str()));
    let receipt = &receipts
        .next()
        .ok_or("Missing staged input receipt")?
        .receipt;
    assert!(receipts.next().is_none());
    assert_eq!(receipt.role, ConversationMessageRole::User);
    let text = context
        .store
        .conversation_message_chunk(
            context.owner,
            &ConversationMessageRead {
                scope: ConversationMessageScope {
                    agent_id: scope.agent_id,
                    conversation_id: scope.conversation_id,
                },
                message_id: &receipt.id,
                offset: 0,
                length: 1024,
            },
            now,
        )
        .await?;
    assert_eq!(text.bytes, BODY.as_bytes());
    assert_eq!(
        context.store.chat_object_retirements(25).await?.len(),
        original_state + upload_ids.len()
    );
    for original in &report.originals {
        assert_eq!(tokio::fs::read(&original.path).await?, BYTES);
    }
    Ok(())
}
