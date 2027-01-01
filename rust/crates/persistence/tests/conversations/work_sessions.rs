use super::*;
use chapchoo_persistence::{
    AgentTaskCommand, AgentTaskContent, DEFAULT_WORK_SESSION_LIMIT, TaskOwnerScope,
    WorkSessionAssignment,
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
