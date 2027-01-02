use super::*;
use chapchoo_persistence::{
    ConversationDeliveryTarget, ConversationInputOutcome, ConversationInputScope,
    ConversationMessageRead, ConversationMessageRole, ConversationMessageScope,
    ConversationMessageWindow, ConversationOperationForwarding, PublishConversationMessage,
};

pub(super) async fn pickup(
    store: &Store,
    f: &Fixture,
    input: &chapchoo_persistence::ConversationInputReceipt,
    snapshot: &SnapshotId,
    native: &NativeConversationId,
) -> Result<(), StoreError> {
    let actor = f.owner.digest();
    let key = f.connector.digest();
    let route = store
        .resolve_connector_route(&f.agent.computer.id)
        .await?
        .ok_or(StoreError::Conflict)?;
    let target = ConversationDeliveryTarget {
        snapshot: snapshot.clone(),
        native_session: native.clone(),
    };
    let operation = ConversationOperationForwarding {
        agent_id: &f.agent.id,
        conversation_id: &input.conversation_id,
        operation_id: &input.id,
        target: &target,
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
        .complete_conversation_input_forwarding(
            &f.source(&key),
            &operation,
            &ConversationInputOutcome::Steered,
        )
        .await
        .map(|_| ())
}

async fn exercise(store: &Store, f: &Fixture) -> Result<String, TestError> {
    let actor = f.owner.digest();
    let original = "  사용자 원문 **보존** 🙂\n두 번째 줄  ";
    let draft = AcceptConversationInput {
        agent_id: f.agent.id.clone(),
        conversation_id: None,
        request_id: "chat-first".into(),
        target: ConversationTarget::NotStarted,
        text: ConversationText::parse(original.into())?,
    };
    // Deliberately skew the application policy clock while the test database
    // retains the host clock, so receipt time cannot pass by copying acceptance.
    let acceptance_now = f.now + 60_000;
    let input = store
        .accept_conversation_input(&actor, &draft, acceptance_now)
        .await?;
    let recovered = store
        .accept_conversation_input(&actor, &draft, acceptance_now)
        .await?;
    assert_eq!(input.id, recovered.id);
    let conversation = input.conversation_id.clone();
    let scope = ConversationMessageScope {
        agent_id: &f.agent.id,
        conversation_id: &conversation,
    };
    assert!(
        store
            .conversation_messages(&actor, &scope, ConversationMessageWindow::Latest, 25, f.now,)
            .await?
            .messages
            .is_empty()
    );
    assert!(matches!(
        store
            .current_conversation(&actor, &f.agent.id, f.now)
            .await?
            .ok_or("Missing conversation")?
            .source,
        ConversationSource::NotStarted
    ));
    let snapshot_a = snapshot("message-source-a")?;
    let native = NativeConversationId::parse("message-native".into())?;
    let key = f.connector.digest();
    store
        .check_conversation_tool_scope(&f.source(&key), &scope)
        .await?;
    store
        .bind_conversation_source(
            &f.source(&key),
            &SourceBinding {
                conversation_id: conversation.clone(),
                expected_previous: None,
                snapshot: snapshot_a.clone(),
                native_session: native.clone(),
            },
        )
        .await?;
    store
        .complete_conversation_source(&f.source(&key), &conversation, &snapshot_a, None)
        .await?;
    let receipt_before = now()? / 1000 * 1000;
    pickup(store, f, &input, &snapshot_a, &native).await?;
    let receipt_after = now()?;
    let first = store
        .conversation_messages(&actor, &scope, ConversationMessageWindow::Latest, 25, f.now)
        .await?;
    assert_eq!(first.messages.len(), 1);
    assert_eq!(first.through, 1);
    let first = first
        .messages
        .into_iter()
        .next()
        .ok_or("Missing first message")?;
    assert_eq!(first.receipt.role, ConversationMessageRole::User);
    assert_eq!(
        first.receipt.source_input_id.as_deref(),
        Some(input.id.as_str())
    );
    assert_eq!(first.receipt.original_accepted_at, Some(acceptance_now));
    assert!((receipt_before..=receipt_after).contains(&first.receipt.received_at));
    assert_eq!(
        first.receipt.source_input_request_id.as_deref(),
        Some("chat-first")
    );
    assert_eq!(first.bytes, i64::try_from(original.len())?);
    let mut bytes = Vec::new();
    for offset in 0..=u32::try_from(original.len())? {
        let chunk = store
            .conversation_message_chunk(
                &actor,
                &ConversationMessageRead {
                    scope: ConversationMessageScope {
                        agent_id: &f.agent.id,
                        conversation_id: &conversation,
                    },
                    message_id: &first.receipt.id,
                    offset,
                    length: 1,
                },
                f.now,
            )
            .await?;
        assert_eq!(chunk.total_bytes, first.bytes);
        bytes.extend(chunk.bytes);
    }
    assert_eq!(String::from_utf8(bytes)?, original);
    assert!(!format!("{:?}", first.receipt).contains(original));
    assert!(matches!(
        store
            .conversation_messages(
                &f.other.digest(),
                &scope,
                ConversationMessageWindow::Latest,
                25,
                f.now
            )
            .await,
        Err(StoreError::NotFound)
    ));
    for (offset, length) in [
        (u32::try_from(original.len())? + 1, 1),
        (0, 0),
        (0, 32769),
        (u32::MAX, 1),
    ] {
        assert!(matches!(
            store
                .conversation_message_chunk(
                    &actor,
                    &ConversationMessageRead {
                        scope: ConversationMessageScope {
                            agent_id: &f.agent.id,
                            conversation_id: &conversation
                        },
                        message_id: &first.receipt.id,
                        offset,
                        length
                    },
                    f.now
                )
                .await,
            Err(StoreError::InvalidInput)
        ));
    }
    assert!(
        store
            .conversation_messages(&actor, &scope, ConversationMessageWindow::Latest, 26, f.now)
            .await
            .is_err()
    );
    store
        .check_conversation_tool_scope(&f.source(&key), &scope)
        .await?;
    assert!(matches!(
        store
            .check_conversation_tool_scope(
                &f.source(&key),
                &ConversationMessageScope {
                    agent_id: &f.other_agent,
                    conversation_id: &conversation,
                }
            )
            .await,
        Err(StoreError::NotFound)
    ));
    let invalid_scope_key = BearerSecret::generate()?.digest();
    assert!(
        store
            .check_conversation_tool_scope(&f.source(&invalid_scope_key), &scope)
            .await
            .is_err()
    );
    let text = ConversationText::parse("Agent domain receipt".into())?;
    let published = store
        .publish_conversation_message(
            &f.source(&key),
            &PublishConversationMessage {
                agent_id: &f.agent.id,
                conversation_id: &conversation,
                text: &text,
            },
        )
        .await?;
    assert_eq!(published.receipt_order, 2);
    assert_eq!(published.role, ConversationMessageRole::Agent);
    assert!(published.source_input_id.is_none());
    assert!(published.source_input_request_id.is_none());
    assert!(matches!(
        store
            .publish_conversation_message(
                &f.source(&key),
                &PublishConversationMessage {
                    agent_id: &f.other_agent,
                    conversation_id: &conversation,
                    text: &text
                }
            )
            .await,
        Err(StoreError::NotFound)
    ));
    let invalid = BearerSecret::generate()?.digest();
    assert!(matches!(
        store
            .publish_conversation_message(
                &f.source(&invalid),
                &PublishConversationMessage {
                    agent_id: &f.agent.id,
                    conversation_id: &conversation,
                    text: &text
                }
            )
            .await,
        Err(StoreError::Unauthenticated)
    ));

    exercise_delivery_retention(store, f, &input, &snapshot_a, &native).await?;

    // Concurrent writers share one conversation allocation, not timestamp or UUID order.
    let mut tasks = tokio::task::JoinSet::new();
    let actor = Arc::new(actor);
    let key = Arc::new(key);
    let input_lane = Arc::new(tokio::sync::Mutex::new(()));
    for index in 0..8 {
        let store = store.clone();
        let actor = actor.clone();
        let key = key.clone();
        let agent = f.agent.id.clone();
        let conversation = conversation.clone();
        let snapshot = snapshot_a.clone();
        let native = native.clone();
        let computer_id = f.agent.computer.id.clone();
        let session = f.session.clone();
        let control = f.control.clone();
        let connection = f.connection.clone();
        let now = f.now;
        let input_lane = input_lane.clone();
        tasks.spawn(async move {
            let text = ConversationText::parse("Intentionally repeated body".into())
                .map_err(|_| StoreError::InvalidInput)?;
            if index % 2 == 0 {
                // Input delivery is FIFO; assistant publications still race
                // with its successful writes to the shared receipt allocator.
                let _input_turn = input_lane.lock().await;
                let input = store
                    .accept_conversation_input(
                        &actor,
                        &AcceptConversationInput {
                            agent_id: agent.clone(),
                            conversation_id: Some(conversation.clone()),
                            request_id: format!("concurrent-chat-{index}"),
                            target: ConversationTarget::Snapshot(snapshot.clone()),
                            text,
                        },
                        now,
                    )
                    .await?;
                let route = store
                    .resolve_connector_route(&computer_id)
                    .await?
                    .ok_or(StoreError::Conflict)?;
                let target = ConversationDeliveryTarget {
                    snapshot,
                    native_session: native,
                };
                let operation = ConversationOperationForwarding {
                    agent_id: &agent,
                    conversation_id: &conversation,
                    operation_id: &input.id,
                    target: &target,
                };
                let claimed = store
                    .claim_conversation_input(
                        &chapchoo_persistence::ConversationInputCandidate {
                            id: input.id.clone(),
                            agent_id: agent.clone(),
                            conversation_id: conversation.clone(),
                        },
                        DirectoryPolicy::default(),
                    )
                    .await?
                    .ok_or(StoreError::InvalidTransition)?;
                store
                    .begin_conversation_input_forwarding(
                        &actor,
                        &route,
                        &operation,
                        now,
                        &claimed.claim_id,
                    )
                    .await?;
                store
                    .complete_conversation_input_forwarding(
                        &ConnectorSource {
                            session_id: &session,
                            control_id: &control,
                            connection_id: &connection,
                            credential: &key,
                        },
                        &operation,
                        &ConversationInputOutcome::Steered,
                    )
                    .await?;
            } else {
                store
                    .publish_conversation_message(
                        &ConnectorSource {
                            session_id: &session,
                            control_id: &control,
                            connection_id: &connection,
                            credential: &key,
                        },
                        &PublishConversationMessage {
                            agent_id: &agent,
                            conversation_id: &conversation,
                            text: &text,
                        },
                    )
                    .await?;
            }
            Ok::<(), StoreError>(())
        });
    }
    while let Some(result) = tasks.join_next().await {
        result??;
    }
    let all = store
        .conversation_messages(
            actor.as_ref(),
            &scope,
            ConversationMessageWindow::Latest,
            25,
            f.now,
        )
        .await?;
    assert_eq!(all.messages.len(), 10);
    assert_eq!(
        all.messages
            .iter()
            .map(|m| m.receipt.receipt_order)
            .collect::<Vec<_>>(),
        (1..=10).collect::<Vec<_>>()
    );
    verify_notification_state(store, f, &scope, &all).await?;
    let older = store
        .conversation_messages(
            actor.as_ref(),
            &scope,
            ConversationMessageWindow::Before(5),
            2,
            f.now,
        )
        .await?;
    assert_eq!(
        older
            .messages
            .iter()
            .map(|m| m.receipt.receipt_order)
            .collect::<Vec<_>>(),
        vec![3, 4]
    );
    let bounded = store
        .conversation_messages(
            actor.as_ref(),
            &scope,
            ConversationMessageWindow::After {
                order: 0,
                through: Some(3),
            },
            25,
            f.now,
        )
        .await?;
    assert_eq!(bounded.through, 3);
    assert_eq!(bounded.messages.len(), 3);
    assert!(
        store
            .conversation_messages(
                actor.as_ref(),
                &scope,
                ConversationMessageWindow::After {
                    order: 3,
                    through: Some(3)
                },
                25,
                f.now
            )
            .await?
            .messages
            .is_empty()
    );
    assert!(
        store
            .conversation_messages(
                actor.as_ref(),
                &scope,
                ConversationMessageWindow::After {
                    order: 0,
                    through: Some(12)
                },
                25,
                f.now
            )
            .await
            .is_err()
    );
    let ids = all
        .messages
        .iter()
        .map(|m| m.receipt.id.clone())
        .collect::<Vec<_>>();
    let snapshot_b = snapshot("message-source-b")?;
    store
        .bind_conversation_source(
            &f.source(&key),
            &SourceBinding {
                conversation_id: conversation.clone(),
                expected_previous: Some(snapshot_a),
                snapshot: snapshot_b.clone(),
                native_session: native.clone(),
            },
        )
        .await?;
    store
        .complete_conversation_source(&f.source(&key), &conversation, &snapshot_b, None)
        .await?;
    assert!(
        store
            .conversation_input_reference(
                actor.as_ref(),
                &f.agent.id,
                &conversation,
                "chat-first",
                f.now
            )
            .await?
            .is_none()
    );
    let retained = store
        .conversation_messages(
            actor.as_ref(),
            &scope,
            ConversationMessageWindow::Latest,
            25,
            f.now,
        )
        .await?;
    assert_eq!(
        retained
            .messages
            .iter()
            .map(|m| m.receipt.id.clone())
            .collect::<Vec<_>>(),
        ids
    );
    let reused_key = AcceptConversationInput {
        agent_id: f.agent.id.clone(),
        conversation_id: Some(conversation.clone()),
        request_id: "chat-first".into(),
        target: ConversationTarget::Snapshot(snapshot_b.clone()),
        text: ConversationText::parse("An explicit new submission".into())?,
    };
    assert!(matches!(
        store
            .accept_conversation_input(&actor, &reused_key, f.now)
            .await,
        Err(StoreError::Conflict)
    ));
    let fresh = store
        .accept_conversation_input(
            &actor,
            &AcceptConversationInput {
                request_id: "chat-explicit-repeat".into(),
                ..reused_key
            },
            f.now,
        )
        .await?;
    assert_ne!(fresh.id, input.id);
    assert_eq!(
        store
            .conversation_messages(
                actor.as_ref(),
                &scope,
                ConversationMessageWindow::Latest,
                25,
                f.now,
            )
            .await?
            .messages
            .len(),
        10
    );
    pickup(store, f, &fresh, &snapshot_b, &native).await?;
    let after = store
        .conversation_messages(
            actor.as_ref(),
            &scope,
            ConversationMessageWindow::Latest,
            25,
            f.now,
        )
        .await?;
    assert_eq!(after.messages.len(), 11);
    assert_eq!(
        after
            .messages
            .iter()
            .filter(|m| m.receipt.source_input_request_id.as_deref() == Some("chat-first"))
            .count(),
        1
    );
    verify_notification_delivery(store, f, &scope).await?;
    Ok(conversation)
}

async fn verify_notification_delivery(
    store: &Store,
    f: &Fixture,
    scope: &ConversationMessageScope<'_>,
) -> Result<(), TestError> {
    use chapchoo_persistence::{
        BindNotificationRegistration, NotificationConnection, NotificationEvent,
        NotificationResult, NotificationTransport, ReadPositionAdvance, ReceiptPosition,
    };
    let owner = f.owner.digest();
    let other = f.other.digest();
    let registration = store
        .bind_notification_registration(
            NotificationConnection::Hosted(&owner),
            &BindNotificationRegistration {
                installation_id: "mac-fixture",
                previous: None,
                transport: NotificationTransport::Local,
                choice_id: "local",
                envelope_key: None,
                provider_registration: None,
                expires_at: f.now + 60_000,
            },
        )
        .await?;
    let connector = f.connector.digest();
    let source = f.source(&connector);
    let text = ConversationText::parse("Same visible message".to_owned())?;
    let draft = PublishConversationMessage {
        agent_id: scope.agent_id,
        conversation_id: scope.conversation_id,
        text: &text,
    };
    let seen = store.publish_conversation_message(&source, &draft).await?;
    let unseen = store.publish_conversation_message(&source, &draft).await?;
    let receipt = ReceiptPosition {
        receipt_id: seen.id,
        order: seen.receipt_order,
    };
    store
        .advance_read_position(
            (&owner).into(),
            ReadPositionAdvance {
                scope: ConversationMessageScope {
                    agent_id: scope.agent_id,
                    conversation_id: scope.conversation_id,
                },
                through: None,
                visible: Some((&receipt, &receipt)),
            },
            f.now,
        )
        .await?;
    assert!(
        store
            .claim_local_notification(NotificationConnection::Hosted(&owner), &registration)
            .await?
            .is_none()
    );
    tokio::time::sleep(std::time::Duration::from_millis(5_100)).await;
    assert!(
        store
            .claim_local_notification(NotificationConnection::Hosted(&other), &registration)
            .await?
            .is_none()
    );
    let first = store
        .claim_local_notification(NotificationConnection::Hosted(&owner), &registration)
        .await?
        .ok_or("Unseen message must remain eligible")?;
    assert!(
        store
            .claim_local_notification(NotificationConnection::Hosted(&owner), &registration)
            .await?
            .is_none()
    );
    let handed_off = store
        .begin_notification_handoff(&first)
        .await?
        .ok_or("Expected handoff")?;
    assert!(
        matches!(handed_off.event, NotificationEvent::Message{receipt_id} if receipt_id == unseen.id)
    );
    assert!(store.begin_notification_handoff(&first).await?.is_none());
    store
        .finish_notification(&first, NotificationResult::InvalidRegistration)
        .await?;
    let retired = store
        .bind_notification_registration(
            NotificationConnection::Hosted(&owner),
            &BindNotificationRegistration {
                installation_id: "mac-fixture",
                previous: Some(&registration),
                transport: NotificationTransport::Local,
                choice_id: "local",
                envelope_key: None,
                provider_registration: None,
                expires_at: f.now + 60_000,
            },
        )
        .await;
    assert!(matches!(
        retired,
        Err(chapchoo_persistence::StoreError::NotFound)
    ));
    assert!(
        store
            .claim_local_notification(NotificationConnection::Hosted(&owner), &registration)
            .await?
            .is_none()
    );
    store
        .remove_notification_registration(NotificationConnection::Hosted(&owner), &registration)
        .await?;
    verify_push_forwarder_grants(store).await?;
    Ok(())
}

async fn verify_push_forwarder_grants(store: &Store) -> Result<(), TestError> {
    use chapchoo_crypto::{BearerSecret, ExternalSecret};
    use chapchoo_persistence::{PushForwarderDestination, PushForwarderUse};
    let grant = BearerSecret::generate()?;
    let token = ExternalSecret::new(b"synthetic-notification-destination".to_vec())?;
    let destination = PushForwarderDestination {
        grant: &grant,
        sender: "sender",
        installation: "installation",
        recipient: "recipient",
    };
    store.save_forwarder_grant(&destination, &token).await?;
    assert!(matches!(
        store
            .use_forwarder_grant("sender", &grant, "recipient")
            .await?,
        PushForwarderUse::Invalid
    ));
    assert!(
        store
            .bind_forwarder_grant(&PushForwarderDestination {
                sender: "another-sender",
                ..destination
            })
            .await?
            .is_none()
    );
    assert!(
        store
            .bind_forwarder_grant(&PushForwarderDestination {
                recipient: "another-recipient",
                ..destination
            })
            .await?
            .is_none()
    );
    let expiry = store.bind_forwarder_grant(&destination).await?;
    assert!(expiry.is_some());
    assert_eq!(store.bind_forwarder_grant(&destination).await?, expiry);
    store
        .revoke_forwarder_grant("another-sender", &grant)
        .await?;
    assert!(
        matches!(store.use_forwarder_grant("sender", &grant, "recipient").await?,
        PushForwarderUse::Token(recovered) if recovered.expose() == token.expose())
    );
    store.revoke_forwarder_grant("sender", &grant).await?;
    assert!(matches!(
        store
            .use_forwarder_grant("sender", &grant, "recipient")
            .await?,
        PushForwarderUse::Invalid
    ));
    store.prune_forwarder_grants().await?;
    Ok(())
}

async fn verify_notification_state(
    store: &Store,
    f: &Fixture,
    scope: &ConversationMessageScope<'_>,
    region: &chapchoo_persistence::ConversationMessageRegion,
) -> Result<(), TestError> {
    use chapchoo_persistence::{NotificationStateFilter, ReadPositionAdvance, ReceiptPosition};
    let owner = f.owner.digest();
    let filter = || NotificationStateFilter {
        agent_id: Some(scope.agent_id),
        team_id: Some(&f.agent.team_id),
        after_agent_id: None,
        limit: 1,
    };
    let initial = store
        .notification_state((&owner).into(), filter(), f.now)
        .await?;
    assert_eq!(initial.unread_total, 5);
    let state = initial.agents.first().ok_or("Missing Agent state")?;
    assert_eq!(state.read_through, 0);
    assert_eq!(
        state
            .first_unread
            .as_ref()
            .ok_or("Missing unread anchor")?
            .order,
        2
    );
    assert!(!state.muted);
    assert!(matches!(
        store
            .notification_state((&f.other.digest()).into(), filter(), f.now)
            .await,
        Err(StoreError::NotFound)
    ));
    let muted = store
        .set_agent_mute((&owner).into(), scope.agent_id, true, f.now)
        .await?;
    assert!(muted.muted);
    assert_eq!(muted.unread_count, 5);
    let position = |order: i64| -> Result<ReceiptPosition, TestError> {
        let receipt = region
            .messages
            .iter()
            .find(|m| m.receipt.receipt_order == order)
            .ok_or("Missing notification test receipt")?;
        Ok(ReceiptPosition {
            receipt_id: receipt.receipt.id.clone(),
            order,
        })
    };
    let advance = |through, visible| ReadPositionAdvance {
        scope: ConversationMessageScope {
            agent_id: scope.agent_id,
            conversation_id: scope.conversation_id,
        },
        through,
        visible,
    };
    let newer = position(8)?;
    let older = position(2)?;
    let attention_only = store
        .advance_read_position(
            (&owner).into(),
            advance(None, Some((&newer, &newer))),
            f.now,
        )
        .await?;
    assert_eq!(attention_only.read_through, 0);
    assert_eq!(attention_only.unread_count, 5);
    let (a, b) = tokio::join!(
        store.advance_read_position((&owner).into(), advance(Some(&newer), None), f.now),
        store.advance_read_position((&owner).into(), advance(Some(&older), None), f.now),
    );
    a?;
    b?;
    let after = store
        .set_agent_mute((&owner).into(), scope.agent_id, false, f.now)
        .await?;
    assert_eq!(after.read_through, 8);
    assert!(!after.muted);
    assert_eq!(
        after.unread_count,
        i64::try_from(
            region
                .messages
                .iter()
                .filter(|m| {
                    m.receipt.receipt_order > 8 && m.receipt.role == ConversationMessageRole::Agent
                })
                .count()
        )?
    );
    let future = ReceiptPosition {
        order: 11,
        ..position(10)?
    };
    assert!(matches!(
        store
            .advance_read_position((&owner).into(), advance(Some(&future), None), f.now)
            .await,
        Err(StoreError::NotFound)
    ));
    let paged = store
        .notification_state(
            (&owner).into(),
            NotificationStateFilter {
                agent_id: None,
                after_agent_id: Some(scope.agent_id),
                ..filter()
            },
            f.now,
        )
        .await?;
    assert_eq!(paged.unread_total, after.unread_count);
    Ok(())
}

macro_rules! verify_notification_baseline {
    ($connection:expr, $migrations:expr) => {{
        retire_synthetic_request_keys($connection)?;
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000075"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000074"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000073"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000072"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000071"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000070"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000069"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000068"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000067"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000066"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000065"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000064"
        );
        assert_eq!(
            $connection.revert_last_migration($migrations)?.to_string(),
            "00000000000063"
        );
        $connection.run_pending_migrations($migrations)?;
        #[derive(diesel::QueryableByName)]
        struct MissingBaseline {
            #[diesel(sql_type=diesel::sql_types::BigInt)]
            n: i64,
        }
        let missing = diesel::sql_query(
            "SELECT COUNT(*) AS n FROM conversation_message_heads h
             LEFT JOIN conversation_read_positions p ON p.conversation_id=h.conversation_id
             WHERE p.conversation_id IS NULL OR p.receipt_order<>h.last_order",
        )
        .get_result::<MissingBaseline>($connection)?;
        assert_eq!(missing.n, 0);
    }};
}

async fn exercise_delivery_retention(
    store: &Store,
    f: &Fixture,
    first: &chapchoo_persistence::ConversationInputReceipt,
    snapshot: &SnapshotId,
    native: &NativeConversationId,
) -> Result<(), TestError> {
    let owner = f.owner.digest();
    let key = f.connector.digest();
    let route = store
        .resolve_connector_route(&f.agent.computer.id)
        .await?
        .ok_or("Missing route")?;
    let target = ConversationDeliveryTarget {
        snapshot: snapshot.clone(),
        native_session: native.clone(),
    };
    let forwarding = ConversationOperationForwarding {
        agent_id: &f.agent.id,
        conversation_id: &first.conversation_id,
        operation_id: &first.id,
        target: &target,
    };
    assert!(
        store
            .conversation_input_reference(
                &owner,
                &f.agent.id,
                &first.conversation_id,
                &first.request_id,
                f.now
            )
            .await?
            .is_none()
    );
    let failed = store
        .accept_conversation_input(
            &owner,
            &AcceptConversationInput {
                agent_id: f.agent.id.clone(),
                conversation_id: Some(first.conversation_id.clone()),
                request_id: "failed-chat-input".into(),
                target: ConversationTarget::Snapshot(snapshot.clone()),
                text: ConversationText::parse(
                    "A failed outgoing item is not a normal Chat message".into(),
                )?,
            },
            f.now,
        )
        .await?;
    let forwarding = ConversationOperationForwarding {
        operation_id: &failed.id,
        ..forwarding
    };
    instructions_fixture::apply(
        store,
        f,
        &owner,
        &route,
        &f.source(&key),
        &forwarding,
        f.now,
    )
    .await?;
    store
        .begin_conversation_input_forwarding(
            &owner,
            &route,
            &forwarding,
            f.now,
            &f.claim(store, forwarding.conversation_id, forwarding.operation_id)
                .await?,
        )
        .await?;
    store
        .complete_conversation_input_forwarding(
            &f.source(&key),
            &forwarding,
            &ConversationInputOutcome::Failed,
        )
        .await?;
    store
        .delete_failed_conversation_input(
            &owner,
            &ConversationInputScope {
                agent_id: &f.agent.id,
                conversation_id: &first.conversation_id,
                target: &ConversationTarget::Snapshot(snapshot.clone()),
            },
            &failed.request_id,
            f.now,
        )
        .await?;
    let scope = ConversationMessageScope {
        agent_id: &f.agent.id,
        conversation_id: &first.conversation_id,
    };
    let messages = store
        .conversation_messages(&owner, &scope, ConversationMessageWindow::Latest, 25, f.now)
        .await?;
    assert_eq!(messages.messages.len(), 2);
    assert!(
        !messages
            .messages
            .iter()
            .any(|message| message.receipt.source_input_id.as_deref() == Some(failed.id.as_str()))
    );
    {
        let input = first;
        let message = messages
            .messages
            .iter()
            .find(|message| message.receipt.source_input_id.as_deref() == Some(input.id.as_str()))
            .ok_or("Chat disappeared with delivery data")?;
        let chunk = store
            .conversation_message_chunk(
                &owner,
                &ConversationMessageRead {
                    scope: ConversationMessageScope {
                        agent_id: &f.agent.id,
                        conversation_id: &first.conversation_id,
                    },
                    message_id: &message.receipt.id,
                    offset: 0,
                    length: 32768,
                },
                f.now,
            )
            .await?;
        assert_eq!(String::from_utf8(chunk.bytes)?, input.text.as_str());
    }
    Ok(())
}

async fn verify_bound_conversation(
    store: &Store,
    f: &Fixture,
    conversation: &str,
) -> Result<(), TestError> {
    assert!(
        store
            .current_conversation(&f.owner.digest(), &f.agent.id, f.now)
            .await?
            .is_none()
    );
    let key = f.connector.digest();
    let message = store
        .publish_conversation_message(
            &f.source(&key),
            &PublishConversationMessage {
                agent_id: &f.agent.id,
                conversation_id: conversation,
                text: &ConversationText::parse(
                    "The actual caller binding is not UI selection".into(),
                )?,
            },
        )
        .await?;
    let region = store
        .conversation_messages(
            &f.owner.digest(),
            &ConversationMessageScope {
                agent_id: &f.agent.id,
                conversation_id: conversation,
            },
            ConversationMessageWindow::Latest,
            1,
            f.now,
        )
        .await?;
    assert_eq!(
        region
            .messages
            .first()
            .ok_or("Missing bound publication")?
            .receipt
            .id,
        message.id
    );
    assert!(
        store
            .current_conversation(&f.owner.digest(), &f.agent.id, f.now)
            .await?
            .is_none()
    );
    Ok(())
}

async fn verify_rollback(
    store: &Store,
    f: &Fixture,
    conversation: &str,
    expected: &str,
) -> Result<(), TestError> {
    let actor = f.owner.digest();
    let scope = ConversationMessageScope {
        agent_id: &f.agent.id,
        conversation_id: conversation,
    };
    let before = store
        .conversation_messages(&actor, &scope, ConversationMessageWindow::Latest, 25, f.now)
        .await?;
    let admitted = store
        .accept_conversation_input(
            &actor,
            &AcceptConversationInput {
                agent_id: f.agent.id.clone(),
                conversation_id: Some(conversation.into()),
                request_id: "rollback-chat".into(),
                target: ConversationTarget::Snapshot(snapshot("message-source-b")?),
                text: ConversationText::parse("Must roll back both receipts".into())?,
            },
            f.now,
        )
        .await;
    let result = match admitted {
        Ok(input) => {
            pickup(
                store,
                f,
                &input,
                &snapshot("message-source-b")?,
                &NativeConversationId::parse("message-native".into())?,
            )
            .await
        }
        Err(error) => Err(error),
    };
    match result {
        Err(StoreError::Database(diesel::result::Error::DatabaseError(_, information))) => {
            assert_eq!(information.message(), expected);
        }
        _ => return Err("Receipt did not encounter the injected database failure".into()),
    }
    let after = store
        .conversation_messages(&actor, &scope, ConversationMessageWindow::Latest, 25, f.now)
        .await?;
    assert_eq!(before.through, after.through);
    assert_eq!(before.messages.len(), after.messages.len());
    assert_eq!(
        store
            .conversation_input_reference(
                &actor,
                &f.agent.id,
                conversation,
                "rollback-chat",
                f.now,
            )
            .await?
            .is_some(),
        expected == "Injected chat failure",
    );
    Ok(())
}
const SQLITE_ROLLBACK: &str = "CREATE TRIGGER reject_chat_fixture BEFORE INSERT ON conversation_inputs WHEN NEW.request_id='rollback-chat' BEGIN SELECT RAISE(ABORT,'Injected input failure'); END";
const POSTGRES_ROLLBACK: &str = "CREATE FUNCTION reject_chat_fixture() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.request_id='rollback-chat' THEN RAISE EXCEPTION 'Injected input failure'; END IF; RETURN NEW; END; $$; CREATE TRIGGER reject_chat_fixture BEFORE INSERT ON conversation_inputs FOR EACH ROW EXECUTE FUNCTION reject_chat_fixture()";
const SQLITE_CHAT_ROLLBACK: &str = "CREATE TRIGGER reject_chat_write_fixture BEFORE INSERT ON conversation_messages WHEN NEW.body='Must roll back both receipts' BEGIN SELECT RAISE(ABORT,'Injected chat failure'); END";
const POSTGRES_CHAT_ROLLBACK: &str = "CREATE FUNCTION reject_chat_write_fixture() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.body='Must roll back both receipts' THEN RAISE EXCEPTION 'Injected chat failure'; END IF; RETURN NEW; END; $$; CREATE TRIGGER reject_chat_write_fixture BEFORE INSERT ON conversation_messages FOR EACH ROW EXECUTE FUNCTION reject_chat_write_fixture()";
macro_rules! verify_owned_cascade {
    ($connection:expr) => {{
        $connection.batch_execute("DELETE FROM conversations")?;
        #[derive(diesel::QueryableByName)]
        struct Children { #[diesel(sql_type=diesel::sql_types::BigInt)] n:i64 }
        assert_eq!(diesel::sql_query("SELECT CAST((SELECT count(*) FROM conversation_messages)+(SELECT count(*) FROM conversation_message_heads) AS BIGINT) AS n")
            .get_result::<Children>($connection)?.n,0);
    }};
}

#[test]
fn sqlite_chat_receipts_and_lifetime() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("chat.sqlite");
    let cipher = cipher()?;
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let runtime = tokio::runtime::Runtime::new()?;
    let store = runtime.block_on(Store::connect_sqlite(path.clone(), cipher))?;
    let f = runtime.block_on(fixture(&store))?;
    let conversation = runtime.block_on(exercise(&store, &f))?;
    let mut connection = diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?;
    connection.batch_execute("PRAGMA foreign_keys=ON")?;
    verify_notification_baseline!(&mut connection, SQLITE_MIGRATIONS);
    connection.batch_execute(SQLITE_ROLLBACK)?;
    runtime.block_on(verify_rollback(
        &store,
        &f,
        &conversation,
        "Injected input failure",
    ))?;
    connection.batch_execute("DROP TRIGGER reject_chat_fixture")?;
    connection.batch_execute(SQLITE_CHAT_ROLLBACK)?;
    runtime.block_on(verify_rollback(
        &store,
        &f,
        &conversation,
        "Injected chat failure",
    ))?;
    connection.batch_execute("DROP TRIGGER reject_chat_write_fixture")?;
    // Current readers require the current schema. Exercise exact bound reads
    // before isolating the historical downgrade guard.
    connection.batch_execute("DELETE FROM agent_conversations")?;
    runtime.block_on(verify_bound_conversation(&store, &f, &conversation))?;
    isolate_pre_instructions_migration!(&mut connection, SQLITE_MIGRATIONS);
    assert!(connection.revert_last_migration(SQLITE_MIGRATIONS).is_err());
    verify_owned_cascade!(&mut connection);
    Ok(())
}
#[test]
fn postgres_chat_receipts_and_lifetime() -> Result<(), TestError> {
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
    let schema = format!("chat_{suffix}");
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
        let f = runtime.block_on(fixture(&store))?;
        let conversation = runtime.block_on(exercise(&store, &f))?;
        let mut connection = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url)?;
        verify_notification_baseline!(&mut connection, POSTGRES_MIGRATIONS);
        connection.batch_execute(POSTGRES_ROLLBACK)?;
        runtime.block_on(verify_rollback(
            &store,
            &f,
            &conversation,
            "Injected input failure",
        ))?;
        connection.batch_execute("DROP TRIGGER reject_chat_fixture ON conversation_inputs; DROP FUNCTION reject_chat_fixture()")?;
        connection.batch_execute(POSTGRES_CHAT_ROLLBACK)?;
        runtime.block_on(verify_rollback(
            &store,
            &f,
            &conversation,
            "Injected chat failure",
        ))?;
        connection.batch_execute("DROP TRIGGER reject_chat_write_fixture ON conversation_messages; DROP FUNCTION reject_chat_write_fixture()")?;
        connection.batch_execute("DELETE FROM agent_conversations")?;
        runtime.block_on(verify_bound_conversation(&store, &f, &conversation))?;
        isolate_pre_instructions_migration!(&mut connection, POSTGRES_MIGRATIONS);
        assert!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)
                .is_err()
        );
        verify_owned_cascade!(&mut connection);
        Ok(())
    })();
    let cleanup = control.batch_execute(&format!("DROP SCHEMA {schema} CASCADE"));
    support::combine(result, cleanup.map_err(Into::into)).map(|_| ())
}
