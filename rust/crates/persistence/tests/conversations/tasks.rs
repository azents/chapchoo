use super::*;
use chapchoo_persistence::{AgentTaskCommand, AgentTaskContent, AgentTaskMutation, AgentTaskState};

fn content(title: &str) -> AgentTaskContent {
    AgentTaskContent {
        title: title.into(),
        summary: None,
        instruction: "Keep the remaining packing list current.".into(),
        working_document: Some("- [ ] Passport".into()),
        handover: Some("The owner has packed the charger.".into()),
        change_summary: Some("The charger was removed from the list.".into()),
        due_at_ms: None,
        observation_until_ms: None,
        review_enabled: false,
    }
}

async fn exercise(store: &Store, fixture: &Fixture) -> Result<(), TestError> {
    let owner = fixture.owner.digest();
    let other = fixture.other.digest();
    let agent = &fixture.agent.id;
    let now = fixture.now;
    let mut invalid = content("Invalid due time");
    invalid.due_at_ms = Some(i64::MAX);
    assert!(matches!(
        store
            .apply_agent_task_command(
                &owner,
                agent,
                "invalid-task-time",
                AgentTaskCommand::Create(invalid),
                now,
            )
            .await,
        Err(StoreError::InvalidInput)
    ));
    let first = store.apply_agent_task_command(
        &owner,
        agent,
        "create-trip",
        AgentTaskCommand::Create(content("Trip")),
        now,
    );
    let replay = store.apply_agent_task_command(
        &owner,
        agent,
        "create-trip",
        AgentTaskCommand::Create(content("Trip")),
        now,
    );
    let (first, replay) = tokio::try_join!(first, replay)?;
    assert_eq!(first.task_id, replay.task_id);
    assert_eq!(first.revision, 1);
    assert_eq!(replay.revision, 1);
    assert!(matches!(
        store
            .apply_agent_task_command(
                &owner,
                agent,
                "create-trip",
                AgentTaskCommand::Create(content("Different trip")),
                now
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let second = store
        .apply_agent_task_command(
            &owner,
            agent,
            "create-grocery",
            AgentTaskCommand::Create(content("Groceries")),
            now,
        )
        .await?;
    let page = store.agent_tasks(&owner, agent, None, 1, now).await?;
    assert_eq!(page.tasks.len(), 1);
    assert_eq!(page.open_count, Some(2));
    assert_eq!(page.completed_count, Some(0));
    let cursor = page.next_cursor.as_deref().ok_or("Expected another page")?;
    let next = store
        .agent_tasks(&owner, agent, Some(cursor), 1, now)
        .await?;
    assert_eq!(next.tasks.len(), 1);
    assert_ne!(page.tasks[0].id, next.tasks[0].id);
    assert!(next.next_cursor.is_none());
    assert!(matches!(
        store.agent_task(&other, agent, &first.task_id, now).await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        store
            .agent_task(&other, &fixture.other_agent, &first.task_id, now)
            .await,
        Err(StoreError::NotFound)
    ));

    let change = |expected_revision, mutation| AgentTaskCommand::Change {
        task_id: first.task_id.clone(),
        expected_revision,
        mutation,
    };
    let updated = store
        .apply_agent_task_command(
            &owner,
            agent,
            "update-trip",
            change(
                1,
                AgentTaskMutation::ReplaceContent(content("Updated trip")),
            ),
            now,
        )
        .await?;
    assert_eq!(updated.revision, 2);
    assert!(matches!(
        store
            .apply_agent_task_command(
                &owner,
                agent,
                "late-update",
                change(1, AgentTaskMutation::ReplaceContent(content("Stale trip"))),
                now
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let paused = store
        .apply_agent_task_command(
            &owner,
            agent,
            "pause-trip",
            change(2, AgentTaskMutation::Pause { resume_at_ms: None }),
            now,
        )
        .await?;
    let task = store.agent_task(&owner, agent, &first.task_id, now).await?;
    assert_eq!(
        task.summary.state,
        AgentTaskState::Paused { resume_at_ms: None }
    );
    assert_eq!(task.content.title, "Updated trip");
    assert_eq!(
        task.content.working_document.as_deref(),
        Some("- [ ] Passport")
    );

    assert!(matches!(
        store
            .apply_agent_task_command(
                &other,
                agent,
                "delete-trip",
                change(paused.revision, AgentTaskMutation::ConfirmDelete),
                now
            )
            .await,
        Err(StoreError::NotFound)
    ));
    for _ in 0..2 {
        let deleted = store
            .apply_agent_task_command(
                &owner,
                agent,
                "delete-trip",
                change(paused.revision, AgentTaskMutation::ConfirmDelete),
                now,
            )
            .await?;
        assert!(deleted.deleted);
        assert_eq!(deleted.revision, 4);
    }
    assert!(matches!(
        store.agent_task(&owner, agent, &first.task_id, now).await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        store
            .apply_agent_task_command(
                &owner,
                agent,
                "post-delete-update",
                change(
                    3,
                    AgentTaskMutation::ReplaceContent(content("Do not restore"))
                ),
                now
            )
            .await,
        Err(StoreError::NotFound)
    ));
    assert_eq!(
        store
            .agent_task(&owner, agent, &second.task_id, now)
            .await?
            .content
            .title,
        "Groceries"
    );
    assert!(
        store
            .current_conversation(&owner, agent, now)
            .await?
            .is_none()
    );
    Ok(())
}

async fn exercise_occurrences(store: &Store, fixture: &Fixture) -> Result<(), TestError> {
    use chapchoo_domain::{LocalTimeResolution, TaskRecurrence};
    use chapchoo_persistence::{
        AgentTaskScheduleDefinition, AgentTaskSchedulePurpose, ConversationMessageWindow,
        CurrentMessagePageRequest,
    };

    let owner = fixture.owner.digest();
    let agent = &fixture.agent.id;
    let now = fixture.now;
    let task = store
        .apply_agent_task_command(
            &owner,
            agent,
            "trip-reminders",
            AgentTaskCommand::Create(content("Trip reminders")),
            now,
        )
        .await?;
    let definition = AgentTaskScheduleDefinition {
        title: None,
        first_at_ms: now - 1_000,
        before_task_due_ms: None,
        time_zone: "Asia/Seoul".into(),
        recurrence: TaskRecurrence::Once,
        resolution: LocalTimeResolution::RequireUnambiguous,
        end_at_ms: None,
        purpose: AgentTaskSchedulePurpose::FixedReminder {
            message: "Remember your passport.".into(),
        },
    };
    let schedule = store
        .create_agent_task_schedule(&owner, agent, &task.task_id, "passport", &definition, now)
        .await?;
    let replay = store
        .create_agent_task_schedule(&owner, agent, &task.task_id, "passport", &definition, now)
        .await?;
    assert_eq!(schedule, replay);
    let second = store
        .create_agent_task_schedule(
            &owner,
            agent,
            &task.task_id,
            "other-reminder",
            &definition,
            now,
        )
        .await?;
    assert_ne!(schedule, second);
    let due = store.due_agent_task_schedules(10).await?;
    assert!(due.contains(&schedule) && due.contains(&second));

    let (first, concurrent) = tokio::try_join!(
        store.admit_agent_task_occurrence(&schedule, now - 2_000),
        store.admit_agent_task_occurrence(&schedule, now - 2_000),
    )?;
    assert!(first.is_none() || concurrent.is_none());
    let accepted = first.or(concurrent).ok_or("Expected one admission")?;
    assert_eq!(accepted.due_at_ms, definition.first_at_ms);
    let other = store
        .admit_agent_task_occurrence(&second, now - 2_000)
        .await?
        .ok_or("Other schedule remains eligible")?;
    assert!(
        store
            .admit_agent_task_occurrence(&schedule, now - 2_000)
            .await?
            .is_none()
    );
    assert!(
        store
            .ready_agent_task_reminders(10)
            .await?
            .contains(&accepted.id)
    );

    let (receipt, replay) = tokio::try_join!(
        store.publish_agent_task_reminder(&accepted.id),
        store.publish_agent_task_reminder(&accepted.id),
    )?;
    let receipt = receipt.ok_or("Expected a Chat receipt")?;
    assert_eq!(replay.as_deref(), Some(receipt.as_str()));
    let page = store
        .current_message_page(
            &owner,
            CurrentMessagePageRequest {
                agent_id: agent,
                team_id: Some(&fixture.team_id),
                expected_conversation_id: None,
                exact_conversation_id: None,
                cached_head: None,
                window: ConversationMessageWindow::Latest,
                limit: 10,
            },
            now,
        )
        .await?;
    assert_eq!(page.region.messages.len(), 1);
    assert_eq!(page.region.messages[0].receipt.id, receipt);
    let conversation = store
        .current_conversation(&owner, agent, now)
        .await?
        .ok_or("Reminder should create the working conversation")?;
    let key = fixture.connector.digest();
    let source = fixture.source(&key);
    let authority = || chapchoo_persistence::AgentTaskAuthority::WorkingAgent {
        source: &source,
        conversation_id: &conversation.id,
    };
    let created = store
        .apply_agent_task_command_as(
            authority(),
            agent,
            "agent-created-task",
            AgentTaskCommand::Create(content("Delegated task")),
        )
        .await?;
    assert_eq!(
        store
            .agent_task(&owner, agent, &created.task_id, now)
            .await?
            .summary
            .title,
        "Delegated task"
    );
    assert!(matches!(
        store
            .agent_tasks_as(authority(), &fixture.other_agent, None, 1)
            .await,
        Err(StoreError::NotFound)
    ));
    assert!(matches!(
        store
            .apply_agent_task_command_as(
                authority(),
                agent,
                "agent-delete-request",
                AgentTaskCommand::Change {
                    task_id: created.task_id,
                    expected_revision: created.revision,
                    mutation: AgentTaskMutation::ConfirmDelete,
                },
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let paused = store
        .apply_agent_task_command_as(
            authority(),
            agent,
            "pause-occurrences",
            AgentTaskCommand::Change {
                task_id: task.task_id.clone(),
                expected_revision: task.revision,
                mutation: AgentTaskMutation::Pause { resume_at_ms: None },
            },
        )
        .await?;
    let completed = store
        .apply_agent_task_command_as(
            authority(),
            agent,
            "complete-occurrences",
            AgentTaskCommand::Change {
                task_id: task.task_id.clone(),
                expected_revision: paused.revision,
                mutation: AgentTaskMutation::Complete,
            },
        )
        .await?;
    store
        .apply_agent_task_command(
            &owner,
            agent,
            "reopen-occurrences",
            AgentTaskCommand::Change {
                task_id: task.task_id.clone(),
                expected_revision: completed.revision,
                mutation: AgentTaskMutation::Reopen,
            },
            now,
        )
        .await?;
    assert!(
        store
            .publish_agent_task_reminder(&other.id)
            .await?
            .is_none()
    );
    assert!(
        !store
            .ready_agent_task_reminders(10)
            .await?
            .contains(&other.id)
    );
    let mut trip = content("Departure");
    trip.due_at_ms = Some(now + 60_000);
    let deadline = store
        .apply_agent_task_command(
            &owner,
            agent,
            "create-departure",
            AgentTaskCommand::Create(trip.clone()),
            now,
        )
        .await?;
    let relative = AgentTaskScheduleDefinition {
        title: None,
        first_at_ms: now + 50_000,
        before_task_due_ms: Some(10_000),
        time_zone: "Asia/Seoul".into(),
        recurrence: TaskRecurrence::Once,
        resolution: LocalTimeResolution::RequireUnambiguous,
        end_at_ms: None,
        purpose: AgentTaskSchedulePurpose::AgentAction {
            instruction: "Check the departure airport.".into(),
            report: chapchoo_persistence::TaskReportPolicy::EveryOccurrence,
        },
    };
    let checkpoint = store
        .create_agent_task_schedule(
            &owner,
            agent,
            &deadline.task_id,
            "departure-check",
            &relative,
            now,
        )
        .await?;
    assert!(
        !store
            .due_agent_task_schedules(50)
            .await?
            .contains(&checkpoint)
    );
    trip.due_at_ms = Some(now + 9_000);
    let updated = store
        .apply_agent_task_command(
            &owner,
            agent,
            "change-departure",
            AgentTaskCommand::Change {
                task_id: deadline.task_id.clone(),
                expected_revision: deadline.revision,
                mutation: AgentTaskMutation::ReplaceContent(trip.clone()),
            },
            now,
        )
        .await?;
    assert_eq!(
        store
            .create_agent_task_schedule(
                &owner,
                agent,
                &deadline.task_id,
                "departure-check",
                &relative,
                now,
            )
            .await?,
        checkpoint
    );
    let occurrence = store
        .admit_agent_task_occurrence(&checkpoint, now - 2_000)
        .await?
        .ok_or("Expected the moved checkpoint")?;
    assert_eq!(occurrence.due_at_ms, now - 1_000);
    trip.due_at_ms = Some(now + 8_000);
    let retimed = store
        .apply_agent_task_command(
            &owner,
            agent,
            "change-departure-after-admission",
            AgentTaskCommand::Change {
                task_id: deadline.task_id.clone(),
                expected_revision: updated.revision,
                mutation: AgentTaskMutation::ReplaceContent(trip),
            },
            now,
        )
        .await?;
    assert!(
        !store
            .due_agent_task_schedules(50)
            .await?
            .contains(&checkpoint)
    );
    store
        .apply_agent_task_command(
            &owner,
            agent,
            "complete-departure-check",
            AgentTaskCommand::Change {
                task_id: deadline.task_id,
                expected_revision: retimed.revision,
                mutation: AgentTaskMutation::Complete,
            },
            now,
        )
        .await?;
    Ok(())
}

async fn exercise_execution(
    store: &Store,
    f: &Fixture,
    mut fixture_sql: impl FnMut(&str) -> Result<(), TestError>,
) -> Result<(), TestError> {
    use chapchoo_domain::{
        AGENT_TASK_INSERTION_PREFIX, HarnessSupply, LaunchCapture, LocalTimeResolution,
        TaskRecurrence,
    };
    use chapchoo_persistence::{
        AgentTaskScheduleDefinition, AgentTaskSchedulePurpose, ConversationDeliveryTarget,
        ConversationForeground, ConversationInputPreparation, ConversationMessageScope,
        ConversationNativeObservation, ConversationNormalEnding, ConversationOperationForwarding,
        TaskDispatchScope, TaskExecutionAction, TaskExecutionState, TaskOwnerScope,
        TaskReportPolicy, TaskResultBatch, TaskResultDisposition, TaskResultInput,
        TaskResultOutcome, TaskResultReport, TaskReviewDecision,
    };

    let owner = f.owner.digest();
    let credential = f.connector.digest();
    let source = f.source(&credential);
    let existing = store
        .current_conversation(&owner, &f.agent.id, f.now)
        .await?
        .ok_or("Expected a working conversation")?;
    let initial = store
        .accept_conversation_input(
            &owner,
            &AcceptConversationInput {
                agent_id: f.agent.id.clone(),
                conversation_id: Some(existing.id),
                request_id: "task-fixture-start".into(),
                target: ConversationTarget::NotStarted,
                text: ConversationText::parse("Start the working chat".into())?,
            },
            f.now,
        )
        .await?;
    let id = initial.conversation_id.as_str();
    let snapshot = snapshot("task-fixture-source")?;
    let native = NativeConversationId::parse("task-fixture-native".into())?;
    let target = ConversationDeliveryTarget {
        snapshot: snapshot.clone(),
        native_session: native.clone(),
    };
    store
        .bind_conversation_source(
            &source,
            &SourceBinding {
                conversation_id: id.into(),
                expected_previous: None,
                snapshot: snapshot.clone(),
                native_session: native.clone(),
            },
        )
        .await?;
    store
        .complete_conversation_source(&source, id, &snapshot, None)
        .await?;
    let route = store
        .resolve_connector_route(&f.agent.computer.id)
        .await?
        .ok_or("Missing Connector route")?;
    let setup = ConversationInputPreparation {
        agent_id: &f.agent.id,
        conversation_id: id,
        operation_id: &initial.id,
    };
    store
        .begin_conversation_input_preparation(
            &owner,
            &route,
            &setup,
            f.now,
            &f.claim(store, id, &initial.id).await?,
        )
        .await?;
    let applied = store
        .begin_execution_authentication(
            &source,
            &setup,
            None,
            Some(&LaunchCapture {
                snapshot: snapshot.clone(),
                through: None,
            }),
        )
        .await?;
    instructions_fixture::apply(
        store,
        f,
        &owner,
        &route,
        &source,
        &ConversationOperationForwarding {
            agent_id: &f.agent.id,
            conversation_id: id,
            operation_id: &initial.id,
            target: &target,
        },
        f.now,
    )
    .await?;
    let foreground = position(1, "task-fixture-running")?;
    store
        .ingest_conversation_pair(
            &source,
            id,
            &CapturedEventPair {
                snapshot: snapshot.clone(),
                position: foreground.clone(),
                raw: b"native foreground".to_vec(),
                normalized: b"state".to_vec(),
            },
        )
        .await?;
    let work = "task-fixture-run";
    store
        .observe_conversation_native(
            &source,
            id,
            &ConversationNativeObservation {
                target: target.clone(),
                position: foreground,
                foreground: ConversationForeground::Running,
                work_id: Some(work.into()),
                preparation: None,
                authentication_id: None,
                applied_supply: Some(HarnessSupply::Managed),
                chat_progress: None,
            },
            None,
        )
        .await?;

    let mut definition = content("Check the shipment");
    definition.review_enabled = true;
    let task = store
        .apply_agent_task_command(
            &owner,
            &f.agent.id,
            "shipment",
            AgentTaskCommand::Create(definition),
            f.now,
        )
        .await?;
    let owner_scope = TaskOwnerScope {
        agent_id: &f.agent.id,
        task_id: &task.task_id,
    };
    let scope = TaskDispatchScope {
        conversation_id: id,
        launch_operation_id: &applied.operation_id,
        target: &target,
    };
    fixture_sql("UPDATE agent_task_review_clocks SET anchor_at=anchor_at-21600000")?;
    let review = store
        .begin_agent_task_review(&source, &scope)
        .await?
        .ok_or("Expected review")?;
    assert!(
        review
            .tasks
            .iter()
            .any(|candidate| candidate.task_id == task.task_id)
    );
    assert!(
        store
            .begin_agent_task_review(&source, &scope)
            .await?
            .is_none()
    );
    let decisions: Vec<_> = review
        .tasks
        .iter()
        .map(|candidate| TaskReviewDecision {
            task_id: candidate.task_id.clone(),
            select: false,
            reason: "The owner is handling the shipment.".into(),
            revisit_at_ms: None,
        })
        .collect();
    store
        .settle_agent_task_review(&source, &scope, &review.id, Some(&decisions))
        .await?;
    assert!(
        store
            .begin_agent_task_review(&source, &scope)
            .await?
            .is_none()
    );

    let definition = AgentTaskScheduleDefinition {
        title: None,
        first_at_ms: f.now - 1_000,
        before_task_due_ms: None,
        time_zone: "UTC".into(),
        recurrence: TaskRecurrence::Once,
        resolution: LocalTimeResolution::RequireUnambiguous,
        end_at_ms: None,
        purpose: AgentTaskSchedulePurpose::AgentAction {
            instruction: "Check the shipment status.".into(),
            report: TaskReportPolicy::EveryOccurrence,
        },
    };
    let schedule = store
        .create_agent_task_schedule(
            &owner,
            &f.agent.id,
            &task.task_id,
            "shipment-schedule",
            &definition,
            f.now,
        )
        .await?;
    let run = store
        .admit_agent_task_occurrence(&schedule, f.now - 2_000)
        .await?
        .ok_or("Expected a scheduled execution")?
        .id;
    let (first, second) = tokio::try_join!(
        store.begin_agent_task_dispatch(&source, &scope),
        store.begin_agent_task_dispatch(&source, &scope),
    )?;
    assert!(first.is_none() || second.is_none());
    let grant = first.or(second).ok_or("Expected a dispatch")?;
    assert_eq!(grant.expected_work.as_deref(), Some(work));
    assert_eq!(grant.runs.len(), 1);
    assert_eq!(grant.runs[0].run_id, run);
    store
        .check_agent_task_dispatch(&source, &scope, &grant.operation_id)
        .await?;
    let message_scope = ConversationMessageScope {
        agent_id: &f.agent.id,
        conversation_id: id,
    };
    let result = TaskResultInput {
        run_id: run,
        outcome: TaskResultOutcome::Succeeded,
        evidence: "The tracking page shows delivery.".into(),
        checked: true,
        edit: Some(chapchoo_persistence::TaskResultEdit {
            expected_revision: grant.runs[0].task_revision,
            summary: Some("Delivered to the front desk.".into()),
            working_document: None,
            handover: None,
        }),
        report: TaskResultReport::Prompt {
            message: "The shipment was delivered.".into(),
        },
    };
    assert!(matches!(
        store
            .submit_agent_task_results(
                &source,
                &message_scope,
                &grant.operation_id,
                std::slice::from_ref(&result)
            )
            .await?,
        TaskResultBatch::PendingInsertion
    ));

    for (ordinal, turn) in [(2, "older-turn"), (3, work)] {
        store.ingest_conversation_pair(&source, id, &CapturedEventPair {
            snapshot: snapshot.clone(),
            position: position(ordinal, &format!("task-insertion-{ordinal}"))?,
            raw: serde_json::to_vec(&serde_json::json!({
                "method": "item/started", "params": {
                    "threadId": native.as_str(), "turnId": turn,
                    "item": { "type": "userMessage", "id": format!("task-item-{ordinal}"),
                        "clientId": format!("{AGENT_TASK_INSERTION_PREFIX}{}", grant.operation_id) }
                }
            }))?,
            normalized: b"[]".to_vec(),
        }).await?;
        let receipt = store
            .submit_agent_task_results(
                &source,
                &message_scope,
                &grant.operation_id,
                std::slice::from_ref(&result),
            )
            .await?;
        match (turn == work, receipt) {
            (false, TaskResultBatch::PendingInsertion) => {}
            (true, TaskResultBatch::Recorded(receipts)) => {
                assert!(matches!(
                    receipts[0].disposition,
                    TaskResultDisposition::Recorded
                ));
                assert!(receipts[0].message_id.is_none());
            }
            _ => return Err("Only the assigned native turn may acknowledge insertion".into()),
        }
        assert!(
            store
                .begin_agent_task_dispatch(&source, &scope)
                .await?
                .is_none()
        );
    }
    store.publish_due_agent_task_reports().await?;
    let TaskResultBatch::Recorded(receipts) = store
        .submit_agent_task_results(
            &source,
            &message_scope,
            &grant.operation_id,
            std::slice::from_ref(&result),
        )
        .await?
    else {
        return Err("Expected a result receipt".into());
    };
    let message = receipts[0]
        .message_id
        .as_deref()
        .ok_or("Expected a Chat receipt")?;
    store.publish_due_agent_task_reports().await?;
    let TaskResultBatch::Recorded(receipts) = store
        .submit_agent_task_results(
            &source,
            &message_scope,
            &grant.operation_id,
            std::slice::from_ref(&result),
        )
        .await?
    else {
        return Err("Expected replay".into());
    };
    assert_eq!(receipts[0].message_id.as_deref(), Some(message));
    let saved = store
        .agent_task(&owner, &f.agent.id, owner_scope.task_id, now()?)
        .await?;
    assert_eq!(
        saved.summary.summary.as_deref(),
        Some("Delivered to the front desk.")
    );
    assert_eq!(saved.summary.revision, grant.runs[0].task_revision + 1);
    let conflicting = TaskResultInput {
        evidence: "Different evidence".into(),
        ..result
    };
    let TaskResultBatch::Recorded(receipts) = store
        .submit_agent_task_results(&source, &message_scope, &grant.operation_id, &[conflicting])
        .await?
    else {
        return Err("Expected a conflict receipt".into());
    };
    assert!(matches!(
        receipts[0].disposition,
        TaskResultDisposition::Conflict
    ));

    let stopped = store
        .control_agent_task_execution(
            &owner,
            &owner_scope,
            "second-shipment",
            TaskExecutionAction::RunOnce {
                revision: saved.summary.revision,
            },
            f.now,
        )
        .await?;
    let stale = store
        .begin_agent_task_dispatch(&source, &scope)
        .await?
        .ok_or("Expected a second dispatch")?;
    store
        .control_agent_task_execution(
            &owner,
            &owner_scope,
            "stop-shipment",
            TaskExecutionAction::Stop { run_id: &stopped },
            f.now,
        )
        .await?;
    assert!(matches!(
        store
            .check_agent_task_dispatch(&source, &scope, &stale.operation_id)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    store
        .decline_agent_task_dispatch(&source, &scope, &stale.operation_id, false)
        .await?;
    let activity = store
        .agent_task_activity(&owner, &owner_scope, None, 10, f.now)
        .await?;
    assert_eq!(activity.executions.len(), 2);
    assert!(
        activity
            .executions
            .iter()
            .any(|run| run.id == stopped && matches!(run.state, TaskExecutionState::Cancelled))
    );
    assert!(
        activity
            .executions
            .iter()
            .any(|run| run.report_message_id.as_deref() == Some(message)
                && matches!(run.state, TaskExecutionState::Succeeded))
    );
    let expired = store
        .control_agent_task_execution(
            &owner,
            &owner_scope,
            "expired-shipment",
            TaskExecutionAction::RunOnce {
                revision: saved.summary.revision,
            },
            f.now,
        )
        .await?;
    fixture_sql(
        "UPDATE agent_task_runs SET connection_wait_ms=259200000 WHERE cause_key='expired-shipment'",
    )?;
    store.maintain_agent_task_connections().await?;
    assert!(
        store
            .begin_agent_task_dispatch(&source, &scope)
            .await?
            .is_none()
    );
    let activity = store
        .agent_task_activity(&owner, &owner_scope, None, 10, f.now)
        .await?;
    assert!(activity.executions.iter().any(|run| {
        run.id == expired
            && matches!(run.state, TaskExecutionState::Failed)
            && run
                .evidence
                .as_deref()
                .is_some_and(|text| text.contains("72-hour"))
    }));
    let retried = store
        .control_agent_task_execution(
            &owner,
            &owner_scope,
            "follow-up-shipment",
            TaskExecutionAction::RunOnce {
                revision: saved.summary.revision,
            },
            f.now,
        )
        .await?;
    for attempt in 1..=4 {
        let base = i64::from(attempt) * 3 + 1;
        let work = format!("follow-up-work-{attempt}");
        let foreground = position(base, &format!("follow-up-foreground-{attempt}"))?;
        store
            .ingest_conversation_pair(
                &source,
                id,
                &CapturedEventPair {
                    snapshot: snapshot.clone(),
                    position: foreground.clone(),
                    raw: b"running".to_vec(),
                    normalized: b"[]".to_vec(),
                },
            )
            .await?;
        store
            .observe_conversation_native(
                &source,
                id,
                &ConversationNativeObservation {
                    target: target.clone(),
                    position: foreground,
                    foreground: ConversationForeground::Running,
                    work_id: Some(work.clone()),
                    preparation: None,
                    authentication_id: None,
                    applied_supply: Some(HarnessSupply::Managed),
                    chat_progress: None,
                },
                None,
            )
            .await?;
        let grant = store
            .begin_agent_task_dispatch(&source, &scope)
            .await?
            .ok_or("Expected the next unresolved execution")?;
        assert_eq!(grant.runs[0].run_id, retried);
        assert_eq!(grant.runs[0].attempt, attempt);
        store.ingest_conversation_pair(&source, id, &CapturedEventPair {
            snapshot: snapshot.clone(), position: position(base + 1, &format!("follow-up-insertion-{attempt}"))?,
            raw: serde_json::to_vec(&serde_json::json!({
                "method": "item/started", "params": {
                    "threadId": native.as_str(), "turnId": work,
                    "item": { "type": "userMessage", "id": format!("follow-up-item-{attempt}"),
                        "clientId": format!("{AGENT_TASK_INSERTION_PREFIX}{}", grant.operation_id) }
                }
            }))?, normalized: b"[]".to_vec(),
        }).await?;
        let ending = ConversationNormalEnding {
            target: target.clone(),
            position: position(base + 2, &format!("follow-up-ending-{attempt}"))?,
            work_id: work.clone(),
            launch_operation_id: applied.operation_id.clone(),
        };
        store.ingest_conversation_pair(&source, id, &CapturedEventPair {
            snapshot: snapshot.clone(), position: ending.position.clone(),
            raw: serde_json::to_vec(&serde_json::json!({
                "method": "turn/completed", "params": {
                    "threadId": native.as_str(), "turn": { "id": work, "status": "completed" }
                }
            }))?, normalized: b"[]".to_vec(),
        }).await?;
        store
            .admit_conversation_continuation(&source, id, &ending)
            .await?;
    }
    assert!(
        store
            .begin_agent_task_dispatch(&source, &scope)
            .await?
            .is_none()
    );
    let activity = store
        .agent_task_activity(&owner, &owner_scope, None, 10, f.now)
        .await?;
    assert!(activity.executions.iter().any(|run| {
        run.id == retried
            && matches!(run.state, TaskExecutionState::Failed)
            && run
                .evidence
                .as_deref()
                .is_some_and(|text| text.contains("three times"))
    }));

    assert!(activity.last_checked_at.is_some());
    assert!(activity.review.is_some_and(|review| matches!(
        review.outcome,
        chapchoo_persistence::TaskReviewOutcome::Wait
    )));
    let scheduled = f.now - 60_000;
    let recurring = AgentTaskScheduleDefinition {
        title: Some("Verify the delivery address".into()),
        first_at_ms: scheduled,
        before_task_due_ms: None,
        time_zone: "UTC".into(),
        recurrence: TaskRecurrence::ElapsedSeconds(120),
        resolution: LocalTimeResolution::RequireUnambiguous,
        end_at_ms: None,
        purpose: AgentTaskSchedulePurpose::FixedReminder {
            message: "Check the delivery address.".into(),
        },
    };
    let series = store
        .create_agent_task_schedule(
            &owner,
            &f.agent.id,
            &task.task_id,
            "weekly-delivery",
            &recurring,
            f.now,
        )
        .await?;
    let moved = chapchoo_persistence::OccurrenceMove {
        task_id: &task.task_id,
        schedule_id: &series,
        request_id: "move-delivery",
        task_revision: saved.summary.revision,
        original_at_ms: scheduled,
        moved_at_ms: f.now + 30_000,
    };
    let task_authority = chapchoo_persistence::AgentTaskAuthority::WorkingAgent {
        source: &source,
        conversation_id: id,
    };
    store
        .move_agent_task_occurrence(task_authority, &f.agent.id, &moved)
        .await?;
    store
        .move_agent_task_occurrence(task_authority, &f.agent.id, &moved)
        .await?;
    let upcoming = store
        .agent_task_activity(&owner, &owner_scope, None, 10, f.now)
        .await?;
    assert!(upcoming.schedules.iter().any(|tracked| tracked.id == series
        && tracked.next_at == Some(moved.moved_at_ms)
        && tracked.definition.title.as_deref() == Some("Verify the delivery address")));
    let owned_tasks = store
        .agent_tasks(&owner, &f.agent.id, None, 100, f.now)
        .await?;
    let owner_row = owned_tasks
        .tasks
        .iter()
        .find(|row| row.id == task.task_id)
        .ok_or("Expected the task in the owner list")?;
    assert_eq!(
        owner_row.next_at_ms,
        upcoming
            .schedules
            .iter()
            .filter_map(|schedule| schedule.next_at)
            .min()
    );
    assert!(
        store
            .admit_agent_task_occurrence(&series, f.now - 120_000)
            .await?
            .is_none()
    );
    fixture_sql(
        "UPDATE agent_task_occurrence_moves SET moved_at=original_at+1000 WHERE request_id='move-delivery'",
    )?;
    let occurrence = store
        .admit_agent_task_occurrence(&series, f.now - 120_000)
        .await?
        .ok_or("Expected the explicitly moved occurrence")?;
    assert_eq!(occurrence.due_at_ms, scheduled + 1000);
    let refreshed = store
        .agent_task_activity(&owner, &owner_scope, None, 10, f.now)
        .await?;
    assert!(
        refreshed
            .schedules
            .iter()
            .any(|tracked| tracked.id == series && tracked.next_at == Some(scheduled + 120_000))
    );

    let mut replacement = content("Temporary item");
    replacement.review_enabled = true;
    let temporary = store
        .apply_agent_task_command(
            &owner,
            &f.agent.id,
            "temporary-review",
            AgentTaskCommand::Create(replacement),
            f.now,
        )
        .await?;
    let temp_scope = TaskOwnerScope {
        agent_id: &f.agent.id,
        task_id: &temporary.task_id,
    };
    let current = store
        .agent_task(&owner, &f.agent.id, &task.task_id, f.now)
        .await?;
    let remaining = store
        .control_agent_task_execution(
            &owner,
            &owner_scope,
            "mixed-grant-kept",
            TaskExecutionAction::RunOnce {
                revision: current.summary.revision,
            },
            f.now,
        )
        .await?;
    store
        .control_agent_task_execution(
            &owner,
            &temp_scope,
            "mixed-grant-deleted",
            TaskExecutionAction::RunOnce {
                revision: temporary.revision,
            },
            f.now,
        )
        .await?;
    let mixed = store
        .begin_agent_task_dispatch(&source, &scope)
        .await?
        .ok_or("Expected a mixed dispatch grant")?;
    assert_eq!(mixed.runs.len(), 2);
    store
        .apply_agent_task_command(
            &owner,
            &f.agent.id,
            "delete-granted-item",
            AgentTaskCommand::Change {
                task_id: temporary.task_id,
                expected_revision: temporary.revision,
                mutation: AgentTaskMutation::ConfirmDelete,
            },
            f.now,
        )
        .await?;
    assert!(matches!(
        store
            .check_agent_task_dispatch(&source, &scope, &mixed.operation_id)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    store
        .decline_agent_task_dispatch(&source, &scope, &mixed.operation_id, false)
        .await?;
    let retained = store
        .begin_agent_task_dispatch(&source, &scope)
        .await?
        .ok_or("Expected the remaining run to be eligible")?;
    assert_eq!(retained.runs.len(), 1);
    assert_eq!(retained.runs[0].run_id, remaining);

    let complete = || AgentTaskCommand::Change {
        task_id: task.task_id.clone(),
        expected_revision: current.summary.revision,
        mutation: AgentTaskMutation::Complete,
    };
    for _ in 0..2 {
        let receipt = store
            .apply_agent_task_command_as(task_authority, &f.agent.id, "finish-series", complete())
            .await?;
        assert_eq!(receipt.revision, current.summary.revision + 1);
    }
    let finished = store
        .agent_task_activity(&owner, &owner_scope, None, 20, f.now)
        .await?;
    assert!(
        finished
            .schedules
            .iter()
            .all(|s| s.next_at.is_none() && s.pending_at.is_none())
    );
    assert!(
        finished
            .executions
            .iter()
            .any(|r| r.id == remaining && matches!(r.state, TaskExecutionState::Cancelled))
    );
    assert!(matches!(
        store
            .check_agent_task_dispatch(&source, &scope, &retained.operation_id)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    Ok(())
}

#[test]
fn sqlite_agent_task_storage() -> Result<(), TestError> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("task.sqlite");
    let cipher = cipher()?;
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let runtime = tokio::runtime::Runtime::new()?;
    let store = runtime.block_on(Store::connect_sqlite(path.clone(), cipher))?;
    let fixture = runtime.block_on(fixture(&store))?;
    runtime.block_on(exercise(&store, &fixture))?;
    runtime.block_on(exercise_occurrences(&store, &fixture))?;
    let mut connection = diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?;
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000075"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000074"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000073"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000072"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000071"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000070"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000069"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000068"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000067"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000066"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000065"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000064"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000063"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000062"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000061"
    );
    assert!(connection.revert_last_migration(SQLITE_MIGRATIONS).is_err());
    connection.run_pending_migrations(SQLITE_MIGRATIONS)?;
    runtime.block_on(exercise_execution(&store, &fixture, |sql| {
        connection.batch_execute(sql).map_err(Into::into)
    }))?;
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000075"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000074"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000073"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000072"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000071"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000070"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000069"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000068"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000067"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000066"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000065"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000064"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000063"
    );
    assert_eq!(
        connection
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000062"
    );
    assert!(connection.revert_last_migration(SQLITE_MIGRATIONS).is_err());
    Ok(())
}

#[test]
fn postgres_agent_task_storage() -> Result<(), TestError> {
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
    let schema = format!("agent_task_{suffix}");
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
        runtime.block_on(exercise(&store, &fixture))?;
        runtime.block_on(exercise_occurrences(&store, &fixture))?;
        let mut connection = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url)?;
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000075"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000074"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000073"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000072"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000071"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000070"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000069"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000068"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000067"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000066"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000065"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000064"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000063"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000062"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000061"
        );
        assert!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)
                .is_err()
        );
        connection.run_pending_migrations(POSTGRES_MIGRATIONS)?;
        runtime.block_on(exercise_execution(&store, &fixture, |sql| {
            tokio::task::block_in_place(|| connection.batch_execute(sql).map_err(Into::into))
        }))?;
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000075"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000074"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000073"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000072"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000071"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000070"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000069"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000068"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000067"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000066"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000065"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000064"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000063"
        );
        assert_eq!(
            connection
                .revert_last_migration(POSTGRES_MIGRATIONS)?
                .to_string(),
            "00000000000062"
        );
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
