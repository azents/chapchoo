use super::*;
use chapchoo_domain::{SendAction, WorkTask, WorkTaskStatus};
use chapchoo_persistence::{
    AgentAttachmentFile, BlobAdmission, BlobEdit, BlobField as F, BlobOverrides,
    ChatObjectNamespace, ConversationMessageRole, ConversationMessageWindow, PendingS3Write,
    VerifiedPendingBytes,
};
use std::collections::BTreeMap;
use std::time::Duration;

fn file(name: &str, needs_preview: bool) -> AgentAttachmentFile {
    AgentAttachmentFile {
        display_name: name.into(),
        original_path: format!("/publication-fixture/{name}"),
        size_bytes: 20,
        identity_kind: "fixture-only".into(),
        volume_identity: b"fixture-volume".to_vec(),
        file_identity: name.as_bytes().to_vec(),
        needs_preview,
    }
}

async fn retired_previews(store: &Store) -> Result<Vec<String>, TestError> {
    let mut keys = store
        .chat_object_retirements(20)
        .await?
        .into_iter()
        .map(|object| {
            assert_eq!(object.namespace(), ChatObjectNamespace::Preview);
            assert!(object.s3_write().is_none());
            object.object_key()
        })
        .collect::<Vec<_>>();
    keys.sort_unstable();
    Ok(keys)
}

async fn exercise(
    store: &Store,
    fixture: &Fixture,
    source: &ConnectorSource<'_>,
    publication: &AttachmentPublicationScope<'_>,
    fixture_sql: impl AsyncFn(&str) -> Result<(), TestError>,
) -> Result<(), TestError> {
    let actor = fixture.owner.digest();
    let overrides = BlobOverrides::capture(|field| {
        (field == F::Endpoint.environment()).then(|| "https://publication.invalid".into())
    });
    let edits = BTreeMap::from([
        (F::Region, BlobEdit::Set("us-east-1".into())),
        (F::Bucket, BlobEdit::Set("fixture".into())),
        (F::Prefix, BlobEdit::Set("attachments".into())),
        (F::AccessKeyId, BlobEdit::Set("fixture-key".into())),
        (F::SecretAccessKey, BlobEdit::Set("fixture-secret".into())),
        (F::Admission, BlobEdit::Set("true".into())),
    ]);
    let configured = store
        .patch_blob_settings(&actor, 0, &overrides, &edits, fixture.now)
        .await?;
    let selection = store
        .inspect_chat_blob_connection(&overrides)
        .await?
        .ok_or("Missing publication selection")?;
    store
        .bind_checked_chat_blob_connection(&overrides, &selection)
        .await?;
    let admission = BlobAdmission {
        overrides: &overrides,
        selection: &selection,
    };
    let recipient = || ConversationMessageScope {
        agent_id: publication.recipient.agent_id,
        conversation_id: publication.recipient.conversation_id,
    };
    let scope = || AttachmentPublicationScope {
        recipient: recipient(),
        execution_id: publication.execution_id,
        launch_operation_id: publication.launch_operation_id,
        target: publication.target,
    };
    let action = || {
        Ok::<_, TestError>(SendAction::Continue {
            title: Some(ConversationText::parse("Fixture publication".into())?),
            tasks: vec![WorkTask {
                text: ConversationText::parse("Record complete set".into())?,
                status: WorkTaskStatus::InProgress,
            }],
            message: Some(ConversationText::parse(
                "Only publish the complete set".into(),
            )?),
        })
    };
    let messages = || async {
        store
            .conversation_messages(
                &actor,
                &recipient(),
                ConversationMessageWindow::Latest,
                25,
                fixture.now,
            )
            .await
    };
    let before = messages().await?.through;
    let derivative = VerifiedPendingBytes {
        size_bytes: 10,
        sha256: [42; 32],
    };
    assert!(matches!(
        store
            .reserve_agent_attachment_send(
                source,
                scope(),
                SendAction::Ignore,
                vec![file("silent.txt", false)]
            )
            .await,
        Err(StoreError::InvalidInput)
    ));
    let incomplete = store
        .reserve_agent_attachment_send(
            source,
            scope(),
            action()?,
            vec![file("card.txt", false), file("image.png", true)],
        )
        .await?;
    assert!(matches!(
        store
            .commit_agent_attachment_send(source, &incomplete)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert_eq!(messages().await?.through, before);
    assert!(
        store
            .conversation_work_summary(&actor, &recipient(), fixture.now)
            .await?
            .is_none()
    );
    for ordinal in [0, 2] {
        assert!(matches!(
            store
                .reserve_agent_filesystem_preview(source, &incomplete, ordinal)
                .await,
            Err(StoreError::InvalidInput)
        ));
    }
    let abandoned = store
        .reserve_agent_filesystem_preview(source, &incomplete, 1)
        .await?;
    assert!(matches!(
        store
            .reserve_agent_filesystem_preview(source, &incomplete, 1)
            .await,
        Err(StoreError::Conflict)
    ));
    assert_eq!(store.abandon_agent_attachment_send(&incomplete).await?, 2);
    assert_eq!(store.abandon_agent_attachment_send(&incomplete).await?, 0);
    assert!(matches!(
        store
            .finalize_agent_filesystem_preview(source, &incomplete, &abandoned, &derivative)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .commit_agent_attachment_send(source, &incomplete)
            .await,
        Err(StoreError::InvalidTransition)
    ));

    assert!(matches!(
        store
            .reserve_checked_agent_attachment_send(
                source,
                scope(),
                action()?,
                vec![file("unqualified-mount.txt", false)],
                &admission,
                true,
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let ready = {
        let temporary_target = publication.target.clone();
        store
            .reserve_checked_agent_attachment_send(
                source,
                AttachmentPublicationScope {
                    target: &temporary_target,
                    ..scope()
                },
                action()?,
                vec![file("second.png", true), file("first.png", true)],
                &admission,
                false,
            )
            .await?
    };
    store
        .patch_blob_settings(
            &actor,
            configured.revision,
            &overrides,
            &BTreeMap::from([(F::Admission, BlobEdit::Set("false".into()))]),
            fixture.now,
        )
        .await?;
    assert!(matches!(
        store
            .reserve_checked_agent_attachment_send(
                source,
                scope(),
                action()?,
                vec![file("new-after-freeze.txt", false)],
                &admission,
                false,
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    store
        .check_agent_attachment_preparation(source, &scope(), &ready)
        .await?;
    let wrong_target = ConversationDeliveryTarget {
        native_session: NativeConversationId::parse("different-native".into())?,
        ..publication.target.clone()
    };
    assert!(matches!(
        store
            .check_agent_attachment_preparation(
                source,
                &AttachmentPublicationScope {
                    target: &wrong_target,
                    ..scope()
                },
                &ready,
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let first = store
        .reserve_agent_filesystem_preview(source, &ready, 0)
        .await?;
    let second = store
        .reserve_agent_filesystem_preview(source, &ready, 1)
        .await?;
    let wrong_route = ConnectorSource {
        connection_id: "different-route",
        ..*source
    };
    for (route, preview) in [(source, &abandoned), (&wrong_route, &first)] {
        assert!(matches!(
            store
                .check_agent_filesystem_preview_write(route, &ready, preview)
                .await,
            Err(StoreError::Conflict)
        ));
        assert!(matches!(
            store
                .finalize_agent_filesystem_preview(route, &ready, preview, &derivative)
                .await,
            Err(StoreError::Conflict)
        ));
    }
    store
        .check_agent_filesystem_preview_write(source, &ready, &first)
        .await?;
    store
        .finalize_agent_filesystem_preview(source, &ready, &first, &derivative)
        .await?;
    assert!(matches!(
        store.commit_agent_attachment_send(source, &ready).await,
        Err(StoreError::InvalidTransition)
    ));
    store
        .finalize_agent_filesystem_preview(source, &ready, &second, &derivative)
        .await?;
    assert_eq!(messages().await?.through, before);
    assert!(
        store
            .conversation_work_summary(&actor, &recipient(), fixture.now)
            .await?
            .is_none()
    );
    let original_limits = store.admin_attachment_limits(&actor, fixture.now).await?;
    let restricted = chapchoo_domain::AttachmentLimits {
        count: std::num::NonZeroU64::MIN,
        ..original_limits
    };
    store
        .update_attachment_limits(&actor, restricted, fixture.now)
        .await?;
    assert!(matches!(
        store.commit_agent_attachment_send(source, &ready).await,
        Err(StoreError::AttachmentLimit(
            chapchoo_domain::AttachmentLimitExceeded::Count
        ))
    ));
    assert_eq!(messages().await?.through, before);
    store
        .update_attachment_limits(&actor, original_limits, fixture.now)
        .await?;
    let receipt = store.commit_agent_attachment_send(source, &ready).await?;
    assert_eq!(receipt.role, ConversationMessageRole::Agent);
    assert_eq!(receipt.receipt_order, before + 1);
    assert_eq!(store.abandon_agent_attachment_send(&ready).await?, 0);
    assert!(matches!(
        store
            .check_agent_attachment_preparation(source, &scope(), &ready)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store.commit_agent_attachment_send(source, &ready).await,
        Err(StoreError::InvalidTransition)
    ));
    assert_eq!(messages().await?.through, before + 1);
    let work = store
        .conversation_work_summary(&actor, &recipient(), fixture.now)
        .await?
        .ok_or("Missing published Work")?;
    assert_eq!(work.title.as_str(), "Fixture publication");
    assert_eq!(retired_previews(store).await?, [abandoned.object_key()]);

    let raced = store
        .reserve_agent_attachment_send(
            source,
            scope(),
            action()?,
            vec![file("race-a.png", true), file("race-b.txt", false)],
        )
        .await?;
    let racing = store
        .reserve_agent_filesystem_preview(source, &raced, 0)
        .await?;
    let (finalize, commit, abandon) = tokio::join!(
        store.finalize_agent_filesystem_preview(source, &raced, &racing, &derivative),
        store.commit_agent_attachment_send(source, &raced),
        store.abandon_agent_attachment_send(&raced),
    );
    let removed = abandon?;
    let mut retired = vec![abandoned.object_key()];
    match commit {
        Ok(accepted) => {
            finalize?;
            assert_eq!(removed, 0);
            assert_eq!(accepted.receipt_order, before + 2);
            assert_eq!(messages().await?.through, before + 2);
        }
        Err(StoreError::InvalidTransition | StoreError::Conflict) => {
            assert!(matches!(
                finalize,
                Ok(()) | Err(StoreError::InvalidTransition)
            ));
            assert_eq!(removed, 2);
            assert_eq!(messages().await?.through, before + 1);
            retired.push(racing.object_key());
        }
        Err(error) => return Err(error.into()),
    }
    retired.sort_unstable();
    assert_eq!(retired_previews(store).await?, retired);

    let stale = store
        .reserve_agent_attachment_send(source, scope(), action()?, vec![file("stale.png", true)])
        .await?;
    let stale_preview = store
        .reserve_agent_filesystem_preview(source, &stale, 0)
        .await?;
    let replacement = snapshot("agent-publication-replacement")?;
    store
        .bind_conversation_source(
            source,
            &SourceBinding {
                conversation_id: publication.recipient.conversation_id.to_owned(),
                expected_previous: Some(publication.target.snapshot.clone()),
                snapshot: replacement.clone(),
                native_session: publication.target.native_session.clone(),
            },
        )
        .await?;
    store
        .complete_conversation_source(
            source,
            publication.recipient.conversation_id,
            &replacement,
            None,
        )
        .await?;
    assert!(matches!(
        store
            .check_agent_filesystem_preview_write(source, &stale, &stale_preview)
            .await,
        Err(StoreError::Conflict)
    ));
    assert!(matches!(
        store
            .finalize_agent_filesystem_preview(source, &stale, &stale_preview, &derivative)
            .await,
        Err(StoreError::Conflict)
    ));
    assert_eq!(store.abandon_agent_attachment_send(&stale).await?, 1);
    retired.push(stale_preview.object_key());
    retired.sort_unstable();
    assert_eq!(retired_previews(store).await?, retired);

    let current = ConversationDeliveryTarget {
        snapshot: replacement,
        native_session: publication.target.native_session.clone(),
    };
    let hosted_scope = || AttachmentPublicationScope {
        target: &current,
        ..scope()
    };
    let before_hosted = messages().await?.through;
    let cancelled = store
        .reserve_agent_attachment_send(
            source,
            hosted_scope(),
            action()?,
            vec![file("before-put.png", true)],
        )
        .await?;
    let intake = Duration::from_secs(20);
    let waiting = store
        .reserve_agent_s3_preview(source, &cancelled, 0, intake)
        .await?;
    assert_eq!(store.abandon_agent_attachment_send(&cancelled).await?, 1);
    assert!(matches!(
        store
            .issue_agent_s3_preview_put(source, &cancelled, waiting)
            .await,
        Err(StoreError::InvalidTransition)
    ));

    let late = store
        .reserve_agent_attachment_send(
            source,
            hosted_scope(),
            action()?,
            vec![file("after-put.png", true)],
        )
        .await?;
    let waiting = store
        .reserve_agent_s3_preview(source, &late, 0, intake)
        .await?;
    let issued = store
        .issue_agent_s3_preview_put(source, &late, waiting)
        .await?;
    let key = issued.object_key();
    assert_eq!(store.abandon_agent_attachment_send(&late).await?, 1);
    let states = store.chat_object_retirements(20).await?;
    assert_eq!(
        states
            .iter()
            .filter(|item| matches!(item.s3_write(), Some(PendingS3Write::Reserved)))
            .count(),
        1
    );
    let unsettled = states
        .iter()
        .find(|item| {
            item.object_key() == key
                && item.namespace() == ChatObjectNamespace::Preview
                && matches!(item.s3_write(), Some(PendingS3Write::PutMayRun))
        })
        .ok_or("Expected exact unsettled preview retirement")?;
    assert!(matches!(
        store.acknowledge_chat_object_retirement(unsettled).await,
        Err(StoreError::InvalidTransition)
    ));
    let published = store
        .settle_agent_s3_preview_put(issued, Some("fixture-version".into()))
        .await?;
    assert!(matches!(
        store
            .finalize_agent_s3_preview(source, &late, published, &derivative)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store.acknowledge_chat_object_retirement(unsettled).await,
        Err(StoreError::InvalidTransition)
    ));
    let retirements = store.chat_object_retirements(20).await?;
    let settled = retirements.iter().find(|item| item.object_key() == key
        && item.namespace() == ChatObjectNamespace::Preview
        && matches!(item.s3_write(), Some(PendingS3Write::Published { version_id: Some(version) }) if version == "fixture-version"))
        .ok_or("Stale acknowledgement removed the positively settled write")?;
    // This fixture has no physical object; the version acknowledgement is a
    // test of metadata gating, not an S3 deletion result.
    store.acknowledge_chat_object_retirement(settled).await?;
    assert!(
        store
            .chat_object_retirements(20)
            .await?
            .iter()
            .all(|item| item.object_key() != key)
    );
    assert_eq!(messages().await?.through, before_hosted);

    let hosted = store
        .reserve_agent_attachment_send(
            source,
            hosted_scope(),
            action()?,
            vec![file("hosted.png", true)],
        )
        .await?;
    let waiting = store
        .reserve_agent_s3_preview(source, &hosted, 0, intake)
        .await?;
    let issued = store
        .issue_agent_s3_preview_put(source, &hosted, waiting)
        .await?;
    let kept = issued.object_key();
    let published = store.settle_agent_s3_preview_put(issued, None).await?;
    assert!(matches!(
        store.commit_agent_attachment_send(source, &hosted).await,
        Err(StoreError::InvalidTransition)
    ));
    store
        .finalize_agent_s3_preview(source, &hosted, published, &derivative)
        .await?;
    assert_eq!(messages().await?.through, before_hosted);
    assert_eq!(
        store
            .commit_agent_attachment_send(source, &hosted)
            .await?
            .receipt_order,
        before_hosted + 1
    );
    assert_eq!(store.abandon_agent_attachment_send(&hosted).await?, 0);
    assert!(
        store
            .chat_object_retirements(20)
            .await?
            .iter()
            .all(|item| item.object_key() != kept)
    );

    let expiring = store
        .reserve_agent_attachment_send(
            source,
            hosted_scope(),
            action()?,
            vec![
                file("expired-preview.png", true),
                file("issued-preview.png", true),
            ],
        )
        .await?;
    let waiting = store
        .reserve_agent_s3_preview(source, &expiring, 0, intake)
        .await?;
    let live = store
        .reserve_agent_s3_preview(source, &expiring, 1, intake)
        .await?;
    let issued = store
        .issue_agent_s3_preview_put(source, &expiring, live)
        .await?;
    let issued_key = issued.object_key();
    assert_eq!(store.expire_unissued_s3_previews(1).await?, 0);
    fixture_sql(
        "UPDATE chat_attachment_objects SET write_started_at=1,s3_issue_before=2
        WHERE namespace='PREVIEW' AND attachment_id IN (
            SELECT id FROM chat_attachments WHERE display_name='expired-preview.png'
        )",
    )
    .await?;
    assert_eq!(store.expire_unissued_s3_uploads(1).await?, 0);
    assert_eq!(store.expire_unissued_s3_previews(1).await?, 1);
    assert_eq!(store.expire_unissued_s3_previews(1).await?, 0);
    assert!(matches!(
        store
            .issue_agent_s3_preview_put(source, &expiring, waiting)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    // The issued key remains live and can settle. The entire set is still
    // unpublished, including the original with the expired derivative.
    let settled = store
        .settle_agent_s3_preview_put(issued, Some("fixture-live-version".into()))
        .await?;
    store
        .finalize_agent_s3_preview(source, &expiring, settled, &derivative)
        .await?;
    assert!(matches!(
        store.commit_agent_attachment_send(source, &expiring).await,
        Err(StoreError::InvalidTransition)
    ));
    assert_eq!(messages().await?.through, before_hosted + 1);
    assert!(
        store
            .chat_object_retirements(20)
            .await?
            .iter()
            .all(|item| item.object_key() != issued_key)
    );
    assert_eq!(store.abandon_agent_attachment_send(&expiring).await?, 2);
    let lost_owner = store
        .reserve_agent_attachment_send(
            source,
            hosted_scope(),
            action()?,
            vec![
                file("restart-confirmed.png", true),
                file("restart-unknown.png", true),
            ],
        )
        .await?;
    let mut issued = Vec::new();
    for ordinal in 0..2 {
        let reserved = store
            .reserve_agent_s3_preview(source, &lost_owner, ordinal, intake)
            .await?;
        issued.push(
            store
                .issue_agent_s3_preview_put(source, &lost_owner, reserved)
                .await?,
        );
    }
    let unknown = issued.pop().ok_or("Missing possible fixture write")?;
    let confirmed = issued.pop().ok_or("Missing confirmed fixture write")?;
    let unknown_key = unknown.object_key();
    let confirmed_key = confirmed.object_key();
    let settled = store
        .settle_agent_s3_preview_put(confirmed, Some("withdrawn-exact".into()))
        .await?;
    assert_eq!(store.retire_withdrawn_agent_attachment_sends(10).await?, 0);
    store.drain_control(source.control_id).await?;
    assert_eq!(store.retire_withdrawn_agent_attachment_sends(10).await?, 1);
    assert_eq!(store.retire_withdrawn_agent_attachment_sends(10).await?, 0);
    assert!(
        store
            .finalize_agent_s3_preview(source, &lost_owner, settled, &derivative)
            .await
            .is_err()
    );
    assert!(
        store
            .commit_agent_attachment_send(source, &lost_owner)
            .await
            .is_err()
    );
    assert_eq!(messages().await?.through, before_hosted + 1);
    let records = store.chat_object_retirements(25).await?;
    assert!(records.iter().all(|record| record.object_key() != kept));
    assert!(records.iter().any(|record| record.object_key() == confirmed_key
        && matches!(record.s3_write(), Some(PendingS3Write::Published { version_id: Some(version) })
            if version == "withdrawn-exact")));
    let uncertain = records
        .iter()
        .find(|record| record.object_key() == unknown_key)
        .ok_or("Missing unresolved retirement")?;
    assert!(matches!(
        uncertain.s3_write(),
        Some(PendingS3Write::PutMayRun)
    ));
    assert!(
        store
            .acknowledge_chat_object_retirement(uncertain)
            .await
            .is_err()
    );
    store
        .settle_agent_s3_preview_put(unknown, Some("late-confirmed".into()))
        .await?;
    assert!(store.chat_object_retirements(25).await?.iter().any(|record| record.object_key() == unknown_key
         && matches!(record.s3_write(), Some(PendingS3Write::Published { version_id: Some(version) })
             if version == "late-confirmed")));
    // The remaining test checks the historical Agent-publication downgrade.
    // Dispose of the synthetic Blob configuration only, keeping publication
    // and retirement rows intact for that check.
    fixture_sql(
        "DELETE FROM installation_settings WHERE section='BLOB_STORAGE';
         UPDATE chat_attachment_blob_binding SET location_digest=NULL WHERE singleton=1;",
    )
    .await?;
    Ok(())
}

async fn scenario(
    store: &Store,
    fixture_sql: impl AsyncFn(&str) -> Result<(), TestError>,
) -> Result<(), TestError> {
    let f = fixture(store).await?;
    let input = preparation(store, &f, "agent-publication-fixture").await?;
    let key = f.connector.digest();
    let source = f.source(&key);
    let draft = draft(&f, &input);
    store
        .begin_execution_authentication(&source, &draft, None, None)
        .await?;
    let target = ConversationDeliveryTarget {
        snapshot: snapshot("agent-publication-source")?,
        native_session: NativeConversationId::parse("agent-publication-native".into())?,
    };
    store
        .complete_conversation_input_preparation(
            &source,
            &draft,
            &chapchoo_persistence::ConversationPreparationOutcome::SessionReady(target.clone()),
        )
        .await?;
    store
        .bind_conversation_source(
            &source,
            &SourceBinding {
                conversation_id: input.conversation_id.clone(),
                expected_previous: None,
                snapshot: target.snapshot.clone(),
                native_session: target.native_session.clone(),
            },
        )
        .await?;
    store
        .complete_conversation_source(&source, &input.conversation_id, &target.snapshot, None)
        .await?;
    exercise(
        store,
        &f,
        &source,
        &AttachmentPublicationScope {
            recipient: ConversationMessageScope {
                agent_id: &f.agent.id,
                conversation_id: &input.conversation_id,
            },
            execution_id: &f.execution,
            launch_operation_id: &input.id,
            target: &target,
        },
        fixture_sql,
    )
    .await
}

#[test]
fn sqlite_agent_attachment_publication_is_atomic() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("publication.sqlite");
    let cipher = cipher()?;
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let runtime = tokio::runtime::Runtime::new()?;
    let store = runtime.block_on(Store::connect_sqlite(path.clone(), cipher))?;
    runtime.block_on(scenario(&store, async |sql| {
        diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?
            .batch_execute(sql)?;
        Ok(())
    }))?;
    let mut connection = diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?;
    retire_synthetic_request_keys(&mut connection)?;
    for expected in [
        "00000000000075",
        "00000000000074",
        "00000000000073",
        "00000000000072",
        "00000000000071",
        "00000000000070",
        "00000000000069",
        "00000000000068",
        "00000000000067",
        "00000000000066",
        "00000000000065",
        "00000000000064",
        "00000000000063",
        "00000000000062",
        "00000000000061",
        "00000000000060",
        "00000000000059",
        "00000000000058",
        "00000000000057",
        "00000000000056",
        "00000000000055",
        "00000000000054",
        "00000000000053",
        "00000000000052",
        "00000000000051",
        "00000000000050",
        "00000000000049",
        "00000000000048",
        "00000000000047",
        "00000000000046",
        "00000000000045",
        "00000000000044",
        "00000000000043",
        "00000000000042",
    ] {
        assert_eq!(
            connection
                .revert_last_migration(SQLITE_MIGRATIONS)?
                .to_string(),
            expected
        );
    }
    assert!(connection.revert_last_migration(SQLITE_MIGRATIONS).is_err());
    Ok(())
}

#[test]
fn postgres_agent_attachment_publication_is_atomic() -> Result<(), TestError> {
    let _lock = POSTGRES_CONVERSATION_LOCK
        .lock()
        .map_err(|_| "PostgreSQL fixture lock poisoned")?;
    let base = std::env::var("CHAPCHOO_TEST_POSTGRES_URL")?;
    let mut control = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&base)?;
    let schema = format!("agent_publication_{}", std::process::id());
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
        let runtime = tokio::runtime::Runtime::new()?;
        let store = runtime.block_on(Store::connect_postgres(url.clone(), cipher))?;
        runtime.block_on(scenario(&store, async |sql| {
            let url = url.clone();
            let sql = sql.to_owned();
            tokio::task::spawn_blocking(move || -> Result<(), TestError> {
                AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url)?
                    .batch_execute(&sql)?;
                Ok(())
            })
            .await?
        }))?;
        let mut connection = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url)?;
        retire_synthetic_request_keys(&mut connection)?;
        for expected in [
            "00000000000075",
            "00000000000074",
            "00000000000073",
            "00000000000072",
            "00000000000071",
            "00000000000070",
            "00000000000069",
            "00000000000068",
            "00000000000067",
            "00000000000066",
            "00000000000065",
            "00000000000064",
            "00000000000063",
            "00000000000062",
            "00000000000061",
            "00000000000060",
            "00000000000059",
            "00000000000058",
            "00000000000057",
            "00000000000056",
            "00000000000055",
            "00000000000054",
            "00000000000053",
            "00000000000052",
            "00000000000051",
            "00000000000050",
            "00000000000049",
            "00000000000048",
            "00000000000047",
            "00000000000046",
            "00000000000045",
            "00000000000044",
            "00000000000043",
            "00000000000042",
        ] {
            assert_eq!(
                connection
                    .revert_last_migration(POSTGRES_MIGRATIONS)?
                    .to_string(),
                expected
            );
        }
        assert!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)
                .is_err()
        );
        Ok(())
    })();
    let cleanup = control.batch_execute(&format!("DROP SCHEMA {schema} CASCADE"));
    support::combine(result, cleanup.map_err(Into::into)).map(|_| ())
}
