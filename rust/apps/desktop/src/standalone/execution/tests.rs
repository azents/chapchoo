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
    timeout: Duration,
) -> TestResult<String> {
    tokio::time::timeout(timeout, async {
        let scope = ConversationMessageScope {
            agent_id: &agent.id,
            conversation_id: conversation,
        };
        loop {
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
    let workspace = NativeStorage::open_local_agent(&host.root, &first.id)?.workspace();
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
#[ignore = "requires a compatible Codex and a disposable Responses fixture on loopback"]
async fn real_codex_replies_through_separate_desktop_connectors() -> TestResult {
    use super::super::commands::{desktop_answer, desktop_conversation, desktop_stop};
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
        let config = format!(
            "model = \"gpt-5.4\"\nmodel_provider = \"fixture\"\napproval_policy = \"on-request\"\n[model_providers.fixture]\nname = \"Desktop fixture\"\nbase_url = \"http://{address}/v1\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n"
        );
        let source = if std::env::var_os("CHAPCHOO_TEST_MANAGED").is_some() {
            StandaloneCodexSource::Managed
        } else {
            StandaloneCodexSource::Local
        };
        host.set_codex_source(source).await?;
        for agent in [&first, &second].into_iter().chain(stop_agent.iter()) {
            let storage = NativeStorage::open_local_agent(&host.root, &agent.id)?;
            std::fs::write(storage.state().join("config.toml"), &config)?;
        }
        if approvals && source == StandaloneCodexSource::Managed {
            let storage = NativeStorage::open_local_agent(&host.root, &first.id)?;
            host.preparer.prepare(&storage, &HarnessSupply::Managed).await?;
        }
        if approvals {
            tokio::try_join!(host.ensure_execution(&first.id), host.ensure_execution(&second.id))?;
            tokio::try_join!(wait_route(&host, &first.id), wait_route(&host, &second.id))?;
        }
        let send = |agent: &AgentSummary| {
            let agent_id = agent.id.clone();
            let request_id = format!("send-{}", agent.handle);
            let instruction = format!("Use the send tool to reply to {}.", agent.handle);
            let host = &host;
            async move {
                let draft = AcceptConversationInput {
                    agent_id,
                    conversation_id: None,
                    request_id,
                    target: ConversationTarget::NotStarted,
                    text: ConversationText::parse(instruction)?,
                };
                if approvals {
                    return Ok(host.input.accept_local(host.owner.clone(), draft, AcceptanceTime::System).await?);
                }
                let accepted = host.store.admit_local_conversation_input(&host.owner, &draft, now()?)
                    .await?
                    .into_receipt();
                Ok::<_, chapchoo::AppError>((&accepted).into())
            }
        };
        let stop = async {
            let Some(agent) = stop_agent.as_ref() else {
                return Ok(None);
            };
            host.ensure_execution(&agent.id).await?;
            Ok::<_, chapchoo::AppError>(Some(send(agent).await?))
        };
        let (first_acceptance, second_acceptance, stop_input) =
            tokio::try_join!(send(&first), send(&second), stop)?;
        Ok::<_, chapchoo::AppError>((
            first,
            second,
            first_acceptance,
            second_acceptance,
            stop_agent.zip(stop_input),
        ))
    }.await;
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
        .chain(stop_fixture.as_ref().map(|(agent, _)| agent))
        .map(|agent| agent.id.clone())
        .collect::<Vec<_>>();
    let result = async {
        if !approvals {
            use super::super::commands::resume_input;
            tokio::try_join!(
                resume_input(
                    &host,
                    &first.id,
                    &first_acceptance.conversation_id,
                    &first_acceptance.request_id,
                    &first_acceptance.id,
                ),
                resume_input(
                    &host,
                    &second.id,
                    &second_acceptance.conversation_id,
                    &second_acceptance.request_id,
                    &second_acceptance.id,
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
                .await??;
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
                        desktop_conversation(&host, agent.id.clone(), None, None).await?,
                    )?;
                    assert_eq!(
                        observed["id"].as_str(),
                        Some(receipt.conversation_id.as_str())
                    );
                    assert_eq!(
                        observed["approvals"][0]["responderToken"].as_str(),
                        Some(responder.as_str())
                    );
                    assert_eq!(
                        host.store
                            .local_execution_id(&host.owner, &agent.id)
                            .await?,
                        execution
                    );
                }
                let answer = serde_json::from_value(serde_json::json!({
                    "agentId": agent.id,
                    "conversationId": receipt.conversation_id,
                    "requestId": format!("approval-{}", agent.handle),
                    "snapshot": target.snapshot.as_str(),
                    "responderToken": responder,
                    "optionId": "approve-once",
                }))?;
                assert!(!desktop_answer(&host, answer).await?.is_empty());
            }
            let body = wait_reply(
                &host,
                agent,
                &receipt.conversation_id,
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
        if let Some((agent, input)) = stop_fixture {
            let (snapshot, work) = tokio::time::timeout(Duration::from_secs(75), async {
                loop {
                    let view = serde_json::to_value(
                        desktop_conversation(&host, agent.id.clone(), None, None).await?,
                    )?;
                    if let (Some(snapshot), Some(work)) =
                        (view["snapshot"].as_str(), view["activeWorkId"].as_str())
                    {
                        break Ok::<_, chapchoo::AppError>((snapshot.to_owned(), work.to_owned()));
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            })
            .await??;
            let request = |work_id: &str, request_id: &str| {
                serde_json::from_value(serde_json::json!({
                    "agentId": agent.id,
                    "conversationId": input.conversation_id,
                    "requestId": request_id,
                    "snapshot": snapshot,
                    "workId": work_id,
                }))
            };
            let execution = host
                .store
                .local_execution_id(&host.owner, &agent.id)
                .await?;
            assert!(
                desktop_stop(&host, request("stale-work-fixture", "stale-stop-fixture")?)
                    .await
                    .is_err()
            );
            desktop_stop(&host, request(&work, "stop-native-fixture")?).await?;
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
        if let Some(execution) = host.store.local_execution_id(&host.owner, &agent).await? {
            assert!(matches!(
                recover_execution(
                    &host.store,
                    &host.owner,
                    &agent,
                    &execution,
                    host.boot.as_deref()
                )
                .await,
                Err(DesktopError::Retirement)
            ));
        }
    }
    Ok(())
}
