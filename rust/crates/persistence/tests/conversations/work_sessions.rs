use super::*;
use chapchoo_persistence::{
    AgentTaskCommand, AgentTaskContent, ConversationRequestKind, DEFAULT_WORK_SESSION_LIMIT,
    TaskOwnerScope, WorkRequestObservation, WorkRequestOwnerScope, WorkSessionAssignment,
    WorkSessionLaunchAdmission, WorkSessionRoute, WorkSessionTerminal,
};

async fn exercise_sessions(store: &Store, fixture: &Fixture) -> Result<(), TestError> {
    let owner = fixture.owner.digest();
    let stranger = fixture.other.digest();
    let key = fixture.connector.digest();
    let source = fixture.source(&key);
    let agent = &fixture.agent.id;
    let task = store
        .apply_agent_task_command(
            &owner,
            agent,
            "create-session-task",
            AgentTaskCommand::Create(AgentTaskContent {
                title: "Fix delivery".into(),
                instruction: "Investigate a delivery delay".into(),
                summary: None,
                working_document: None,
                handover: None,
                change_summary: None,
                due_at_ms: None,
                observation_until_ms: None,
                review_enabled: false,
            }),
            fixture.now,
        )
        .await?;
    let scope = || TaskOwnerScope {
        agent_id: agent,
        task_id: &task.task_id,
    };
    let input = store
        .admit_conversation_input(
            &owner,
            &AcceptConversationInput {
                agent_id: agent.clone(),
                request_id: "start-main".to_owned(),
                conversation_id: None,
                target: ConversationTarget::NotStarted,
                text: ConversationText::parse("Investigate delivery".to_owned())?,
            },
            fixture.now,
        )
        .await?;
    let chapchoo_persistence::ConversationInputAdmission::Accepted(main) = input else {
        return Err("Expected a new main conversation".into());
    };
    let assign = |request_id, title| {
        store.accept_work_session_assignment(
            &source,
            &main.conversation_id,
            scope(),
            request_id,
            WorkSessionAssignment {
                title,
                goal: "Trace the delivery worker",
                handover: Some("Compare the stored receipt."),
                requested_directory: None,
            },
        )
    };
    let (initial, replay) = tokio::try_join!(
        assign("investigate", "Investigate"),
        assign("investigate", "Investigate"),
    )?;
    assert_eq!(initial.id, replay.id);
    assert!(matches!(
        assign("investigate", "Different work").await,
        Err(StoreError::Conflict)
    ));
    let sibling = assign("review", "Review").await?;
    assert_ne!(sibling.id, initial.id);

    let page = store
        .work_sessions(&owner, scope(), None, 1, fixture.now)
        .await?;
    assert_eq!(page.len(), 1);
    let second = store
        .work_sessions(&owner, scope(), Some(&page[0].id), 1, fixture.now)
        .await?;
    assert_eq!(second.len(), 1);
    assert_ne!(page[0].id, second[0].id);
    assert!(matches!(
        store
            .work_sessions(&stranger, scope(), None, 10, fixture.now)
            .await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        store
            .work_sessions(
                &stranger,
                TaskOwnerScope {
                    agent_id: &fixture.other_agent,
                    task_id: &task.task_id
                },
                None,
                10,
                fixture.now
            )
            .await,
        Err(StoreError::NotFound)
    ));
    let current = store
        .current_conversation(&owner, agent, fixture.now)
        .await?
        .ok_or("Missing main conversation")?;
    assert_eq!(current.id, main.conversation_id);

    assert_eq!(
        store.work_session_limit(&owner, agent, fixture.now).await?,
        DEFAULT_WORK_SESSION_LIMIT
    );
    store
        .set_work_session_limit(&owner, agent, Some(8), fixture.now)
        .await?;
    assert!(matches!(
        store
            .set_work_session_limit(&stranger, agent, Some(1), fixture.now)
            .await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        store
            .set_work_session_limit(&owner, agent, Some(0), fixture.now)
            .await,
        Err(StoreError::InvalidInput)
    ));
    assert_eq!(
        store.work_session_limit(&owner, agent, fixture.now).await?,
        8
    );
    store
        .set_work_session_limit(&owner, agent, None, fixture.now)
        .await?;
    assert_eq!(
        store.work_session_limit(&owner, agent, fixture.now).await?,
        DEFAULT_WORK_SESSION_LIMIT
    );
    store
        .set_work_session_limit(&owner, agent, Some(1), fixture.now)
        .await?;
    assert!(matches!(
        store
            .reserve_work_session(WorkSessionRoute {
                source: &source,
                agent_id: agent,
                main_conversation_id: &main.conversation_id,
            })
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let current_route = store
        .prepare_connector_connection(&fixture.session, &key, &fixture.control)
        .await?;
    store
        .admit_connector_connection_with_capabilities(
            &fixture.session,
            &key,
            current_route.expected.as_ref(),
            &current_route.owner,
            DirectoryPolicy::default(),
            chapchoo_persistence::ConnectorCapabilities {
                input_epoch: chapchoo_persistence::OwnerInputEpoch::Independent,
                work_sessions: true,
            },
        )
        .await?;
    let capable = ConnectorSource {
        connection_id: &current_route.owner.connection_id,
        ..source
    };
    let route = || WorkSessionRoute {
        source: &capable,
        agent_id: agent,
        main_conversation_id: &main.conversation_id,
    };
    let (first, other) = tokio::try_join!(
        store.reserve_work_session(route()),
        store.reserve_work_session(route())
    )?;
    let reservation = match (first, other) {
        (Some(reservation), None) | (None, Some(reservation)) => reservation,
        _ => return Err("Expected precisely one start reservation".into()),
    };
    assert_eq!(reservation.id, initial.id);
    assert_eq!(reservation.task_id, task.task_id);
    let generation = &reservation.generation;
    let thread = NativeConversationId::parse("work-thread".into())?;
    let captured = snapshot("work-capture")?;
    assert!(matches!(
        store
            .observe_work_session_start(route(), generation, &thread, &captured)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let (first, replay) = tokio::try_join!(
        store.begin_work_session(route(), generation),
        store.begin_work_session(route(), generation)
    )?;
    assert!(matches!(
        (first, replay),
        (
            WorkSessionLaunchAdmission::Granted,
            WorkSessionLaunchAdmission::AlreadyAdmitted
        ) | (
            WorkSessionLaunchAdmission::AlreadyAdmitted,
            WorkSessionLaunchAdmission::Granted
        )
    ));
    store
        .observe_work_session_start(route(), generation, &thread, &captured)
        .await?;
    let captured_piece =
        |ordinal, occurrence: &str, raw: &[u8]| -> Result<CapturedEventPair, TestError> {
            Ok(CapturedEventPair {
                snapshot: captured.clone(),
                position: SourcePosition::new(
                    ordinal,
                    EventOccurrenceId::parse(occurrence.to_owned())?,
                )?,
                raw: raw.to_vec(),
                normalized: Vec::new(),
            })
        };
    let late = captured_piece(2, "later", b"second event")?;
    assert!(matches!(
        store
            .append_work_session_capture(route(), generation, &thread, &late, &[])
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let original = captured_piece(1, "first", b"private coordination")?;
    store
        .append_work_session_capture(route(), generation, &thread, &original, &[])
        .await?;
    store
        .append_work_session_capture(route(), generation, &thread, &original, &[])
        .await?;
    assert!(matches!(
        store
            .append_work_session_capture(
                route(),
                generation,
                &thread,
                &captured_piece(1, "first", b"conflicting event")?,
                &[]
            )
            .await,
        Err(StoreError::Conflict)
    ));
    store
        .append_work_session_capture(route(), generation, &thread, &late, &[])
        .await?;
    assert!(matches!(
        store
            .observe_work_session_start(route(), generation, &thread, &snapshot("foreign-capture")?)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let replacement = store
        .prepare_connector_connection(&fixture.session, &key, &fixture.control)
        .await?;
    store
        .admit_connector_connection_with_capabilities(
            &fixture.session,
            &key,
            replacement.expected.as_ref(),
            &replacement.owner,
            DirectoryPolicy::default(),
            chapchoo_persistence::ConnectorCapabilities {
                input_epoch: chapchoo_persistence::OwnerInputEpoch::Independent,
                work_sessions: true,
            },
        )
        .await?;
    let current_source = ConnectorSource {
        connection_id: &replacement.owner.connection_id,
        ..source
    };
    let current = || WorkSessionRoute {
        source: &current_source,
        agent_id: agent,
        main_conversation_id: &main.conversation_id,
    };
    assert!(
        store
            .work_session_source(route(), generation, &captured)
            .await
            .is_err()
    );
    assert!(
        store
            .work_session_source(current(), generation, &captured)
            .await
            .is_err()
    );
    assert!(matches!(
        store
            .rebind_work_session(
                current(),
                generation,
                capable.connection_id,
                &thread,
                &snapshot("foreign-capture")?
            )
            .await,
        Err(StoreError::NotFound)
    ));
    for _ in 0..2 {
        store
            .rebind_work_session(
                current(),
                generation,
                capable.connection_id,
                &thread,
                &captured,
            )
            .await?;
    }
    assert_eq!(
        store
            .work_session_source(current(), generation, &captured)
            .await?,
        thread
    );
    assert_eq!(
        store.begin_work_session(current(), generation).await?,
        WorkSessionLaunchAdmission::AlreadyAdmitted
    );
    let route = current;
    let approval_frame = captured_piece(3, "permission", b"original permission event")?;
    store
        .append_work_session_capture(route(), generation, &thread, &approval_frame, &[])
        .await?;
    let request = WorkRequestObservation {
        responder: "original-responder",
        occurrence: &approval_frame.position,
        kind: ConversationRequestKind::Permission,
        question: b"original fixture question",
        remaining_ms: Some(180_000),
    };
    assert!(
        store
            .poll_work_request(route(), generation, &request)
            .await?
            .is_none()
    );
    let answer_scope = WorkRequestOwnerScope {
        task: scope(),
        session: &reservation.id,
        generation,
        responder: request.responder,
    };
    assert!(matches!(
        store
            .accept_work_answer(&stranger, &answer_scope, b"wrong owner", fixture.now)
            .await,
        Err(StoreError::NotFound)
    ));
    let sibling_scope = WorkRequestOwnerScope {
        task: scope(),
        session: &sibling.id,
        ..answer_scope
    };
    assert!(matches!(
        store
            .work_request_question(&owner, &sibling_scope, fixture.now)
            .await,
        Err(StoreError::NotFound)
    ));
    let (target, original) = store
        .work_request_question(&owner, &answer_scope, fixture.now)
        .await?;
    assert_eq!(target.native_session, thread);
    assert_eq!(original.occurrence, approval_frame.position);
    assert_eq!(original.content, request.question);
    store
        .accept_work_answer(&owner, &answer_scope, b"fixture answer", fixture.now)
        .await?;
    for _ in 0..2 {
        assert_eq!(
            store
                .poll_work_request(route(), generation, &request)
                .await?
                .as_deref(),
            Some(b"fixture answer".as_slice())
        );
    }
    store
        .close_work_request(route(), generation, request.responder)
        .await?;
    assert!(
        store
            .poll_work_request(route(), generation, &request)
            .await?
            .is_none()
    );
    assert!(matches!(
        store
            .accept_work_answer(&owner, &answer_scope, b"different choice", fixture.now)
            .await,
        Err(StoreError::Conflict)
    ));
    let main_after_start = store
        .current_conversation(&owner, agent, fixture.now)
        .await?
        .ok_or("Missing main conversation")?;
    assert_eq!(main_after_start.id, main.conversation_id);
    store
        .record_work_session_terminal(route(), generation, WorkSessionTerminal::Uncertain)
        .await?;
    assert!(store.reserve_work_session(route()).await?.is_none());
    store
        .record_work_session_terminal(route(), generation, WorkSessionTerminal::Finished)
        .await?;
    let next = store
        .reserve_work_session(route())
        .await?
        .ok_or("Missing next reservation")?;
    assert_eq!(next.id, sibling.id);
    assert!(matches!(
        store
            .request_work_session_stop(&owner, scope(), &next.id, generation, fixture.now)
            .await,
        Err(StoreError::NotFound)
    ));
    store
        .request_work_session_stop(&owner, scope(), &next.id, &next.generation, fixture.now)
        .await?;
    assert!(
        store
            .work_session_stop_requested(route(), &next.generation)
            .await?
    );
    assert_eq!(
        store.begin_work_session(route(), &next.generation).await?,
        WorkSessionLaunchAdmission::AlreadyAdmitted
    );
    assert_eq!(
        store.begin_work_session(route(), generation).await?,
        WorkSessionLaunchAdmission::AlreadyAdmitted
    );
    Ok(())
}

#[test]
fn sqlite_work_session_authority() -> Result<(), TestError> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("work-sessions.sqlite");
    let cipher = cipher()?;
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let runtime = tokio::runtime::Runtime::new()?;
    let store = runtime.block_on(Store::connect_sqlite(path.clone(), cipher))?;
    let fixture = runtime.block_on(fixture(&store))?;
    runtime.block_on(exercise_sessions(&store, &fixture))?;
    let mut connection = diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?;
    assert!(connection.revert_last_migration(SQLITE_MIGRATIONS).is_err());
    Ok(())
}

#[test]
fn postgres_work_session_authority() -> Result<(), TestError> {
    let _fixture_lock = POSTGRES_CONVERSATION_LOCK
        .lock()
        .map_err(|_| "PostgreSQL fixture lock poisoned")?;
    let base = std::env::var("CHAPCHOO_TEST_POSTGRES_URL")
        .map_err(|_| "Disposable PostgreSQL is required")?;
    let mut control = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&base)?;
    let suffix = BearerSecret::generate()?.digest().as_bytes()[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let schema = format!("delegated_session_{suffix}");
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
        let fixture = runtime.block_on(fixture(&store))?;
        runtime.block_on(exercise_sessions(&store, &fixture))?;
        let mut connection = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url)?;
        assert!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)
                .is_err()
        );
        Ok(())
    })();
    control.batch_execute(&format!("DROP SCHEMA {schema} CASCADE"))?;
    result
}
