use super::*;
use chapchoo_persistence::{
    AttachmentForwardingStage, AttachmentPickup, AttachmentPickupCompletion, BlobAdmission,
    BlobEdit, BlobField, BlobOverrides, ChatPreviewScope, ChatUploadScope,
    ConversationDeliveryTarget, ConversationInputAdmission, ConversationInputOutcome,
    ConversationInputScope, ConversationOperationForwarding, PendingS3Write, PickedUpOriginal,
    QueuedAttachmentPreparation, StagedAttachment, VerifiedPendingBytes,
};
use std::collections::BTreeMap;

async fn exercise(
    store: &Store,
    fixture_sql: impl AsyncFn(&str) -> Result<(), TestError>,
) -> Result<(), TestError> {
    let f = fixture(store).await?;
    let actor = f.owner.digest();
    let overrides = BlobOverrides::capture(|name| {
        (name == BlobField::Endpoint.environment()).then(|| "https://fixture.invalid".into())
    });
    let edits = BTreeMap::from([
        (BlobField::Region, BlobEdit::Set("us-east-1".into())),
        (BlobField::Bucket, BlobEdit::Set("fixture".into())),
        (BlobField::Prefix, BlobEdit::Set("attachments".into())),
        (BlobField::AccessKeyId, BlobEdit::Set("fixture-key".into())),
        (
            BlobField::SecretAccessKey,
            BlobEdit::Set("fixture-secret".into()),
        ),
        (BlobField::Admission, BlobEdit::Set("true".into())),
    ]);
    let configured = store
        .patch_blob_settings(&actor, 0, &overrides, &edits, f.now)
        .await?;
    let selection = store
        .inspect_chat_blob_connection(&overrides)
        .await?
        .ok_or("Missing fixture selection")?;
    store
        .bind_checked_chat_blob_connection(&overrides, &selection)
        .await?;
    let baseline = store
        .accept_conversation_input(
            &actor,
            &AcceptConversationInput {
                agent_id: f.agent.id.clone(),
                conversation_id: None,
                request_id: "seed-chat".to_owned(),
                target: ConversationTarget::NotStarted,
                text: ConversationText::parse("Fixture text".to_owned())?,
            },
            f.now,
        )
        .await?;
    let scope = ChatUploadScope {
        agent_id: &f.agent.id,
        conversation_id: &baseline.conversation_id,
    };
    let queue_scope = ConversationInputScope {
        agent_id: scope.agent_id,
        conversation_id: scope.conversation_id,
        target: &ConversationTarget::NotStarted,
    };
    let before = store
        .conversation_inputs(&actor, &queue_scope, None, 25, f.now)
        .await?;
    assert_eq!(before.len(), 1);
    assert!(matches!(
        store
            .reserve_pending_chat_upload(&f.other.digest(), &scope, "private.txt")
            .await,
        Err(StoreError::NotFound)
    ));

    let reservation = store
        .reserve_pending_chat_upload(&actor, &scope, "private.txt")
        .await?;
    let verified = VerifiedPendingBytes {
        size_bytes: 9,
        sha256: [11; 32],
    };
    let interrupted = store
        .reserve_pending_chat_upload(&actor, &scope, "interrupted.txt")
        .await?;
    for _ in 0..2 {
        store
            .abandon_unfinished_filesystem_upload(&interrupted)
            .await?;
    }
    assert!(matches!(
        store
            .check_pending_chat_write(&actor, &scope, &interrupted)
            .await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        store
            .finalize_pending_chat_upload(&actor, &scope, &interrupted, &verified)
            .await,
        Err(StoreError::NotFound)
    ));
    let retirements = store.chat_object_retirements(25).await?;
    assert_eq!(retirements.len(), 1);
    assert_eq!(retirements[0].object_key(), interrupted.object_key());
    // Fixture has no external bytes or writer for this reservation.
    store
        .acknowledge_chat_object_retirement(&retirements[0])
        .await?;
    assert!(matches!(
        store
            .finalize_pending_chat_upload(&f.other.digest(), &scope, &reservation, &verified)
            .await,
        Err(StoreError::NotFound)
    ));
    let upload = store
        .finalize_pending_chat_upload(&actor, &scope, &reservation, &verified)
        .await?;
    store
        .abandon_unfinished_filesystem_upload(&reservation)
        .await?;
    assert!(store.chat_object_retirements(25).await?.is_empty());
    let recovered = store
        .finalize_pending_chat_upload(&actor, &scope, &reservation, &verified)
        .await?;
    assert_eq!(upload.upload_id, recovered.upload_id);
    assert_ne!(upload.upload_id, reservation.object_key());
    assert_eq!(upload.completed_at, recovered.completed_at);
    assert!(matches!(
        store
            .finalize_pending_chat_upload(
                &actor,
                &scope,
                &reservation,
                &VerifiedPendingBytes {
                    size_bytes: 10,
                    ..verified
                },
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let after = store
        .conversation_inputs(&actor, &queue_scope, None, 25, f.now)
        .await?;
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].reference.id, baseline.id);

    let intake = std::time::Duration::from_secs(60);
    let mut restart_objects = Vec::new();
    for (name, settle, finish) in [
        ("restart-settled.txt", true, false),
        ("restart-possible.txt", false, false),
        ("restart-finalized.txt", true, true),
        ("restart-unversioned.txt", true, false),
    ] {
        let object = store
            .reserve_pending_s3_upload(&actor, &scope, name, intake)
            .await?;
        store
            .advance_pending_s3_write(
                &object,
                Some(&PendingS3Write::Reserved),
                &PendingS3Write::PutMayRun,
            )
            .await?;
        if settle {
            store
                .advance_pending_s3_write(
                    &object,
                    Some(&PendingS3Write::PutMayRun),
                    &PendingS3Write::Published {
                        version_id: (name != "restart-unversioned.txt")
                            .then(|| "restart-exact".into()),
                    },
                )
                .await?;
        }
        if finish {
            store
                .finalize_pending_chat_upload(&actor, &scope, &object, &verified)
                .await?;
        }
        restart_objects.push(object);
    }
    assert_eq!(store.expire_settled_unfinished_s3_uploads(10).await?, 0);
    fixture_sql("UPDATE chat_attachment_objects SET write_started_at=1,s3_finalize_before=2
                 WHERE namespace='PENDING' AND attachment_id IN (SELECT id FROM chat_attachments WHERE display_name LIKE 'restart-%')").await?;
    let [settled, possible, finalized, unversioned] = restart_objects.as_slice() else {
        return Err("Missing restart cases".into());
    };
    assert!(matches!(
        store
            .finalize_pending_chat_upload(&actor, &scope, settled, &verified)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert_eq!(store.expire_settled_unfinished_s3_uploads(10).await?, 2);
    assert_eq!(store.expire_settled_unfinished_s3_uploads(10).await?, 0);
    let retired = store.chat_object_retirements(25).await?;
    assert_eq!(retired.len(), 2);
    assert!(retired.iter().any(|row| row.object_key() == settled.object_key() &&
        matches!(row.s3_write(), Some(PendingS3Write::Published { version_id: Some(version) }) if version == "restart-exact")));
    assert!(
        retired
            .iter()
            .any(|row| row.object_key() == unversioned.object_key()
                && matches!(
                    row.s3_write(),
                    Some(PendingS3Write::Published { version_id: None })
                ))
    );
    store
        .finalize_pending_chat_upload(&actor, &scope, finalized, &verified)
        .await?;
    assert!(matches!(
        store
            .finalize_pending_chat_upload(&actor, &scope, possible, &verified)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    for row in retired {
        store.acknowledge_chat_object_retirement(&row).await?;
    }
    let unwritten = store
        .reserve_pending_s3_upload(&actor, &scope, "hosted-before-write.txt", intake)
        .await?;
    assert!(matches!(
        store
            .advance_pending_s3_write(&unwritten, None, &PendingS3Write::PutMayRun)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    store.abandon_unissued_s3_upload(&unwritten).await?;
    assert!(matches!(
        store
            .advance_pending_s3_write(
                &unwritten,
                Some(&PendingS3Write::Reserved),
                &PendingS3Write::PutMayRun
            )
            .await,
        Err(StoreError::NotFound)
    ));
    let retired = store.chat_object_retirements(25).await?;
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].object_key(), unwritten.object_key());
    assert!(matches!(
        retired[0].s3_write(),
        Some(PendingS3Write::Reserved)
    ));
    store
        .acknowledge_chat_object_retirement(&retired[0])
        .await?;
    let aged = store
        .reserve_pending_s3_upload(&actor, &scope, "hosted-expired-pregrant.txt", intake)
        .await?;
    assert_eq!(store.expire_unissued_s3_uploads(10).await?, 0);
    fixture_sql("UPDATE chat_attachment_objects SET write_started_at=1,s3_issue_before=2 WHERE attachment_id IN (SELECT id FROM chat_attachments WHERE display_name='hosted-expired-pregrant.txt')").await?;
    assert!(matches!(
        store
            .advance_pending_s3_write(
                &aged,
                Some(&PendingS3Write::Reserved),
                &PendingS3Write::PutMayRun
            )
            .await,
        Err(StoreError::Conflict)
    ));
    assert_eq!(store.expire_unissued_s3_uploads(10).await?, 1);
    assert_eq!(store.expire_unissued_s3_uploads(10).await?, 0);
    let retired = store.chat_object_retirements(25).await?;
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].object_key(), aged.object_key());
    assert!(matches!(
        retired[0].s3_write(),
        Some(PendingS3Write::Reserved)
    ));
    store
        .acknowledge_chat_object_retirement(&retired[0])
        .await?;

    let aging_preview = store
        .reserve_pending_s3_upload(&actor, &scope, "hosted-expired-preview.png", intake)
        .await?;
    store
        .advance_pending_s3_write(
            &aging_preview,
            Some(&PendingS3Write::Reserved),
            &PendingS3Write::PutMayRun,
        )
        .await?;
    store
        .advance_pending_s3_write(
            &aging_preview,
            Some(&PendingS3Write::PutMayRun),
            &PendingS3Write::Published {
                version_id: Some("expired-preview-source".into()),
            },
        )
        .await?;
    let waiting = store
        .reserve_user_s3_preview(&actor, &scope, &aging_preview, intake)
        .await?;
    fixture_sql(
        "UPDATE chat_attachment_objects SET write_started_at=1,s3_issue_before=2
        WHERE namespace='PREVIEW' AND attachment_id IN (
            SELECT id FROM chat_attachments WHERE display_name='hosted-expired-preview.png'
        )",
    )
    .await?;
    assert_eq!(store.expire_unissued_s3_previews(1).await?, 1);
    assert_eq!(store.expire_unissued_s3_previews(1).await?, 0);
    assert!(matches!(
        store
            .issue_user_s3_preview(&actor, &scope, &aging_preview, waiting)
            .await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        store
            .finalize_pending_chat_upload(&actor, &scope, &aging_preview, &verified)
            .await,
        Err(StoreError::NotFound)
    ));
    let retired = store.chat_object_retirements(25).await?;
    assert_eq!(retired.len(), 2);
    assert!(retired.iter().any(|record| record.object_key() == aging_preview.object_key()
        && matches!(record.s3_write(), Some(PendingS3Write::Published { version_id: Some(version) })
            if version == "expired-preview-source")));
    assert!(retired.iter().any(|record| record.namespace()
        == chapchoo_persistence::ChatObjectNamespace::Preview
        && matches!(record.s3_write(), Some(PendingS3Write::Reserved))));
    for record in retired {
        store.acknowledge_chat_object_retirement(&record).await?;
    }

    let mut uploads = vec![upload.upload_id];
    for name in ["second.txt", "age-for-expiry.txt"] {
        let reservation = if name == "second.txt" {
            store
                .reserve_pending_s3_upload(&actor, &scope, name, intake)
                .await?
        } else {
            store
                .reserve_pending_chat_upload(&actor, &scope, name)
                .await?
        };
        if name == "second.txt" {
            let put = PendingS3Write::PutMayRun;
            store
                .advance_pending_s3_write(&reservation, Some(&PendingS3Write::Reserved), &put)
                .await?;
            assert_eq!(store.expire_unissued_s3_uploads(10).await?, 0);
            store.abandon_unissued_s3_upload(&reservation).await?;
            store
                .abandon_unfinished_filesystem_upload(&reservation)
                .await?;
            assert!(store.chat_object_retirements(25).await?.is_empty());
            assert!(matches!(
                store
                    .finalize_pending_chat_upload(&actor, &scope, &reservation, &verified)
                    .await,
                Err(StoreError::InvalidTransition)
            ));
            assert!(matches!(
                store
                    .advance_pending_s3_write(&reservation, Some(&PendingS3Write::Reserved), &put)
                    .await,
                Err(StoreError::Conflict)
            ));
            store
                .advance_pending_s3_write(
                    &reservation,
                    Some(&put),
                    &PendingS3Write::Published {
                        version_id: Some("fixture-version".to_owned()),
                    },
                )
                .await?;
            assert!(matches!(
                store
                    .reserve_user_s3_preview(&f.other.digest(), &scope, &reservation, intake)
                    .await,
                Err(StoreError::NotFound)
            ));
            let preview = store
                .reserve_user_s3_preview(&actor, &scope, &reservation, intake)
                .await?;
            assert!(matches!(
                store
                    .finalize_pending_chat_upload(&actor, &scope, &reservation, &verified)
                    .await,
                Err(StoreError::InvalidTransition)
            ));
            let issued = store
                .issue_user_s3_preview(&actor, &scope, &reservation, preview)
                .await?;
            let settled = store
                .settle_user_s3_preview(issued, Some("fixture-preview-version".into()))
                .await?;
            assert!(matches!(
                store
                    .finalize_pending_chat_upload(&actor, &scope, &reservation, &verified)
                    .await,
                Err(StoreError::InvalidTransition)
            ));
            uploads.push(
                store
                    .finalize_s3_upload_with_preview(
                        &actor,
                        &scope,
                        &reservation,
                        &verified,
                        settled,
                        &VerifiedPendingBytes {
                            size_bytes: 16,
                            sha256: [9; 32],
                        },
                    )
                    .await?
                    .upload_id,
            );
            // Losing the receipt after finalization must not retire either
            // the completed original or its committed derivative.
            store
                .abandon_settled_s3_upload(&reservation, Some("fixture-version".into()))
                .await?;
            assert!(store.chat_object_retirements(25).await?.is_empty());
            continue;
        }
        uploads.push(
            store
                .finalize_pending_chat_upload(&actor, &scope, &reservation, &verified)
                .await?
                .upload_id,
        );
    }
    fixture_sql(AGE_FIXTURE).await?;
    let send = AcceptConversationInput {
        agent_id: f.agent.id.clone(),
        conversation_id: Some(baseline.conversation_id.clone()),
        request_id: "attachment-send".to_owned(),
        target: ConversationTarget::NotStarted,
        text: ConversationText::parse("Keep the entire set".to_owned())?,
    };
    // Partner remains unbound when the other upload is ineligible.
    assert!(matches!(
        store
            .admit_conversation_input_with_uploads(&actor, &send, &uploads, f.now)
            .await,
        Err(StoreError::AttachmentReselectionRequired)
    ));
    assert_eq!(store.expire_completed_chat_uploads(10).await?, 1);
    assert!(matches!(
        store
            .admit_conversation_input_with_uploads(&actor, &send, &uploads, f.now)
            .await,
        Err(StoreError::AttachmentReselectionRequired)
    ));
    assert!(
        store
            .conversation_input_reference(
                &actor,
                scope.agent_id,
                scope.conversation_id,
                &send.request_id,
                f.now
            )
            .await?
            .is_none()
    );
    uploads.pop();
    let old_limits = store.admin_attachment_limits(&actor, f.now).await?;
    let one = std::num::NonZeroU64::new(1).ok_or("Expected fixture count")?;
    store
        .update_attachment_limits(
            &actor,
            chapchoo_domain::AttachmentLimits {
                count: one,
                ..old_limits
            },
            f.now,
        )
        .await?;
    assert!(matches!(
        store
            .admit_conversation_input_with_uploads(&actor, &send, &uploads, f.now)
            .await,
        Err(StoreError::AttachmentLimit(
            chapchoo_domain::AttachmentLimitExceeded::Count
        ))
    ));
    store
        .update_attachment_limits(&actor, old_limits, f.now)
        .await?;
    let oversized = AcceptConversationInput {
        agent_id: send.agent_id.clone(),
        conversation_id: send.conversation_id.clone(),
        request_id: send.request_id.clone(),
        target: send.target.clone(),
        text: ConversationText::parse(
            "\"".repeat(chapchoo_domain::MAX_NATIVE_INPUT_FRAME_BYTES / 2),
        )?,
    };
    assert!(matches!(
        store
            .admit_conversation_input_with_uploads(&actor, &oversized, &uploads, f.now)
            .await,
        Err(StoreError::InvalidInput)
    ));
    assert!(
        store
            .conversation_input_reference(
                &actor,
                scope.agent_id,
                scope.conversation_id,
                &send.request_id,
                f.now,
            )
            .await?
            .is_none()
    );
    let accepted = store
        .admit_conversation_input_with_uploads(&actor, &send, &uploads, f.now)
        .await?;
    assert!(matches!(accepted, ConversationInputAdmission::Accepted(_)));
    let recovered = store
        .admit_conversation_input_with_uploads(&actor, &send, &uploads, f.now)
        .await?;
    assert!(matches!(recovered, ConversationInputAdmission::Existing(_)));
    let accepted = accepted.into_receipt();
    assert_eq!(accepted.id, recovered.into_receipt().id);
    let retained = store
        .conversation_inputs(&actor, &queue_scope, None, 25, f.now)
        .await?;
    let files = &retained
        .iter()
        .find(|input| input.reference.id == accepted.id)
        .ok_or("Attached send not retained")?
        .attachments;
    assert_eq!(
        files.iter().map(|file| &file.id).collect::<Vec<_>>(),
        uploads.iter().collect::<Vec<_>>(),
    );
    assert!(!files[0].has_saved_preview);
    assert!(files[1].has_saved_preview);
    let mut preview = ChatPreviewScope {
        conversation: chapchoo_persistence::ConversationMessageScope {
            agent_id: scope.agent_id,
            conversation_id: scope.conversation_id,
        },
        attachment_id: &files[1].id,
        message_id: None,
        input_id: Some(&accepted.id),
    };
    assert_eq!(
        store
            .chat_preview(&actor, &preview)
            .await?
            .version_id
            .as_deref(),
        Some("fixture-preview-version"),
    );
    for input_id in [None, Some(baseline.id.as_str())] {
        preview.input_id = input_id;
        assert!(matches!(
            store.chat_preview(&actor, &preview).await,
            Err(StoreError::NotFound)
        ));
    }
    preview.input_id = Some(&accepted.id);
    assert!(matches!(
        store.chat_preview(&f.other.digest(), &preview).await,
        Err(StoreError::NotFound)
    ));
    uploads.reverse();
    assert!(matches!(
        store
            .admit_conversation_input_with_uploads(&actor, &send, &uploads, f.now)
            .await,
        Err(StoreError::Conflict)
    ));
    assert!(matches!(
        store.admit_conversation_input(&actor, &send, f.now).await,
        Err(StoreError::Conflict)
    ));
    fixture_sql(PICKUP_READY_FIXTURE).await?;
    let claim = f
        .claim(store, &accepted.conversation_id, &accepted.id)
        .await?;
    let target = ConversationDeliveryTarget {
        snapshot: snapshot("attachment-snapshot")?,
        native_session: NativeConversationId::parse("attachment-native".to_owned())?,
    };
    let operation = ConversationOperationForwarding {
        agent_id: &f.agent.id,
        conversation_id: &accepted.conversation_id,
        operation_id: &accepted.id,
        target: &target,
    };
    let pickup = AttachmentPickup {
        operation: &operation,
        claim_id: &claim,
    };
    let computer = ComputerRequest {
        computer_id: &f.agent.computer.id,
        request_id: &f.agent.computer.current_request_id,
    };
    let stage = chapchoo_persistence::QueuedConversationCommand::StageAttachments(
        ConversationOperationForwarding { ..operation },
    );
    let authority = chapchoo_persistence::ConversationInputAuthority {
        agent_id: f.agent.id.clone(),
        conversation_id: accepted.conversation_id.clone(),
        input_id: accepted.id.clone(),
        claim_id: claim.clone(),
    };
    store
        .queued_connector_delivery_snapshot(&authority, computer, &f.execution, &stage)
        .await?;
    let key = f.connector.digest();
    let source = f.source(&key);
    let wrong_key = BearerSecret::generate()?.digest();
    assert!(matches!(
        store
            .connector_attachment_manifest(&f.source(&wrong_key), &pickup)
            .await,
        Err(StoreError::Unauthenticated)
    ));
    let manifest = store
        .connector_attachment_manifest(&source, &pickup)
        .await?;
    assert_eq!(manifest.len(), 2);
    // A current Kubernetes Connector route is not by itself mount proof.
    assert!(matches!(
        store
            .connector_attachment_manifest_for_storage(&source, &pickup, true)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let mut staged: Vec<_> = manifest
        .into_iter()
        .map(|member| StagedAttachment {
            attachment_id: member.attachment_id,
            size_bytes: member.size_bytes,
            sha256: member.sha256,
        })
        .collect();
    assert_eq!(staged[0].attachment_id, uploads[1]);
    assert_eq!(staged[1].attachment_id, uploads[0]);
    assert!(matches!(
        store
            .verify_connector_attachment_pickup(&source, &pickup, &staged[..1])
            .await,
        Err(StoreError::Conflict)
    ));
    staged.reverse();
    assert!(matches!(
        store
            .verify_connector_attachment_pickup(&source, &pickup, &staged)
            .await,
        Err(StoreError::Conflict)
    ));
    staged.reverse();
    let evidence = store
        .verify_connector_attachment_pickup(&source, &pickup, &staged)
        .await?;
    let route = store
        .resolve_connector_route(&f.agent.computer.id)
        .await?
        .ok_or("Missing route")?;
    let observed = store
        .verify_queued_attachment_observation(
            &authority,
            &route,
            &f.execution,
            &operation,
            "observed-stage",
            &staged,
        )
        .await?;
    assert!(observed.binds(
        &operation,
        &claim,
        &f.execution,
        &f.session,
        &route.component
    ));
    assert!(matches!(
        store
            .verify_queued_attachment_observation(
                &authority,
                &route,
                &f.execution,
                &operation,
                "observed-stage",
                &staged[..1],
            )
            .await,
        Err(StoreError::Conflict)
    ));
    assert!(matches!(
        store
            .queued_begin_conversation_input_forwarding(&authority, &route, &operation)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(evidence.binds(
        &operation,
        &claim,
        &f.execution,
        &f.session,
        &route.component
    ));
    assert!(!evidence.binds(
        &operation,
        &baseline.id,
        &f.execution,
        &f.session,
        &route.component
    ));
    assert!(!evidence.binds(
        &operation,
        &claim,
        &f.execution,
        "obsolete-session",
        &route.component
    ));
    let replacement = store
        .prepare_connector_connection(&f.session, &key, &f.control)
        .await?;
    let replacement_route = store
        .admit_connector_connection(
            &f.session,
            &key,
            replacement.expected.as_ref(),
            &replacement.owner,
            DirectoryPolicy::default(),
        )
        .await?;
    assert!(matches!(
        store
            .verify_queued_attachment_observation(
                &authority,
                &route,
                &f.execution,
                &operation,
                "observed-stage",
                &staged
            )
            .await,
        Err(StoreError::Conflict)
    ));
    assert!(!evidence.binds(
        &operation,
        &claim,
        &f.execution,
        &f.session,
        &replacement_route
    ));
    assert!(matches!(
        store.connector_attachment_manifest(&source, &pickup).await,
        Err(StoreError::Unauthenticated)
    ));
    let source = ConnectorSource {
        connection_id: &replacement.owner.connection_id,
        ..source
    };
    store
        .verify_connector_attachment_pickup(&source, &pickup, &staged)
        .await?;
    store
        .release_conversation_input_claim(&accepted.conversation_id, &accepted.id, &claim, false)
        .await?;
    let reclaimed = store
        .claim_conversation_input(
            &chapchoo_persistence::ConversationInputCandidate {
                id: accepted.id.clone(),
                conversation_id: accepted.conversation_id.clone(),
                agent_id: f.agent.id.clone(),
            },
            DirectoryPolicy::default(),
        )
        .await?
        .ok_or("Expected replacement claim")?;
    assert_ne!(reclaimed.claim_id, claim);
    let current_route = store
        .resolve_connector_route(&f.agent.computer.id)
        .await?
        .ok_or("Missing replacement route")?;
    assert!(matches!(
        store
            .verify_queued_attachment_observation(
                &authority,
                &current_route,
                &f.execution,
                &operation,
                "observed-stage",
                &staged
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .queued_connector_delivery_snapshot(&authority, computer, &f.execution, &stage)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let authority = chapchoo_persistence::ConversationInputAuthority {
        claim_id: reclaimed.claim_id.clone(),
        ..authority
    };
    assert!(matches!(
        store
            .verify_connector_attachment_pickup(&source, &pickup, &staged)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let pickup = AttachmentPickup {
        operation: &operation,
        claim_id: &reclaimed.claim_id,
    };
    store
        .verify_connector_attachment_pickup(&source, &pickup, &staged)
        .await?;
    fixture_sql(REVOKE_SUBMITTER_FIXTURE).await?;
    assert!(matches!(
        store.connector_attachment_manifest(&source, &pickup).await,
        Err(StoreError::Unauthenticated)
    ));
    assert!(matches!(
        store
            .verify_connector_attachment_pickup(&source, &pickup, &staged)
            .await,
        Err(StoreError::Unauthenticated)
    ));
    fixture_sql(RESTORE_SUBMITTER_FIXTURE).await?;

    // A legacy result must not give a file input a receipt or retire its bytes,
    // even with a matching delivery row and a live route.
    fixture_sql(POSSIBLE_PICKUP_FIXTURE).await?;
    assert!(matches!(
        store
            .queued_connector_delivery_snapshot(&authority, computer, &f.execution, &stage)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .complete_conversation_input_forwarding(
                &source,
                &operation,
                &ConversationInputOutcome::Steered,
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    store
        .fail_conversation_input(scope.conversation_id, &accepted.id)
        .await?;
    assert!(
        store
            .conversation_input_failed_for_owner(scope.conversation_id, &accepted.id)
            .await?
    );
    // Settling the queue as failed must not turn missing pickup evidence
    // into proof of non-delivery.
    fixture_sql("UPDATE conversation_input_delivery SET attachment_pickup_key='fixture-possible-stage'
        WHERE operation_id IN (SELECT id FROM conversation_inputs WHERE request_id='attachment-send')").await?;
    assert!(
        store
            .conversation_input_failed_for_owner(scope.conversation_id, &accepted.id)
            .await?
    );
    let failed_scope = ConversationInputScope {
        target: &ConversationTarget::Snapshot(target.snapshot.clone()),
        ..queue_scope
    };
    let retirement_count = store.chat_object_retirements(25).await?.len();
    assert!(
        store
            .claim_conversation_input(
                &chapchoo_persistence::ConversationInputCandidate {
                    agent_id: scope.agent_id.into(),
                    conversation_id: scope.conversation_id.into(),
                    id: accepted.id.clone(),
                },
                DirectoryPolicy::default()
            )
            .await?
            .is_none()
    );
    for remove_delivery in [false, true] {
        if remove_delivery {
            fixture_sql(REMOVE_POSSIBLE_PICKUP_FIXTURE).await?;
        }
        assert!(matches!(
            store
                .delete_failed_conversation_input(&actor, &failed_scope, &send.request_id, f.now)
                .await,
            Err(StoreError::InvalidTransition)
        ));
        assert_eq!(
            store.chat_object_retirements(25).await?.len(),
            retirement_count
        );
    }
    fixture_sql(
        "UPDATE conversation_inputs SET queue_state='PENDING' WHERE request_id='attachment-send'",
    )
    .await?;
    store
        .verify_connector_attachment_pickup(&source, &pickup, &staged)
        .await?;

    // Use the ordinary preparation and native/source acknowledgements before
    // asking the Store to grant forwarding for the measured set.
    fixture_sql("UPDATE conversations SET source_state='NOT_STARTED',source_snapshot=NULL,native_session_id=NULL").await?;
    let setup = chapchoo_persistence::ConversationInputPreparation {
        agent_id: operation.agent_id,
        conversation_id: operation.conversation_id,
        operation_id: operation.operation_id,
    };
    store
        .queued_begin_conversation_input_preparation(&authority, &current_route, &setup)
        .await?;
    let instructions =
        chapchoo_domain::ProjectInstructions::new(vec![chapchoo_domain::InstructionSource {
            kind: chapchoo_domain::InstructionSourceKind::Product,
            text: "Preserve user files.".into(),
        }])?;
    store
        .seal_queued_project_instructions(
            &authority,
            &current_route,
            &setup,
            &instructions,
            br#"{"tools":[]}"#,
        )
        .await?;
    store
        .complete_conversation_input_preparation(
            &source,
            &setup,
            &chapchoo_persistence::ConversationPreparationOutcome::SessionReady(target.clone()),
        )
        .await?;
    store
        .bind_conversation_source(
            &source,
            &SourceBinding {
                conversation_id: accepted.conversation_id.clone(),
                expected_previous: None,
                snapshot: target.snapshot.clone(),
                native_session: target.native_session.clone(),
            },
        )
        .await?;
    store
        .complete_conversation_source(&source, &accepted.conversation_id, &target.snapshot, None)
        .await?;
    let stage = "staging-fixture";
    // This fixture has a live Kubernetes Connector but no observed saved
    // mount. Production cannot stage or verify bytes on that route yet.
    assert!(matches!(
        store
            .queued_attachment_preparation_for_storage(
                &authority,
                &current_route,
                &operation,
                computer.request_id,
                true,
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .verify_connector_attachment_pickup_for_storage(&source, &pickup, &staged, true)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .verify_queued_attachment_observation_for_storage(
                &authority,
                &current_route,
                &f.execution,
                &operation,
                (stage, &staged),
                true,
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store.queued_attachment_preparation(&authority, &current_route, &operation, computer.request_id).await?,
        QueuedAttachmentPreparation::Stage { computer_id, execution_id }
            if computer_id == computer.computer_id && execution_id == f.execution
    ));
    assert!(matches!(
        store
            .queued_attachment_preparation(
                &authority,
                &current_route,
                &operation,
                "changed-request"
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let proof = store
        .verify_queued_attachment_observation(
            &authority,
            &current_route,
            &f.execution,
            &operation,
            stage,
            &staged,
        )
        .await?;
    let forwarding = AttachmentForwardingStage {
        call_id: stage,
        verification: &proof,
        measured: &staged,
        require_live_hosted_mount: false,
    };
    assert!(matches!(
        store
            .queued_begin_attachment_forwarding(
                &authority,
                &current_route,
                &operation,
                &AttachmentForwardingStage {
                    require_live_hosted_mount: true,
                    ..forwarding
                },
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .queued_begin_attachment_forwarding(
                &authority,
                &current_route,
                &operation,
                &AttachmentForwardingStage {
                    call_id: "other-stage",
                    ..forwarding
                },
            )
            .await,
        Err(StoreError::Conflict)
    ));
    assert!(matches!(
        store
            .queued_begin_attachment_forwarding(
                &authority,
                &current_route,
                &operation,
                &AttachmentForwardingStage {
                    measured: &staged[..1],
                    ..forwarding
                }
            )
            .await,
        Err(StoreError::Conflict)
    ));
    assert!(matches!(
        store
            .queued_begin_attachment_forwarding(
                &authority,
                &current_route,
                &operation,
                &AttachmentForwardingStage {
                    verification: &evidence,
                    ..forwarding
                }
            )
            .await,
        Err(StoreError::Conflict)
    ));
    assert!(matches!(
        store
            .queued_begin_attachment_forwarding(&authority, &current_route, &operation, &forwarding)
            .await?,
        chapchoo_persistence::ConversationForwardingAdmission::Granted(_)
    ));
    assert!(matches!(
        store
            .queued_attachment_preparation(
                &authority,
                &current_route,
                &operation,
                computer.request_id
            )
            .await?,
        QueuedAttachmentPreparation::AlreadyAttempted
    ));
    assert!(matches!(
        store
            .queued_begin_attachment_forwarding(&authority, &current_route, &operation, &forwarding)
            .await?,
        chapchoo_persistence::ConversationForwardingAdmission::Existing(_)
    ));
    assert!(matches!(
        store.connector_input_chunk(&source, &operation, 0).await,
        Err(StoreError::InvalidTransition)
    ));
    let text_command =
        chapchoo_persistence::QueuedConversationCommand::Input(ConversationOperationForwarding {
            ..operation
        });
    assert!(matches!(
        store
            .queued_connector_delivery_snapshot(&authority, computer, &f.execution, &text_command)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    use chapchoo_persistence::QueuedConversationCommand::ForwardAttachments;
    store
        .queued_connector_delivery_snapshot(
            &authority,
            computer,
            &f.execution,
            &ForwardAttachments {
                draft: ConversationOperationForwarding { ..operation },
                stage_call_id: stage,
                route: &current_route,
            },
        )
        .await?;
    assert!(matches!(
        store
            .queued_connector_delivery_snapshot(
                &authority,
                computer,
                &f.execution,
                &ForwardAttachments {
                    draft: ConversationOperationForwarding { ..operation },
                    stage_call_id: "different-stage",
                    route: &current_route,
                }
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .queued_connector_delivery_snapshot(
                &authority,
                computer,
                &f.execution,
                &ForwardAttachments {
                    draft: ConversationOperationForwarding { ..operation },
                    stage_call_id: stage,
                    route: &route,
                }
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let body = store
        .connector_staged_input_chunk(&source, &pickup, stage, 0)
        .await?;
    assert_eq!(body.bytes, b"Keep the entire set");
    let terminal = store
        .connector_staged_input_chunk(&source, &pickup, stage, body.total_bytes)
        .await?;
    assert_eq!(terminal.offset, body.total_bytes);
    assert!(terminal.bytes.is_empty());
    assert!(matches!(
        store
            .connector_staged_input_chunk(&source, &pickup, "different-stage", 0)
            .await,
        Err(StoreError::Conflict)
    ));
    assert!(matches!(
        store
            .connector_staged_input_chunk(
                &source,
                &AttachmentPickup {
                    claim_id: &claim,
                    ..pickup
                },
                stage,
                0,
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .connector_staged_input_chunk(&f.source(source.credential), &pickup, stage, 0)
            .await,
        Err(StoreError::Unauthenticated)
    ));
    fixture_sql(REVOKE_SUBMITTER_FIXTURE).await?;
    assert!(matches!(
        store
            .connector_staged_input_chunk(&source, &pickup, stage, body.total_bytes)
            .await,
        Err(StoreError::Unauthenticated)
    ));
    fixture_sql(RESTORE_SUBMITTER_FIXTURE).await?;
    let originals = [
        PickedUpOriginal {
            attachment_id: &staged[0].attachment_id,
            path: "/fixture/0",
            identity_kind: "fixture-only",
            volume_identity: b"volume",
            file_identity: b"first",
        },
        PickedUpOriginal {
            attachment_id: &staged[1].attachment_id,
            path: "/fixture/1",
            identity_kind: "fixture-only",
            volume_identity: b"volume",
            file_identity: b"second",
        },
    ];
    let report = AttachmentPickupCompletion {
        claim_id: pickup.claim_id,
        stage_call_id: stage,
        inserted_native_message_id: "native-message",
        originals: &originals,
    };
    assert!(matches!(
        store
            .complete_attachment_pickup(
                &source,
                &operation,
                &AttachmentPickupCompletion {
                    originals: &originals[..1],
                    ..report
                }
            )
            .await,
        Err(StoreError::Conflict)
    ));
    assert!(matches!(
        store
            .complete_attachment_pickup(
                &source,
                &operation,
                &AttachmentPickupCompletion {
                    stage_call_id: "obsolete-stage",
                    ..report
                }
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let before = store.chat_object_retirements(25).await?.len();
    fixture_sql(
        "CREATE UNIQUE INDEX fixture_reject_same_file ON chat_attachment_originals(file_identity)",
    )
    .await?;
    let duplicate = [
        PickedUpOriginal { ..originals[0] },
        PickedUpOriginal {
            file_identity: originals[0].file_identity,
            ..originals[1]
        },
    ];
    assert!(
        store
            .complete_attachment_pickup(
                &source,
                &operation,
                &AttachmentPickupCompletion {
                    originals: &duplicate,
                    ..report
                }
            )
            .await
            .is_err()
    );
    assert_eq!(store.chat_object_retirements(25).await?.len(), before);
    fixture_sql("DROP INDEX fixture_reject_same_file").await?;
    assert!(matches!(
        store
            .fail_conversation_input_attempt(&source, &operation)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .conversation_input_queue_state(operation.conversation_id, operation.operation_id)
            .await?,
        chapchoo_persistence::ConversationInputQueueState::Pending
    ));
    let later = store
        .accept_conversation_input(
            &actor,
            &AcceptConversationInput {
                request_id: "plain-input-after-attachment".into(),
                target: ConversationTarget::Snapshot(target.snapshot.clone()),
                ..send.clone()
            },
            f.now,
        )
        .await?;
    let next = chapchoo_persistence::ConversationInputCandidate {
        agent_id: operation.agent_id.into(),
        conversation_id: operation.conversation_id.into(),
        id: later.id.clone(),
    };
    assert!(
        store
            .claim_conversation_input(&next, DirectoryPolicy::default())
            .await?
            .is_none()
    );
    assert!(matches!(
        store
            .release_conversation_input_claim(
                operation.conversation_id,
                operation.operation_id,
                &authority.claim_id,
                true,
            )
            .await?,
        chapchoo_persistence::ConversationInputQueueState::Error
    ));
    assert!(
        store
            .conversation_input_failed_for_owner(operation.conversation_id, operation.operation_id)
            .await?
    );
    let manual_retry = chapchoo_persistence::RetryConversationInput {
        agent_id: operation.agent_id.into(),
        conversation_id: operation.conversation_id.into(),
        target: ConversationTarget::Snapshot(target.snapshot.clone()),
        original_input_id: accepted.id.clone(),
        original_request_id: send.request_id.clone(),
        request_id: "retry-unverified-pickup".into(),
    };
    let possible_plan = store.plan_attachment_retry(&actor, &manual_retry).await?;
    assert!(!possible_plan.members().is_empty());
    assert!(
        store
            .claim_conversation_input(&next, DirectoryPolicy::default())
            .await?
            .is_some()
    );
    store
        .fail_conversation_input(operation.conversation_id, &later.id)
        .await?;
    for _ in 0..2 {
        assert_eq!(
            store
                .complete_attachment_pickup(&source, &operation, &report)
                .await?,
            chapchoo_persistence::ConversationInputReportAcknowledgement::Recorded
        );
    }
    assert!(
        store
            .plan_attachment_retry(&actor, &manual_retry)
            .await
            .is_err(),
        "A late success must close the retry before replacement"
    );
    fixture_sql(
        "CREATE TEMP TABLE fixture_assert_pickup_preview (verified INTEGER NOT NULL CHECK(verified=1));
         INSERT INTO fixture_assert_pickup_preview SELECT CASE WHEN count(*)=1 THEN 1 ELSE 0 END
         FROM chat_attachments a JOIN chat_attachment_objects o ON o.attachment_id=a.id
         WHERE a.display_name='second.txt' AND a.message_id IS NOT NULL
           AND o.namespace='PREVIEW' AND o.completed_at IS NOT NULL AND o.size_bytes=16;",
    )
    .await?;
    assert_eq!(store.chat_object_retirements(25).await?.len(), before + 2);
    assert!(matches!(
        store
            .complete_conversation_input_forwarding(
                &source,
                &operation,
                &chapchoo_persistence::ConversationInputOutcome::Steered,
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .complete_attachment_pickup(
                &source,
                &operation,
                &AttachmentPickupCompletion {
                    inserted_native_message_id: "other-native-message",
                    ..report
                }
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let recovered = store
        .conversation_input_reference(
            &actor,
            scope.agent_id,
            scope.conversation_id,
            &send.request_id,
            f.now,
        )
        .await?
        .ok_or("Expected retained receipt reference")?;
    assert_eq!(recovered.id, accepted.id);
    assert_eq!(recovered.accepted_at, accepted.accepted_at);
    assert!(matches!(
        store
            .admit_conversation_input_with_uploads(&actor, &send, &uploads, f.now)
            .await,
        Err(StoreError::Conflict)
    ));
    uploads.reverse();
    let recovered = store
        .admit_conversation_input_with_uploads(&actor, &send, &uploads, f.now)
        .await?;
    assert!(matches!(recovered, ConversationInputAdmission::Existing(_)));
    assert_eq!(recovered.into_receipt().id, accepted.id);

    let reservation = store
        .reserve_pending_chat_upload(&actor, &scope, "before-native.txt")
        .await
        .map_err(|error| format!("Reserve before-native fixture: {error:?}"))?;
    let completed = store
        .finalize_pending_chat_upload(&actor, &scope, &reservation, &verified)
        .await?;
    let rejected = store
        .admit_conversation_input_with_uploads(
            &actor,
            &AcceptConversationInput {
                request_id: "attachment-before-native".into(),
                target: ConversationTarget::Snapshot(target.snapshot.clone()),
                ..send
            },
            std::slice::from_ref(&completed.upload_id),
            f.now,
        )
        .await
        .map_err(|error| format!("Admit before-native input: {error:?}"))?
        .into_receipt();
    let prepare = chapchoo_persistence::ConversationInputPreparation {
        agent_id: scope.agent_id,
        conversation_id: scope.conversation_id,
        operation_id: &rejected.id,
    };
    let claim = f
        .claim(store, scope.conversation_id, &rejected.id)
        .await
        .map_err(|error| format!("Claim before-native input: {error}"))?;
    store
        .begin_conversation_input_preparation(&actor, &current_route, &prepare, f.now, &claim)
        .await
        .map_err(|error| format!("Begin before-native preparation: {error:?}"))?;
    let retry = chapchoo_persistence::RetryConversationInput {
        agent_id: scope.agent_id.into(),
        conversation_id: scope.conversation_id.into(),
        target: ConversationTarget::Snapshot(target.snapshot.clone()),
        original_input_id: rejected.id.clone(),
        original_request_id: rejected.request_id,
        request_id: "retry-before-native".into(),
    };
    assert!(matches!(
        store.plan_attachment_retry(&actor, &retry).await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(
        store
            .reject_unsealed_preparation(&current_route, &prepare)
            .await
            .map_err(|error| format!("Reject unsealed preparation: {error:?}"))?
    );
    assert!(
        !store
            .reject_unsealed_preparation(&current_route, &prepare)
            .await?
    );
    fixture_sql(
        "CREATE TEMP TABLE fixture_assert_non_delivery (verified INTEGER NOT NULL CHECK(verified=1));
         INSERT INTO fixture_assert_non_delivery SELECT CASE WHEN count(*)=1 THEN 1 ELSE 0 END
         FROM conversation_inputs WHERE request_id='attachment-before-native'
         AND queue_state='ERROR' AND attachment_non_delivery_at>=accepted_at;",
    )
    .await?;
    assert!(matches!(
        store.plan_attachment_retry(&f.other.digest(), &retry).await,
        Err(StoreError::NotFound)
    ));
    let plan = store.plan_attachment_retry(&actor, &retry).await?;
    assert_eq!(plan.members().len(), 1);
    let member = &plan.members()[0];
    assert_eq!(member.attachment_id, completed.upload_id);
    assert_eq!(member.object_key(), reservation.object_key());
    assert_eq!(member.sha256, verified.sha256);
    assert!(plan.expires_at() > rejected.accepted_at);
    assert_eq!(store.expire_failed_attachment_bytes(10).await?, 0);
    let measured = [StagedAttachment {
        attachment_id: member.attachment_id.clone(),
        size_bytes: member.size_bytes,
        sha256: member.sha256,
    }];
    assert!(matches!(
        store.commit_attachment_retry(&actor, &plan, &[]).await,
        Err(StoreError::Conflict)
    ));
    fixture_sql(
        "INSERT INTO chat_attachment_objects(object_id,attachment_id,namespace,write_started_at,completed_at,size_bytes,sha256)
         SELECT i.id,a.id,'PREVIEW',o.write_started_at,o.completed_at,o.size_bytes,o.sha256
         FROM conversation_inputs i JOIN chat_attachments a ON a.input_id=i.id
         JOIN chat_attachment_objects o ON o.attachment_id=a.id AND o.namespace='PENDING'
         WHERE i.request_id='attachment-before-native';
         UPDATE conversation_inputs SET accepted_at=0,attachment_non_delivery_at=1
         WHERE request_id='attachment-before-native';",
    )
    .await?;
    assert!(matches!(
        store.plan_attachment_retry(&actor, &retry).await,
        Err(StoreError::InvalidTransition)
    ));
    assert_eq!(store.expire_failed_attachment_bytes(10).await?, 1);
    assert_eq!(store.expire_failed_attachment_bytes(10).await?, 0);
    assert!(matches!(
        store
            .commit_attachment_retry(&actor, &plan, &measured)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let new_retirements = store.chat_object_retirements(25).await?;
    assert_eq!(new_retirements.len(), before + 3);
    assert!(
        new_retirements
            .iter()
            .any(|object| object.object_key() == member.object_key())
    );
    fixture_sql(
        "CREATE TEMP TABLE fixture_assert_preserved (verified INTEGER NOT NULL CHECK(verified=1));
         INSERT INTO fixture_assert_preserved SELECT CASE WHEN count(*)=1 THEN 1 ELSE 0 END
         FROM conversation_inputs i JOIN chat_attachments a ON a.input_id=i.id
         JOIN chat_attachment_objects o ON o.attachment_id=a.id AND o.namespace='PREVIEW'
         WHERE i.request_id='attachment-before-native' AND i.queue_state='ERROR'
         AND a.display_name='before-native.txt' AND a.ordinal=0;",
    )
    .await?;
    let mut same_set = Vec::new();
    for name in ["retry-second.txt", "retry-first.txt"] {
        let reservation = store
            .reserve_pending_chat_upload(&actor, &scope, name)
            .await?;
        same_set.push(
            store
                .finalize_pending_chat_upload(&actor, &scope, &reservation, &verified)
                .await?
                .upload_id,
        );
    }
    let original = store
        .admit_conversation_input_with_uploads(
            &actor,
            &AcceptConversationInput {
                agent_id: scope.agent_id.into(),
                conversation_id: Some(scope.conversation_id.into()),
                request_id: "attachment-rebind-original".into(),
                target: retry.target.clone(),
                text: ConversationText::parse("Keep my exact retry body".into())?,
            },
            &same_set,
            f.now,
        )
        .await?
        .into_receipt();
    let before_replacement = chapchoo_persistence::ConversationInputPreparation {
        operation_id: &original.id,
        ..prepare
    };
    let claim = f.claim(store, scope.conversation_id, &original.id).await?;
    store
        .begin_conversation_input_preparation(
            &actor,
            &current_route,
            &before_replacement,
            f.now,
            &claim,
        )
        .await?;
    fixture_sql(
        "UPDATE conversation_inputs SET mac_execution_id=(SELECT c.current_execution_id
         FROM conversations v JOIN agents a ON a.id=v.agent_id JOIN computers c ON c.id=a.computer_id
         WHERE v.id=conversation_inputs.conversation_id) WHERE request_id='attachment-rebind-original';
         INSERT INTO conversation_input_delivery(operation_id,execution_id,source_snapshot,native_session_id,delivery_state)
         SELECT id,mac_execution_id,'fixture-snapshot','fixture-native','POSSIBLE'
         FROM conversation_inputs WHERE request_id='attachment-rebind-original'",
    ).await?;
    let retry_request = chapchoo_persistence::RetryConversationInput {
        request_id: "attachment-rebind-replacement".into(),
        original_request_id: original.request_id.clone(),
        original_input_id: original.id.clone(),
        ..retry
    };
    assert!(matches!(
        store.plan_attachment_retry(&actor, &retry_request).await,
        Err(StoreError::InvalidTransition)
    ));
    store
        .reject_unforwarded_mac_input(
            &chapchoo_persistence::ConversationInputAuthority {
                agent_id: scope.agent_id.into(),
                conversation_id: scope.conversation_id.into(),
                input_id: original.id.clone(),
                claim_id: claim.clone(),
            },
            &f.execution,
        )
        .await?;
    let plan = store.plan_attachment_retry(&actor, &retry_request).await?;
    assert_eq!(
        plan.members()
            .iter()
            .map(|member| &member.attachment_id)
            .collect::<Vec<_>>(),
        same_set.iter().collect::<Vec<_>>()
    );
    let mut measured = plan
        .members()
        .iter()
        .rev()
        .map(|member| StagedAttachment {
            attachment_id: member.attachment_id.clone(),
            size_bytes: member.size_bytes,
            sha256: member.sha256,
        })
        .collect::<Vec<_>>();
    assert!(matches!(
        store
            .commit_attachment_retry(&actor, &plan, &measured)
            .await,
        Err(StoreError::Conflict)
    ));
    measured.reverse();
    fixture_sql(RETRY_DOCKER_FIXTURE).await?;
    assert!(
        store
            .hosted_chat_attachment_target(&actor, scope.agent_id)
            .await?
    );
    let frozen = store
        .patch_blob_settings(
            &actor,
            configured.revision,
            &overrides,
            &BTreeMap::from([(BlobField::Admission, BlobEdit::Set("false".into()))]),
            f.now,
        )
        .await?;
    assert!(matches!(
        store
            .commit_live_hosted_attachment_retry(&actor, &plan, &measured, &overrides)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let reopened = store
        .patch_blob_settings(
            &actor,
            frozen.revision,
            &overrides,
            &BTreeMap::from([(BlobField::Admission, BlobEdit::Set("true".into()))]),
            f.now,
        )
        .await?;
    let replacement = store
        .commit_live_hosted_attachment_retry(&actor, &plan, &measured, &overrides)
        .await?;
    assert!(matches!(
        replacement,
        ConversationInputAdmission::Accepted(_)
    ));
    let replacement = replacement.into_receipt();
    assert_ne!(replacement.id, original.id);
    assert_eq!(replacement.text, original.text);
    fixture_sql(REMOVE_RETRY_DOCKER_FIXTURE).await?;
    let repeated = store
        .commit_live_hosted_attachment_retry(&actor, &plan, &[], &overrides)
        .await?;
    assert!(matches!(repeated, ConversationInputAdmission::Existing(_)));
    assert_eq!(repeated.into_receipt().id, replacement.id);
    let recovered = store
        .recover_attachment_retry(&actor, &retry_request)
        .await?
        .ok_or("Expected retained attachment Retry")?;
    assert_eq!(recovered.id, replacement.id);
    assert_eq!(recovered.accepted_at, replacement.accepted_at);
    let mismatched = chapchoo_persistence::RetryConversationInput {
        original_request_id: "mistaken-original-request".into(),
        ..retry_request.clone()
    };
    assert!(matches!(
        store.recover_attachment_retry(&actor, &mismatched).await,
        Err(StoreError::Conflict)
    ));
    assert_eq!(
        store.chat_object_retirements(25).await?.len(),
        new_retirements.len()
    );
    fixture_sql(
        "CREATE TEMP TABLE fixture_assert_rebound (verified INTEGER NOT NULL CHECK(verified=1));
         INSERT INTO fixture_assert_rebound
         SELECT CASE WHEN count(*)=2 THEN 1 ELSE 0 END
         FROM conversation_inputs i JOIN chat_attachments a ON a.input_id=i.id
         JOIN chat_attachment_objects o ON o.attachment_id=a.id AND o.namespace='PENDING'
         WHERE i.request_id='attachment-rebind-replacement' AND i.queue_state='PENDING'
         AND ((a.ordinal=0 AND a.display_name='retry-second.txt') OR (a.ordinal=1 AND a.display_name='retry-first.txt'));
         INSERT INTO fixture_assert_rebound
         SELECT CASE WHEN count(*)=0 THEN 1 ELSE 0 END
         FROM conversation_inputs WHERE request_id='attachment-rebind-original';",
    ).await?;
    let retry_claim = f
        .claim(store, scope.conversation_id, &replacement.id)
        .await?;
    let retry_authority = chapchoo_persistence::ConversationInputAuthority {
        agent_id: scope.agent_id.into(),
        conversation_id: scope.conversation_id.into(),
        input_id: replacement.id.clone(),
        claim_id: retry_claim.clone(),
    };
    let retry_prepare = chapchoo_persistence::ConversationInputPreparation {
        operation_id: &replacement.id,
        ..prepare
    };
    store
        .queued_begin_conversation_input_preparation(
            &retry_authority,
            &current_route,
            &retry_prepare,
        )
        .await?;
    store
        .seal_queued_project_instructions(
            &retry_authority,
            &current_route,
            &retry_prepare,
            &instructions,
            br#"{"tools":[]}"#,
        )
        .await?;
    store
        .complete_conversation_input_preparation(
            &source,
            &retry_prepare,
            &chapchoo_persistence::ConversationPreparationOutcome::SessionReady(target.clone()),
        )
        .await?;
    let retry_operation = ConversationOperationForwarding {
        operation_id: &replacement.id,
        ..operation
    };
    let retry_stage = "retry-stage-fixture";
    let proof = store
        .verify_queued_attachment_observation(
            &retry_authority,
            &current_route,
            &f.execution,
            &retry_operation,
            retry_stage,
            &measured,
        )
        .await?;
    let grant = store
        .queued_begin_attachment_forwarding(
            &retry_authority,
            &current_route,
            &retry_operation,
            &AttachmentForwardingStage {
                call_id: retry_stage,
                verification: &proof,
                measured: &measured,
                require_live_hosted_mount: false,
            },
        )
        .await?;
    assert!(matches!(
        grant,
        chapchoo_persistence::ConversationForwardingAdmission::Granted(_)
    ));
    let retry_originals = [
        PickedUpOriginal {
            attachment_id: &measured[0].attachment_id,
            path: "/fixture/retry/0",
            file_identity: b"retry-first",
            ..originals[0]
        },
        PickedUpOriginal {
            attachment_id: &measured[1].attachment_id,
            path: "/fixture/retry/1",
            file_identity: b"retry-second",
            ..originals[1]
        },
    ];
    store
        .complete_attachment_pickup(
            &source,
            &retry_operation,
            &AttachmentPickupCompletion {
                claim_id: &retry_claim,
                stage_call_id: retry_stage,
                inserted_native_message_id: "native-retry-message",
                originals: &retry_originals,
            },
        )
        .await?;
    assert!(matches!(
        store
            .conversation_input_queue_state(scope.conversation_id, &replacement.id)
            .await?,
        chapchoo_persistence::ConversationInputQueueState::Absent
    ));
    let after_receipt = store
        .recover_attachment_retry(&actor, &retry_request)
        .await?
        .ok_or("Expected Retry recovery after pickup")?;
    assert_eq!(after_receipt.id, replacement.id);
    assert_eq!(after_receipt.text, replacement.text);
    assert_eq!(after_receipt.accepted_at, replacement.accepted_at);
    assert!(matches!(
        store.recover_attachment_retry(&actor, &mismatched).await,
        Err(StoreError::Conflict)
    ));
    assert_eq!(
        store.chat_object_retirements(25).await?.len(),
        new_retirements.len() + 2
    );
    // Expiration kept the preview while the failed message still owned it.
    // Explicit removal retires it, but cannot retire a newer receipt's data.
    let old_preview_key = format!(
        "CB{}",
        rejected
            .id
            .strip_prefix("CO")
            .ok_or("Expected fixture operation identifier")?
    );
    for _ in 0..2 {
        store
            .delete_failed_conversation_input(
                &actor,
                &failed_scope,
                "attachment-before-native",
                f.now,
            )
            .await?;
    }
    let retired = store.chat_object_retirements(25).await?;
    assert_eq!(retired.len(), new_retirements.len() + 3);
    let preview = retired
        .iter()
        .find(|object| object.object_key() == old_preview_key)
        .ok_or("Expected retirement for removed preview owner")?;
    assert_eq!(
        preview.namespace(),
        chapchoo_persistence::ChatObjectNamespace::Preview
    );
    let taken = store.take_chat_retirement_batch(1).await?;
    assert_eq!(taken.len(), 1);
    let later = store.take_chat_retirement_batch(25).await?;
    assert_eq!(later.len(), retired.len() - 1);
    assert!(
        !later
            .iter()
            .any(|item| item.object_key() == taken[0].object_key())
    );
    assert!(store.take_chat_retirement_batch(25).await?.is_empty());
    assert_eq!(
        store.chat_object_retirements(25).await?.len(),
        retired.len()
    );
    // Simulate elapsed backoff without making the test depend on wall time.
    fixture_sql("UPDATE chat_attachment_retirements SET retire_not_before=0").await?;
    assert_eq!(
        store.take_chat_retirement_batch(25).await?.len(),
        retired.len()
    );
    assert!(
        store
            .recover_attachment_retry(&actor, &retry_request)
            .await?
            .is_some()
    );
    // Attachment Send to a stopped Cloud Computer uses the ordinary queue
    // wake. It does not need a live Connector, and a later Stop still wins.
    fixture_sql("UPDATE computers SET desired_state='STOPPED',current_execution_id=NULL,current_request_id='attachment-stop',current_action='STOP',current_phase='COMPLETED' WHERE id IN (SELECT computer_id FROM agents WHERE id IN (SELECT agent_id FROM conversations WHERE source_snapshot='attachment-snapshot'))").await?;
    let stopped_send = AcceptConversationInput {
        agent_id: scope.agent_id.into(),
        conversation_id: Some(scope.conversation_id.into()),
        target: ConversationTarget::Snapshot(target.snapshot.clone()),
        request_id: "attached-send-to-stopped".into(),
        text: ConversationText::parse("Send one file to the stopped Computer".into())?,
    };
    let stopped_scope = ConversationInputScope {
        agent_id: scope.agent_id,
        conversation_id: scope.conversation_id,
        target: &stopped_send.target,
    };
    let before = store
        .conversation_inputs(&actor, &stopped_scope, None, 25, f.now)
        .await?
        .len();
    // Allocate a synthetic upload through the lower seam to check that the
    // Hosted Send boundary still rejects the unsupported Kubernetes allocation.
    let upload = store
        .reserve_pending_chat_upload(&actor, &scope, "stopped-send.bin")
        .await?;
    let upload = store
        .finalize_pending_chat_upload(&actor, &scope, &upload, &verified)
        .await?;
    let uploads = [upload.upload_id];
    assert!(
        !store
            .hosted_chat_attachment_target(&actor, scope.agent_id)
            .await?
    );
    assert!(
        store
            .chat_upload_owner_available(&actor, scope.agent_id)
            .await?
    );
    assert_eq!(
        store
            .ensure_chat_upload_conversation(&actor, scope.agent_id)
            .await?,
        scope.conversation_id
    );
    assert!(matches!(
        store
            .admit_qualified_conversation_input(&actor, &stopped_send, &uploads, f.now, Some(true))
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert_eq!(
        store
            .conversation_inputs(&actor, &stopped_scope, None, 25, f.now)
            .await?
            .len(),
        before
    );
    // An offline queue entry needs the exact retained allocation, but not a
    // running process. Exercise a non-completed restart with no live pair.
    fixture_sql(
        "UPDATE computers SET desired_state='RUNNING',current_phase='BLOCKED',current_action='RESTART',observed_power='UNKNOWN',saved_environment='VERIFIED' WHERE current_request_id='attachment-stop';
         UPDATE computer_resources SET presence='PRESENT',resource_uid='original-pvc',absence_confirmed_at=NULL WHERE resource_kind='PVC' AND computer_id IN (SELECT id FROM computers WHERE current_request_id='attachment-stop');
         INSERT INTO chat_kubernetes_pinned_mounts(computer_id,provider_id,pvc_uid,bound_volume,storage_class,ext4_root)
         SELECT id,provider_id,'original-pvc','bound-volume','local-path',substr(current_payload_hash,1,20) FROM computers WHERE current_request_id='attachment-stop';",
    ).await?;
    assert!(
        store
            .hosted_chat_attachment_target(&actor, scope.agent_id)
            .await?,
        "disconnection or blocked power progress alone cannot disqualify a verified original"
    );
    let staged = store
        .reserve_pending_chat_upload(&actor, &scope, "offline-original.bin")
        .await?;
    let staged = store
        .finalize_pending_chat_upload(&actor, &scope, &staged, &verified)
        .await?;
    let offline_ids = [staged.upload_id];
    let offline = AcceptConversationInput {
        request_id: "offline-pinned-kubernetes".into(),
        ..stopped_send.clone()
    };
    let accepted = store
        .admit_live_hosted_conversation_input(&actor, &offline, &offline_ids, f.now, &overrides)
        .await?;
    assert!(matches!(accepted, ConversationInputAdmission::Accepted(_)));
    let replay = store
        .admit_live_hosted_conversation_input(&actor, &offline, &offline_ids, f.now, &overrides)
        .await?;
    assert!(matches!(replay, ConversationInputAdmission::Existing(_)));
    assert_eq!(accepted.into_receipt().id, replay.into_receipt().id);
    let before = before + 1;
    assert_eq!(
        store
            .conversation_inputs(&actor, &stopped_scope, None, 25, f.now)
            .await?
            .len(),
        before
    );
    fixture_sql(
        "UPDATE chat_kubernetes_pinned_mounts SET quarantined=TRUE WHERE pvc_uid='original-pvc'",
    )
    .await?;
    assert!(
        !store
            .hosted_chat_attachment_target(&actor, scope.agent_id)
            .await?
    );
    assert!(matches!(
        store
            .admit_live_hosted_conversation_input(
                &actor,
                &stopped_send,
                &uploads,
                f.now,
                &overrides
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    fixture_sql("UPDATE chat_kubernetes_pinned_mounts SET quarantined=FALSE,pvc_uid='different-pvc' WHERE pvc_uid='original-pvc'").await?;
    assert!(
        !store
            .hosted_chat_attachment_target(&actor, scope.agent_id)
            .await?
    );
    fixture_sql("DELETE FROM chat_kubernetes_pinned_mounts WHERE pvc_uid='different-pvc'; UPDATE computers SET desired_state='STOPPED',current_action='STOP',current_phase='COMPLETED' WHERE current_request_id='attachment-stop';").await?;
    fixture_sql(STOPPED_DOCKER_FIXTURE).await?;
    assert!(
        store
            .hosted_chat_attachment_target(&actor, scope.agent_id)
            .await?
    );
    assert_eq!(
        store
            .ensure_chat_upload_conversation(&actor, scope.agent_id)
            .await?,
        scope.conversation_id
    );
    // Preparing an upload does not admit text or create a queue wake.
    let pending = store
        .reserve_pending_chat_upload(&actor, &scope, "upload-without-send.bin")
        .await?;
    let pending = store
        .finalize_pending_chat_upload(&actor, &scope, &pending, &verified)
        .await?;
    assert_eq!(
        store
            .conversation_inputs(&actor, &stopped_scope, None, 25, f.now)
            .await?
            .len(),
        before
    );

    let attached = store
        .admit_live_hosted_conversation_input(&actor, &stopped_send, &uploads, f.now, &overrides)
        .await?
        .into_receipt();
    let candidate = chapchoo_persistence::ConversationInputCandidate {
        id: attached.id.clone(),
        agent_id: scope.agent_id.into(),
        conversation_id: attached.conversation_id,
    };
    let wake = store
        .conversation_input_wake(&candidate)
        .await?
        .ok_or("Missing ordinary attachment wake")?;
    assert_eq!(wake.predecessor, "attachment-stop");
    fixture_sql("UPDATE computers SET current_request_id='attachment-newer-stop' WHERE current_request_id='attachment-stop'").await?;
    assert!(store.conversation_input_wake(&candidate).await?.is_none());
    let selection = store
        .resolve_bound_chat_blob_connection(&overrides)
        .await?
        .ok_or("Missing bound fixture selection")?;
    let grant = BlobAdmission {
        overrides: &overrides,
        selection: &selection,
    };
    let intake = std::time::Duration::from_secs(30);
    let reserved = store
        .reserve_checked_pending_s3_upload(&actor, &scope, "before-freeze.bin", intake, &grant)
        .await?;
    store
        .patch_blob_settings(
            &actor,
            reopened.revision,
            &overrides,
            &BTreeMap::from([(BlobField::Admission, BlobEdit::Set("false".into()))]),
            f.now,
        )
        .await?;
    assert!(matches!(
        store
            .reserve_checked_pending_s3_upload(&actor, &scope, "after-freeze.bin", intake, &grant)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    store.abandon_unissued_s3_upload(&reserved).await?;
    assert!(matches!(
        store
            .admit_live_hosted_conversation_input(&actor, &stopped_send, &uploads, f.now, &overrides)
            .await?,
        ConversationInputAdmission::Existing(receipt) if receipt.id == attached.id
    ));
    let new_send = AcceptConversationInput {
        agent_id: scope.agent_id.into(),
        conversation_id: Some(scope.conversation_id.into()),
        target: stopped_send.target.clone(),
        request_id: "send-after-admission-freeze".into(),
        text: ConversationText::parse("New message while attachment admission is off".into())?,
    };
    let before_freeze_attempt = store
        .conversation_inputs(&actor, &stopped_scope, None, 25, f.now)
        .await?
        .len();
    assert!(matches!(
        store
            .admit_live_hosted_conversation_input(
                &actor,
                &new_send,
                &[pending.upload_id],
                f.now,
                &overrides
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert_eq!(
        store
            .conversation_inputs(&actor, &stopped_scope, None, 25, f.now)
            .await?
            .len(),
        before_freeze_attempt
    );
    assert!(matches!(
        store
            .admit_live_hosted_conversation_input(&actor, &new_send, &[], f.now, &overrides)
            .await?,
        ConversationInputAdmission::Accepted(_)
    ));
    Ok(())
}

// Reproject the stopped fixture as a Hosted Docker allocation. This is only a
// queue policy seam: no Docker Provider or native mounting is simulated here.
const STOPPED_DOCKER_FIXTURE: &str = "
    UPDATE computer_providers SET provider_kind='DOCKER',docker_daemon_id='fixture-attachment-daemon'
    WHERE id IN (SELECT provider_id FROM computers WHERE current_request_id='attachment-stop');
    UPDATE computer_resources SET resource_kind='DOCKER_VOLUME',native_scope_kind='DOCKER_DAEMON',
        native_scope='fixture-attachment-daemon',resource_uid=NULL,
        docker_volume_metadata='{\"driver\":\"local\",\"scope\":\"local\",\"options\":{},\"created_at\":\"2026-01-01T00:00:00Z\",\"labels\":{}}',
        presence='PRESENT',absence_confirmed_at=NULL
    WHERE resource_kind='PVC' AND computer_id IN (SELECT id FROM computers WHERE current_request_id='attachment-stop');";
// Reproject the fixture's one saved allocation, then restore its native
// scope. Leave its execution, allocation owner and observation state intact.
const RETRY_DOCKER_FIXTURE: &str = "
    UPDATE computer_providers SET provider_kind='DOCKER',docker_daemon_id='fixture-retry-daemon'
    WHERE id IN (SELECT provider_id FROM computer_resources WHERE resource_kind='PVC' AND name='conversation-pvc');
    UPDATE computer_resources SET resource_kind='DOCKER_VOLUME',native_scope_kind='DOCKER_DAEMON',
        native_scope='fixture-retry-daemon',
        docker_volume_metadata='{\"driver\":\"local\",\"scope\":\"local\",\"options\":{},\"created_at\":\"2026-01-01T00:00:00Z\",\"labels\":{}}'
    WHERE resource_kind='PVC' AND name='conversation-pvc' AND resource_uid IS NULL;";
const REMOVE_RETRY_DOCKER_FIXTURE: &str = "
    UPDATE computer_resources SET resource_kind='PVC',native_scope_kind='KUBERNETES_NAMESPACE',
        native_scope='fixture',docker_volume_metadata=NULL
    WHERE resource_kind='DOCKER_VOLUME' AND native_scope='fixture-retry-daemon';
    UPDATE computer_providers SET provider_kind='KUBERNETES',docker_daemon_id=NULL WHERE docker_daemon_id='fixture-retry-daemon';";
const AGE_FIXTURE: &str = "UPDATE chat_attachment_objects SET write_started_at=0,completed_at=0 WHERE attachment_id IN (SELECT id FROM chat_attachments WHERE display_name='age-for-expiry.txt')";
const PICKUP_READY_FIXTURE: &str = "
    DELETE FROM conversation_inputs WHERE request_id='seed-chat';
    UPDATE conversations SET source_state='READY',source_snapshot='attachment-snapshot',native_session_id='attachment-native'
    WHERE id IN (SELECT conversation_id FROM conversation_inputs WHERE request_id='attachment-send');";
const REVOKE_SUBMITTER_FIXTURE: &str = "UPDATE auth_sessions SET revoked_at=created_at WHERE id IN (SELECT submitting_session_id FROM conversation_inputs WHERE request_id='attachment-send')";
const RESTORE_SUBMITTER_FIXTURE: &str = "UPDATE auth_sessions SET revoked_at=NULL WHERE id IN (SELECT submitting_session_id FROM conversation_inputs WHERE request_id='attachment-send')";
const POSSIBLE_PICKUP_FIXTURE: &str = "
    INSERT INTO conversation_input_delivery(operation_id,execution_id,source_snapshot,native_session_id,delivery_state)
    SELECT i.id,pc.current_execution_id,c.source_snapshot,c.native_session_id,'POSSIBLE'
    FROM conversation_inputs i JOIN conversations c ON c.id=i.conversation_id
    JOIN agents a ON a.id=c.agent_id JOIN computers pc ON pc.id=a.computer_id
    WHERE i.request_id='attachment-send';";
const REMOVE_POSSIBLE_PICKUP_FIXTURE: &str = "DELETE FROM conversation_input_delivery WHERE operation_id IN (SELECT id FROM conversation_inputs WHERE request_id='attachment-send')";

#[test]
fn sqlite_pending_upload_is_private_and_does_not_enqueue() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("uploads.sqlite");
    let cipher = cipher()?;
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let store = Store::connect_sqlite(path.clone(), cipher).await?;
        exercise(&store, async move |sql| {
            diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?
                .batch_execute(sql)?;
            Ok(())
        })
        .await
    })
}

#[test]
fn postgres_pending_upload_is_private_and_does_not_enqueue() -> Result<(), TestError> {
    let _lock = POSTGRES_CONVERSATION_LOCK
        .lock()
        .map_err(|_| "PostgreSQL fixture lock poisoned")?;
    let base = std::env::var("CHAPCHOO_TEST_POSTGRES_URL")?;
    let mut control = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&base)?;
    let schema = format!("attachment_uploads_{}", std::process::id());
    control.batch_execute(&format!("CREATE SCHEMA {schema}"))?;
    let separator = if base.contains('?') { '&' } else { '?' };
    let url = format!("{base}{separator}options=-csearch_path%3D{schema}");
    let result = (|| -> Result<(), TestError> {
        let cipher = cipher()?;
        prepare_postgres(
            &url,
            &cipher,
            chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
        )?;
        tokio::runtime::Runtime::new()?.block_on(async {
            let store = Store::connect_postgres(url.clone(), cipher).await?;
            exercise(&store, async move |sql: &str| {
                let url = url.clone();
                let sql = sql.to_owned();
                tokio::task::spawn_blocking(move || -> Result<(), TestError> {
                    AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url)?
                        .batch_execute(&sql)?;
                    Ok(())
                })
                .await?
            })
            .await
        })
    })();
    let cleanup = control.batch_execute(&format!("DROP SCHEMA {schema} CASCADE"));
    support::combine(result, cleanup.map_err(Into::into)).map(|_| ())
}
