use super::*;
use chapchoo_persistence::{
    AgentTaskCommand, AgentTaskContent, ConversationFieldChange, ConversationFieldUpdate,
    ConversationRecordField, ConversationRecordKind, ConversationRecordUpdate,
    ConversationRequestKind, DEFAULT_WORK_SESSION_LIMIT, TaskOwnerScope, WorkInboxOutcome,
    WorkInstructionDraft, WorkRecoveryDraft, WorkReport, WorkReportKind, WorkRequestObservation,
    WorkRequestOwnerScope, WorkSessionAssignment, WorkSessionLaunchAdmission, WorkSessionRoute,
    WorkSessionTerminal, WorkTimelineRead,
};

async fn exercise_sessions(
    store: &Store,
    fixture: &Fixture,
    postgres_url: Option<&str>,
    sqlite_path: Option<&std::path::Path>,
) -> Result<(), TestError> {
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
    if let Some(url) = postgres_url {
        assert_catalog_lock_order(store, route(), url).await?;
    }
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
    let large_tool_output = vec![b'x'; 40_000];
    let first_display = [ConversationRecordUpdate {
        kind: ConversationRecordKind::Tool,
        native_id: "tool-fixture".to_owned(),
        fields: vec![
            ConversationFieldUpdate {
                field: ConversationRecordField::Description,
                change: ConversationFieldChange::Replace(vec![b'v'; 32 * 1024]),
            },
            ConversationFieldUpdate {
                field: ConversationRecordField::ToolOutput,
                change: ConversationFieldChange::Replace(large_tool_output.clone()),
            },
        ],
    }];
    store
        .append_work_session_capture(route(), generation, &thread, &original, &first_display)
        .await?;
    store
        .append_work_session_capture(route(), generation, &thread, &original, &first_display)
        .await?;
    let timeline = WorkTimelineRead {
        task: scope(),
        session: &reservation.id,
        before: None,
        limit: 1,
    };
    let latest = store
        .work_session_timeline(&owner, &timeline, fixture.now)
        .await?;
    assert_eq!(latest.items.len(), 1);
    let tool = &latest.items[0];
    assert_eq!(tool.kind, "TOOL");
    let output = tool
        .fields
        .iter()
        .find(|field| field.name == "TOOL_OUTPUT")
        .ok_or("Tool output metadata missing")?;
    assert!(output.body.is_empty());
    assert_eq!(output.total_bytes, i64::try_from(large_tool_output.len())?);
    let two_messages = store
        .work_session_timeline(
            &owner,
            &WorkTimelineRead {
                task: scope(),
                limit: 2,
                ..timeline
            },
            fixture.now,
        )
        .await?;
    assert_eq!(two_messages.items.len(), 2);
    assert!(two_messages.next_before.is_none());
    let assignment = &two_messages.items[0];
    assert_eq!(assignment.kind, "ASSIGNMENT");
    assert!(assignment.instruction_text.is_none());
    let metadata = assignment
        .fields
        .first()
        .ok_or("Assignment body metadata missing")?;
    assert_eq!(metadata.name, "INSTRUCTION");
    assert!(metadata.body.is_empty());
    let assignment_body = store
        .work_session_timeline_field(
            &owner,
            &timeline,
            assignment.ordinal,
            &metadata.name,
            0,
            fixture.now,
        )
        .await?;
    assert_eq!(
        assignment_body.body,
        b"Trace the delivery worker\n\nCompare the stored receipt."
    );
    let mut complete_output = Vec::new();
    while complete_output.len() < large_tool_output.len() {
        let part = store
            .work_session_timeline_field(
                &owner,
                &timeline,
                tool.ordinal,
                "TOOL_OUTPUT",
                u32::try_from(complete_output.len())?,
                fixture.now,
            )
            .await?;
        assert!(!part.body.is_empty());
        complete_output.extend(part.body);
    }
    assert_eq!(complete_output, large_tool_output);
    let prior = store
        .work_session_timeline(
            &owner,
            &WorkTimelineRead {
                before: latest.next_before,
                task: scope(),
                ..timeline
            },
            fixture.now,
        )
        .await?;
    assert_eq!(prior.items[0].kind, "ASSIGNMENT");
    assert_eq!(
        prior.items[0].instruction_text.as_deref(),
        Some("Trace the delivery worker\n\nCompare the stored receipt.")
    );
    assert!(matches!(
        store
            .work_session_timeline(&stranger, &timeline, fixture.now)
            .await,
        Err(StoreError::NotFound)
    ));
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
    let current_route = store
        .resolve_connector_route(&fixture.agent.computer.id)
        .await?
        .ok_or("Missing capable Connector")?;
    assert!(current_route.work_sessions);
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
    const EXPIRE_LAUNCH_RESERVATION: &str =
        "UPDATE work_session_executions SET lease_until=0 WHERE state='RUNNING'";
    if let Some(url) = postgres_url {
        let mut connection =
            <AsyncPgConnection as diesel_async::AsyncConnection>::establish(url).await?;
        diesel_async::RunQueryDsl::execute(
            diesel::sql_query(EXPIRE_LAUNCH_RESERVATION),
            &mut connection,
        )
        .await?;
    }
    if let Some(path) = sqlite_path {
        let mut connection =
            diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?;
        diesel::sql_query(EXPIRE_LAUNCH_RESERVATION).execute(&mut connection)?;
    }
    let registration = store
        .bind_notification_registration(
            chapchoo_persistence::NotificationConnection::Hosted(&owner),
            &chapchoo_persistence::BindNotificationRegistration {
                installation_id: "work-approval-fixture",
                previous: None,
                transport: chapchoo_persistence::NotificationTransport::Local,
                choice_id: "local",
                envelope_key: None,
                provider_registration: None,
                expires_at: fixture.now + 60_000,
            },
        )
        .await?;
    let approval_frame = captured_piece(3, "permission", b"original permission event")?;
    store
        .append_work_session_capture(route(), generation, &thread, &approval_frame, &[])
        .await?;
    assert!(
        store
            .claim_local_notification(
                chapchoo_persistence::NotificationConnection::Hosted(&owner),
                &registration,
            )
            .await?
            .is_none()
    );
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
    let live = store
        .list_owner_work_requests(&owner, agent, Default::default(), fixture.now)
        .await?
        .requests;
    assert_eq!(live.len(), 1);
    assert!(
        live[0]
            .notification_id
            .as_deref()
            .is_some_and(|value| value.starts_with("work-"))
    );
    let responders = (0..19)
        .map(|index| format!("a-fixture-{index:02}"))
        .collect::<Vec<_>>();
    let large_question = vec![b'x'; 30 * 1024];
    for (index, responder) in responders.iter().enumerate() {
        let frame = captured_piece(i64::try_from(index)? + 4, responder, b"fixture approval")?;
        store
            .append_work_session_capture(route(), generation, &thread, &frame, &[])
            .await?;
        store
            .poll_work_request(
                route(),
                generation,
                &WorkRequestObservation {
                    responder,
                    occurrence: &frame.position,
                    kind: ConversationRequestKind::Form,
                    question: if index < 2 {
                        &large_question
                    } else {
                        b"small fixture question"
                    },
                    remaining_ms: None,
                },
            )
            .await?;
    }
    let listing = chapchoo_persistence::WorkApprovalQuery {
        session_id: Some(&live[0].session_id),
        ..Default::default()
    };
    let first = store
        .list_owner_work_requests(&owner, agent, listing, fixture.now)
        .await?;
    assert!(first.has_more);
    assert_eq!(first.requests.len(), 1);
    assert_eq!(first.requests[0].responder, responders[0]);
    let exact = store
        .list_owner_work_requests(
            &owner,
            agent,
            chapchoo_persistence::WorkApprovalQuery {
                notification_id: live[0].notification_id.as_deref(),
                ..Default::default()
            },
            fixture.now,
        )
        .await?;
    assert!(!exact.has_more);
    assert_eq!(exact.requests.len(), 1);
    assert_eq!(exact.requests[0].responder, request.responder);

    let mut listed = first
        .requests
        .iter()
        .map(|row| row.responder.clone())
        .collect::<Vec<_>>();
    let mut boundary = (
        first.requests[0].generation.clone(),
        first.requests[0].responder.clone(),
    );
    loop {
        let listing = chapchoo_persistence::WorkApprovalQuery {
            session_id: Some(&live[0].session_id),
            after: Some((&boundary.0, &boundary.1)),
            ..Default::default()
        };
        let page = store
            .list_owner_work_requests(&owner, agent, listing, fixture.now)
            .await?;
        listed.extend(page.requests.iter().map(|row| row.responder.clone()));
        if !page.has_more {
            break;
        }
        let last = page.requests.last().ok_or("Missing approval page cursor")?;
        boundary = (last.generation.clone(), last.responder.clone());
    }
    let mut expected = responders.clone();
    expected.push(request.responder.to_owned());
    assert_eq!(listed, expected);
    for responder in &responders {
        store
            .close_work_request(route(), generation, responder)
            .await?;
    }
    let delivery = store
        .claim_local_notification(
            chapchoo_persistence::NotificationConnection::Hosted(&owner),
            &registration,
        )
        .await?
        .ok_or("Missing scoped permission delivery")?;
    let handed_off = store
        .begin_notification_handoff(&delivery)
        .await?
        .ok_or("Live permission was suppressed")?;
    assert!(matches!(handed_off.event,
        chapchoo_persistence::NotificationEvent::Permission { occurrence_id }
        if Some(occurrence_id.as_str()) == live[0].notification_id.as_deref()));
    assert!(handed_off.receipt_order.is_none());
    store
        .finish_notification(&delivery, chapchoo_persistence::NotificationResult::Retire)
        .await?;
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
    let report_source = EventOccurrenceId::parse("worker-report-fixture".into())?;
    let report_body = ConversationText::parse("A private investigation update".into())?;
    let worker_report = WorkReport {
        event: &report_source,
        kind: WorkReportKind::Progress,
        body: &report_body,
    };
    let accepted = store
        .accept_work_report(route(), generation, &worker_report)
        .await?;
    assert_eq!(
        store
            .accept_work_report(route(), generation, &worker_report)
            .await?,
        accepted
    );
    assert!(matches!(
        store
            .accept_work_report(
                route(),
                generation,
                &WorkReport {
                    kind: WorkReportKind::Failure,
                    ..worker_report
                }
            )
            .await,
        Err(StoreError::Conflict)
    ));

    let coordination = store
        .owner_work_coordination(&owner, &scope(), None, 24, fixture.now)
        .await?;
    assert!(
        coordination
            .iter()
            .any(|event| event.event_id() == accepted && event.kind == "PROGRESS")
    );
    assert!(matches!(
        store
            .owner_work_coordination(&stranger, &scope(), None, 24, fixture.now)
            .await,
        Err(StoreError::NotFound)
    ));

    let agent_text = ConversationText::parse("Inspect the later test".into())?;
    let owner_text = ConversationText::parse("Inspect the earlier test first".into())?;
    let instruction = WorkInstructionDraft {
        task: scope(),
        session: &reservation.id,
        request_id: "direct-fixture",
        text: &agent_text,
        replaces: None,
    };
    let agent_input = store
        .accept_agent_work_instruction(route(), &instruction)
        .await?;
    let owner_instruction = WorkInstructionDraft {
        task: scope(),
        text: &owner_text,
        ..instruction
    };
    assert!(matches!(
        store
            .accept_owner_work_instruction(&stranger, &owner_instruction, fixture.now)
            .await,
        Err(StoreError::NotFound)
    ));
    let owner_input = store
        .accept_owner_work_instruction(&owner, &owner_instruction, fixture.now)
        .await?;
    assert_ne!(agent_input, owner_input);
    assert_eq!(
        store
            .accept_owner_work_instruction(&owner, &owner_instruction, fixture.now)
            .await?,
        owner_input
    );
    let first = store
        .claim_work_instruction(route(), generation)
        .await?
        .ok_or("Missing owner instruction")?;
    assert!(first.author_is_owner);
    assert_eq!(first.id, owner_input);
    assert_eq!(first.text, owner_text);
    let repeated_read = store
        .claim_work_instruction(route(), generation)
        .await?
        .ok_or("The undelivered read must remain recoverable")?;
    assert_eq!(repeated_read.id, first.id);
    assert!(
        store
            .begin_work_instruction(route(), generation, &first.id)
            .await?
    );
    assert!(
        store
            .begin_work_instruction(route(), generation, &first.id)
            .await?
    );
    store
        .settle_work_instruction(route(), generation, &first.id, WorkInboxOutcome::Uncertain)
        .await?;
    let second = store
        .claim_work_instruction(route(), generation)
        .await?
        .ok_or("Missing Agent instruction")?;
    assert!(!second.author_is_owner);
    assert_eq!(second.id, agent_input);
    assert_eq!(second.text, agent_text);
    assert!(
        store
            .begin_work_instruction(route(), generation, &second.id)
            .await?
    );
    store
        .settle_work_instruction(route(), generation, &second.id, WorkInboxOutcome::Inserted)
        .await?;
    assert!(
        store
            .claim_work_instruction(route(), generation)
            .await?
            .is_none()
    );
    let resend = WorkInstructionDraft {
        request_id: "resend-owner-input",
        replaces: Some(&owner_input),
        ..owner_instruction
    };
    let resent_id = store
        .accept_owner_work_instruction(&owner, &resend, fixture.now)
        .await?;
    assert_ne!(resent_id, owner_input);
    assert_eq!(
        store
            .accept_owner_work_instruction(&owner, &resend, fixture.now)
            .await?,
        resent_id
    );
    assert!(matches!(
        store
            .accept_owner_work_instruction(
                &owner,
                &WorkInstructionDraft {
                    request_id: "resend-owner-input-again",
                    ..resend
                },
                fixture.now
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let resent = store
        .claim_work_instruction(route(), generation)
        .await?
        .ok_or("Missing explicit resend")?;
    assert_eq!(resent.id, resent_id);
    assert_eq!(resent.text, owner_text);
    assert!(
        store
            .begin_work_instruction(route(), generation, &resent.id)
            .await?
    );
    store
        .settle_work_instruction(route(), generation, &resent.id, WorkInboxOutcome::Inserted)
        .await?;
    store
        .settle_work_instruction(route(), generation, &resent.id, WorkInboxOutcome::Uncertain)
        .await?;
    let latest_instruction = store
        .work_session_timeline(&owner, &timeline, fixture.now)
        .await?;
    assert_eq!(
        latest_instruction.items[0].instruction_state.as_deref(),
        Some("DELIVERED")
    );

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
    store
        .abandon_work_session_launch(
            route(),
            &next.generation,
            current_source.connection_id,
            WorkSessionTerminal::Failed,
        )
        .await?;
    assert_eq!(
        store.begin_work_session(route(), generation).await?,
        WorkSessionLaunchAdmission::AlreadyAdmitted
    );
    let failed = store
        .accept_work_session_assignment(
            &current_source,
            &main.conversation_id,
            scope(),
            "original-recovery-fixture",
            WorkSessionAssignment {
                title: "Inspect a fixture",
                goal: "Inspect the fixture without changing it",
                handover: None,
                requested_directory: None,
            },
        )
        .await?;
    let original = store
        .reserve_work_session(route())
        .await?
        .ok_or("Missing recoverable session")?;
    assert_eq!(original.id, failed.id);
    assert_eq!(
        store
            .begin_work_session(route(), &original.generation)
            .await?,
        WorkSessionLaunchAdmission::Granted
    );
    store
        .abandon_work_session_launch(
            route(),
            &original.generation,
            current_source.connection_id,
            WorkSessionTerminal::Failed,
        )
        .await?;
    let request = WorkRecoveryDraft {
        task: scope(),
        failed_session: &original.id,
        request_id: "recover-once",
        safe_repeat_reason: "The original worker failed before opening its native thread.",
    };
    let replacement = store.queue_work_session_recovery(route(), &request).await?;
    assert_ne!(replacement, original.id);
    assert_eq!(
        store.queue_work_session_recovery(route(), &request).await?,
        replacement
    );
    let retry = store
        .reserve_work_session(route())
        .await?
        .ok_or("Missing replacement session")?;
    assert_eq!(retry.id, replacement);
    assert_eq!(
        store.begin_work_session(route(), &retry.generation).await?,
        WorkSessionLaunchAdmission::Granted
    );
    store
        .record_work_session_terminal(route(), &retry.generation, WorkSessionTerminal::Failed)
        .await?;
    assert!(matches!(
        store
            .queue_work_session_recovery(
                route(),
                &WorkRecoveryDraft {
                    task: scope(),
                    failed_session: &retry.id,
                    request_id: "recover-twice",
                    safe_repeat_reason: request.safe_repeat_reason,
                }
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let queued = store
        .accept_work_session_assignment(
            &current_source,
            &main.conversation_id,
            scope(),
            "stop-fixture",
            WorkSessionAssignment {
                title: "Queued work",
                goal: "Check output",
                handover: None,
                requested_directory: None,
            },
        )
        .await?;
    assert!(
        store
            .accept_agent_all_work_stop(&owner, agent, "stop-all-fixture", fixture.now)
            .await?
            .is_none()
    );
    let (sessions, total) = store
        .list_owner_work_sessions(&owner, &scope(), None, 40, fixture.now)
        .await?;
    assert_eq!(usize::try_from(total)?, sessions.len());
    let (older, _) = store
        .list_owner_work_sessions(&owner, &scope(), Some(&sessions[0].id), 1, fixture.now)
        .await?;
    assert_eq!(older[0].id, sessions[1].id);
    assert_eq!(
        store
            .owner_work_session(&owner, &scope(), &older[0].id, fixture.now)
            .await?
            .id,
        older[0].id,
    );
    assert!(
        sessions
            .iter()
            .any(|session| session.id == queued.id && session.state == "STOPPED")
    );
    let later = store
        .accept_work_session_assignment(
            &current_source,
            &main.conversation_id,
            scope(),
            "later-independent-fixture",
            WorkSessionAssignment {
                title: "Later work",
                goal: "Check output",
                handover: None,
                requested_directory: None,
            },
        )
        .await?;
    store
        .accept_agent_all_work_stop(&owner, agent, "stop-all-fixture", fixture.now)
        .await?;
    let reserved = store
        .reserve_work_session(route())
        .await?
        .ok_or("Independent work was stopped")?;
    assert_eq!(reserved.id, later.id);
    assert_eq!(
        store
            .begin_work_session(route(), &reserved.generation)
            .await?,
        WorkSessionLaunchAdmission::Granted
    );
    store
        .record_work_session_terminal(
            route(),
            &reserved.generation,
            WorkSessionTerminal::Interrupted,
        )
        .await?;
    assert!(matches!(
        store
            .queue_work_session_recovery(
                route(),
                &WorkRecoveryDraft {
                    task: scope(),
                    failed_session: &reserved.id,
                    request_id: "interrupted-recovery-fixture",
                    safe_repeat_reason: "Completion was not confirmed",
                },
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(
        store
            .list_owner_work_sessions(&owner, &scope(), None, 40, fixture.now)
            .await?
            .0
            .iter()
            .any(|session| session.id == reserved.id && session.state == "INTERRUPTED")
    );
    let resume_draft = WorkInstructionDraft {
        task: scope(),
        session: &reservation.id,
        request_id: "resume-previous-native-thread",
        text: &owner_text,
        replaces: None,
    };
    let pending_resume = store
        .accept_owner_work_instruction(&owner, &resume_draft, fixture.now)
        .await?;
    let reopening = store
        .reserve_work_session(route())
        .await?
        .ok_or("Missing resumable worker")?;
    assert_eq!(reopening.id, reservation.id);
    let (target, _) = reopening.resume.ok_or("Missing retained native thread")?;
    assert_eq!(
        store
            .begin_work_session(route(), &reopening.generation)
            .await?,
        WorkSessionLaunchAdmission::Granted
    );
    store
        .abandon_work_session_launch(
            route(),
            &reopening.generation,
            current_source.connection_id,
            WorkSessionTerminal::Failed,
        )
        .await?;
    let accepted = store
        .reserve_work_session(route())
        .await?
        .ok_or("Unopened attempt displaced the pending resume")?;
    assert_ne!(accepted.generation, reopening.generation);
    assert!(
        accepted.resume.ok_or("Lost the previous native thread")?.0 == target,
        "Reserving after an abandoned launch must retain the original native target"
    );
    assert_eq!(
        store
            .begin_work_session(route(), &accepted.generation)
            .await?,
        WorkSessionLaunchAdmission::Granted
    );
    store
        .observe_work_session_start(route(), &accepted.generation, &thread, &captured)
        .await?;
    assert!(
        store
            .begin_work_instruction(route(), &accepted.generation, &pending_resume)
            .await?
    );
    store
        .record_work_session_terminal(
            route(),
            &accepted.generation,
            WorkSessionTerminal::Interrupted,
        )
        .await?;
    let blocker = store
        .accept_work_session_assignment(
            &current_source,
            &main.conversation_id,
            scope(),
            "reserve-final-capacity-slot",
            WorkSessionAssignment {
                title: "Use the available slot",
                goal: "Keep the resend waiting for capacity",
                handover: None,
                requested_directory: None,
            },
        )
        .await?;
    let occupied = store
        .reserve_work_session(route())
        .await?
        .ok_or("Missing capacity blocker")?;
    assert_eq!(occupied.id, blocker.id);
    store
        .accept_owner_work_instruction(
            &owner,
            &WorkInstructionDraft {
                request_id: "resend-interrupted-work",
                replaces: Some(&pending_resume),
                ..resume_draft
            },
            fixture.now,
        )
        .await?;
    assert!(store.reserve_work_session(route()).await?.is_none());
    let waiting = store
        .owner_work_session(&owner, &scope(), &accepted.id, fixture.now)
        .await?;
    assert_eq!(waiting.state, "QUEUED");
    assert_eq!(waiting.queue_reason.as_deref(), Some("CAPACITY"));
    assert!(waiting.can_stop && waiting.generation.is_none());
    store
        .stop_queued_work_session(&owner, scope(), &accepted.id, fixture.now)
        .await?;
    store
        .request_work_session_stop(
            &owner,
            scope(),
            &occupied.id,
            &occupied.generation,
            fixture.now,
        )
        .await?;
    assert!(store.reserve_work_session(route()).await?.is_none());
    store
        .stop_all_work_sessions(&owner, agent, fixture.now)
        .await?;
    store
        .accept_work_report(
            route(),
            generation,
            &WorkReport {
                event: &EventOccurrenceId::parse("late-result".into())?,
                kind: WorkReportKind::Result,
                body: &report_body,
            },
        )
        .await?;
    Ok(())
}

#[derive(diesel::QueryableByName)]
struct LateReport {
    #[diesel(sql_type = diesel::sql_types::Text)]
    state: String,
}

const LATE_REPORT: &str =
    "SELECT state FROM work_session_inbox WHERE source_event_id='report:late-result'";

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
    runtime.block_on(exercise_sessions(&store, &fixture, None, Some(&path)))?;
    let mut connection = diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?;
    let late: LateReport = diesel::sql_query(LATE_REPORT).get_result(&mut connection)?;
    assert_eq!(late.state, "STOPPED");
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
        runtime.block_on(exercise_sessions(&store, &fixture, Some(&url), None))?;
        let mut connection = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url)?;
        let late: LateReport = diesel::sql_query(LATE_REPORT).get_result(&mut connection)?;
        assert_eq!(late.state, "STOPPED");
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

async fn assert_catalog_lock_order(
    store: &Store,
    route: WorkSessionRoute<'_>,
    url: &str,
) -> Result<(), TestError> {
    use diesel_async::{AsyncConnection, SimpleAsyncConnection};
    use std::time::Duration;

    let mut blocker = AsyncPgConnection::establish(url).await?;
    let mut observer = AsyncPgConnection::establish(url).await?;
    let pid: BackendPid = diesel_async::RunQueryDsl::get_result(
        diesel::sql_query("SELECT pg_backend_pid() AS pid"),
        &mut blocker,
    )
    .await?;
    blocker
        .batch_execute(
            "BEGIN; SELECT t.id FROM teams t JOIN agents a ON a.team_id=t.id
             WHERE a.handle='chat-fixture' FOR NO KEY UPDATE OF t",
        )
        .await?;
    let (catalog, order) = tokio::join!(store.work_sessions_available(route), async {
        let queued = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let wait: LockWait = diesel_async::RunQueryDsl::get_result(
                    diesel::sql_query(
                        "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
                         WHERE $1=ANY(pg_blocking_pids(pid))) AS blocked",
                    )
                    .bind::<diesel::sql_types::Integer, _>(pid.pid),
                    &mut observer,
                )
                .await?;
                if wait.blocked {
                    return Ok::<(), TestError>(());
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        let computer = blocker
            .batch_execute(
                "SELECT c.id FROM computers c JOIN agents a ON a.computer_id=c.id
                 WHERE a.handle='chat-fixture' FOR NO KEY UPDATE OF c NOWAIT",
            )
            .await;
        let release = blocker.batch_execute("ROLLBACK").await;
        queued??;
        computer?;
        release?;
        Ok::<(), TestError>(())
    });
    order?;
    assert!(catalog?);
    Ok(())
}
