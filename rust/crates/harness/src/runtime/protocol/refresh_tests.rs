use super::*;

async fn live_state() -> Result<(tempfile::TempDir, State, Arc<Observations>), TestError> {
    live_state_with_scope(true).await
}

async fn live_state_with_scope(
    empty: bool,
) -> Result<(tempfile::TempDir, State, Arc<Observations>), TestError> {
    let saved = tempfile::tempdir()?;
    let storage = NativeStorage::open(saved.path())?;
    let capture = crate::CaptureLog::create(&storage)?;
    let native = NativeConversationId::parse("refresh-native".into())?;
    capture.bind_native(&native)?;
    let observations = Arc::new(Observations::default());
    observations.bind(capture.snapshot()?, native, empty)?;
    let done = CancellationToken::new();
    let stopping = done.clone();
    let child = tokio::process::Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let launch = tempfile::tempdir()?;
    let mut state = state(storage)?;
    let versions = crate::NativeComponentVersions {
        node: "v24.0.0".into(),
        adapter: "2.6.0".into(),
        codex: "0.165.0".into(),
    };
    state.live = Some(Live {
        setup_connection_id: None,
        child,
        protocol: tokio::spawn(async move {
            stopping.cancelled().await;
            Ok(())
        }),
        stderr: tokio::spawn(async { Ok(()) }),
        done,
        ended: CancellationToken::new(),
        restore: None,
        _github: None,
        session: None,
        requests: Arc::default(),
        _installation: RuntimeInstallation::Hosted(AppliedSupply {
            lease: Arc::new(launch.path().into()),
            node: "/unused/node".into(),
            adapter: "/unused/adapter".into(),
            codex: "/unused/codex".into(),
            freshness: crate::Freshness::Current,
            versions: versions.clone(),
        }),
        preparation: crate::NativePreparationObservation {
            github_computer_revision: None,
            freshness: crate::Freshness::Current,
            versions,
        },
        requested_supply: HarnessSupply::Managed,
        applied_supply: HarnessSupply::Managed,
        launch: Arc::new(launch),
        task_guidance: None,
        task_skill: None,
        capture,
        observations: observations.clone(),
        api_key_source: None,
        _authentication: NativeAuthenticationBinding {
            agent_id: "agent".into(),
            conversation_id: "conversation".into(),
            operation_id: "preparation".into(),
            execution_id: "execution".into(),
            authentication_id: "authentication".into(),
            source: [11; 24],
        },
        tools: None,
        instructions: Default::default(),
        tool_catalog: Vec::new(),
        github_profile: Default::default(),
    });
    Ok((saved, state, observations))
}
fn ingest(
    state: &State,
    observations: &Observations,
    session: &str,
    update: Value,
) -> Result<(), TestError> {
    let line = json!({"method":"session/update","params":{"sessionId":session,"update":update}})
        .to_string();
    let capture = &state.live.as_ref().ok_or("Missing test owner")?.capture;
    observations.record_live(capture, &line)?;
    Ok(())
}
async fn finish(mut state: State) -> Result<(), TestError> {
    // This fixture has no namespace ownership. Reap only its exact owned child.
    state
        .live
        .as_mut()
        .ok_or("Missing test owner")?
        .child
        .kill()
        .await?;
    state.retire().await?;
    Ok(())
}

#[tokio::test]
async fn setup_stages_task_guidance_before_an_ordinary_turn() -> Result<(), TestError> {
    struct Guidance(TaskGuidance);
    impl NativeAuthenticationProvider for Guidance {
        fn acquire(
            &self,
            _: chapchoo_domain::LaunchCapture,
        ) -> crate::NativeAuthenticationFuture<'_, crate::NativeAuthentication> {
            Box::pin(async { Err(Error::NotAdmitted) })
        }
        fn check<'a>(
            &'a self,
            _: &'a NativeAuthenticationBinding,
        ) -> crate::NativeAuthenticationFuture<'a, ()> {
            Box::pin(async { Err(Error::NotAdmitted) })
        }
    }
    impl crate::NativeToolsProvider for Guidance {
        fn task_guidance(&self) -> Option<&TaskGuidance> {
            Some(&self.0)
        }
        fn provide<'a>(
            &'a self,
            _: &'a NativeAuthenticationBinding,
        ) -> crate::NativeToolsFuture<'a, crate::NativeToolProvision> {
            Box::pin(async { Err(crate::NativeToolsError::new("Unexpected setup".into())) })
        }
    }

    let (_saved, mut state, observations) = live_state_with_scope(false).await?;
    let live = state.live.as_mut().ok_or("Missing test owner")?;
    let capture = live.capture.clone();
    let native_session = capture.native_session()?.ok_or("Missing native session")?;
    let context = NativeContext::Resume {
        session: native_session.clone(),
        replay: CaptureReplay::AlreadyCaptured,
    };
    let (local, remote) = duplex(8192);
    let (read, write) = tokio::io::split(local);
    let (connection, driver) = app_server::Connection::connect(
        read,
        write,
        live.done.clone(),
        capture.clone(),
        observations.clone(),
    );
    let driver = tokio::spawn(driver);
    let fixture = tokio::spawn(async move {
        let (read, mut write) = tokio::io::split(remote);
        let mut lines = BufReader::new(read).lines();
        let mut skill = None;
        let mut withheld_discovery = false;
        while let Some(line) = lines.next_line().await? {
            let frame: Value = serde_json::from_str(&line)?;
            let method = frame["method"].as_str().ok_or("Missing fixture method")?;
            let result = match method {
                "initialized" => continue,
                "thread/resume" => json!({"thread":{"id":"refresh-native"}}),
                "initialize" | "thread/unsubscribe" => json!({}),
                "model/list"
                | "mcpServerStatus/list"
                | "permissionProfile/list"
                | "experimentalFeature/list" => json!({"data":[],"nextCursor":null}),
                "configRequirements/read" => json!({"requirements":null}),
                "skills/extraRoots/set" => {
                    let root = frame["params"]["extraRoots"][0]
                        .as_str()
                        .ok_or("Missing skill root")?;
                    skill = Some(
                        std::path::Path::new(root)
                            .join(task_guidance::NAME)
                            .join("SKILL.md"),
                    );
                    json!({})
                }
                "skills/list" if !withheld_discovery => {
                    withheld_discovery = true;
                    continue;
                }
                "skills/list" => json!({"data":[{
                    "cwd":frame["params"]["cwds"][0],
                    "skills":[{"name":task_guidance::NAME,"path":skill.as_ref().ok_or("Missing staged skill")?,"enabled":true}]
                }]}),
                _ => {
                    return Err::<(), TestError>(
                        format!("Unexpected fixture method: {method}").into(),
                    );
                }
            };
            let response = json!({"id":frame["id"],"result":result});
            write.write_all(format!("{response}\n").as_bytes()).await?;
        }
        Ok(())
    });
    live.session = Some(Session::AppServer(
        connection
            .open(&state.storage.workspace(), &context, &[], None, false)
            .await
            .map_err(|error| format!("Open fixture session: {error}"))?,
    ));
    let content = "---\nname: chapchoo-agent-tasks\n---\nFixture task guidance.".to_owned();
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(content.as_bytes()).into();
    let provider = Arc::new(Guidance(TaskGuidance::new(1, content, hash)?));
    for (budget, staged) in [(2, false), (10, false), (10, true)] {
        state
            .start(
                HarnessSupply::Managed,
                context.clone(),
                capture.clone(),
                provider.clone(),
                provider.clone(),
                StartConfiguration {
                    expires_at: tokio::time::Instant::now() + Duration::from_secs(budget),
                    scope: &crate::NativeToolScope {
                        agent_id: "agent".into(),
                        conversation_id: "conversation".into(),
                    },
                    instructions: &Default::default(),
                    tool_catalog: &[],
                    github_profile: &Default::default(),
                    empty_scope: false,
                },
            )
            .await
            .map_err(|error| format!("Reuse fixture session: {error}"))?;
        assert_eq!(
            state
                .live
                .as_ref()
                .ok_or("Missing test owner")?
                .task_skill
                .is_some(),
            staged,
        );
    }
    let target = NativeTextTarget {
        snapshot: capture.snapshot()?,
        native_session,
    };
    observations.record_app_server_turn(&capture, &json!({
        "method":"turn/started",
        "params":{"threadId":"refresh-native","turn":{"id":"ordinary-turn","status":"inProgress"}}
    }).to_string(), &target)?;
    assert!(observations.current()?.work.is_some());
    task_guidance::apply(state.live.as_mut().ok_or("Missing test owner")?)
        .await
        .map_err(|error| format!("Keep staged task guidance during the turn: {error}"))?;
    observations.record_app_server_turn(&capture, &json!({
        "method":"turn/completed",
        "params":{"threadId":"refresh-native","turn":{"id":"ordinary-turn","status":"completed"}}
    }).to_string(), &target)?;
    finish(state)
        .await
        .map_err(|error| format!("Retire fixture: {error}"))?;
    driver
        .await?
        .map_err(|error| format!("Stop fixture driver: {error}"))?;
    fixture.await??;
    Ok(())
}

#[tokio::test]
async fn reconnect_reuses_the_restored_thread_without_adopting_old_external_tools()
-> Result<(), TestError> {
    reconnect_with_foreground(NativeForeground::Idle, false).await
}

#[tokio::test]
async fn idle_reconnect_preserves_possible_forwarding_without_waiting_for_its_result()
-> Result<(), TestError> {
    reconnect_with_foreground(NativeForeground::Idle, true).await
}

#[tokio::test]
async fn reconnect_during_a_running_turn_delivers_follow_up_to_that_turn() -> Result<(), TestError>
{
    reconnect_with_foreground(NativeForeground::Running, false).await
}

async fn reconnect_with_foreground(
    before: NativeForeground,
    leave_possible_forwarding: bool,
) -> Result<(), TestError> {
    struct PriorTools(crate::NativeExternalPreparation);
    impl crate::NativeToolLifetime for PriorTools {
        fn close(&self) {}
        fn quiescent(&self) -> bool {
            true
        }
        fn complete_optional(
            &mut self,
        ) -> crate::NativeToolsFuture<'_, crate::NativeOptionalTools> {
            Box::pin(async {
                Ok(crate::NativeOptionalTools {
                    supply: Some(crate::NativeExternalSupply::from_catalogue(b"fixture")),
                    preparation: Some(self.0.clone()),
                    ..Default::default()
                })
            })
        }
        fn verify(&self) -> crate::NativeToolsFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
        fn finish(&mut self) -> crate::NativeToolsFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
    }
    struct ReconnectedTools(ContinuationRoute);
    impl crate::NativeToolsProvider for ReconnectedTools {
        fn setup_route(&self) -> Option<&ContinuationRoute> {
            Some(&self.0)
        }
        fn setup_connection_id(&self) -> Option<&str> {
            Some("new-connection")
        }
        fn has_pending_external(&self) -> bool {
            true
        }
        fn confirm_external_reuse<'a>(
            &'a self,
            _: &'a NativeTextTarget,
            _: Option<(
                &'a crate::NativeExternalPreparation,
                crate::NativeExternalSupply,
            )>,
            _: bool,
        ) -> crate::NativeToolsFuture<'a, bool> {
            Box::pin(async {
                Err(crate::NativeToolsError::new(
                    "Must not adopt old optional grants".into(),
                ))
            })
        }
        fn provide<'a>(
            &'a self,
            _: &'a NativeAuthenticationBinding,
        ) -> crate::NativeToolsFuture<'a, crate::NativeToolProvision> {
            Box::pin(async {
                Err(crate::NativeToolsError::new(
                    "Must not replace the native owner".into(),
                ))
            })
        }
    }
    let (_saved, mut state, observations) = live_state_with_scope(false).await?;
    let live = state.live.as_mut().ok_or("Missing fixture owner")?;
    let native = live
        .capture
        .native_session()?
        .ok_or("Missing fixture session")?;
    let target = NativeTextTarget {
        snapshot: live.capture.snapshot()?,
        native_session: native.clone(),
    };
    let (local, remote) = duplex(8192);
    let (read, write) = tokio::io::split(local);
    let (connection, driver) = app_server::Connection::connect(
        read,
        write,
        live.done.clone(),
        live.capture.clone(),
        observations.clone(),
    );
    let driver = tokio::spawn(driver);
    let fixture = tokio::spawn(async move {
        let (read, mut write) = tokio::io::split(remote);
        let mut lines = BufReader::new(read).lines();
        while let Some(line) = lines.next_line().await? {
            let frame: Value = serde_json::from_str(&line)?;
            let method = frame["method"].as_str().ok_or("Missing fixture method")?;
            let result = match method {
                "initialized" => continue,
                "turn/steer" => {
                    let params = &frame["params"];
                    assert_eq!(params["threadId"], "refresh-native");
                    assert_eq!(params["expectedTurnId"], "running-turn");
                    assert_eq!(params["input"][0]["text"], "follow up");
                    let inserted = json!({"method":"item/started","params":{
                        "threadId":"refresh-native", "turnId":"running-turn",
                        "item":{"type":"userMessage","id":"follow-up-id","clientId":params["clientUserMessageId"]}
                    }});
                    write.write_all(format!("{inserted}\n").as_bytes()).await?;
                    json!({"turnId":"running-turn"})
                }
                "thread/resume" => json!({"thread":{"id":"refresh-native"}}),
                "initialize" | "thread/unsubscribe" => json!({}),
                "model/list"
                | "mcpServerStatus/list"
                | "permissionProfile/list"
                | "experimentalFeature/list" => json!({"data":[],"nextCursor":null}),
                "configRequirements/read" => json!({"requirements":null}),
                _ => {
                    return Err::<(), TestError>(
                        format!("Unexpected fixture method: {method}").into(),
                    );
                }
            };
            let response = json!({"id":frame["id"],"result":result});
            write.write_all(format!("{response}\n").as_bytes()).await?;
        }
        Ok(())
    });
    live.session = Some(Session::AppServer(
        connection
            .open(
                &state.storage.workspace(),
                &NativeContext::Resume {
                    session: native,
                    replay: CaptureReplay::AlreadyCaptured,
                },
                &[],
                None,
                false,
            )
            .await?,
    ));
    let old = crate::NativeExternalPreparation {
        session_id: "session".into(),
        control_id: "old-control".into(),
        connection_id: "old-connection".into(),
        execution_id: "execution".into(),
        operation_id: "previous-setup".into(),
    };
    let mut provision = crate::NativeToolProvision::new(
        crate::NativeMcpDeclaration::http(
            "http://127.0.0.1:4321/mcp",
            chapchoo_crypto::BearerSecret::generate()?,
        )?,
        Box::new(PriorTools(old.clone())),
    );
    provision.complete_optional().await?;
    provision.bind_external(target.clone(), Some(&old));
    live.setup_connection_id = Some(old.connection_id.clone());
    live.tools = Some(provision);
    let capture = live.capture.clone();
    let turn = |method: &str, status: &str| {
        observations.record_app_server_turn(&capture, &json!({
            "method":method,"params":{"threadId":"refresh-native","turn":{"id":"running-turn","status":status}}
        }).to_string(), &target)
    };
    if before == NativeForeground::Running {
        turn("turn/started", "inProgress")?;
    } else {
        ingest(
            &state,
            &observations,
            "refresh-native",
            json!({"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}),
        )?;
    }
    let previous_input = NativeInputOperation {
        operation_id: "unsettled-input".into(),
        target: target.clone(),
        text: ConversationText::parse("Prior input".into())?,
    };
    if leave_possible_forwarding {
        assert!(state.inputs.begin(&previous_input)?.is_none());
    }
    assert!(!state.refresh_safe());
    let next = ContinuationRouteLease::open();
    let tools = ReconnectedTools(next.route());
    let operation = NativeSetupOperation {
        operation_id: "reconnect-setup".into(),
        scope: crate::NativeToolScope {
            agent_id: "agent".into(),
            conversation_id: "conversation".into(),
        },
        supply: HarnessSupply::Managed,
        intent: NativeSetupIntent::Existing(target.clone()),
        instructions: Default::default(),
        tool_catalog: Vec::new(),
        github_profile: Default::default(),
    };
    assert_eq!(observations.current()?.foreground, before);
    if before == NativeForeground::Running || leave_possible_forwarding {
        assert!(!state.can_reuse_setup(&operation, Some("old-connection")));
        assert!(!state.can_reuse_setup(&operation, None));
    }
    let mut mismatched = operation.clone();
    mismatched.tool_catalog = b"changed".to_vec();
    assert_eq!(
        state.try_reuse_setup(&mismatched, &tools, false).await?,
        None
    );
    assert_eq!(
        state.try_reuse_setup(&operation, &tools, false).await?,
        Some(NativeSetupObservation::Ready(target.clone()))
    );
    assert_eq!(observations.current()?.foreground, before);
    if leave_possible_forwarding {
        assert!(matches!(
            state.inputs.recover(&previous_input),
            Err(Error::DeliveryUncertain)
        ));
        assert!(!state.can_reuse_setup(&operation, Some("new-connection")));
    }
    if before == NativeForeground::Running {
        assert!(!state.can_reuse_setup(&operation, Some("new-connection")));
        let session = state
            .live
            .as_ref()
            .and_then(|owner| owner.session.as_ref())
            .ok_or("Missing live session")?;
        let message = ConversationText::parse("follow up".into())?;
        let receipt = tokio::time::timeout(
            Duration::from_secs(3),
            session.steer(&message, Some(&tools.0)),
        )
        .await??;
        assert_eq!(
            receipt,
            Some(NativePromptAcceptance::Inserted {
                native_message_id: "follow-up-id".into()
            })
        );
        assert_eq!(
            observations.current()?.foreground,
            NativeForeground::Running
        );
        turn("turn/completed", "completed")?;
    }
    let recovered = state.setups.observe(&NativeSetupRequest {
        operation_id: operation.operation_id.clone(),
        scope: operation.scope.clone(),
        supply: operation.supply.clone(),
        intent: operation.intent.clone(),
    })?;
    assert_eq!(recovered.connection_id.as_deref(), Some("new-connection"));
    assert!(!recovered.external_tools_applied);
    assert_eq!(
        state
            .live
            .as_ref()
            .and_then(|live| live.tools.as_ref())
            .and_then(crate::NativeToolProvision::applied_external)
            .map(|applied| applied.connection_id.as_str()),
        Some("old-connection")
    );
    assert!(!state.refresh_safe());
    drop(next);
    assert_eq!(
        state.try_reuse_setup(&operation, &tools, false).await?,
        None
    );
    finish(state).await?;
    driver.await??;
    fixture.await??;
    Ok(())
}

#[tokio::test]
async fn deferred_setup_resolves_optional_tools_only_at_the_idle_cut() -> Result<(), TestError> {
    struct Settings {
        saved: AtomicUsize,
        selected: AtomicUsize,
    }
    impl crate::NativeToolsProvider for Settings {
        fn has_pending_external(&self) -> bool {
            true
        }
        fn resolve_external(
            &self,
        ) -> crate::NativeToolsFuture<'_, Option<Arc<dyn crate::NativeToolsProvider>>> {
            Box::pin(async move {
                self.selected
                    .store(self.saved.load(Ordering::SeqCst), Ordering::SeqCst);
                Err(crate::NativeToolsError::new(
                    "End of selection fixture".into(),
                ))
            })
        }
        fn provide<'a>(
            &'a self,
            _: &'a NativeAuthenticationBinding,
        ) -> crate::NativeToolsFuture<'a, crate::NativeToolProvision> {
            Box::pin(async {
                Err(crate::NativeToolsError::new(
                    "Unexpected native provision".into(),
                ))
            })
        }
    }
    let (_saved, mut state, observations) = live_state().await?;
    let live = state.live.as_ref().ok_or("Missing fixture owner")?;
    let operation = NativeSetupOperation {
        operation_id: "next-preparation".into(),
        scope: crate::NativeToolScope {
            agent_id: "agent".into(),
            conversation_id: "conversation".into(),
        },
        supply: HarnessSupply::Managed,
        intent: NativeSetupIntent::Existing(NativeTextTarget {
            snapshot: live.capture.snapshot()?,
            native_session: live
                .capture
                .native_session()?
                .ok_or("Missing fixture session")?,
        }),
        instructions: Default::default(),
        tool_catalog: Vec::new(),
        github_profile: Default::default(),
    };
    let settings = Arc::new(Settings {
        saved: AtomicUsize::new(1),
        selected: AtomicUsize::new(0),
    });
    let auth = Arc::new(CountingProvider(AtomicUsize::new(0)));
    ingest(
        &state,
        &observations,
        "refresh-native",
        json!({"sessionUpdate":"state_update","state":"running"}),
    )?;
    assert!(state.requires_idle_application(&operation, settings.as_ref()));
    let expires_at = tokio::time::Instant::now() + Duration::from_secs(300);
    assert!(matches!(
        state
            .setup(
                operation.clone(),
                auth.clone(),
                settings.clone(),
                expires_at
            )
            .await,
        Err(Error::DeliveryUncertain)
    ));
    assert_eq!(settings.selected.load(Ordering::SeqCst), 0);
    settings.saved.store(2, Ordering::SeqCst);
    ingest(
        &state,
        &observations,
        "refresh-native",
        json!({"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}),
    )?;
    assert!(matches!(
        state
            .setup(operation, auth, settings.clone(), expires_at)
            .await,
        Err(Error::ToolsProvision(_))
    ));
    assert_eq!(settings.selected.load(Ordering::SeqCst), 2);
    finish(state).await
}

#[tokio::test]
async fn startup_wire_observations_do_not_prime_the_actor_ending() -> Result<(), TestError> {
    let (_saved, state, observations) = live_state().await?;
    let running = json!({"sessionUpdate":"state_update","state":"running"});
    let ended = json!({"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"});
    ingest(&state, &observations, "refresh-native", running.clone())?;
    ingest(&state, &observations, "refresh-native", ended.clone())?;
    assert!(state.normal_ending()?.is_none());
    ingest(&state, &observations, "refresh-native", running.clone())?;
    assert_eq!(state.observe()?.foreground, NativeForeground::Running);
    observations.enable_normal_endings()?;
    ingest(&state, &observations, "refresh-native", ended.clone())?;
    assert!(state.normal_ending()?.is_none());
    ingest(&state, &observations, "refresh-native", running)?;
    ingest(&state, &observations, "refresh-native", ended)?;
    assert!(state.normal_ending()?.is_some());
    finish(state).await
}

#[tokio::test]
async fn child_interactions_are_explicitly_unsupported_without_root_occurrences()
-> Result<(), TestError> {
    let saved = tempfile::tempdir()?;
    let storage = NativeStorage::open(saved.path())?;
    let capture = crate::CaptureLog::create(&storage)?;
    capture.bind_native(&NativeConversationId::parse("native".into())?)?;
    let observations = Arc::new(Observations::default());
    observations.bind(
        capture.snapshot()?,
        NativeConversationId::parse("native".into())?,
        true,
    )?;
    let requests: Requests = Arc::default();
    let (sdk, peer) = duplex(65536);
    let (read, write) = tokio::io::split(sdk);
    let outgoing = SinkExt::<String>::sink_map_err(
        FramedWrite::new(write, LinesCodec::new()),
        std::io::Error::other,
    );
    let log = capture.clone();
    let observed = observations.clone();
    let (ingress, mut recorded) = tokio::sync::mpsc::unbounded_channel();
    let incoming = FramedRead::new(read, LinesCodec::new()).map(move |line| {
        let line = line.map_err(std::io::Error::other)?;
        crate::runtime::capture(&line, &|line| observed.record_live(&log, line))
            .map_err(std::io::Error::other)?;
        if line.contains("\"sessionUpdate\"") {
            let _ = ingress.send(());
        }
        Ok::<_, std::io::Error>(line)
    });
    let (ready, rx) = oneshot::channel();
    let done = CancellationToken::new();
    let connection = tokio::spawn(connect(
        Lines::new(outgoing, incoming),
        requests.clone(),
        observations.clone(),
        ready,
        done.clone(),
        storage.workspace(),
        NativeContext::New,
    ));
    let (read, mut write) = tokio::io::split(peer);
    let mut read = BufReader::new(read);
    let initialize = request(&mut read).await?;
    reply(&mut write, &initialize, initialization(2)).await?;
    let new = request(&mut read).await?;
    reply(&mut write, &new, json!({"sessionId":"native"})).await?;
    acknowledge_title(&mut read, &mut write).await?;
    let _session = rx.await??;
    // Stock strict-v2 rendering: terminal is independent and every first call
    // is already an update. Capture ingress, not a timing sleep, is the barrier.
    for update in [
        json!({"sessionUpdate":"state_update","state":"running"}),
        json!({"sessionUpdate":"terminal_update","terminalId":"command","command":"fixture command","cwd":"/project"}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"command","status":"in_progress","content":[{"type":"terminal","terminalId":"command"}]}),
        json!({"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}),
    ] {
        let typed =
            schema::UpdateSessionNotification::new("native", serde_json::from_value(update)?);
        write
            .write_all(
                format!(
                    "{}\n",
                    json!({"jsonrpc":"2.0","method":"session/update","params":typed})
                )
                .as_bytes(),
            )
            .await?;
        recorded.recv().await.ok_or("Missing captured ingress")?;
    }
    assert!(!observations.quiescent());
    write.write_all(format!("{}\n", json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"native","update":{"sessionUpdate":"terminal_update","terminalId":"command","exitStatus":{"exitCode":0,"signal":null}}}})).as_bytes()).await?;
    recorded
        .recv()
        .await
        .ok_or("Missing physical terminal completion")?;
    assert!(observations.quiescent());
    for (session, update) in [
        (
            "native",
            json!({"sessionUpdate":"subagent_update","sessionId":"child","capabilities":{}}),
        ),
        (
            "child",
            json!({"sessionUpdate":"state_update","state":"running"}),
        ),
        (
            "child",
            json!({"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}),
        ),
    ] {
        write.write_all(format!("{}\n", json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,"update":update}})).as_bytes()).await?;
    }
    for (id, method, params) in [
        (
            77,
            "session/request_permission",
            json!({"sessionId":"child","title":"Child permission","options":[{"optionId":"allow","name":"Allow","kind":"allow_once"}]}),
        ),
        (
            78,
            "elicitation/create",
            json!({"sessionId":"child","mode":"form","message":"Child form","requestedSchema":{"type":"object","properties":{},"required":[]}}),
        ),
    ] {
        write
            .write_all(
                format!(
                    "{}\n",
                    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
                )
                .as_bytes(),
            )
            .await?;
        let mut line = String::new();
        read.read_line(&mut line).await?;
        let response: Value = serde_json::from_str(&line)?;
        assert_eq!(response["id"], id);
        assert_eq!(response["error"]["code"], -32602);
        assert!(requests.lock().await.is_empty());
        assert_eq!(
            capture
                .current_boundary()?
                .ok_or("Missing source")?
                .through
                .ok_or("Missing root association")?
                .ordinal(),
            6
        );
        assert!(
            !observations.quiescent(),
            "an unsupported interaction is not work completion"
        );
    }
    done.cancel();
    connection.await??;
    Ok(())
}

#[tokio::test]
async fn refresh_gate_combines_native_calls_child_work_and_input_report_ownership()
-> Result<(), TestError> {
    let (_saved, mut state, observed) = live_state().await?;
    assert!(!state.refresh_safe());
    ingest(
        &state,
        &observed,
        "refresh-native",
        json!({"sessionUpdate":"state_update","state":"running"}),
    )?;
    ingest(
        &state,
        &observed,
        "refresh-native",
        json!({"sessionUpdate":"terminal_update","terminalId":"terminal","command":"fixture command","cwd":"/project"}),
    )?;
    ingest(
        &state,
        &observed,
        "refresh-native",
        json!({"sessionUpdate":"tool_call_update","toolCallId":"terminal","status":"in_progress","content":[{"type":"terminal","terminalId":"terminal"}]}),
    )?;
    ingest(
        &state,
        &observed,
        "refresh-native",
        json!({"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}),
    )?;
    assert!(!state.refresh_safe());
    ingest(
        &state,
        &observed,
        "refresh-native",
        json!({"sessionUpdate":"terminal_update","terminalId":"terminal","exitStatus":{"exitCode":null,"signal":null}}),
    )?;
    assert!(!state.refresh_safe());
    ingest(
        &state,
        &observed,
        "refresh-native",
        json!({"sessionUpdate":"terminal_update","terminalId":"terminal","exitStatus":{"exitCode":0,"signal":null}}),
    )?;
    assert!(state.refresh_safe());
    ingest(
        &state,
        &observed,
        "refresh-native",
        json!({"sessionUpdate":"subagent_update","sessionId":"child"}),
    )?;
    let root_through = state
        .live
        .as_ref()
        .ok_or("Missing owner")?
        .capture
        .current_boundary()?
        .ok_or("Missing boundary")?
        .through;
    ingest(
        &state,
        &observed,
        "child",
        json!({"sessionUpdate":"state_update","state":"idle"}),
    )?;
    assert!(!state.refresh_safe());
    ingest(
        &state,
        &observed,
        "child",
        json!({"sessionUpdate":"state_update","state":"running"}),
    )?;
    ingest(
        &state,
        &observed,
        "child",
        json!({"sessionUpdate":"state_update","state":"idle","stopReason":"end_turn"}),
    )?;
    assert_eq!(
        state
            .live
            .as_ref()
            .ok_or("Missing owner")?
            .capture
            .current_boundary()?
            .ok_or("Missing boundary")?
            .through,
        root_through,
        "child lifecycle does not rewrite or append root originals"
    );
    assert!(state.refresh_safe());
    let input = NativeInputOperation {
        operation_id: "input".into(),
        target: NativeTextTarget {
            snapshot: state
                .live
                .as_ref()
                .ok_or("Missing owner")?
                .capture
                .snapshot()?,
            native_session: NativeConversationId::parse("refresh-native".into())?,
        },
        text: ConversationText::parse("already accepted".into())?,
    };
    state.inputs.begin(&input)?;
    assert!(!state.refresh_safe());
    state
        .inputs
        .completed("input", NativePromptAcceptance::Steered)?;
    assert!(
        !state.refresh_safe(),
        "known pickup remains owned until report acknowledgement"
    );
    state
        .inputs
        .release_reported("input", &NativePromptAcceptance::Steered)?;
    assert!(state.refresh_safe());
    finish(state).await
}

#[tokio::test]
async fn cancelled_project_publication_waiter_retains_physical_completion() -> Result<(), TestError>
{
    let saved = tempfile::tempdir()?;
    let storage = NativeStorage::open(saved.path())?;
    let mut state = state(storage.clone())?;
    let worker = storage.clone();
    let (started, entered) = oneshot::channel();
    let (release, released) = std::sync::mpsc::channel();
    state.project_write = Some(tokio::task::spawn_blocking(move || {
        let _ = started.send(());
        released.recv().map_err(|_| Error::Storage)?;
        worker.publish_project_instructions("selected project instructions\n")
    }));
    entered.await?;
    {
        let partial = state.retire();
        tokio::pin!(partial);
        std::future::poll_fn(|cx| {
            assert!(partial.as_mut().poll(cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
    }
    assert!(state.project_write.is_some());
    release.send(())?;
    assert_eq!(state.retire().await?, Retirement::NoNativeStarted);
    assert!(state.project_write.is_none());
    assert_eq!(
        std::fs::read_to_string(storage.workspace().join("AGENTS.md"))?,
        "selected project instructions\n"
    );
    Ok(())
}
