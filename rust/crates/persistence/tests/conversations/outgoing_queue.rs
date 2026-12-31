use super::*;
use chapchoo_persistence::{
    ConversationDeliveryTarget, ConversationForwardingAdmission, ConversationInputAdmission,
    ConversationInputAuthority, ConversationInputOutcome, ConversationInputScope,
    ConversationMessageScope, ConversationMessageWindow, ConversationOperationForwarding,
    IndependentTextInsertion, NativeInputEvent, RetryConversationInput,
};

async fn exercise_queue(
    store: &Store,
    f: &Fixture,
    fixture_db: &mut dyn SimpleConnection,
) -> Result<(), TestError> {
    let actor = f.owner.digest();
    let key = f.connector.digest();
    let first = store
        .accept_conversation_input(
            &actor,
            &AcceptConversationInput {
                agent_id: f.agent.id.clone(),
                conversation_id: None,
                target: ConversationTarget::NotStarted,
                request_id: "queue-first".into(),
                text: ConversationText::parse("  Retained original 🙂\n ".into())?,
            },
            f.now,
        )
        .await?;
    let conversation = &first.conversation_id;
    let messages = ConversationMessageScope {
        agent_id: &f.agent.id,
        conversation_id: conversation,
    };
    assert!(
        store
            .conversation_messages(
                &actor,
                &messages,
                ConversationMessageWindow::Latest,
                25,
                f.now,
            )
            .await?
            .messages
            .is_empty(),
        "Enqueue must not fabricate delivered Chat"
    );
    let snapshot = snapshot("queue-source")?;
    let native = NativeConversationId::parse("queue-native".into())?;
    store
        .bind_conversation_source(
            &f.source(&key),
            &SourceBinding {
                conversation_id: conversation.clone(),
                expected_previous: None,
                snapshot: snapshot.clone(),
                native_session: native.clone(),
            },
        )
        .await?;
    let target = ConversationTarget::Snapshot(snapshot.clone());
    let scope = ConversationInputScope {
        agent_id: &f.agent.id,
        conversation_id: conversation,
        target: &target,
    };
    // The outgoing table remains readable before native history becomes ready.
    assert_eq!(
        store
            .conversation_inputs(&actor, &scope, None, 25, f.now)
            .await?
            .len(),
        1
    );
    store
        .complete_conversation_source(&f.source(&key), conversation, &snapshot, None)
        .await?;
    let delivery = ConversationDeliveryTarget {
        snapshot,
        native_session: native,
    };
    let operation = ConversationOperationForwarding {
        agent_id: &f.agent.id,
        conversation_id: conversation,
        operation_id: &first.id,
        target: &delivery,
    };
    let route = store
        .resolve_connector_route(&f.agent.computer.id)
        .await?
        .ok_or("Missing queue route")?;
    assert!(
        matches!(
            store
                .begin_conversation_input_forwarding(
                    &actor,
                    &route,
                    &operation,
                    f.now,
                    &f.claim(store, operation.conversation_id, operation.operation_id)
                        .await?
                )
                .await,
            Err(StoreError::InvalidTransition)
        ),
        "Missing settings cannot waive applied product/function evidence"
    );
    store
        .save_system_prompt(&actor, &f.agent.id, "", f.now)
        .await?;
    assert!(
        matches!(
            store
                .begin_conversation_input_forwarding(
                    &actor,
                    &route,
                    &operation,
                    f.now,
                    &f.claim(store, operation.conversation_id, operation.operation_id)
                        .await?
                )
                .await,
            Err(StoreError::InvalidTransition)
        ),
        "An explicit empty setting still requires an applied selection"
    );
    instructions_fixture::apply(store, f, &actor, &route, &f.source(&key), &operation, f.now)
        .await?;
    assert!(matches!(
        store
            .begin_conversation_input_forwarding(
                &actor,
                &route,
                &operation,
                f.now,
                &f.claim(store, operation.conversation_id, operation.operation_id)
                    .await?
            )
            .await?,
        ConversationForwardingAdmission::Granted(_)
    ));
    store
        .complete_conversation_input_forwarding(
            &f.source(&key),
            &operation,
            &ConversationInputOutcome::Failed,
        )
        .await?;
    assert_eq!(
        store
            .conversation_inputs(&actor, &scope, None, 25, f.now)
            .await?
            .len(),
        1
    );
    assert!(matches!(
        store
            .begin_conversation_input_forwarding(
                &actor,
                &route,
                &operation,
                f.now,
                &f.claim(store, operation.conversation_id, operation.operation_id)
                    .await?
            )
            .await?,
        ConversationForwardingAdmission::Existing(_)
    ));
    let retry = RetryConversationInput {
        agent_id: f.agent.id.clone(),
        conversation_id: conversation.clone(),
        target: target.clone(),
        original_input_id: first.id.clone(),
        original_request_id: first.request_id.clone(),
        request_id: "queue-replacement".into(),
    };
    assert!(matches!(
        store
            .retry_failed_conversation_input(&f.other.digest(), &retry, f.now,)
            .await,
        Err(StoreError::NotFound)
    ));
    let rejected = RetryConversationInput {
        request_id: "queue-rejected-replacement".into(),
        ..retry.clone()
    };
    assert!(matches!(
        store
            .retry_failed_conversation_input(&actor, &rejected, f.now)
            .await,
        Err(StoreError::Database(_))
    ));
    assert!(
        store
            .conversation_input_reference(
                &actor,
                &f.agent.id,
                conversation,
                &first.request_id,
                f.now,
            )
            .await?
            .is_some(),
        "A rejected replacement must restore the old queue row"
    );
    let competitor = RetryConversationInput {
        request_id: "queue-competing-replacement".into(),
        ..retry.clone()
    };
    let (one, two) = tokio::join!(
        store.retry_failed_conversation_input(&actor, &retry, f.now),
        store.retry_failed_conversation_input(&actor, &competitor, f.now),
    );
    let (replacement, retry) = match (one, two) {
        (Ok(ConversationInputAdmission::Accepted(value)), Err(StoreError::NotFound)) => {
            (value, retry)
        }
        (Err(StoreError::NotFound), Ok(ConversationInputAdmission::Accepted(value))) => {
            (value, competitor)
        }
        _ => return Err("Competing retries must create exactly one replacement".into()),
    };
    assert_ne!(replacement.id, first.id);
    assert_eq!(replacement.text, first.text);
    assert!(
        store
            .conversation_input_reference(
                &actor,
                &f.agent.id,
                conversation,
                &first.request_id,
                f.now,
            )
            .await?
            .is_none()
    );
    assert!(matches!(store.retry_failed_conversation_input(
        &actor, &retry, f.now,
    ).await?, ConversationInputAdmission::Existing(value) if value.id == replacement.id));
    let another = RetryConversationInput {
        request_id: "queue-another-replacement".into(),
        ..retry
    };
    assert!(matches!(
        store
            .retry_failed_conversation_input(&actor, &another, f.now,)
            .await,
        Err(StoreError::NotFound)
    ));
    assert_eq!(
        store
            .conversation_inputs(&actor, &scope, None, 25, f.now)
            .await?
            .len(),
        1
    );
    let operation = ConversationOperationForwarding {
        operation_id: &replacement.id,
        ..operation
    };
    instructions_fixture::apply(store, f, &actor, &route, &f.source(&key), &operation, f.now)
        .await?;
    store
        .begin_conversation_input_forwarding(
            &actor,
            &route,
            &operation,
            f.now,
            &f.claim(store, operation.conversation_id, operation.operation_id)
                .await?,
        )
        .await?;
    // A lost receipt outlives the claim. Backdate this durable input in the
    // fixture instead of making the test sleep through the delivery budget.
    tokio::task::block_in_place(|| {
        fixture_db.batch_execute(
        "UPDATE conversation_inputs SET accepted_at=accepted_at-300001 WHERE queue_state='PENDING'"
    )
    })?;
    store.sweep_expirations(0).await?;
    assert!(
        store
            .conversation_input_failed_for_owner(conversation, &replacement.id)
            .await?
    );
    let outcome = ConversationInputOutcome::Inserted {
        native_message_id: "queue-actual-message".into(),
    };
    for _ in 0..2 {
        assert_eq!(
            store
                .complete_conversation_input_forwarding(&f.source(&key), &operation, &outcome)
                .await?,
            chapchoo_persistence::ConversationInputReportAcknowledgement::Recorded
        );
    }
    assert!(
        store
            .conversation_inputs(&actor, &scope, None, 25, f.now)
            .await?
            .is_empty()
    );
    let received = store
        .conversation_messages(
            &actor,
            &messages,
            ConversationMessageWindow::Latest,
            25,
            f.now,
        )
        .await?;
    assert_eq!(received.messages.len(), 1);
    assert_eq!(
        received.messages[0].receipt.source_input_id.as_deref(),
        Some(replacement.id.as_str())
    );
    assert_eq!(
        received.messages[0].receipt.original_accepted_at,
        Some(replacement.accepted_at - 300_001)
    );
    let last = store
        .accept_conversation_input(
            &actor,
            &AcceptConversationInput {
                agent_id: f.agent.id.clone(),
                conversation_id: Some(conversation.clone()),
                target: target.clone(),
                request_id: "queue-delete".into(),
                text: ConversationText::parse("Delete this failed queue item".into())?,
            },
            f.now,
        )
        .await?;
    let operation = ConversationOperationForwarding {
        operation_id: &last.id,
        ..operation
    };
    instructions_fixture::apply(store, f, &actor, &route, &f.source(&key), &operation, f.now)
        .await?;
    store
        .begin_conversation_input_forwarding(
            &actor,
            &route,
            &operation,
            f.now,
            &f.claim(store, operation.conversation_id, operation.operation_id)
                .await?,
        )
        .await?;
    store
        .fail_conversation_input(conversation, &last.id)
        .await?;
    let manual = RetryConversationInput {
        agent_id: f.agent.id.clone(),
        conversation_id: conversation.clone(),
        target: target.clone(),
        original_input_id: last.id.clone(),
        original_request_id: last.request_id.clone(),
        request_id: "retry-after-missing-receipt".into(),
    };
    let retried = store
        .retry_failed_conversation_input(&actor, &manual, f.now)
        .await?
        .into_receipt();
    assert_ne!(retried.id, last.id);
    assert_eq!(retried.text, last.text);
    assert_eq!(
        store
            .retry_failed_conversation_input(&actor, &manual, f.now)
            .await?
            .into_receipt()
            .id,
        retried.id
    );
    store
        .fail_conversation_input(conversation, &retried.id)
        .await?;
    store
        .delete_failed_conversation_input(&actor, &scope, &retried.request_id, f.now)
        .await?;
    store
        .delete_failed_conversation_input(&actor, &scope, &last.request_id, f.now)
        .await?;
    let replay = AcceptConversationInput {
        agent_id: f.agent.id.clone(),
        conversation_id: Some(conversation.clone()),
        target: target.clone(),
        request_id: retried.request_id.clone(),
        text: retried.text.clone(),
    };
    assert!(matches!(
        store.admit_conversation_input(&actor, &replay, f.now).await,
        Err(StoreError::Conflict)
    ));
    let repeated_content = AcceptConversationInput {
        request_id: "deliberate-repeat-after-removal".into(),
        ..replay
    };
    let ConversationInputAdmission::Accepted(fresh) = store
        .admit_conversation_input(&actor, &repeated_content, f.now)
        .await?
    else {
        return Err("A deliberate repeat must create a fresh request".into());
    };
    assert_ne!(fresh.id, retried.id);
    store
        .fail_conversation_input(conversation, &fresh.id)
        .await?;
    store
        .delete_failed_conversation_input(&actor, &scope, &fresh.request_id, f.now)
        .await?;
    store
        .delete_failed_conversation_input(&actor, &scope, &last.request_id, f.now)
        .await?;
    assert_eq!(
        store
            .complete_conversation_input_forwarding(
                &f.source(&key),
                &operation,
                &ConversationInputOutcome::Steered,
            )
            .await?,
        chapchoo_persistence::ConversationInputReportAcknowledgement::Closed,
        "Deletion closure cannot open a successful user-receipt publication fence"
    );
    assert!(
        store
            .conversation_input_reference(
                &actor,
                &f.agent.id,
                conversation,
                &last.request_id,
                f.now,
            )
            .await?
            .is_none()
    );
    assert_eq!(
        store
            .conversation_messages(
                &actor,
                &messages,
                ConversationMessageWindow::Latest,
                25,
                f.now,
            )
            .await?
            .messages
            .len(),
        1
    );
    let waiting = store
        .accept_conversation_input(
            &actor,
            &AcceptConversationInput {
                agent_id: f.agent.id.clone(),
                conversation_id: Some(conversation.clone()),
                target: target.clone(),
                request_id: "waiting-past-deadline".into(),
                text: ConversationText::parse("Keep my original".into())?,
            },
            f.now,
        )
        .await?;
    tokio::task::block_in_place(|| {
        fixture_db.batch_execute(
        "UPDATE conversation_inputs SET accepted_at=accepted_at-300001 WHERE request_id='waiting-past-deadline'"
    )
    })?;
    let overdue = chapchoo_persistence::ConversationInputCandidate {
        id: waiting.id.clone(),
        agent_id: f.agent.id.clone(),
        conversation_id: conversation.clone(),
    };
    assert!(
        store
            .claim_conversation_input(&overdue, DirectoryPolicy::default())
            .await?
            .is_none()
    );
    store.sweep_expirations(0).await?;
    assert!(
        store
            .conversation_input_failed_for_owner(conversation, &waiting.id)
            .await?
    );
    assert!(
        store
            .conversation_inputs(&actor, &scope, None, 25, f.now)
            .await?
            .iter()
            .any(|row| row.reference.id == waiting.id)
    );
    exercise_consumer(store, f, conversation, &target).await?;
    exercise_independent_results(store, f, &operation, &scope, fixture_db).await
}

async fn exercise_independent_results(
    store: &Store,
    f: &Fixture,
    target: &ConversationOperationForwarding<'_>,
    scope: &ConversationInputScope<'_>,
    fixture_db: &mut dyn SimpleConnection,
) -> Result<(), TestError> {
    let actor = f.owner.digest();
    let key = f.connector.digest();
    let source = f.source(&key);
    let first = store
        .accept_conversation_input(
            &actor,
            &AcceptConversationInput {
                agent_id: scope.agent_id.into(),
                conversation_id: Some(scope.conversation_id.into()),
                request_id: "independent-original".into(),
                target: scope.target.clone(),
                text: ConversationText::parse("Original independent delivery".into())?,
            },
            f.now,
        )
        .await?;
    let route = store
        .resolve_connector_route(&f.agent.computer.id)
        .await?
        .ok_or("Missing route")?;
    let original = ConversationOperationForwarding {
        operation_id: &first.id,
        ..*target
    };
    instructions_fixture::apply(store, f, &actor, &route, &source, &original, f.now).await?;
    let authority = ConversationInputAuthority {
        agent_id: scope.agent_id.into(),
        conversation_id: scope.conversation_id.into(),
        input_id: first.id.clone(),
        claim_id: f.claim(store, scope.conversation_id, &first.id).await?,
    };
    assert!(matches!(
        store
            .queued_begin_independent_text_forwarding(&authority, &route, &original)
            .await?,
        ConversationForwardingAdmission::Granted(_)
    ));
    assert!(matches!(
        store
            .queued_begin_independent_text_forwarding(&authority, &route, &original)
            .await?,
        ConversationForwardingAdmission::Existing(_)
    ));
    assert!(matches!(
        store.connector_input_chunk(&source, &original, 0).await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(matches!(
        store
            .connector_independent_input_chunk(
                &source,
                &original,
                0,
                &authority.claim_id,
                first.expires_at() + 1
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let chunk = store
        .connector_independent_input_chunk(
            &source,
            &original,
            0,
            &authority.claim_id,
            first.expires_at(),
        )
        .await?;
    assert_eq!(chunk.bytes, first.text.as_str().as_bytes());
    assert!(matches!(
        store
            .complete_conversation_input_forwarding(
                &source,
                &original,
                &ConversationInputOutcome::Steered
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    store
        .fail_conversation_input(scope.conversation_id, &first.id)
        .await?;
    tokio::task::block_in_place(|| {
        fixture_db.batch_execute(
        "UPDATE conversation_goals SET disposition='completed'
         WHERE conversation_id IN (SELECT conversation_id FROM conversation_inputs WHERE request_id='independent-original');
         INSERT INTO conversation_goals(conversation_id,goal_key,original_objective,objective,disposition)
         SELECT conversation_id,'independent-new-work','New work','New work','active'
         FROM conversation_inputs WHERE request_id='independent-original';
         INSERT INTO conversation_work_items(conversation_id,goal_key,title,tasks_json,reply_ready)
         SELECT conversation_id,goal_key,'New work','[]',FALSE
         FROM conversation_goals WHERE goal_key='independent-new-work';",
    )
    })?;
    let retry = store
        .retry_failed_conversation_input(
            &actor,
            &RetryConversationInput {
                agent_id: scope.agent_id.into(),
                conversation_id: scope.conversation_id.into(),
                target: scope.target.clone(),
                original_input_id: first.id.clone(),
                original_request_id: first.request_id.clone(),
                request_id: "independent-retry".into(),
            },
            f.now,
        )
        .await?
        .into_receipt();
    let replay = || IndependentTextInsertion {
        publication_id: &authority.claim_id,
        event: NativeInputEvent::Item("independent-first"),
    };
    let (a, repeated) = tokio::try_join!(
        store.record_independent_text_insertion(&source, &original, replay()),
        store.record_independent_text_insertion(&source, &original, replay()),
    )?;
    assert_eq!(a, repeated);
    let b = store
        .record_independent_text_insertion(
            &source,
            &original,
            IndependentTextInsertion {
                publication_id: &authority.claim_id,
                event: NativeInputEvent::Item("independent-second"),
            },
        )
        .await?;
    assert_ne!(a, b);
    assert!(
        !String::from_utf8(
            store
                .conversation_goal_context(&source, scope.conversation_id, target.target)
                .await?
        )?
        .contains("independent-new-work"),
        "A late result cannot mark later Work ready"
    );
    let remaining = store
        .conversation_inputs(&actor, scope, None, 25, f.now)
        .await?;
    assert!(remaining.iter().any(|input| input.reference.id == retry.id));
    let successor = ConversationOperationForwarding {
        operation_id: &retry.id,
        ..*target
    };
    instructions_fixture::apply(store, f, &actor, &route, &source, &successor, f.now).await?;
    let next_authority = ConversationInputAuthority {
        agent_id: scope.agent_id.into(),
        conversation_id: scope.conversation_id.into(),
        input_id: retry.id.clone(),
        claim_id: f.claim(store, scope.conversation_id, &retry.id).await?,
    };
    assert!(matches!(
        store
            .queued_begin_independent_text_forwarding(&next_authority, &route, &successor)
            .await?,
        ConversationForwardingAdmission::Granted(_)
    ));
    assert!(matches!(
        store
            .record_independent_text_insertion(
                &source,
                &successor,
                IndependentTextInsertion {
                    publication_id: &next_authority.claim_id,
                    event: NativeInputEvent::Item("independent-first"),
                },
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let c = store
        .record_independent_text_insertion(
            &source,
            &successor,
            IndependentTextInsertion {
                publication_id: &next_authority.claim_id,
                event: NativeInputEvent::Item("independent-retry"),
            },
        )
        .await?;
    assert!(
        String::from_utf8(
            store
                .conversation_goal_context(&source, scope.conversation_id, target.target)
                .await?
        )?
        .contains("independent-new-work")
    );
    assert!(
        store
            .conversation_inputs(&actor, scope, None, 25, f.now)
            .await?
            .iter()
            .all(|input| input.reference.id != retry.id)
    );
    let receipt_scope = ConversationMessageScope {
        agent_id: scope.agent_id,
        conversation_id: scope.conversation_id,
    };
    let page = store
        .conversation_messages(
            &actor,
            &receipt_scope,
            ConversationMessageWindow::Latest,
            25,
            f.now,
        )
        .await?;
    let ids: Vec<_> = page
        .messages
        .iter()
        .filter(|item| {
            matches!(
                item.receipt.source_input_id.as_deref(),
                Some(id) if id == first.id || id == retry.id
            )
        })
        .map(|item| item.receipt.id.as_str())
        .collect();
    assert_eq!(ids, vec![a.as_str(), b.as_str(), c.as_str()]);
    Ok(())
}

async fn exercise_consumer(
    store: &Store,
    f: &Fixture,
    conversation: &str,
    target: &ConversationTarget,
) -> Result<(), TestError> {
    use chapchoo_persistence::ConversationInputQueueState as State;
    let actor = f.owner.digest();
    let draft = AcceptConversationInput {
        agent_id: f.agent.id.clone(),
        conversation_id: Some(conversation.into()),
        target: target.clone(),
        request_id: "orphan-consumer".into(),
        text: ConversationText::parse("Retained after owner loss".into())?,
    };
    let short = DirectoryPolicy {
        component_validity_ms: 1,
        ..DirectoryPolicy::default()
    };
    let admitted = store
        .admit_conversation_input(&actor, &draft, f.now)
        .await?;
    let ConversationInputAdmission::Accepted(first) = admitted else {
        return Err("Expected fresh consumer".into());
    };
    let candidate = chapchoo_persistence::ConversationInputCandidate {
        id: first.id.clone(),
        agent_id: f.agent.id.clone(),
        conversation_id: conversation.into(),
    };
    let first_claim = store
        .claim_conversation_input(&candidate, short)
        .await?
        .ok_or("Expected FIFO claim")?;
    // Real elapsed time is the database lease's contract at this boundary.
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    assert!(matches!(
        store
            .admit_conversation_input(&actor, &draft, f.now)
            .await?,
        ConversationInputAdmission::Existing(_)
    ));
    assert_eq!(
        store
            .renew_conversation_input_consumer(
                conversation,
                &first.id,
                &first_claim.claim_id,
                DirectoryPolicy::default(),
            )
            .await?,
        State::Absent,
        "Recovery reads must not renew an expired owner"
    );
    let mut changes = store.changes().subscribe().map_err(|_| "subscription")?;
    store.sweep_expirations(0).await?;
    assert_eq!(
        tokio::time::timeout(std::time::Duration::from_secs(2), changes.next()).await?,
        Ok(chapchoo_changes::Change::Conversation(
            conversation.to_owned()
        )),
    );
    assert_eq!(
        store
            .conversation_input_queue_state(conversation, &first.id)
            .await?,
        State::Pending,
        "Pre-attempt expiry preserves the accepted message for rediscovery"
    );
    let successor = store
        .claim_conversation_input(&candidate, DirectoryPolicy::default())
        .await?
        .ok_or("Expected recovered claim")?;
    assert_ne!(successor.claim_id, first_claim.claim_id);
    assert_eq!(
        store
            .release_conversation_input_claim(conversation, &first.id, &first_claim.claim_id, true)
            .await?,
        State::Absent
    );
    assert_eq!(
        store
            .conversation_input_queue_state(conversation, &first.id)
            .await?,
        State::Pending
    );
    assert_eq!(successor.receipt.text, first.text);
    store
        .release_conversation_input_claim(conversation, &first.id, &first_claim.claim_id, true)
        .await?;
    assert_eq!(
        store
            .renew_conversation_input_consumer(
                conversation,
                &first.id,
                &successor.claim_id,
                DirectoryPolicy::default(),
            )
            .await?,
        State::Pending,
        "A stale worker cannot fail or release its successor"
    );
    store
        .release_conversation_input_claim(conversation, &first.id, &successor.claim_id, true)
        .await?;
    let retry = RetryConversationInput {
        agent_id: f.agent.id.clone(),
        conversation_id: conversation.into(),
        target: target.clone(),
        original_input_id: first.id.clone(),
        original_request_id: first.request_id.clone(),
        request_id: "orphan-replacement".into(),
    };
    let ConversationInputAdmission::Accepted(replacement) = store
        .retry_failed_conversation_input(&actor, &retry, f.now)
        .await?
    else {
        return Err("Expected fresh retry consumer".into());
    };
    assert_eq!(replacement.text, first.text);
    let replacement_claim = f.claim(store, conversation, &replacement.id).await?;
    store
        .fail_conversation_input(conversation, &first.id)
        .await?;
    assert_eq!(
        store
            .conversation_input_queue_state(conversation, &replacement.id)
            .await?,
        State::Pending,
        "Late old finalization cannot close the replacement"
    );
    assert_eq!(
        store
            .renew_conversation_input_consumer(
                conversation,
                &replacement.id,
                &replacement_claim,
                DirectoryPolicy::default()
            )
            .await?,
        State::Pending
    );
    store
        .fail_conversation_input(conversation, &replacement.id)
        .await?;
    assert_eq!(
        store
            .conversation_input_queue_state(conversation, &replacement.id)
            .await?,
        State::Error
    );
    let orphan = AcceptConversationInput {
        request_id: "restart-orphan".into(),
        ..draft
    };
    let ConversationInputAdmission::Accepted(orphan) = store
        .admit_conversation_input(&actor, &orphan, f.now)
        .await?
    else {
        return Err("Expected fresh restart orphan".into());
    };
    let candidate = chapchoo_persistence::ConversationInputCandidate {
        id: orphan.id.clone(),
        ..candidate
    };
    let orphan_claim = store
        .claim_conversation_input(
            &candidate,
            DirectoryPolicy {
                component_validity_ms: 1_000,
                ..DirectoryPolicy::default()
            },
        )
        .await?
        .ok_or("Expected orphan claim")?;
    let route = store
        .resolve_connector_route(&f.agent.computer.id)
        .await?
        .ok_or("Missing route")?;
    store
        .begin_conversation_input_preparation(
            &actor,
            &route,
            &chapchoo_persistence::ConversationInputPreparation {
                agent_id: &f.agent.id,
                conversation_id: conversation,
                operation_id: &orphan.id,
            },
            f.now,
            &orphan_claim.claim_id,
        )
        .await?;
    tokio::time::sleep(std::time::Duration::from_millis(1_005)).await;
    store.sweep_expirations(0).await?;
    assert_eq!(
        store
            .conversation_input_queue_state(conversation, &orphan.id)
            .await?,
        State::Error,
        "Possible native work remains Error after process loss and is never replayed"
    );
    Ok(())
}

#[test]
fn sqlite_outgoing_queue_lifecycle() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("outgoing.sqlite");
    let cipher = cipher()?;
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let mut connection = diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?;
    connection.batch_execute("CREATE TRIGGER reject_queue_fixture BEFORE INSERT ON conversation_inputs WHEN NEW.request_id='queue-rejected-replacement' BEGIN SELECT RAISE(ABORT,'Injected replacement failure'); END")?;
    let runtime = tokio::runtime::Runtime::new()?;
    let store = runtime.block_on(Store::connect_sqlite(path, cipher))?;
    let f = runtime.block_on(fixture(&store))?;
    runtime.block_on(exercise_queue(&store, &f, &mut connection))
}

#[test]
fn postgres_outgoing_queue_lifecycle() -> Result<(), TestError> {
    let _fixture_lock = POSTGRES_CONVERSATION_LOCK
        .lock()
        .map_err(|_| "Fixture lock poisoned")?;
    let base = std::env::var("CHAPCHOO_TEST_POSTGRES_URL")
        .map_err(|_| "Disposable PostgreSQL is required")?;
    let mut control = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&base)?;
    let suffix = BearerSecret::generate()?.digest().as_bytes()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let schema = format!("outgoing_{suffix}");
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
        let mut connection = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url)?;
        connection.batch_execute("CREATE FUNCTION reject_queue_fixture() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.request_id='queue-rejected-replacement' THEN RAISE EXCEPTION 'Injected replacement failure'; END IF; RETURN NEW; END; $$; CREATE TRIGGER reject_queue_fixture BEFORE INSERT ON conversation_inputs FOR EACH ROW EXECUTE FUNCTION reject_queue_fixture()")?;
        let runtime = tokio::runtime::Runtime::new()?;
        let store = runtime.block_on(Store::connect_postgres(url, cipher))?;
        let f = runtime.block_on(fixture(&store))?;
        runtime.block_on(exercise_queue(&store, &f, &mut connection))
    })();
    control.batch_execute(&format!("DROP SCHEMA {schema} CASCADE"))?;
    result
}
