use super::*;
use chapchoo_crypto::{ExternalSecret, RootKey};
use chapchoo_persistence::{
    AgentSummary, AuthenticationAcceptedResult, AuthenticationScope, ConversationMessageRead,
    ConversationMessageRole, ConversationMessageScope, ConversationMessageWindow,
    CreateAgentProfile, CreateLocalAgent, LocalAgentSave, RegisterApiKey, ResolvedRoute,
};

type TestResult<T = ()> = Result<T, chapchoo::AppError>;

async fn installation(root: &Path) -> DesktopResult<Installation> {
    Installation::open_with_key(root.to_owned(), |_| {
        RootKey::parse(format!("{}=", "A".repeat(43))).map_err(|_| DesktopError::Keychain)
    })
    .await
}

async fn draft(host: &Host, handle: &str) -> TestResult<CreateLocalAgent> {
    let AuthenticationAcceptedResult::Record { authentication_id } = host
        .device
        .register_key(
            &host.owner,
            &RegisterApiKey {
                scope: AuthenticationScope::Personal,
                request_id: request_id()?,
                name: handle.to_owned(),
                key: ExternalSecret::new(format!("synthetic-connection-{handle}").into_bytes())?,
            },
            now()?,
        )
        .await?
    else {
        return Err("Missing authentication receipt".into());
    };
    let image = host
        .store
        .agent_profile_images(&host.owner, None, 1, now()?)
        .await?
        .pop()
        .ok_or("Missing catalogue image")?;
    Ok(CreateLocalAgent {
        request_id: request_id()?,
        name: handle.into(),
        profile: CreateAgentProfile {
            handle: handle.into(),
            image_id: image.id,
            palette_key: "butter".into(),
        },
        authentication_id,
    })
}

async fn agent(host: &Host, handle: &str) -> TestResult<AgentSummary> {
    let draft = draft(host, handle).await?;
    let LocalAgentSave::Prepare(intent) = host
        .store
        .reserve_local_agent(&host.owner, &draft, now()?)
        .await?
    else {
        return Err("Missing workspace intent".into());
    };
    prepare_workspace(host.root.clone(), &host.store, &host.owner, &intent).await?;
    let LocalAgentSave::Ready(agent) = host
        .store
        .reserve_local_agent(&host.owner, &draft, now()?)
        .await?
    else {
        return Err("Missing saved Agent".into());
    };
    Ok(*agent)
}

async fn wait_route(host: &Host, agent: &str) -> TestResult<ResolvedRoute> {
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            if let Some(route) = host.computers.resolve_local_connector_route(agent).await? {
                return Ok(route);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await?
}

async fn wait_reply(
    host: &Host,
    agent: &AgentSummary,
    conversation: &str,
    request_id: &str,
    timeout: Duration,
) -> TestResult<String> {
    tokio::time::timeout(timeout, async {
        let scope = ConversationMessageScope {
            agent_id: &agent.id,
            conversation_id: conversation,
        };
        loop {
            if host
                .input
                .input(
                    &host.owner,
                    &agent.id,
                    conversation,
                    request_id,
                    chapchoo_service::AcceptanceTime::System,
                )
                .await?
                .is_some_and(|input| input.failed)
            {
                return Err(
                    format!("Fixture input for {} could not be delivered", agent.handle).into(),
                );
            }
            let messages = host
                .store
                .conversation_messages(
                    &host.owner,
                    &scope,
                    ConversationMessageWindow::Latest,
                    25,
                    now()?,
                )
                .await?;
            if let Some(message) = messages
                .messages
                .iter()
                .find(|value| value.receipt.role == ConversationMessageRole::Agent)
            {
                let chunk = host
                    .store
                    .conversation_message_chunk(
                        &host.owner,
                        &ConversationMessageRead {
                            scope,
                            message_id: &message.receipt.id,
                            offset: 0,
                            length: 4096,
                        },
                        now()?,
                    )
                    .await?;
                return Ok(String::from_utf8(chunk.bytes)?);
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    })
    .await?
}

#[tokio::test]
async fn recovers_an_unavailable_host_without_reopening_the_installation() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("app-data");
    let state = super::super::DesktopState {
        path: root.clone(),
        installation: tokio::sync::OnceCell::new_with(Some(installation(&root).await?)),
        runtime: Arc::default(),
        changed: Arc::default(),
        closing: CancellationToken::new(),
    };
    let previous = state.host().await?;
    let saved = agent(&previous, "recover-local").await?;
    previous.admission.store(false, Ordering::Release);

    let (next, concurrent) = tokio::try_join!(state.host(), state.host())?;
    assert!(Arc::ptr_eq(&next, &concurrent));
    assert_ne!(*next.control_id.borrow(), *previous.control_id.borrow());
    assert!(matches!(
        installation(&root).await,
        Err(DesktopError::AlreadyOpen)
    ));
    let agents = next
        .store
        .local_agents(&next.owner, None, 50, now()?)
        .await?;
    assert_eq!(
        agents.iter().map(|agent| &agent.id).collect::<Vec<_>>(),
        vec![&saved.id]
    );
    next.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn expired_registration_reconnects_without_restarting_execution() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("app-data");
    let host = Host::open_installation(installation(&root).await?).await?;
    let agent = agent(&host, "busy-mac").await?;
    host.ensure_execution(&agent.id).await?;
    let old = wait_route(&host, &agent.id).await?;
    let execution = host
        .store
        .local_execution_id(&host.owner, &agent.id)
        .await?
        .ok_or("No execution")?;
    let old_id = old.component.control_id;
    let policy = host.computers.policy().directory;
    assert!(
        host.store
            .replace_expired_local_control(&host.owner, &old_id, policy)
            .await
            .is_err()
    );

    // Age only the isolated registration. No test delay, user event or
    // explicit reconnect is needed to make SQLite reject its next renewal.
    tokio::task::spawn_blocking(move || -> TestResult {
        use diesel::{Connection, RunQueryDsl, SqliteConnection, connection::SimpleConnection};
        let mut db = SqliteConnection::establish(
            root.join("chapchoo.sqlite3")
                .to_str()
                .ok_or("Invalid test path")?,
        )?;
        // Match the Store's busy timeout on this separate fixture connection.
        db.batch_execute("PRAGMA busy_timeout=5000")?;
        let changed = diesel::sql_query(
            "UPDATE control_instances SET renewed_at=1,expires_at=2 WHERE draining=FALSE",
        )
        .execute(&mut db)?;
        assert_eq!(changed, 1);
        Ok(())
    })
    .await??;
    let mut registration = host.control_id.clone();
    tokio::time::timeout(
        Duration::from_secs(25),
        registration.wait_for(|id| id != &old_id),
    )
    .await??;
    let route = wait_route(&host, &agent.id).await?;
    assert_ne!(old.component.connection_id, route.component.connection_id);
    assert_eq!(route.component.control_id, *registration.borrow());
    assert!(host.computers.renew_control(&old_id).await.is_err());
    assert!(
        host.store
            .replace_expired_local_control(&host.owner, &old_id, policy)
            .await
            .is_err()
    );
    assert_eq!(
        host.store
            .local_execution_id(&host.owner, &agent.id)
            .await?,
        Some(execution)
    );
    assert!(host.has_execution(&agent.id).await);
    assert!(!host.unavailable.is_cancelled());
    host.shutdown().await;
    assert!(
        host.computers
            .renew_control(&route.component.control_id)
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn control_loss_reopens_only_active_connectors_without_a_client_request() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("app-data");
    let state = Arc::new(super::super::DesktopState {
        path: root.clone(),
        installation: tokio::sync::OnceCell::new_with(Some(installation(&root).await?)),
        runtime: Arc::default(),
        changed: Arc::default(),
        closing: CancellationToken::new(),
    });
    let previous = state.host().await?;
    let first = agent(&previous, "open-a").await?;
    let second = agent(&previous, "open-b").await?;
    let unopened = agent(&previous, "unopened").await?;
    previous.ensure_execution(&first.id).await?;
    previous.ensure_execution(&second.id).await?;
    let old = wait_route(&previous, &first.id).await?;
    wait_route(&previous, &second.id).await?;
    let supervisor = {
        let state = state.clone();
        tokio::spawn(async move { state.supervise(|_| {}).await })
    };
    let previous_id = previous.control_id.borrow().clone();
    previous.computers.drain_control(&previous_id).await?;
    tokio::time::timeout(Duration::from_secs(25), previous.unavailable.cancelled()).await?;
    let route = wait_route(&previous, &first.id).await?;
    assert_ne!(old.component.connection_id, route.component.connection_id);
    wait_route(&previous, &second.id).await?;
    let next = state.host().await?;
    assert_ne!(*previous.control_id.borrow(), *next.control_id.borrow());
    assert!(!next.has_execution(&unopened.id).await);
    assert_eq!(next.streams.active_streams(), 2);
    state.closing.cancel();
    supervisor.await?;
    next.shutdown().await;
    assert!(state.host().await.is_err());
    Ok(())
}

#[tokio::test]
async fn two_desktop_connectors_have_separate_routes_and_reopen_the_same_workspace() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("app-data");
    let host = Host::open_installation(installation(&root).await?).await?;
    assert!(matches!(
        installation(&root).await,
        Err(DesktopError::AlreadyOpen)
    ));
    let first = agent(&host, "first-fixture").await?;
    let second = agent(&host, "second-fixture").await?;
    assert_eq!(first.computer.id, second.computer.id);
    let workspace = crate::workspaces::local(&host.root, &first.id)?.workspace();
    std::fs::write(workspace.join("draft.txt"), "persist across reopen")?;
    let interrupted = draft(&host, "pending-fixture").await?;
    let LocalAgentSave::Prepare(intent) = host
        .store
        .reserve_local_agent(&host.owner, &interrupted, now()?)
        .await?
    else {
        return Err("Missing interrupted workspace intent".into());
    };
    let unfinished = intent.agent_id();

    let routes = async {
        tokio::try_join!(
            host.ensure_execution(&first.id),
            host.ensure_execution(&second.id)
        )?;
        let (left, right) =
            tokio::try_join!(wait_route(&host, &first.id), wait_route(&host, &second.id))?;
        assert_ne!(left.component.connection_id, right.component.connection_id);
        assert_eq!(left.component.control_id, right.component.control_id);
        assert!(
            host.store
                .local_execution_id(&host.owner, &first.id)
                .await?
                .is_some()
        );
        assert!(
            host.store
                .local_execution_id(&host.owner, &second.id)
                .await?
                .is_some()
        );
        assert_eq!(host.streams.active_streams(), 2);
        Ok::<_, chapchoo::AppError>(())
    }
    .await;
    host.shutdown().await;
    routes?;
    assert!(
        host.store
            .local_execution_id(&host.owner, &first.id)
            .await?
            .is_none()
    );
    assert!(
        host.store
            .local_execution_id(&host.owner, &second.id)
            .await?
            .is_none()
    );
    drop(host);

    let reopened = Host::open_installation(installation(&root).await?).await?;
    let agents = reopened
        .store
        .local_agents(&reopened.owner, None, 50, now()?)
        .await?;
    assert_eq!(agents.len(), 3);
    assert!(agents.iter().any(|value| value.id == unfinished));
    assert!(
        agents
            .iter()
            .all(|value| value.computer.id == first.computer.id)
    );
    assert_eq!(
        std::fs::read_to_string(workspace.join("draft.txt"))?,
        "persist across reopen"
    );
    assert_eq!(reopened.streams.active_streams(), 0);
    reopened.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn reopening_releases_an_unfinished_connector_binding() -> TestResult {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("app-data");
    let host = Host::open_installation(installation(&root).await?).await?;
    let agent = agent(&host, "reopen-fixture").await?;
    let previous = host
        .store
        .reserve_local_execution(
            &host.owner,
            &agent.id,
            &ConnectorSessionDraft {
                request_id: request_id()?,
                initial_key: BearerSecret::generate()?,
            },
            now()?,
        )
        .await?;
    host.shutdown().await;
    drop(host);

    let reopened = Host::open_installation(installation(&root).await?).await?;
    let outcome = async {
        assert_eq!(
            reopened
                .store
                .local_execution_id(&reopened.owner, &agent.id)
                .await?,
            None
        );
        reopened.prepare_open_conversation(&agent.id).await?;
        let current = reopened
            .store
            .local_execution_id(&reopened.owner, &agent.id)
            .await?
            .ok_or("Missing replacement Connector binding")?;
        assert_ne!(current, previous.execution_id);
        Ok::<_, chapchoo::AppError>(())
    }
    .await;
    reopened.shutdown().await;
    outcome
}

async fn fixture_text_draft(
    host: &Host,
    agent_id: &str,
    request_id: String,
    instruction: String,
) -> TestResult<chapchoo_persistence::AcceptConversationInput> {
    use chapchoo_domain::{ConversationTarget, ConversationText};

    let current = host
        .store
        .current_conversation(&host.owner, agent_id, now()?)
        .await?;
    let target = current
        .as_ref()
        .and_then(|value| value.source.snapshot())
        .map_or(ConversationTarget::NotStarted, |snapshot| {
            ConversationTarget::Snapshot(snapshot.clone())
        });
    Ok(chapchoo_persistence::AcceptConversationInput {
        agent_id: agent_id.into(),
        conversation_id: current.map(|value| value.id),
        request_id,
        target,
        text: ConversationText::parse(instruction)?,
    })
}

async fn configure_fixture_approval(host: &Host, agent: &AgentSummary) -> TestResult<()> {
    use super::super::chat;
    use chapchoo_domain::{ConversationModelTuning, ConversationPermissionMode};

    chat::chat_prepare(host, agent.id.clone()).await?;
    let model = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(model) = host
                .conversation
                .model(&host.owner, &agent.id, now()?)
                .await?
                && model
                    .permission_modes
                    .contains(&ConversationPermissionMode::AskForApproval)
            {
                break Ok::<_, DesktopError>(model);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .map_err(|_| format!("{} did not advertise the approval capability", agent.handle))??;
    host.conversation
        .save_model(
            &host.owner,
            &agent.id,
            &chapchoo_persistence::ConversationModelSave {
                target: model.target,
                request_id: format!("approval-mode-{}", agent.handle),
                expected_request_id: model.saved_request_id,
                model_id: None,
                tuning: ConversationModelTuning {
                    permission_mode: Some(ConversationPermissionMode::AskForApproval),
                    ..Default::default()
                },
            },
            now()?,
        )
        .await?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires a compatible Codex and a disposable Responses fixture on loopback"]
async fn real_codex_replies_through_separate_desktop_connectors() -> TestResult {
    use super::super::chat::{self, actions, inputs, records, settings};
    use chapchoo_domain::{ConversationTarget, ConversationText};
    use chapchoo_persistence::AcceptConversationInput;
    use chapchoo_service::AcceptanceTime;

    let _ = tracing_subscriber::fmt()
        .with_test_writer()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init();
    let address: std::net::SocketAddr = std::env::var("CHAPCHOO_TEST_MODEL_FIXTURE")?.parse()?;
    let approvals = std::env::var_os("CHAPCHOO_TEST_APPROVALS").is_some();
    let attachments = std::env::var_os("CHAPCHOO_TEST_ATTACHMENTS").is_some();
    assert!(address.ip().is_loopback());
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("app-data");
    let host = Host::open_installation(installation(&root).await?).await?;
    let prepared = async {
        let first = agent(&host, "first-fixture").await?;
        let second = agent(&host, "second-fixture").await?;
        let stop_agent = if approvals {
            Some(agent(&host, "stop-fixture").await?)
        } else {
            None
        };
        // Keep the smoke test independent of marketplace sync and its background Git process.
        let config = format!(
            r#"model = "gpt-5.4"
model_provider = "fixture"
approval_policy = "on-request"

[features]
plugins = false

[model_providers.fixture]
name = "Desktop fixture"
base_url = "http://{address}/v1"
wire_api = "responses"
requires_openai_auth = true
"#
        );
        let source = if std::env::var_os("CHAPCHOO_TEST_MANAGED").is_some() {
            StandaloneCodexSource::Managed
        } else {
            StandaloneCodexSource::Local
        };
        host.set_codex_source(source).await?;
        for agent in [&first, &second].into_iter().chain(stop_agent.iter()) {
            let storage = crate::workspaces::local(&host.root, &agent.id)?;
            std::fs::write(storage.state().join("config.toml"), &config)?;
        }
        if attachments {
            let storage = crate::workspaces::local(&host.root, &first.id)?;
            std::fs::write(storage.workspace().join("published.png"), fixture_png())?;
            std::fs::write(storage.workspace().join("published.txt"), b"original text")?;
        }
        if approvals && source == StandaloneCodexSource::Managed {
            let storage = crate::workspaces::local(&host.root, &first.id)?;
            host.preparer
                .prepare(&storage, &HarnessSupply::Managed)
                .await?;
        }
        if approvals {
            tokio::try_join!(
                configure_fixture_approval(&host, &first),
                configure_fixture_approval(&host, &second),
            )?;
        }
        let send = |agent: &AgentSummary| {
            let agent_id = agent.id.clone();
            let request_id = format!("send-{}", agent.handle);
            let instruction = format!("Use the send tool to reply to {}.", agent.handle);
            let host = &host;
            let attach = attachments && agent.handle == "first-fixture";
            async move {
                if attach {
                    return accept_fixture_upload(host, agent_id, request_id, instruction).await;
                }
                let draft = fixture_text_draft(host, &agent_id, request_id, instruction).await?;
                if approvals {
                    return Ok(host
                        .input
                        .accept_local(host.owner.clone(), draft, AcceptanceTime::System)
                        .await?);
                }
                let accepted = host
                    .store
                    .admit_local_conversation_input(&host.owner, &draft, now()?)
                    .await?
                    .into_receipt();
                Ok::<_, chapchoo::AppError>((&accepted).into())
            }
        };
        let (first_acceptance, second_acceptance) = tokio::try_join!(send(&first), send(&second))?;
        Ok::<_, chapchoo::AppError>((
            first,
            second,
            first_acceptance,
            second_acceptance,
            stop_agent,
        ))
    }
    .await;
    let (first, second, first_acceptance, second_acceptance, stop_fixture) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            host.shutdown().await;
            return Err(error);
        }
    };
    let host = if approvals {
        host
    } else {
        host.shutdown().await;
        drop(host);
        Host::open_installation(installation(&root).await?).await?
    };
    let agents_to_retire = [&first, &second]
        .into_iter()
        .chain(stop_fixture.iter())
        .map(|agent| agent.id.clone())
        .collect::<Vec<_>>();
    let result = async {
        if !approvals {
            let acceptance = inputs::chat_input_acceptance(
                &host, first.id.clone(), None, first_acceptance.request_id.clone(),
            ).await?.ok_or("Missing accepted input after reopen")?;
            assert_eq!(serde_json::to_value(acceptance)?["id"], first_acceptance.id);
            chat::chat_prepare(&host, first.id.clone()).await?;
            assert!(!host.has_execution(&first.id).await);
            tokio::try_join!(
                inputs::chat_resume_input(
                    &host,
                    serde_json::from_value(serde_json::json!({
                        "agentId": first.id,
                        "conversationId": first_acceptance.conversation_id,
                    }))?,
                    first_acceptance.request_id.clone(),
                    first_acceptance.id.clone(),
                ),
                inputs::chat_resume_input(
                    &host,
                    serde_json::from_value(serde_json::json!({
                        "agentId": second.id,
                        "conversationId": second_acceptance.conversation_id,
                    }))?,
                    second_acceptance.request_id.clone(),
                    second_acceptance.id.clone(),
                )
            )?;
        }
        for (agent, receipt) in [(&first, &first_acceptance), (&second, &second_acceptance)] {
            if approvals && agent.id == first.id {
                let (target, responder) = tokio::time::timeout(Duration::from_secs(75), async {
                    loop {
                        if let Some(observed) = host
                            .store
                            .conversation_native_observation(
                                &host.owner,
                                &agent.id,
                                &receipt.conversation_id,
                                now()?,
                            )
                            .await?
                        {
                            let requests = host
                                .store
                                .conversation_live_requests(
                                    &host.owner,
                                    &agent.id,
                                    &receipt.conversation_id,
                                    &observed.target,
                                    now()?,
                                )
                                .await?;
                            if let Some(request) = requests.first() {
                                break Ok::<_, chapchoo::AppError>((
                                    observed.target,
                                    request.responder_token.clone(),
                                ));
                            }
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                })
                .await.map_err(|_| "First Agent did not expose its requested approval")??;
                let question = host
                    .conversation
                    .permission_question(
                        (&host.owner).into(),
                        &ConversationMessageScope {
                            agent_id: &agent.id,
                            conversation_id: &receipt.conversation_id,
                        },
                        &target,
                        &responder,
                        now()?,
                    )
                    .await?;
                assert!(
                    question
                        .description
                        .as_deref()
                        .is_some_and(|text| text.contains("desktop fixture"))
                );
                assert!(
                    question
                        .options
                        .iter()
                        .any(|option| option.option_id.to_string() == "approve-once")
                );
                let other = wait_reply(
                    &host,
                    &second,
                    &second_acceptance.conversation_id,
                    &second_acceptance.request_id,
                    Duration::from_secs(45),
                )
                .await
                .map_err(|error| {
                    format!("Second Agent reply while approval was pending: {error}")
                })?;
                assert!(other.contains(&second.handle));
                let execution = host
                    .store
                    .local_execution_id(&host.owner, &agent.id)
                    .await?;
                for _ in 0..2 {
                    let observed = serde_json::to_value(
                        chat::chat_current(&host, agent.id.clone()).await?,
                    )?;
                    assert_eq!(
                        observed["capture"]["conversationId"].as_str(),
                        Some(receipt.conversation_id.as_str())
                    );
                    assert_eq!(
                        observed["capture"]["native"]["snapshotId"],
                        target.snapshot.as_str()
                    );
                    assert_eq!(
                        observed["capture"]["native"]["nativeSessionId"],
                        target.native_session.as_str()
                    );
                    assert_eq!(
                        host.store
                            .local_execution_id(&host.owner, &agent.id)
                            .await?,
                        execution
                    );
                }
                let scope = serde_json::json!({ "agentId": agent.id, "conversationId": receipt.conversation_id });
                let native_target = serde_json::json!({ "snapshotId": target.snapshot.as_str(), "nativeSessionId": target.native_session.as_str() });
                let live = records::chat_live_requests(&host, agent.id.clone(), receipt.conversation_id.clone(), serde_json::from_value(native_target.clone())?).await?;
                assert_eq!(serde_json::to_value(live)?[0]["responderToken"], responder);
                let request_id = format!("approval-{}", agent.handle);
                let answer = serde_json::from_value(serde_json::json!({
                    "scope": scope,
                    "target": native_target,
                    "requestId": request_id,
                    "responderToken": responder,
                    "answer": { "type": "permission", "optionId": "approve-once" },
                }))?;
                let accepted = serde_json::to_value(actions::chat_answer(&host, answer).await?)?;
                let recovered = serde_json::to_value(actions::chat_answer_result(&host, serde_json::from_value(scope)?, request_id).await?)?;
                assert_eq!(accepted["id"], recovered["id"]);
            }
            let body = wait_reply(
                &host,
                agent,
                &receipt.conversation_id,
                &receipt.request_id,
                Duration::from_secs(150),
            )
            .await?;
            assert!(body.contains(&agent.handle));
            let recorded = host
                .store
                .current_conversation(&host.owner, &agent.id, now()?)
                .await?
                .ok_or("Missing delivered conversation")?;
            let snapshot = recorded
                .source
                .snapshot()
                .ok_or("Missing delivered snapshot")?;
            let header = serde_json::to_value(chat::chat_current(&host, agent.id.clone()).await?)?;
            assert_eq!(header["capture"]["conversationId"], recorded.id);
            assert_eq!(header["capture"]["snapshotId"], snapshot.as_str());
            let profile = serde_json::to_value(settings::chat_system_prompt(&host, agent.id.clone()).await?)?;
            assert_eq!(profile["agentId"], agent.id);
            let recovered = inputs::chat_input_acceptance(
                &host, agent.id.clone(), Some(recorded.id.clone()), receipt.request_id.clone(),
            ).await?.ok_or("Missing input receipt after dispatch")?;
            assert_eq!(serde_json::to_value(recovered)?["id"], receipt.id);
            let (send, mut frames) = tokio::sync::mpsc::unbounded_channel::<serde_json::Value>();
            let events = tauri::ipc::Channel::new(move |event| {
                let _ = send.send(event.deserialize()?);
                Ok(())
            });
            chat::chat_messages(&host, serde_json::from_value(serde_json::json!({
                "agentId": agent.id,
                "conversationId": recorded.id,
            }))?, serde_json::from_value(serde_json::json!({ "type": "latest" }))?, events.clone()).await?;
            let mut messages = Vec::new();
            loop {
                let frame = frames.try_recv()?;
                if frame["type"] == "complete" {
                    assert!(frame["through"].is_string());
                    break;
                }
                assert_eq!(frame["type"], "message");
                messages.push(frame["message"].clone());
            }
            assert!(frames.try_recv().is_err());
            if attachments && agent.id == first.id {
                let status = inputs::chat_input_status(
                    &host,
                    serde_json::from_value(serde_json::json!({ "agentId": agent.id, "conversationId": recorded.id }))?,
                    receipt.request_id.clone(),
                ).await?;
                assert_eq!(serde_json::to_value(status)?["observation"], "inserted");
                fixture_file_scopes(&host, &messages, &agent.id, &second.id, &recorded.id).await?;
            }
            assert!(messages.iter().any(|value| value["role"] == "agent" && value["order"].is_string() && value["text"] == body));
            let crossed = chat::chat_messages(&host, serde_json::from_value(serde_json::json!({
                "agentId": if agent.id == first.id { &second.id } else { &first.id },
                "conversationId": recorded.id,
            }))?, serde_json::from_value(serde_json::json!({ "type": "latest" }))?, events).await;
            assert!(matches!(crossed, Err(DesktopError::NotFound)));
            assert!(frames.try_recv().is_err());
            assert!(
                host.store
                    .local_conversation_input_completed(
                        &host.owner,
                        &agent.id,
                        &recorded.id,
                        &receipt.request_id,
                        now()?,
                    )
                    .await?
            );
            let duplicate = AcceptConversationInput {
                agent_id: agent.id.clone(),
                conversation_id: Some(recorded.id),
                request_id: receipt.request_id.clone(),
                target: ConversationTarget::Snapshot(snapshot.clone()),
                text: ConversationText::parse("Repeat an already accepted request".into())?,
            };
            assert!(matches!(
                host.store
                    .admit_local_conversation_input(&host.owner, &duplicate, now()?)
                    .await,
                Err(chapchoo_persistence::StoreError::Conflict)
            ));
        }
        if let Some(agent) = stop_fixture {
            // Start the Stop case here so the exact work under test cannot
            // age out while the independent approval scenarios are running.
            configure_fixture_approval(&host, &agent).await?;
            let draft = fixture_text_draft(
                &host, &agent.id, "send-stop-fixture".into(),
                "Use the send tool to reply to stop-fixture.".into(),
            ).await?;
            let input = host.input.accept_local(host.owner.clone(), draft, AcceptanceTime::System).await?;
            let (target, work) = tokio::time::timeout(Duration::from_secs(75), async {
                loop {
                    let view = serde_json::to_value(
                        chat::chat_current(&host, agent.id.clone()).await?,
                    )?;
                    let capture = &view["capture"];
                    if let Some(work) = capture["observed"]["workId"].as_str()
                        && !capture["native"].is_null()
                    {
                        break Ok::<_, chapchoo::AppError>((capture["native"].clone(), work.to_owned()));
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            })
            .await.map_err(|_| "Stop Agent did not expose active work")??;
            let request = |work_id: &str, request_id: &str| {
                serde_json::from_value(serde_json::json!({
                    "scope": { "agentId": agent.id, "conversationId": input.conversation_id },
                    "requestId": request_id,
                    "target": target,
                    "workId": work_id,
                }))
            };
            let execution = host
                .store
                .local_execution_id(&host.owner, &agent.id)
                .await?;
            assert!(
                actions::chat_stop(&host, request("stale-work-fixture", "stale-stop-fixture")?)
                    .await
                    .is_err()
            );
            actions::chat_stop(&host, request(&work, "stop-native-fixture")?).await?;
            tokio::time::timeout(Duration::from_secs(12), async {
                loop {
                    let result = actions::chat_stop_result(
                        &host,
                        serde_json::from_value(serde_json::json!({
                            "agentId": agent.id,
                            "conversationId": input.conversation_id,
                        }))?,
                        "stop-native-fixture".to_owned(),
                    ).await?;
                    match serde_json::to_value(result)?["observation"].as_str() {
                        Some("published") => break Ok::<_, chapchoo::AppError>(()),
                        Some("pending") => tokio::time::sleep(Duration::from_millis(125)).await,
                        _ => break Err("Stop did not publish for the selected work".into()),
                    }
                }
            }).await.map_err(|_| "Stop Agent did not publish the selected Stop")??;
            assert_eq!(
                host.store
                    .local_execution_id(&host.owner, &agent.id)
                    .await?,
                execution
            );
        }
        assert_eq!(host.streams.active_streams(), 2 + usize::from(approvals));
        Ok::<_, chapchoo::AppError>(())
    }
    .await;
    host.shutdown().await;
    result?;
    assert_eq!(host.streams.active_streams(), 0);
    for agent in agents_to_retire {
        assert!(!host.has_execution(&agent).await);
        assert_eq!(
            host.store.local_execution_id(&host.owner, &agent).await?,
            None
        );
    }
    if attachments {
        drop(host);
        let reopened = Host::open_installation(installation(&root).await?).await?;
        let result =
            fixture_reopened_file(&reopened, &first.id, &first_acceptance.conversation_id).await;
        reopened.shutdown().await;
        result?;
    }
    Ok(())
}

fn fixture_png() -> &'static [u8] {
    // 1x1 RGBA, with verified PNG chunks.
    &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240,
        31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ]
}

async fn accept_fixture_upload(
    host: &Host,
    agent_id: String,
    request_id: String,
    instruction: String,
) -> TestResult<chapchoo_service::ConversationInputAcceptance> {
    use super::super::chat::files;
    use chapchoo_domain::{ConversationTarget, ConversationText};
    use chapchoo_persistence::AcceptConversationInput;
    use serde_json::{from_value, json, to_value};
    let begin = |name: &str, bytes: usize| {
        from_value(json!({
            "agentId": agent_id, "displayName": name, "sizeBytes": bytes,
        }))
    };
    let png = fixture_png();
    let interrupted =
        to_value(files::chat_begin_upload(host, begin("interrupted.png", png.len())?).await?)?;
    let interrupted = interrupted["transferId"]
        .as_str()
        .ok_or("Missing upload ID")?;
    assert!(
        files::chat_upload_piece(host, interrupted.into(), 1, png[..1].into())
            .await
            .is_err()
    );
    files::chat_upload_piece(host, interrupted.into(), 0, png[..1].into()).await?;
    files::chat_cancel_upload(host, interrupted.into()).await?;
    assert!(
        files::chat_finish_upload(host, interrupted.into())
            .await
            .is_err()
    );

    let upload =
        to_value(files::chat_begin_upload(host, begin("uploaded.png", png.len())?).await?)?;
    let transfer = upload["transferId"].as_str().ok_or("Missing upload ID")?;
    for (index, piece) in png.chunks(32).enumerate() {
        files::chat_upload_piece(
            host,
            transfer.into(),
            u64::try_from(index * 32)?,
            piece.into(),
        )
        .await?;
    }
    let upload_id = files::chat_finish_upload(host, transfer.into()).await?;
    let conversation_id = upload["conversationId"]
        .as_str()
        .ok_or("Missing conversation ID")?;
    let file_store = host
        .attachments
        .as_ref()
        .ok_or("Missing test attachment store")?
        .bytes();
    let chapchoo_service::AttachmentByteStore::Filesystem(storage) = file_store else {
        return Err("Expected filesystem attachment store".into());
    };
    let scope = chapchoo_persistence::ChatUploadScope {
        agent_id: &agent_id,
        conversation_id,
    };
    for data in [b"".as_slice(), png] {
        let (confirmation, confirmed) = tokio::sync::oneshot::channel();
        drop(confirmation);
        let cancelled = storage
            .upload_local_confirmed(
                &host.owner,
                &scope,
                "cancelled.png",
                u64::try_from(data.len())?,
                data,
                confirmed,
            )
            .await;
        assert!(matches!(
            cancelled,
            Err(chapchoo_service::FilesystemUploadError::Cancelled)
        ));
    }
    let failed = to_value(files::chat_begin_upload(host, begin("invalid.png", 8)?).await?)?;
    let transfer = failed["transferId"]
        .as_str()
        .ok_or("Missing failed transfer ID")?;
    files::chat_upload_piece(host, transfer.into(), 0, png[..8].into()).await?;
    assert!(
        files::chat_finish_upload(host, transfer.into())
            .await
            .is_err()
    );

    let draft = AcceptConversationInput {
        agent_id,
        conversation_id: Some(conversation_id.into()),
        request_id,
        target: ConversationTarget::NotStarted,
        text: ConversationText::parse(instruction)?,
    };
    let accepted = host
        .store
        .admit_local_input_with_uploads(&host.owner, &draft, &[upload_id], now()?)
        .await?;
    Ok((&accepted.into_receipt()).into())
}

async fn fixture_file_scopes(
    host: &Host,
    messages: &[serde_json::Value],
    agent: &str,
    other: &str,
    conversation: &str,
) -> TestResult {
    use super::super::chat::files;
    use serde_json::{Value, from_value, json, to_value};
    use tauri::ipc::{InvokeResponseBody, IpcResponse};
    let user = messages
        .iter()
        .find(|message| message["role"] == "user")
        .ok_or("Missing user message")?;
    let reply = messages
        .iter()
        .find(|message| message["role"] == "agent")
        .ok_or("Missing reply")?;
    let preview = |agent: &str, message: &Value| {
        from_value(json!({
            "conversation": { "agentId": agent, "conversationId": conversation },
            "messageId": message["id"],
            "attachmentId": message["attachments"][0]["id"],
        }))
    };
    let original = |agent: &str, message: &Value, file: usize| {
        from_value(json!({
            "conversation": { "agentId": agent, "conversationId": conversation },
            "messageId": message["id"],
            "attachmentId": message["attachments"][file]["id"],
        }))
    };
    assert_eq!(user["attachments"][0]["displayName"], "uploaded.png");
    assert_eq!(reply["attachments"][0]["displayName"], "published.png");
    assert_eq!(reply["attachments"][1]["displayName"], "published.txt");
    for message in [user, reply] {
        assert_eq!(message["attachments"][0]["hasSavedPreview"], true);
        let response = files::chat_preview_file(host, preview(agent, message)?)
            .await?
            .body()?;
        assert!(
            matches!(response, InvokeResponseBody::Raw(bytes) if bytes.starts_with(b"\x89PNG"))
        );
        assert!(
            files::chat_preview_file(host, preview(other, message)?)
                .await
                .is_err()
        );
    }
    let probe = |scope| async {
        Ok::<_, chapchoo::AppError>(to_value(files::chat_probe_original(host, scope).await?)?)
    };
    assert_eq!(probe(original(agent, user, 0)?).await?["state"], "image");
    assert_eq!(probe(original(other, reply, 0)?).await?["state"], "missing");
    assert_eq!(probe(original(agent, reply, 0)?).await?["state"], "image");
    assert_eq!(probe(original(agent, reply, 1)?).await?["state"], "file");

    let workspace = crate::workspaces::local(&host.root, agent)?.workspace();
    let path = workspace.join("published.txt");
    std::fs::write(&path, b"edited in place")?;
    assert_eq!(probe(original(agent, reply, 1)?).await?["state"], "file");
    let retired = workspace.join("renamed.txt");
    std::fs::rename(&path, &retired)?;
    assert_eq!(probe(original(agent, reply, 1)?).await?["state"], "missing");
    std::os::unix::fs::symlink(&retired, &path)?;
    assert_ne!(probe(original(agent, reply, 1)?).await?["state"], "file");
    std::fs::remove_file(&path)?;
    std::fs::write(&path, b"edited in place")?;
    assert_eq!(probe(original(agent, reply, 1)?).await?["state"], "missing");
    Ok(())
}

async fn fixture_reopened_file(host: &Host, agent: &str, conversation: &str) -> TestResult {
    use super::super::chat::files;
    use chapchoo_persistence::{ChatOriginalScope, ChatPreviewScope};
    use serde_json::{from_value, json, to_value};
    let scope = || ConversationMessageScope {
        agent_id: agent,
        conversation_id: conversation,
    };
    let page = host
        .store
        .conversation_messages(
            &host.owner,
            &scope(),
            ConversationMessageWindow::Latest,
            25,
            now()?,
        )
        .await?;
    let message = page
        .messages
        .iter()
        .find(|message| message.receipt.role == ConversationMessageRole::Agent)
        .ok_or("Missing saved Agent reply after reopening")?;
    let attachment = message
        .attachments
        .first()
        .ok_or("Missing saved attachment after reopening")?;
    let request = json!({
        "conversation": { "agentId": agent, "conversationId": conversation },
        "messageId": message.receipt.id,
        "attachmentId": attachment.id,
    });
    let original = host
        .store
        .chat_original(
            &host.owner,
            &ChatOriginalScope {
                conversation: scope(),
                message_id: &message.receipt.id,
                attachment_id: &attachment.id,
            },
        )
        .await?;
    let storage = crate::workspaces::local(&host.root, agent)?;
    let identity = crate::workspaces::attachments(&host.root, &storage)?;
    let file = identity.open_original(&crate::workspaces::local(&host.root, agent)?, &original)?;
    assert_eq!(file.read_chunk(0, fixture_png().len())?, fixture_png());
    files::chat_preview_file(host, from_value(request.clone())?).await?;
    let stored = host
        .store
        .local_chat_preview(
            &host.owner,
            &ChatPreviewScope {
                conversation: scope(),
                message_id: Some(&message.receipt.id),
                input_id: None,
                attachment_id: &attachment.id,
            },
        )
        .await?;
    std::fs::remove_file(
        host.root
            .join("chat-attachments")
            .join("previews")
            .join(stored.object_key),
    )?;
    assert!(matches!(
        files::chat_preview_file(host, from_value(request.clone())?).await,
        Err(DesktopError::NotFound)
    ));
    assert_eq!(
        to_value(files::chat_probe_original(host, from_value(request)?).await?)?["state"],
        "image"
    );
    assert!(!host.has_execution(agent).await);
    Ok(())
}

#[tokio::test]
async fn paired_creation_is_scoped_and_read_only_recovery_does_not_start_work() -> TestResult {
    use crate::standalone::remote::client::Client;
    use chapchoo_protocol::{
        accounts::client_changes_server::ClientChanges,
        computers::{self as wire, local_agents_server::LocalAgents},
    };
    use tokio_stream::StreamExt;
    use tonic::Request;
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("paired");
    let host = Arc::new(Host::open_installation(installation(&root).await?).await?);
    let client = Client::for_test(host.clone());
    let mut changes = client.watch(Request::new(())).await?.into_inner();
    assert_eq!(
        changes.next().await.ok_or("No readiness")??.scope,
        chapchoo_protocol::accounts::ChangeScope::Ready as i32
    );
    let agent = draft(&host, "paired-agent").await?;
    let mut request = wire::CreateAgentRequest {
        team_id: host.team.clone(),
        request_id: agent.request_id,
        name: agent.name,
        handle: agent.profile.handle,
        profile_image_id: agent.profile.image_id,
        palette_key: agent.profile.palette_key,
        authentication_id: agent.authentication_id,
        environment: Some(wire::create_agent_request::Environment::ProviderId(
            "cloud".into(),
        )),
    };
    assert!(client.create(Request::new(request.clone())).await.is_err());
    request.environment = Some(wire::create_agent_request::Environment::LocalInstallation(
        (),
    ));
    let team = std::mem::take(&mut request.team_id);
    assert!(client.create(Request::new(request.clone())).await.is_err());
    request.team_id = team;
    let create = || async {
        client
            .create(Request::new(request.clone()))
            .await
            .map(|r| r.into_inner().outcome)
    };
    let Some(wire::create_agent_result::Outcome::Agent(agent)) = create().await? else {
        return Err("Creation missing".into());
    };
    assert!(
        matches!(create().await?,Some(wire::create_agent_result::Outcome::Agent(v)) if v.id==agent.id)
    );
    let read_prompt = || async {
        client
            .get_system_prompt(Request::new(wire::AgentRequest {
                agent_id: agent.id.clone(),
            }))
            .await
            .map(|response| response.into_inner().content)
    };
    assert_eq!(read_prompt().await?, "");
    for content in ["  Korean only\n한국어\n", ""] {
        let saved = client
            .save_system_prompt(Request::new(wire::SaveSystemPromptRequest {
                agent_id: agent.id.clone(),
                content: content.to_owned(),
            }))
            .await?
            .into_inner();
        assert_eq!(saved.content, content);
        assert_eq!(read_prompt().await?, content);
    }
    assert!(
        client
            .save_system_prompt(Request::new(wire::SaveSystemPromptRequest {
                agent_id: agent.id.clone(),
                content: "가".repeat(6_000),
            }))
            .await
            .is_err()
    );
    assert_eq!(read_prompt().await?, "");
    let _change = tokio::time::timeout(Duration::from_secs(3), changes.next())
        .await?
        .ok_or("No change")??;
    let history = client
        .creation_result(Request::new(wire::CreationResultRequest {
            request_id: request.request_id.clone(),
        }))
        .await?
        .into_inner();
    assert!(
        matches!(history.outcome,Some(wire::historical_creation_result::Outcome::Present(v)) if v.assigned_agent_id==agent.id)
    );
    let listed = client
        .list(Request::new(wire::AgentListRequest {
            team_id: host.team.clone(),
            page: None,
        }))
        .await?
        .into_inner();
    assert_eq!(listed.items.len(), 1);
    assert!(!host.has_execution(&agent.id).await);
    drop(changes);
    drop(client);
    host.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn paired_chat_changes_target_the_owning_agent() -> TestResult {
    use crate::standalone::remote::client::Client;
    use chapchoo_protocol::accounts::{ChangeScope, client_changes_server::ClientChanges};
    use tokio_stream::StreamExt;

    let temp = tempfile::tempdir()?;
    let host = Arc::new(
        Host::open_installation(installation(&temp.path().join("paired-chat")).await?).await?,
    );
    let saved = agent(&host, "paired-chat").await?;
    let draft = fixture_text_draft(&host, &saved.id, request_id()?, "Hello".into()).await?;
    let receipt = host
        .store
        .admit_local_conversation_input(&host.owner, &draft, now()?)
        .await?
        .into_receipt();
    let mut stream = Client::for_test(host.clone())
        .watch(tonic::Request::new(()))
        .await?
        .into_inner();
    assert_eq!(
        stream.next().await.ok_or("No readiness")??.scope,
        ChangeScope::Ready as i32
    );
    host.store
        .changes()
        .publish(chapchoo_changes::Change::Conversation(
            receipt.conversation_id.clone(),
        ));
    let notification = tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await?
        .ok_or("Missing chat change")??;
    assert_eq!(notification.scope, ChangeScope::Chat as i32);
    assert_eq!(notification.agent_ids, vec![saved.id]);
    drop(stream);
    host.shutdown().await;
    Ok(())
}

mod relay;
