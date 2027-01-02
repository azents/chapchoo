use base64::{Engine, engine::general_purpose::URL_SAFE};
use chapchoo_crypto::{BearerSecret, CredentialCipher, ExternalSecret, RootKey, SecretDigest};
use chapchoo_domain::{
    ConversationTarget, ConversationText, DisplaySettings, HarnessSupply, NativeConversationId,
    SnapshotId,
};
use chapchoo_persistence::{
    AcceptConversationInput, AuthenticationAcceptedResult, AuthenticationScope, ComponentKeyDraft,
    ComponentKeyPolicy, ComputerRequest, ConnectionOwner, ConnectionStartupAdmission,
    ConnectorSessionDraft, ConnectorSessionResult, ConnectorSource,
    ConversationForwardingAdmission, ConversationInputAuthority, ConversationInputOutcome,
    ConversationInputPreparation, ConversationInputQueueState, ConversationOperationForwarding,
    ConversationPreparationAdmission, CreateAgentProfile, CreateLocalAgent, DirectoryPolicy,
    LocalAgentSave, QueuedConversationCommand, QueuedSetupContext, RegisterApiKey,
    SQLITE_MIGRATIONS, StandaloneCodexSource, Store, StoreError, WorkspacePreparation,
    prepare_sqlite,
};
use chapchoo_persistence::{
    ConversationInputScope, ConversationModelChoice, ConversationModelObservation,
    ConversationModelSave, ConversationModelTarget, SourceBinding,
};
use diesel::{
    Connection, RunQueryDsl, SqliteConnection,
    connection::SimpleConnection,
    migration::MigrationSource,
    sql_types::{BigInt, Binary},
};
use diesel_migrations::MigrationHarness;
use std::{error::Error, sync::Arc, time::SystemTime};

type TestError = Box<dyn Error + Send + Sync>;

#[derive(diesel::QueryableByName)]
struct Count {
    #[diesel(sql_type = BigInt)]
    total: i64,
}

#[tokio::test]
async fn standalone_reopens_the_same_private_installation() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("standalone.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([23; 32]),
    )?)?);
    prepare_sqlite(&path, &cipher, DisplaySettings::parse("en", "UTC", "en-US"))?;
    let store = Store::connect_sqlite(path.clone(), cipher.clone()).await?;
    let (first, repeated) = tokio::try_join!(
        store.bootstrap_standalone(1_000),
        store.bootstrap_standalone(1_001)
    )?;
    assert_eq!(first.computer_id, repeated.computer_id);
    assert_eq!(first.personal_space_id, repeated.personal_space_id);
    assert_eq!(first.codex_source, StandaloneCodexSource::Managed);
    store
        .set_standalone_codex_source(&first.owner, StandaloneCodexSource::Local)
        .await?;
    drop(store);

    let store = Store::connect_sqlite(path.clone(), cipher).await?;
    let reopened = store.bootstrap_standalone(1_002).await?;
    assert_eq!(first.computer_id, reopened.computer_id);
    assert_eq!(first.personal_space_id, reopened.personal_space_id);
    assert_eq!(reopened.codex_source, StandaloneCodexSource::Local);
    assert!(matches!(
        store
            .set_standalone_codex_source(&first.owner, StandaloneCodexSource::Managed)
            .await,
        Err(StoreError::Unauthenticated)
    ));

    let mut database = SqliteConnection::establish(path.to_str().ok_or("Invalid fixture path")?)?;
    database.batch_execute("PRAGMA foreign_keys=ON")?;
    let count = diesel::sql_query(
        "SELECT count(*) AS total
         FROM users u JOIN computers c ON c.owner_user_id=u.id
         JOIN standalone_installations l ON l.computer_id=c.id
         WHERE u.email_key IS NULL AND u.delivery_email IS NULL
           AND u.password_hash IS NULL AND NOT u.is_admin AND c.kind='LOCAL'",
    )
    .get_result::<Count>(&mut database)?;
    assert_eq!(count.total, 1);
    let auth_count = diesel::sql_query("SELECT count(*) AS total FROM auth_sessions")
        .get_result::<Count>(&mut database)?;
    assert_eq!(auth_count.total, 0);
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
    ] {
        assert_eq!(
            database
                .revert_last_migration(SQLITE_MIGRATIONS)?
                .to_string(),
            expected
        );
    }
    assert_eq!(
        database
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000048"
    );
    assert!(database.revert_last_migration(SQLITE_MIGRATIONS).is_err());
    database.run_pending_migrations(SQLITE_MIGRATIONS)?;

    let synthetic_session = BearerSecret::generate()?.digest();
    diesel::sql_query(
        "INSERT INTO auth_sessions(id,user_id,current_hash,recovery_nonce,recovery_ciphertext,
          created_at,rotated_at,expires_at)
         SELECT X'01900000000070008000000000000042',user_id,?,zeroblob(24),zeroblob(59),0,0,2000
         FROM standalone_installations",
    )
    .bind::<Binary, _>(synthetic_session.as_bytes().as_slice())
    .execute(&mut database)?;
    assert!(matches!(
        store.current_identity(&synthetic_session, 1_003).await,
        Err(StoreError::Unauthenticated)
    ));
    Ok(())
}

#[tokio::test]
async fn standalone_prepares_chat_preview_without_recreating_the_installation()
-> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("standalone.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([24; 32]),
    )?)?);
    prepare_sqlite(&path, &cipher, DisplaySettings::parse("en", "UTC", "en-US"))?;
    let store = Store::connect_sqlite(path.clone(), cipher.clone()).await?;
    let original = store.bootstrap_standalone(1_000).await?;
    store
        .set_standalone_codex_source(&original.owner, StandaloneCodexSource::Local)
        .await?;
    drop(store);

    let mut database = SqliteConnection::establish(path.to_str().ok_or("Invalid fixture path")?)?;
    database.batch_execute("PRAGMA foreign_keys=ON")?;
    assert_eq!(
        database
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000075"
    );
    assert_eq!(
        database
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000074"
    );
    assert_eq!(
        database
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000073"
    );
    assert_eq!(
        database
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000072"
    );
    let applied_connection = SQLITE_MIGRATIONS
        .migrations()?
        .into_iter()
        .find(|migration| migration.name().version().to_string() == "00000000000067")
        .ok_or("Missing applied connection migration")?;
    database.revert_migration(applied_connection.as_ref())?;
    database.batch_execute(
        "UPDATE __diesel_schema_migrations SET version='00000000000067' WHERE version='00000000000068';
         UPDATE __diesel_schema_migrations SET version='00000000000068' WHERE version='00000000000069';
         UPDATE __diesel_schema_migrations SET version='00000000000069' WHERE version='00000000000070';
         UPDATE __diesel_schema_migrations SET version='00000000000070' WHERE version='00000000000071';",
    )?;
    drop(database);

    for _ in 0..2 {
        prepare_sqlite(&path, &cipher, DisplaySettings::parse("en", "UTC", "en-US"))?;
    }
    let reopened = Store::connect_sqlite(path, cipher)
        .await?
        .bootstrap_standalone(1_001)
        .await?;
    assert_eq!(reopened.computer_id, original.computer_id);
    assert_eq!(reopened.personal_space_id, original.personal_space_id);
    assert_eq!(reopened.codex_source, StandaloneCodexSource::Local);
    Ok(())
}

#[tokio::test]
async fn standalone_replays_agent_save_after_interrupted_workspace_preparation()
-> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("standalone.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([24; 32]),
    )?)?);
    prepare_sqlite(&path, &cipher, DisplaySettings::parse("en", "UTC", "en-US"))?;
    let store = Store::connect_sqlite(path.clone(), cipher.clone()).await?;
    let owner = store.bootstrap_standalone(1_000).await?.owner;
    let AuthenticationAcceptedResult::Record { authentication_id } = store
        .register_external_api_key(
            &owner,
            &RegisterApiKey {
                scope: AuthenticationScope::Personal,
                request_id: "fixture-authentication".to_owned(),
                name: "Fixture connection".to_owned(),
                key: ExternalSecret::new(b"fixture-key".to_vec())?,
            },
            1_001,
        )
        .await?
    else {
        return Err("Missing saved model connection".into());
    };
    let images = store.agent_profile_images(&owner, None, 1, 1_001).await?;
    let [image] = images.as_slice() else {
        return Err("Missing Agent profile image".into());
    };
    let mut draft = CreateLocalAgent {
        request_id: "fixture-agent".to_owned(),
        name: "First Agent".to_owned(),
        profile: CreateAgentProfile {
            handle: "first-agent".to_owned(),
            image_id: image.id.clone(),
            palette_key: "butter".to_owned(),
        },
        authentication_id,
    };
    let LocalAgentSave::Prepare(original) =
        store.reserve_local_agent(&owner, &draft, 1_002).await?
    else {
        return Err("Missing workspace intent".into());
    };
    assert_eq!(original.name, "First Agent");
    assert_eq!(original.handle, "first-agent");
    assert!(
        store
            .local_agents(&owner, None, 20, 1_003)
            .await?
            .is_empty()
    );
    assert!(
        store
            .local_creation_receipt(&owner, &draft.request_id)
            .await?
            .is_none()
    );
    store
        .finish_local_workspace(&owner, &original, WorkspacePreparation::Failed)
        .await?;
    drop(store);

    let store = Store::connect_sqlite(path.clone(), cipher).await?;
    let install = store.bootstrap_standalone(1_004).await?;
    let recovered = store
        .pending_local_workspaces(&install.owner, None, 20)
        .await?;
    let [intent] = recovered.as_slice() else {
        return Err("Missing recovered workspace intent".into());
    };
    assert_eq!(intent.agent_id(), original.agent_id());
    assert_eq!(intent.name, original.name);
    assert_eq!(intent.handle, original.handle);
    assert!(
        store
            .local_creation_receipt(&install.owner, &draft.request_id)
            .await?
            .is_none()
    );
    store
        .finish_local_workspace(&install.owner, intent, WorkspacePreparation::Ready)
        .await?;
    store
        .finish_local_workspace(&install.owner, intent, WorkspacePreparation::Failed)
        .await?;
    let LocalAgentSave::Ready(agent) = store
        .reserve_local_agent(&install.owner, &draft, 1_005)
        .await?
    else {
        return Err("Saved request did not return its ready Agent".into());
    };
    assert_eq!(agent.id, original.agent_id());
    assert!(matches!(
        store.local_creation_receipt(&install.owner, &draft.request_id).await?,
        Some(chapchoo_persistence::AgentCreationResult::Present { assigned_agent_id, .. }) if assigned_agent_id == agent.id
    ));
    assert_eq!(agent.computer.id, install.computer_id);
    assert_eq!(
        agent
            .authentication
            .as_ref()
            .map(|entry| entry.authentication_id.as_str()),
        Some(draft.authentication_id.as_str())
    );
    let agents = store.local_agents(&install.owner, None, 20, 1_006).await?;
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].id, agent.id);
    draft.name.push_str(" changed");
    assert!(matches!(
        store
            .reserve_local_agent(&install.owner, &draft, 1_007)
            .await,
        Err(StoreError::Conflict)
    ));
    Ok(())
}

async fn connect(
    store: &Store,
    session: &ConnectorSessionResult,
    control_id: &str,
    now: i64,
) -> Result<(ConnectionOwner, SecretDigest), TestError> {
    let key = store
        .exchange_connector_key(
            &session.id,
            &session.initial_key.digest(),
            &ComponentKeyDraft {
                request_id: "fixture-connector-key".to_owned(),
                token: BearerSecret::generate()?,
            },
            ComponentKeyPolicy::default(),
            now,
        )
        .await?
        .token
        .digest();
    let prepared = store
        .prepare_connector_connection(&session.id, &key, control_id)
        .await?;
    store
        .admit_connector_connection(
            &session.id,
            &key,
            prepared.expected.as_ref(),
            &prepared.owner,
            DirectoryPolicy::default(),
        )
        .await?;
    Ok((prepared.owner, key))
}

#[tokio::test]
async fn standalone_routes_and_retires_each_execution_on_one_computer() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("standalone.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([25; 32]),
    )?)?);
    prepare_sqlite(&path, &cipher, DisplaySettings::parse("en", "UTC", "en-US"))?;
    let store = Store::connect_sqlite(path.clone(), cipher).await?;
    let now: i64 = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_millis()
        .try_into()?;
    let install = store.bootstrap_standalone(now).await?;
    let AuthenticationAcceptedResult::Record { authentication_id } = store
        .register_external_api_key(
            &install.owner,
            &RegisterApiKey {
                scope: AuthenticationScope::Personal,
                request_id: "fixture-authentication".to_owned(),
                name: "Fixture connection".to_owned(),
                key: ExternalSecret::new(b"fixture-key".to_vec())?,
            },
            now,
        )
        .await?
    else {
        return Err("Missing saved model connection".into());
    };
    let images = store
        .agent_profile_images(&install.owner, None, 1, now)
        .await?;
    let [image] = images.as_slice() else {
        return Err("Missing Agent profile image".into());
    };
    let mut agents = Vec::new();
    for handle in ["agent-one", "agent-two"] {
        let LocalAgentSave::Prepare(workspace) = store
            .reserve_local_agent(
                &install.owner,
                &CreateLocalAgent {
                    request_id: handle.to_owned(),
                    name: handle.to_owned(),
                    profile: CreateAgentProfile {
                        handle: handle.to_owned(),
                        image_id: image.id.clone(),
                        palette_key: "butter".to_owned(),
                    },
                    authentication_id: authentication_id.clone(),
                },
                now,
            )
            .await?
        else {
            return Err("Missing workspace intent".into());
        };
        store
            .finish_local_workspace(&install.owner, &workspace, WorkspacePreparation::Ready)
            .await?;
        agents.push(workspace.agent_id());
    }
    let [first_agent, second_agent] = agents.as_slice() else {
        return Err("Missing Agent pair".into());
    };
    let start = ConnectorSessionDraft {
        request_id: "fixture-execution".to_owned(),
        initial_key: BearerSecret::generate()?,
    };
    let other_start = ConnectorSessionDraft {
        request_id: "fixture-execution".to_owned(),
        initial_key: BearerSecret::generate()?,
    };
    let (first, second) = tokio::try_join!(
        store.reserve_local_execution(&install.owner, first_agent, &start, now),
        store.reserve_local_execution(&install.owner, second_agent, &other_start, now),
    )?;
    assert_ne!(first.id, second.id);
    assert_ne!(first.execution_id, second.execution_id);
    assert!(
        store
            .reserve_workspace_execution(
                &install.owner,
                first_agent,
                &start,
                now,
                Some(&second.execution_id)
            )
            .await
            .is_err()
    );
    let resumed = store
        .reserve_workspace_execution(
            &install.owner,
            first_agent,
            &start,
            now,
            Some(&first.execution_id),
        )
        .await?;
    assert_eq!(resumed.id, first.id);
    let mut database = SqliteConnection::establish(path.to_str().ok_or("Invalid fixture path")?)?;
    database.batch_execute(
        "UPDATE local_agent_executions
         SET boot_identity='previous-boot-fixture', boot_signature=zeroblob(32)",
    )?;
    for version in [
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
    ] {
        assert_eq!(
            database
                .revert_last_migration(SQLITE_MIGRATIONS)?
                .to_string(),
            version
        );
    }
    assert_eq!(
        database
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000057"
    );
    assert_eq!(
        database
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000056"
    );
    assert_eq!(
        database
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000055"
    );
    assert_eq!(
        database
            .revert_last_migration(SQLITE_MIGRATIONS)?
            .to_string(),
        "00000000000054"
    );
    // Epoch 2 must reject downgrade before any assignment or execution is lost.
    assert!(database.revert_last_migration(SQLITE_MIGRATIONS).is_err());
    database.run_pending_migrations(SQLITE_MIGRATIONS)?;
    drop(database);
    let control = store
        .register_control("http://127.0.0.1:1", DirectoryPolicy::default())
        .await?;
    let ((first_owner, first_key), (second_owner, second_key)) = tokio::try_join!(
        connect(&store, &first, &control.id, now),
        connect(&store, &second, &control.id, now),
    )?;
    let first_route = store
        .resolve_local_connector_route(first_agent)
        .await?
        .ok_or("Missing route A")?;
    let second_route = store
        .resolve_local_connector_route(second_agent)
        .await?
        .ok_or("Missing route B")?;
    assert_eq!(
        first_route.component.connection_id,
        first_owner.connection_id
    );
    assert_eq!(
        second_route.component.connection_id,
        second_owner.connection_id
    );
    let startup_targets = store.connection_startup_targets(None, 10).await?;
    assert_eq!(startup_targets.len(), 2);
    assert!(startup_targets.iter().any(|target| {
        target.execution_id == first.execution_id
            && target.local_agent_id.as_ref() == Some(first_agent)
    }));
    assert!(
        store
            .admit_scoped_connection_startup(
                &install.computer_id,
                &second_route,
                Some(&first.execution_id)
            )
            .await?
            .is_empty()
    );
    let input = store
        .admit_local_conversation_input(
            &install.owner,
            &AcceptConversationInput {
                agent_id: second_agent.clone(),
                conversation_id: None,
                request_id: "initial-local-input".to_owned(),
                target: ConversationTarget::NotStarted,
                text: ConversationText::parse("Hello".to_owned())?,
            },
            now,
        )
        .await?
        .into_receipt();
    let source_a = ConnectorSource {
        session_id: &first.id,
        control_id: &first_owner.control_id,
        connection_id: &first_owner.connection_id,
        credential: &first_key,
    };
    let source_b = ConnectorSource {
        session_id: &second.id,
        control_id: &second_owner.control_id,
        connection_id: &second_owner.connection_id,
        credential: &second_key,
    };
    let scope = || chapchoo_persistence::ComputerRequest {
        computer_id: &install.computer_id,
        request_id: "standalone-installation",
    };
    store
        .verify_local_connector_command(&source_a, scope(), &first.execution_id, first_agent)
        .await?;
    store
        .verify_local_connector_command(&source_b, scope(), &second.execution_id, second_agent)
        .await?;
    assert!(
        store
            .verify_local_connector_command(&source_a, scope(), &second.execution_id, second_agent)
            .await
            .is_err()
    );
    assert!(
        store
            .verify_local_connector_command(&source_a, scope(), &first.execution_id, second_agent)
            .await
            .is_err()
    );
    assert!(
        store
            .verify_local_connector_command(
                &source_a,
                chapchoo_persistence::ComputerRequest {
                    request_id: "stale",
                    ..scope()
                },
                &first.execution_id,
                first_agent,
            )
            .await
            .is_err()
    );
    assert!(
        store
            .connector_current_conversation(&source_a)
            .await?
            .is_none()
    );
    assert!(
        store
            .connector_conversation(&source_a, &input.conversation_id)
            .await
            .is_err()
    );
    assert!(
        store
            .connector_current_conversation(&source_b)
            .await?
            .is_some()
    );
    let starts = store
        .admit_scoped_connection_startup(
            &install.computer_id,
            &second_route,
            Some(&second.execution_id),
        )
        .await?;
    let [
        ConnectionStartupAdmission::Dispatch {
            agent_id,
            operation_id,
            ..
        },
    ] = starts.as_slice()
    else {
        return Err("Missing Agent B startup dispatch".into());
    };
    assert_eq!(agent_id, second_agent);
    assert!(
        store
            .connection_startup_may_dispatch(&install.computer_id, &second_route, operation_id)
            .await?
    );
    assert!(
        store
            .connector_current_conversation(&source_a)
            .await?
            .is_none()
    );
    let setup = ConversationInputPreparation {
        agent_id: second_agent,
        conversation_id: &input.conversation_id,
        operation_id,
    };
    let applied = store
        .begin_execution_authentication(&source_b, &setup, None, None)
        .await?;
    assert_eq!(applied.execution_id, second.execution_id);
    assert_eq!(
        store
            .execution_authentication_material(&source_b, &setup, None)
            .await?
            .secret
            .expose(),
        b"fixture-key"
    );
    assert!(matches!(
        store
            .execution_authentication_material(&source_a, &setup, None)
            .await,
        Err(StoreError::Unauthenticated)
    ));
    let candidates = store.waiting_conversation_inputs(None, &input.id).await?;
    let [candidate] = candidates.as_slice() else {
        return Err("Missing queued local input".into());
    };
    let claimed = store
        .claim_conversation_input(candidate, DirectoryPolicy::default())
        .await?
        .ok_or("Local input was not admitted to its ready execution")?;
    assert_eq!(claimed.agent_id, *second_agent);
    assert_eq!(claimed.receipt.id, input.id);
    let mut authority = ConversationInputAuthority {
        agent_id: second_agent.clone(),
        conversation_id: input.conversation_id.clone(),
        input_id: input.id.clone(),
        claim_id: claimed.claim_id,
    };
    let queued_agent = store.queued_conversation_agent(&authority).await?;
    assert_eq!(queued_agent.id, *second_agent);
    let dispatched = QueuedConversationCommand::Setup {
        draft: ConversationInputPreparation {
            agent_id: second_agent,
            conversation_id: &input.conversation_id,
            operation_id: &input.id,
        },
        supply: &HarnessSupply::Managed,
        context: QueuedSetupContext::Initial {
            allow_fresh: true,
            require_retained_source: false,
        },
    };
    assert!(matches!(
        store
            .verify_queued_local_connector_delivery(
                &authority,
                ComputerRequest {
                    computer_id: &install.computer_id,
                    request_id: &queued_agent.computer.current_request_id
                },
                &second.execution_id,
                &dispatched,
                &second_route,
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let mut database = SqliteConnection::establish(path.to_str().ok_or("Invalid fixture path")?)?;
    database.batch_execute("UPDATE conversation_inputs SET consumer_expires_at=1")?;
    store.sweep_expirations(0).await?;
    let reclaimed = store
        .claim_conversation_input(candidate, DirectoryPolicy::default())
        .await?
        .ok_or("Expired pre-dispatch local work was not queued again")?;
    assert_ne!(reclaimed.claim_id, authority.claim_id);
    authority.claim_id = reclaimed.claim_id;
    assert_eq!(
        store.queued_conversation_agent(&authority).await?.id,
        *second_agent
    );
    database.batch_execute(
        "INSERT INTO conversation_input_preparation(operation_id,execution_id,supply_kind,preparation_state,fresh_native_allowed)
         SELECT i.id,b.execution_id,'MANAGED','POSSIBLE',TRUE FROM conversation_inputs i
         JOIN conversations c ON c.id=i.conversation_id JOIN local_agent_executions b ON b.agent_id=c.agent_id;
         UPDATE conversation_inputs SET consumer_expires_at=1;",
    )?;
    store.sweep_expirations(0).await?;
    assert_eq!(
        store
            .conversation_input_queue_state(&input.conversation_id, &input.id)
            .await?,
        ConversationInputQueueState::Error
    );
    let snapshot = SnapshotId::parse("fixture-local-model-snapshot".into())?;
    let native = NativeConversationId::parse("fixture-local-model-native".into())?;
    store
        .bind_conversation_source(
            &source_b,
            &SourceBinding {
                conversation_id: input.conversation_id.clone(),
                expected_previous: None,
                snapshot: snapshot.clone(),
                native_session: native.clone(),
            },
        )
        .await?;
    store
        .complete_conversation_source(&source_b, &input.conversation_id, &snapshot, None)
        .await?;
    verify_local_voice_lease(
        &store,
        &install.owner,
        &second_route,
        second_agent,
        &input.conversation_id,
        &second.execution_id,
    )
    .await?;
    let material = store
        .execution_authentication_material(&source_b, &setup, None)
        .await?;
    let target = ConversationModelTarget {
        conversation_id: input.conversation_id.clone(),
        snapshot: snapshot.clone(),
        native_session: native,
        launch_operation_id: applied.operation_id,
    };
    let choice = ConversationModelChoice {
        id: "fixture-local-model".into(),
        label: "Fixture model".into(),
        capabilities: None,
    };
    store
        .observe_conversation_model(
            &source_b,
            &ConversationModelObservation {
                target: target.clone(),
                order: 0,
                current: None,
                options: Some(vec![choice.clone()]),
                api_key_source: Some(*material.source.as_bytes()),
                permission_modes: Vec::new(),
            },
        )
        .await?;
    database.batch_execute(
        "INSERT INTO conversation_input_delivery(operation_id,execution_id,source_snapshot,native_session_id,delivery_state)
         SELECT i.id,b.execution_id,c.source_snapshot,c.native_session_id,'POSSIBLE' FROM conversation_inputs i
         JOIN conversations c ON c.id=i.conversation_id JOIN local_agent_executions b ON b.agent_id=c.agent_id;",
    )?;
    assert!(matches!(
        store
            .reserve_workspace_execution(
                &install.owner,
                second_agent,
                &other_start,
                now,
                Some(&second.execution_id)
            )
            .await,
        Err(StoreError::InvalidTransition)
    ));
    let save = ConversationModelSave {
        target,
        request_id: "fixture-local-model-save".into(),
        expected_request_id: None,
        model_id: Some(choice.id.clone()),
        tuning: Default::default(),
    };
    assert!(matches!(
        store
            .save_conversation_model(&install.owner, second_agent, &save, now)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    database.batch_execute("UPDATE conversation_input_delivery SET delivery_state='FAILED'")?;
    let recovered = store
        .reserve_workspace_execution(
            &install.owner,
            second_agent,
            &other_start,
            now,
            Some(&second.execution_id),
        )
        .await?;
    assert_eq!(recovered.execution_id, second.execution_id);
    let saved = store
        .save_conversation_model(&install.owner, second_agent, &save, now)
        .await?;
    assert_eq!(saved.model.ok_or("Missing saved model")?.id, choice.id);

    let target = ConversationTarget::Snapshot(snapshot);
    let input_scope = ConversationInputScope {
        agent_id: second_agent,
        conversation_id: &input.conversation_id,
        target: &target,
    };
    store
        .delete_local_failed_conversation_input(
            &install.owner,
            &input_scope,
            &input.request_id,
            &input.id,
            now,
        )
        .await?;
    let replacement = AcceptConversationInput {
        agent_id: second_agent.clone(),
        conversation_id: Some(input.conversation_id.clone()),
        request_id: "replacement-local-input".into(),
        text: ConversationText::parse("Replacement input".into())?,
        target: target.clone(),
    };
    assert!(matches!(
        store
            .admit_local_conversation_input(
                &install.owner,
                &AcceptConversationInput {
                    request_id: input.request_id.clone(),
                    ..replacement.clone()
                },
                now,
            )
            .await,
        Err(StoreError::Conflict)
    ));
    let replacement_input = store
        .admit_local_conversation_input(&install.owner, &replacement, now)
        .await?
        .into_receipt();
    database.batch_execute("UPDATE conversation_inputs SET queue_state='ERROR'")?;
    assert_ne!(replacement_input.id, input.id);
    assert!(matches!(
        store
            .delete_local_failed_conversation_input(
                &install.owner,
                &input_scope,
                &replacement_input.request_id,
                &input.id,
                now
            )
            .await,
        Err(StoreError::Conflict)
    ));
    assert_eq!(
        store
            .local_conversation_input_id(
                &install.owner,
                second_agent,
                &input.conversation_id,
                &replacement_input.request_id,
                now
            )
            .await?
            .as_deref(),
        Some(replacement_input.id.as_str())
    );
    assert!(
        store
            .resolve_connector_route(&install.computer_id)
            .await?
            .is_none()
    );
    // Schedule the first local input before the connection-startup worker.
    let input = store
        .admit_local_conversation_input(
            &install.owner,
            &AcceptConversationInput {
                agent_id: first_agent.clone(),
                conversation_id: None,
                request_id: "input-before-startup".into(),
                target: ConversationTarget::NotStarted,
                text: ConversationText::parse("Hello".into())?,
            },
            now,
        )
        .await?
        .into_receipt();
    let conversation_id = input.conversation_id.clone();
    let candidates = store.waiting_conversation_inputs(None, &input.id).await?;
    let [candidate] = candidates.as_slice() else {
        return Err("Missing first Agent's queued input".into());
    };
    let claimed = store
        .claim_conversation_input(candidate, DirectoryPolicy::default())
        .await?
        .ok_or("Could not claim first Agent's input")?;
    let authority = ConversationInputAuthority {
        agent_id: first_agent.clone(),
        conversation_id: conversation_id.clone(),
        input_id: input.id.clone(),
        claim_id: claimed.claim_id,
    };
    let draft = ConversationInputPreparation {
        agent_id: first_agent,
        conversation_id: &conversation_id,
        operation_id: &input.id,
    };
    assert!(matches!(
        store
            .queued_begin_conversation_input_preparation(&authority, &first_route, &draft)
            .await?,
        ConversationPreparationAdmission::Granted { .. }
    ));
    let original = store
        .project_instructions_for_startup(&first_route, first_agent, &conversation_id)
        .await?;
    let tools = br#"{"tools":[]}"#;
    store
        .seal_queued_project_instructions(&authority, &first_route, &draft, &original, tools)
        .await?;
    let snapshot = SnapshotId::parse("local-prompt-source".into())?;
    let native_session = NativeConversationId::parse("local-prompt-native".into())?;
    store
        .bind_conversation_source(
            &source_a,
            &SourceBinding {
                conversation_id: conversation_id.clone(),
                expected_previous: None,
                snapshot: snapshot.clone(),
                native_session: native_session.clone(),
            },
        )
        .await?;
    store
        .complete_conversation_source(&source_a, &conversation_id, &snapshot, None)
        .await?;
    let target = chapchoo_persistence::ConversationDeliveryTarget {
        snapshot,
        native_session,
    };
    let ready = chapchoo_persistence::ConversationPreparationOutcome::SessionReady(target.clone());
    store
        .report_conversation_input_preparation(
            &source_a,
            &draft,
            &ready,
            Some(source_a.connection_id),
            false,
        )
        .await?;
    let forwarding = ConversationOperationForwarding {
        agent_id: first_agent,
        conversation_id: &conversation_id,
        operation_id: &input.id,
        target: &target,
    };
    assert!(matches!(
        store
            .queued_begin_conversation_input_forwarding(&authority, &first_route, &forwarding)
            .await?,
        ConversationForwardingAdmission::Granted(_)
    ));
    store
        .complete_conversation_input_forwarding(
            &source_a,
            &forwarding,
            &ConversationInputOutcome::Inserted {
                native_message_id: "first-native-input".into(),
            },
        )
        .await?;
    let applied = store
        .latest_system_prompt(&install.owner, first_agent, now)
        .await?
        .ok_or("Missing applied prompt after input consumption")?;
    assert_eq!(applied.operation_id, input.id);
    assert_eq!(applied.applied_target.as_ref(), Some(&target));

    let startups = store
        .admit_connection_startup(&install.computer_id, &first_route)
        .await?;
    assert_eq!(
        store
            .latest_system_prompt(&install.owner, first_agent, now)
            .await?
            .as_ref(),
        Some(&applied),
        "Connection reconciliation must not erase the completed local input's applied prompt"
    );
    assert!(matches!(
        startups.as_slice(),
        [ConnectionStartupAdmission::Settled { .. }]
    ));
    assert!(
        store
            .admit_project_refresh(
                &first_route,
                first_agent,
                &conversation_id,
                &original,
                tools,
                now,
            )
            .await?
            .is_none()
    );

    let reconnected = store
        .prepare_connector_connection(&first.id, &first_key, &control.id)
        .await?;
    store
        .admit_connector_connection(
            &first.id,
            &first_key,
            reconnected.expected.as_ref(),
            &reconnected.owner,
            DirectoryPolicy::default(),
        )
        .await?;
    let first_route = store
        .resolve_local_connector_route(first_agent)
        .await?
        .ok_or("Missing reconnected first Agent route")?;
    assert_ne!(first_route.component.connection_id, source_a.connection_id);
    let source_a = ConnectorSource {
        connection_id: &reconnected.owner.connection_id,
        ..source_a
    };
    let Some(ConnectionStartupAdmission::Dispatch {
        operation_id: reprepare,
        ..
    }) = store
        .admit_connection_startup(&install.computer_id, &first_route)
        .await?
        .pop()
    else {
        return Err("Old connection evidence must not settle the new connection".into());
    };
    assert!(
        store
            .latest_system_prompt(&install.owner, first_agent, now)
            .await?
            .is_none(),
        "A genuine new preparation invalidates the superseded evidence"
    );
    let draft = ConversationInputPreparation {
        operation_id: &reprepare,
        ..draft
    };
    store
        .seal_startup_project_instructions(&first_route, &draft, &original, tools, now)
        .await?;
    store
        .complete_conversation_input_preparation(&source_a, &draft, &ready)
        .await?;

    // A local Computer has no cloud power intent. Its own live Agent
    // execution must still apply saved changes without an incoming message.
    for text in ["first", "latest"] {
        store
            .save_system_prompt(&install.owner, first_agent, text, now)
            .await?;
    }
    let latest = store
        .project_instructions_for_startup(&first_route, first_agent, &conversation_id)
        .await?;
    assert_eq!(latest.sources[0].text, "latest");
    let Some(ConnectionStartupAdmission::Dispatch {
        operation_id: refresh,
        execution_id,
        ..
    }) = store
        .admit_project_refresh(
            &first_route,
            first_agent,
            &conversation_id,
            &latest,
            tools,
            now,
        )
        .await?
    else {
        return Err("Live local execution did not refresh".into());
    };
    assert_eq!(execution_id, first.execution_id);
    assert!(
        store
            .connection_startup_may_dispatch(&install.computer_id, &first_route, &refresh)
            .await?
    );
    store
        .complete_conversation_input_preparation(
            &source_a,
            &ConversationInputPreparation {
                operation_id: &refresh,
                ..draft
            },
            &ready,
        )
        .await?;
    assert!(
        store
            .admit_project_refresh(
                &first_route,
                first_agent,
                &conversation_id,
                &latest,
                tools,
                now
            )
            .await?
            .is_none()
    );
    let mixed = ConnectorSource {
        session_id: &first.id,
        control_id: &second_owner.control_id,
        connection_id: &second_owner.connection_id,
        credential: &first_key,
    };
    assert!(store.verify_connector_connection(&mixed).await.is_err());
    assert!(
        !store
            .release_local_execution(&install.owner, second_agent, &first.execution_id, now,)
            .await?
    );
    assert!(
        store
            .release_local_execution(&install.owner, first_agent, &first.execution_id, now,)
            .await?
    );
    let first_source = ConnectorSource {
        session_id: &first.id,
        control_id: &first_owner.control_id,
        connection_id: &first_owner.connection_id,
        credential: &first_key,
    };
    assert!(
        store
            .verify_connector_connection(&first_source)
            .await
            .is_err()
    );
    let second_source = ConnectorSource {
        session_id: &second.id,
        control_id: &second_owner.control_id,
        connection_id: &second_owner.connection_id,
        credential: &second_key,
    };
    assert_eq!(
        store
            .verify_connector_connection(&second_source)
            .await?
            .local_agent_id
            .as_deref(),
        Some(second_agent.as_str()),
    );
    let replacement = store
        .reserve_local_execution(
            &install.owner,
            first_agent,
            &ConnectorSessionDraft {
                request_id: "fixture-replacement".to_owned(),
                initial_key: BearerSecret::generate()?,
            },
            now,
        )
        .await?;
    assert_ne!(replacement.execution_id, first.execution_id);
    Ok(())
}

async fn verify_local_voice_lease(
    store: &Store,
    owner: &chapchoo_persistence::LocalOwner,
    route: &chapchoo_persistence::ResolvedRoute,
    agent: &str,
    conversation: &str,
    execution: &str,
) -> Result<(), TestError> {
    use chapchoo_persistence::{VoiceCallAction, VoiceCallOutcome, VoiceCallScope};
    let scope = |tab_id| VoiceCallScope {
        agent_id: agent,
        conversation_id: conversation,
        tab_id,
    };
    let policy = DirectoryPolicy::default();
    let VoiceCallOutcome::Admitted { call, .. } = store
        .voice_call(
            owner.into(),
            scope("calling-device"),
            VoiceCallAction::Start {
                attempt: "local-voice",
                route,
            },
            policy,
        )
        .await?
    else {
        return Err("Local voice lease was not admitted".into());
    };
    let inspect = || VoiceCallAction::Inspect { call: &call, route };
    assert!(
        store
            .voice_call(owner.into(), scope("other-device"), inspect(), policy)
            .await
            .is_err()
    );
    assert!(matches!(
        store.voice_call(owner.into(), scope("calling-device"), inspect(), policy).await?,
        VoiceCallOutcome::Inspected { execution_id, .. } if execution_id == execution
    ));
    let _ = store
        .voice_call(
            owner.into(),
            scope("calling-device"),
            VoiceCallAction::End { call: &call },
            policy,
        )
        .await?;
    assert_eq!(
        store
            .voice_call(
                owner.into(),
                scope("calling-device"),
                VoiceCallAction::ObserveRetirement { call: &call },
                policy
            )
            .await?,
        VoiceCallOutcome::Retired
    );
    Ok(())
}
