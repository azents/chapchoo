use super::*;
use chapchoo_domain::LaunchCapture;
use chapchoo_persistence::{
    ConversationInputPreparation, ConversationMessageRole, ConversationMessageWindow,
    CurrentMessagePageRequest, RetainedCaption, VoiceCallAction as Action,
    VoiceCallOutcome as Outcome, VoiceCallScope, VoiceContextRequest,
};

async fn exercise(
    store: &Store,
    f: &Fixture,
    mut fixture_sql: impl FnMut(&str) -> Result<(), TestError>,
) -> Result<(), TestError> {
    let owner = f.owner.digest();
    let other = f.other.digest();
    let key = f.connector.digest();
    let source = f.source(&key);
    let input = store
        .accept_conversation_input(
            &owner,
            &AcceptConversationInput {
                agent_id: f.agent.id.clone(),
                conversation_id: None,
                request_id: "voice-setup".into(),
                target: ConversationTarget::NotStarted,
                text: ConversationText::parse("Prepare existing conversation".into())?,
            },
            f.now,
        )
        .await?;
    let id = input.conversation_id.as_str();
    let route = store
        .resolve_connector_route(&f.agent.computer.id)
        .await?
        .ok_or("Missing fixture route")?;
    let snap = snapshot("voice-source")?;
    store
        .bind_conversation_source(
            &source,
            &SourceBinding {
                conversation_id: id.into(),
                expected_previous: None,
                snapshot: snap.clone(),
                native_session: NativeConversationId::parse("voice-thread".into())?,
            },
        )
        .await?;
    store
        .complete_conversation_source(&source, id, &snap, None)
        .await?;
    let setup = ConversationInputPreparation {
        agent_id: &f.agent.id,
        conversation_id: id,
        operation_id: &input.id,
    };
    let claim = f.claim(store, id, &input.id).await?;
    store
        .begin_conversation_input_preparation(&owner, &route, &setup, f.now, &claim)
        .await?;
    store
        .begin_execution_authentication(
            &source,
            &setup,
            None,
            Some(&LaunchCapture {
                snapshot: snap,
                through: None,
            }),
        )
        .await?;
    let scope = |tab| VoiceCallScope {
        agent_id: &f.agent.id,
        conversation_id: id,
        tab_id: tab,
    };
    let policy = DirectoryPolicy::default();
    let start = || Action::Start {
        route: &route,
        attempt: "first",
    };
    assert!(
        store
            .voice_call((&other).into(), scope("first-tab"), start(), policy)
            .await
            .is_err()
    );
    let (left, right) = tokio::join!(
        store.voice_call((&owner).into(), scope("left"), start(), policy),
        store.voice_call((&owner).into(), scope("right"), start(), policy)
    );
    let (call, expires, win, lose) = match (left?, right?) {
        (
            Outcome::Admitted {
                call,
                expires_at,
                remaining_ms,
            },
            Outcome::Busy,
        ) => {
            assert_eq!(remaining_ms, policy.component_validity_ms);
            (call, expires_at, "left", "right")
        }
        (
            Outcome::Busy,
            Outcome::Admitted {
                call,
                expires_at,
                remaining_ms,
            },
        ) => {
            assert_eq!(remaining_ms, policy.component_validity_ms);
            (call, expires_at, "right", "left")
        }
        _ => return Err("Expected exactly one admission".into()),
    };
    let grant = store
        .voice_execution_grant(&source, &f.agent.id, id, &call)
        .await?;
    assert_eq!(grant.native_session.as_str(), "voice-thread");
    assert_eq!(grant.operation_id, input.id);
    assert_eq!(grant.execution_id, f.execution);
    assert!(grant.startup.is_none());
    assert!(
        store
            .voice_execution_context(
                &source,
                &f.agent.id,
                id,
                &call,
                VoiceContextRequest::Prepare
            )
            .await
            .is_err()
    );
    fixture_sql(
        r#"INSERT INTO project_instruction_evidence
        (operation_id,agent_id,conversation_id,execution_id,sources_json,rendered_document,owner_content,tool_catalog,applied_snapshot,applied_native_session,applied_at,created_at)
        SELECT k.launch_operation_id,v.agent_id,v.id,k.execution_id,
          '{"sources":[{"kind":"owner","text":"Use a formal tone."}]}',
          '', 'Use a formal tone.', '',k.source_snapshot,k.native_session_id,1,1
        FROM conversation_voice_calls k JOIN conversations v ON v.id=k.conversation_id
        WHERE k.retired_at IS NULL"#,
    )?;
    let prepared = store
        .voice_execution_context(
            &source,
            &f.agent.id,
            id,
            &call,
            VoiceContextRequest::Prepare,
        )
        .await?
        .startup
        .ok_or("Missing verified startup context")?;
    assert_eq!(prepared.applied_operation_id, input.id);
    assert_eq!(prepared.instructions.sources[0].text, "Use a formal tone.");
    assert!(
        store
            .voice_execution_context(
                &source,
                &f.agent.id,
                id,
                &call,
                VoiceContextRequest::ValidateApplied(&input.id),
            )
            .await?
            .startup
            .is_none()
    );
    let bound = store
        .bind_voice_hangup(&source, &f.agent.id, id, &input.id)
        .await?;
    assert_eq!(bound, call);
    let unrelated_launch = f.agent.id.replacen("AG", "CO", 1);
    assert!(
        store
            .bind_voice_hangup(&source, &f.agent.id, id, &unrelated_launch)
            .await
            .is_err(),
    );
    let inspect = || Action::Inspect {
        call: &call,
        route: &route,
    };
    assert_eq!(
        store
            .voice_call((&owner).into(), scope(win), inspect(), policy)
            .await?,
        Outcome::Inspected {
            execution_id: f.execution.clone(),
            expires_at: expires
        }
    );
    assert!(
        store
            .voice_call((&owner).into(), scope(lose), inspect(), policy)
            .await
            .is_err()
    );
    assert!(grant.remaining_ms > 0 && grant.remaining_ms <= policy.component_validity_ms);
    let retained = |assistant: &'static str| {
        [
            RetainedCaption {
                segment: 1,
                assistant: false,
                text: "Synthetic user speech",
            },
            RetainedCaption {
                segment: 2,
                assistant: true,
                text: assistant,
            },
        ]
    };
    let read = |window| {
        store.current_message_page(
            &owner,
            CurrentMessagePageRequest {
                agent_id: &f.agent.id,
                team_id: None,
                expected_conversation_id: Some(id),
                exact_conversation_id: Some(id),
                cached_head: None,
                window,
                limit: 25,
            },
            f.now,
        )
    };
    let starting_head = read(ConversationMessageWindow::Latest)
        .await?
        .region
        .through;
    let first = retained("Synthetic reply");
    assert!(
        store
            .voice_call(
                (&owner).into(),
                scope(lose),
                Action::Retain {
                    call: &call,
                    route: &route,
                    captions: &first
                },
                policy,
            )
            .await
            .is_err()
    );
    store
        .voice_call(
            (&owner).into(),
            scope(win),
            Action::Retain {
                call: &call,
                route: &route,
                captions: &first,
            },
            policy,
        )
        .await?;
    let initial = read(ConversationMessageWindow::Latest).await?.region;
    assert_eq!(initial.through, starting_head + 2);
    let segment_id = &initial
        .messages
        .last()
        .ok_or("Missing captured reply")?
        .receipt
        .id;
    let interrupted = "Synthetic reply with **unfinished** words";
    for captions in [&retained(interrupted)[..], &first[..], &[][..]] {
        store
            .voice_call(
                (&owner).into(),
                scope(win),
                Action::Retain {
                    call: &call,
                    route: &route,
                    captions,
                },
                policy,
            )
            .await?;
    }
    let refreshed = read(ConversationMessageWindow::After {
        order: initial.through,
        through: None,
    })
    .await?;
    assert!(refreshed.reset);
    let reply = refreshed
        .region
        .messages
        .last()
        .ok_or("Missing updated reply")?;
    assert_eq!(reply.receipt.role, ConversationMessageRole::Agent);
    assert_eq!(&reply.receipt.id, segment_id);
    assert_eq!(reply.caption_body.as_deref(), Some(interrupted));
    let speech = &refreshed.region.messages[refreshed.region.messages.len() - 2];
    assert_eq!(speech.receipt.role, ConversationMessageRole::User);
    assert_eq!(
        speech.caption_body.as_deref(),
        Some("Synthetic user speech")
    );
    assert!(speech.receipt.source_input_id.is_none());
    assert!(
        store
            .voice_execution_grant(&source, &f.other_agent, id, &call)
            .await
            .is_err()
    );
    assert!(matches!(
        store
            .voice_call((&owner).into(), scope(win), start(), policy)
            .await?,
        Outcome::Current {
            call: current, expires_at, remaining_ms
        } if current == call && expires_at == expires && (1..=policy.component_validity_ms).contains(&remaining_ms)
    ));
    assert!(
        store
            .voice_call(
                (&owner).into(),
                scope(lose),
                Action::End { call: &call },
                policy
            )
            .await
            .is_err()
    );
    assert!(matches!(
        store
            .voice_call(
                (&owner).into(),
                scope(win),
                Action::Renew {
                    call: &call,
                    route: &route
                },
                policy
            )
            .await?,
        Outcome::Current { .. }
    ));
    // Simulate the elapsed DB deadline without a sleep or a client clock.
    fixture_sql(
        "UPDATE conversation_voice_calls SET admitted_at=1,expires_at=2 WHERE retired_at IS NULL",
    )?;
    assert_eq!(
        store
            .voice_call((&owner).into(), scope(win), start(), policy)
            .await?,
        Outcome::Retired
    );
    let next = || Action::Start {
        route: &route,
        attempt: "explicit-next",
    };
    let Outcome::Admitted { call: second, .. } = store
        .voice_call((&owner).into(), scope(lose), next(), policy)
        .await?
    else {
        return Err("No successor admission".into());
    };
    assert_ne!(second, call);
    let stale = retained("Stale response from original call, not to be kept");
    assert_eq!(
        store
            .voice_call(
                (&owner).into(),
                scope(win),
                Action::Retain {
                    call: &call,
                    route: &route,
                    captions: &stale
                },
                policy,
            )
            .await?,
        Outcome::Retired
    );
    let reopened = read(ConversationMessageWindow::Latest).await?.region;
    assert_eq!(reopened.through, initial.through);
    assert_eq!(
        reopened
            .messages
            .last()
            .and_then(|m| m.caption_body.as_deref()),
        Some(interrupted)
    );
    assert!(
        store
            .retire_bound_voice_call(&source, &f.agent.id, id, &bound, &input.id)
            .await
            .is_err(),
        "A delayed hang-up must not retarget the successor",
    );
    assert!(
        store
            .voice_execution_grant(&source, &f.agent.id, id, &call)
            .await
            .is_err()
    );
    assert_eq!(
        store
            .voice_call(
                (&owner).into(),
                scope(win),
                Action::End { call: &call },
                policy
            )
            .await?,
        Outcome::Retired
    );
    assert!(matches!(
        store
            .voice_call(
                (&owner).into(),
                scope(lose),
                Action::Renew {
                    call: &second,
                    route: &route
                },
                policy
            )
            .await?,
        Outcome::Current { .. }
    ));
    let second_bound = store
        .bind_voice_hangup(&source, &f.agent.id, id, &input.id)
        .await?;
    assert_eq!(second_bound, second);
    store
        .retire_bound_voice_call(&source, &f.agent.id, id, &second_bound, &input.id)
        .await?;
    assert_eq!(
        store
            .voice_call(
                (&owner).into(),
                scope(lose),
                Action::ObserveRetirement { call: &second },
                policy,
            )
            .await?,
        Outcome::Retired
    );
    assert!(
        store
            .bind_voice_hangup(&source, &f.agent.id, id, &input.id)
            .await
            .is_err()
    );
    assert_eq!(
        store
            .voice_call(
                (&owner).into(),
                scope(lose),
                Action::End { call: &second },
                policy
            )
            .await?,
        Outcome::Retired
    );
    assert_eq!(
        store
            .voice_call((&owner).into(), scope(lose), next(), policy)
            .await?,
        Outcome::Retired
    );
    let for_attempt = |attempt| Action::Start {
        attempt,
        route: &route,
    };
    let Outcome::Admitted { call: original, .. } = store
        .voice_call(
            (&owner).into(),
            scope(win),
            for_attempt("before-replacement"),
            policy,
        )
        .await?
    else {
        return Err("Expected a call before launch replacement".into());
    };
    // Same thread, Computer and credential, but a new native launch. The
    // change is synthetic; the renewal uses the production Store transaction.
    fixture_sql(
        "UPDATE execution_authentication_applications SET is_current=FALSE WHERE operation_id=(SELECT launch_operation_id FROM conversation_voice_calls WHERE retired_at IS NULL);
         INSERT INTO execution_authentication_applications(operation_id,execution_id,agent_id,conversation_id,authentication_id,selection_request_id,is_current,admitted_at)
         SELECT agent_id,execution_id,agent_id,conversation_id,authentication_id,selection_request_id,TRUE,admitted_at+1 FROM execution_authentication_applications WHERE operation_id=(SELECT launch_operation_id FROM conversation_voice_calls WHERE retired_at IS NULL)",
    )?;
    let renew = |call| Action::Renew {
        call,
        route: &route,
    };
    assert!(
        store
            .voice_execution_grant(&source, &f.agent.id, id, &original)
            .await
            .is_err()
    );
    assert_eq!(
        store
            .voice_call((&owner).into(), scope(win), renew(&original), policy)
            .await?,
        Outcome::Retired
    );
    assert_eq!(
        store
            .voice_call(
                (&owner).into(),
                scope(win),
                for_attempt("before-replacement"),
                policy
            )
            .await?,
        Outcome::Retired
    );
    let Outcome::Admitted { call: active, .. } = store
        .voice_call(
            (&owner).into(),
            scope(win),
            for_attempt("before-logout"),
            policy,
        )
        .await?
    else {
        return Err("Expected a call on the replacement launch".into());
    };
    fixture_sql("UPDATE connector_connections SET expires_at=1")?;
    for action in [
        for_attempt("expired-host"),
        Action::Inspect {
            call: &active,
            route: &route,
        },
    ] {
        assert!(matches!(
            store
                .voice_call((&owner).into(), scope(win), action, policy)
                .await,
            Err(StoreError::Conflict)
        ));
    }
    assert!(store.agent(&owner, &f.agent.id, now()?).await.is_ok());
    store.logout_session(&owner, now()?).await?;
    assert!(
        store
            .voice_execution_grant(&source, &f.agent.id, id, &active)
            .await
            .is_err()
    );
    assert!(matches!(
        store
            .voice_call((&owner).into(), scope(win), renew(&active), policy)
            .await,
        Err(StoreError::Unauthenticated)
    ));
    Ok(())
}

#[test]
fn sqlite_call_device_fence() -> Result<(), TestError> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("voice.sqlite");
    let cipher = cipher()?;
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let mut cx = diesel::SqliteConnection::establish(path.to_str().ok_or("Invalid path")?)?;
    tokio::runtime::Runtime::new()?.block_on(async {
        let store = Store::connect_sqlite(path, cipher).await?;
        let f = fixture(&store).await?;
        exercise(&store, &f, |q| Ok(cx.batch_execute(q)?)).await
    })
}

#[test]
fn postgres_call_device_fence() -> Result<(), TestError> {
    let _lock = POSTGRES_CONVERSATION_LOCK
        .lock()
        .map_err(|_| "Fixture lock poisoned")?;
    let base = std::env::var("CHAPCHOO_TEST_POSTGRES_URL")
        .map_err(|_| "Disposable PostgreSQL is required")?;
    let mut control = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&base)?;
    let schema = format!("voice_fence_{}", std::process::id());
    control.batch_execute(&format!("CREATE SCHEMA {schema}"))?;
    let sep = if base.contains('?') { '&' } else { '?' };
    let url = format!("{base}{sep}options=-csearch_path%3D{schema}");
    let result = (|| -> Result<(), TestError> {
        let cipher = cipher()?;
        prepare_postgres(
            &url,
            &cipher,
            chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
        )?;
        let mut cx = AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url)?;
        tokio::runtime::Runtime::new()?.block_on(async {
            let store = Store::connect_postgres(url, cipher).await?;
            let f = fixture(&store).await?;
            exercise(&store, &f, |q| {
                std::thread::scope(|s| {
                    s.spawn(|| -> Result<(), TestError> { Ok(cx.batch_execute(q)?) })
                        .join()
                        .map_err(|_| "Fixture SQL worker failed")?
                })
            })
            .await
        })
    })();
    support::combine(
        result,
        control
            .batch_execute(&format!("DROP SCHEMA {schema} CASCADE"))
            .map_err(Into::into),
    )
    .map(|_| ())
}
