use super::*;
use chapchoo_persistence::{AgentTaskCommand, AgentTaskContent, AgentTaskMutation, AgentTaskState};

fn content(title: &str) -> AgentTaskContent {
    AgentTaskContent {
        title: title.into(),
        instruction: "Keep the remaining packing list current.".into(),
        working_document: Some("- [ ] Passport".into()),
        handover: Some("The owner has packed the charger.".into()),
        change_summary: Some("The charger was removed from the list.".into()),
        due_at_ms: None,
        observation_until_ms: None,
    }
}

async fn exercise(store: &Store, fixture: &Fixture) -> Result<(), TestError> {
    let owner = fixture.owner.digest();
    let other = fixture.other.digest();
    let agent = &fixture.agent.id;
    let now = fixture.now;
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
        first_at_ms: now - 1_000,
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
    let completed = store
        .apply_agent_task_command(
            &owner,
            agent,
            "complete-occurrences",
            AgentTaskCommand::Change {
                task_id: task.task_id.clone(),
                expected_revision: task.revision,
                mutation: AgentTaskMutation::Complete,
            },
            now,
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
