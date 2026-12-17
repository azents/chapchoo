//! Real Control stream and supported SDK with an isolated synthetic HTTP service.
mod docker;
use super::*;
use crate::test_support;
use base64::{Engine, engine::general_purpose::URL_SAFE};
use chapchoo_crypto::{BootstrapProviderPermit, CredentialCipher, PasswordCost, RootKey};
use chapchoo_domain::Password;
use chapchoo_persistence::{Store, prepare_sqlite};
use chapchoo_rpc::{ComponentAuthenticationServices, ComponentConnectionServices};
use chapchoo_service::{
    AcceptanceTime, AccountsConfig, AccountsService, ComputerRequest, ComputersService,
    CreationOutcome, PasswordWork, SessionPolicy,
};
use http::{Method, Request as HttpRequest, Response as HttpResponse};
use http_body_util::BodyExt;
use kube::{Client, client::Body};
use serde_json::{Value, json};
use std::{collections::BTreeMap, convert::Infallible, sync::Mutex};
use tokio::net::TcpListener;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::transport::Server;

async fn assert_unverified_command_failed(
    connections: &ComponentConnectionServices,
    app: &ComputersService,
    provider_id: &str,
    actor: &chapchoo_crypto::SecretDigest,
    request: ComputerRequest<'_>,
) -> Result<(), AppError> {
    let route = app
        .resolve_provider_route(provider_id)
        .await?
        .ok_or("Expected current Provider route")?;
    let owner = wire::ExpectedOwner {
        instance_id: route.component.control_id,
        connection_id: route.component.connection_id,
    };
    let snapshot = app.delivery_snapshot(Some(actor), request, None).await?;
    let computer = wire::ComputerContext {
        computer_id: snapshot.computer.id,
        request_id: snapshot.computer.current_request_id,
        execution_id: snapshot
            .computer
            .current_execution_id
            .or(snapshot.computer.expected_old_execution_id)
            .unwrap_or_default(),
    };
    let invocation = connections
        .converge_provider(
            provider_id,
            &owner,
            &computer,
            tokio::time::Instant::now() + Duration::from_secs(10),
        )
        .await?;
    assert_eq!(
        invocation.outcome,
        wire::ForwardingOutcome::Completed as i32
    );
    let reply = invocation.result.ok_or("Expected exact Provider reply")?;
    assert_eq!(reply.outcome, wire::CommandOutcome::Failed as i32);
    let identity = reply.identity.ok_or("Expected correlated Provider call")?;
    assert_eq!(identity.request_id, computer.request_id);
    assert_eq!(identity.connection_id, owner.connection_id);
    Ok(())
}

#[tokio::test]
async fn propagated_loop_error_waits_for_its_started_effect_before_returning()
-> Result<(), AppError> {
    let (release, released) = tokio::sync::oneshot::channel();
    let (completed, completion) = tokio::sync::oneshot::channel();
    let mut owned = Box::pin(own_effects(async |effects| {
        let _waiter = effects.start(async move {
            let _ = released.await;
            let _ = completed.send(7);
        })?;
        Err::<(), AppError>(std::io::Error::other("Private loop failure").into())?;
        Ok(())
    }));
    std::future::poll_fn(|context| {
        assert!(
            owned.as_mut().poll(context).is_pending(),
            "The loop failure must not drop an unfinished SDK task"
        );
        std::task::Poll::Ready(())
    })
    .await;
    release.send(()).map_err(|_| "Effect was cancelled")?;
    let failure = owned.await.err().ok_or("Missing primary failure")?;
    assert_eq!(failure.to_string(), "Private loop failure");
    assert_eq!(completion.await?, 7);
    Ok(())
}

#[tokio::test]
async fn provider_stream_creates_pod_only_after_acknowledged_original_resource_uids()
-> Result<(), AppError> {
    let dir = tempfile::tempdir()?;
    test_support::scope(async |fixture| {
    let path = dir.path().join("provider.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([39; 32]),
    )?)?);
    prepare_sqlite(&path, &cipher, chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"))?;
    let setup = BearerSecret::generate()?;
    let owner = cipher.issue_provider_bootstrap("provider")?;
    let proof = BootstrapProviderPermit::new("provider".into())?.authenticated();
    let auth_config=chapchoo_rpc::ProviderBootstrapConfig { secret_key_provider_ids:vec!["provider".into()], ..Default::default() };
    let authenticator=Arc::new(chapchoo_rpc::ProviderAuthenticator::new(auth_config,cipher.clone(),None)?);
    let store = Store::connect_sqlite(path, cipher).await?;
    let app = Arc::new(ComputersService::new(store.clone()));
    let accounts = AccountsService::new(
        store.clone(),
        PasswordWork::new(1, PasswordCost::new(10)?)?,
        None,
        AccountsConfig {
            general_web_url: "http://localhost:3000".into(),
            setup_proof: Some(setup.digest()),
            session_policy: SessionPolicy::default(),
        },
    )?;
    let user = accounts
        .initialize(
            &setup,
            chapchoo_domain::EmailAddress::parse("provider@example.invalid")?,
            Password::parse("Aa1!fixture-provider".into())?,
            AcceptanceTime::System,
            None,
        )
        .await?;
    let authentication_id = test_support::authentication(&store, &user.token.digest(), AcceptanceTime::System.now()?).await?;
    let team = accounts
        .list_teams(&user.token.digest(), AcceptanceTime::System.now()?)
        .await?
        .remove(0);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let endpoint = format!("http://{}", listener.local_addr()?);
    let peer_listener = TcpListener::bind("127.0.0.1:0").await?;
    let control = app
        .register_control(&format!("http://{}", peer_listener.local_addr()?))
        .await?;
    let connections = ComponentConnectionServices::new(
        app.clone(),
        control.id.clone(),
        Arc::new(std::sync::atomic::AtomicBool::new(true)),
    );
    let authentication = ComponentAuthenticationServices::new(app.clone(), control.id.clone(), connections.clone()).with_provider_authenticator(authenticator);
    let cleanup_app = app.clone();
    let cleanup_control = control.id.clone();
    let cleanup_connections = connections.clone();
    fixture.cleanup(async move {
        let primary = cleanup_app.drain_control(&cleanup_control).await.map_err(Into::into);
        let cleanup = cleanup_connections.drain().await.map_err(Into::into);
        test_support::completed(primary, cleanup)
    });
    let stopped = fixture.shutdown();
    fixture.server(
        Server::builder()
            .add_service(authentication.provider_server())
            .add_service(connections.provider_server())
            .serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
                let _ = stopped.await;
            }),
    );
    let peer = chapchoo_rpc::PeerServices::new(app.clone(), connections.clone());
    let stopped_peer = fixture.shutdown();
    fixture.server(
        Server::builder()
            .add_service(peer.server())
            .serve_with_incoming_shutdown(TcpListenerStream::new(peer_listener), async {
                let _ = stopped_peer.await;
            }),
    );
    let request_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let requests = request_count.clone();
    let objects = Arc::new(Mutex::new(BTreeMap::<String, Value>::new()));
    let substrate = objects.clone();
    let created = Arc::new(Mutex::new(Vec::<String>::new()));
    let failures = Arc::new(Mutex::new(Vec::<String>::new()));
    let calls = created.clone();
    let violations = failures.clone();
    let database = app.clone();
    let finalizer = Arc::new(Mutex::new(None::<(String, Option<tokio::time::Instant>)>));
    let delayed_finalizer = finalizer.clone();
    let deletions = Arc::new(Mutex::new(BTreeMap::<String, usize>::new()));
    let deleted = deletions.clone();
    let lose_pod_response = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let lose_next = lose_pod_response.clone();
    let pending_pod = Arc::new(Mutex::new(None::<(String, Value)>));
    let pending_create = pending_pod.clone();
    let current_owner = user.token.digest();
    let current_team = team.id.clone();
    let service = tower::service_fn(move |request: HttpRequest<Body>| {
        requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let objects = objects.clone();
        let calls = calls.clone();
        let violations = violations.clone();
        let database = database.clone();
        let finalizer = finalizer.clone();
        let deletions = deletions.clone();
        let actor = current_owner.clone();
        let team_id = current_team.clone();
        let lose_next = lose_next.clone();
        let pending_create = pending_create.clone();
        async move {
            let method = request.method().clone();
            let path = request.uri().path().to_owned();
            let watch = request
                .uri()
                .query()
                .is_some_and(|q| q.contains("watch=true"));
            let watch_name = request.uri().query().and_then(|query| {
                url::form_urlencoded::parse(query.as_bytes())
                    .find(|(key, _)| key == "fieldSelector")
                    .and_then(|(_, value)| value.strip_prefix("metadata.name=").map(str::to_owned))
            });
            let bytes = request
                .into_body()
                .collect()
                .await
                .map(|b| b.to_bytes())
                .unwrap_or_default();
            let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let mut code = 200;
            let response = if method == Method::POST {
                let kind = body["kind"].as_str().unwrap_or("").to_owned();
                if kind == "Secret" || kind == "Pod" {
                    let agents = database
                        .agents(&actor, &team_id, None, 20, AcceptanceTime::System)
                        .await;
                    let valid =
                        if let Ok(agents) = agents {
                            if let Some(agent) = agents.iter().find(|a| {
                                body["metadata"]["annotations"]["chapchoo.com/computer"].as_str()
                                    == Some(&a.computer.id)
                            }) {
                                if let Ok(snapshot) = database
                                    .delivery_snapshot(
                                        Some(&actor),
                                        ComputerRequest {
                                            computer_id: &agent.computer.id,
                                            request_id: &agent.computer.current_request_id,
                                        },
                                        None,
                                    )
                                    .await
                                {
                                    snapshot.resources.iter().any(|r| {
                                        r.kind() == chapchoo_domain::ManagedResourceKind::Pvc && r.identity().is_some()
                                    }) && (kind != "Pod"
                                        || snapshot.resources.iter().any(|r| {
                                            r.kind() == chapchoo_domain::ManagedResourceKind::BootstrapSecret
                                                && r.identity().is_some()
                                        }))
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                    if !valid && let Ok(mut violations) = violations.lock() {
                        violations.push(kind.clone());
                    }
                }
                if let Ok(mut calls) = calls.lock() {
                    calls.push(kind.clone());
                }
                let mut response = body;
                response["metadata"]["uid"] = json!(format!("uid-{kind}"));
                response["metadata"]["resourceVersion"] = json!("opaque-current");
                if kind == "Pod" {
                    response["status"] = json!({"phase":"Running"});
                }
                let key = format!(
                    "{path}/{}",
                    response["metadata"]["name"].as_str().unwrap_or("")
                );
                if kind == "Pod" && lose_next.swap(false, std::sync::atomic::Ordering::SeqCst) {
                    if let Ok(mut pending) = pending_create.lock() {
                        *pending = Some((key, response));
                    }
                    code = 500;
                    json!({"apiVersion":"v1","kind":"Status","status":"Failure","reason":"InternalError","code":500})
                } else {
                    if kind == "Pod"
                        && let Ok(mut pending) = pending_create.lock()
                        && let Some((name, pod)) = pending.take()
                        && let Ok(mut objects) = objects.lock()
                    {
                        objects.insert(name, pod);
                    }
                    if let Ok(mut objects) = objects.lock() {
                        if let std::collections::btree_map::Entry::Vacant(slot) = objects.entry(key) {
                            slot.insert(response.clone());
                            code = 201;
                        } else {
                            code = 409;
                            response = json!({"apiVersion":"v1","kind":"Status","status":"Failure","reason":"AlreadyExists","code":409});
                        }
                    }
                    response
                }
            } else if watch {
                let pod = objects
                    .lock()
                    .ok()
                    .and_then(|objects| objects.values().find(|v| v["kind"] == "Pod"
                        && v["metadata"]["name"].as_str() == watch_name.as_deref()).cloned());
                let watch_lost = finalizer.lock().is_ok_and(|gate| {
                    gate.as_ref().is_some_and(|(target, _)| {
                        target.rsplit('/').next() == watch_name.as_deref()
                    })
                });
                if let Some(mut pod) = pod.filter(|_| !watch_lost) {
                    pod["status"] = json!({"phase":"Succeeded","containerStatuses":[{"name":"computer-connector","image":"fixture","imageID":"fixture-id","ready":false,"restartCount":0,"state":{"terminated":{"containerID":"containerd://fixture","exitCode":0,"reason":"Completed","finishedAt":"2026-11-02T00:00:00Z"}}}]});
                    json!({"type":"DELETED","object":pod})
                } else {
                    json!({"type":"ERROR","object":{"apiVersion":"v1","kind":"Status","code":410,"reason":"Expired"}})
                }
            } else if method == Method::DELETE {
                if let Ok(mut calls) = deletions.lock() {
                    *calls.entry(path.clone()).or_default() += 1;
                }
                let delayed = if let Ok(mut finalizer) = finalizer.lock()
                    && let Some((target, started)) = finalizer.as_mut()
                    && target == &path
                {
                    started.get_or_insert_with(tokio::time::Instant::now);
                    true
                } else {
                    false
                };
                if !delayed && let Ok(mut objects) = objects.lock() {
                    objects.remove(&path);
                }
                json!({"apiVersion":"v1","kind":"Status","status":"Success"})
            } else {
                let finalized = if let Ok(finalizer) = finalizer.lock()
                    && let Some((target, Some(started))) = finalizer.as_ref()
                {
                    target == &path && started.elapsed() >= Duration::from_secs(11)
                } else {
                    false
                };
                if finalized && let Ok(mut objects) = objects.lock() {
                    objects.remove(&path);
                }
                match objects
                    .lock()
                    .ok()
                    .and_then(|objects| objects.get(&path).cloned())
                {
                    Some(value) => value,
                    None => {
                        code = 404;
                        json!({"apiVersion":"v1","kind":"Status","status":"Failure","reason":"NotFound","code":404})
                    }
                }
            };
            let mut response = HttpResponse::new(Body::from(response.to_string().into_bytes()));
            *response.status_mut() =
                http::StatusCode::from_u16(code).unwrap_or(http::StatusCode::INTERNAL_SERVER_ERROR);
            Ok::<_, Infallible>(response)
        }
    });
    let adapter = Kubernetes::new(
        Client::new(service, "fixture"),
        chapchoo_kubernetes::Config {
            namespace: "fixture".into(),
            image: "computer:fixture".into(),
            image_pull_policy: "IfNotPresent".into(),
            storage_class: None,
            storage_request: "1Gi".into(),
            saved_mount: "/saved".into(),
            service_account: "computer".into(),
            cpu_request: "100m".into(),
            memory_request: "128Mi".into(),
            cpu_limit: "1".into(),
            memory_limit: "1Gi".into(),
        },
    )?;
    let stop = CancellationToken::new();
    let provider_stop = stop.clone();
    let key = app.exchange_bootstrap_provider(&proof,"Fixture",chapchoo_service::ProviderCapabilities { create:true,start:true,stop:true,restart:true }, &chapchoo_domain::ProviderSubstrate::Kubernetes,&key_request_id()?,AcceptanceTime::System).await?;
    let assigned_provider = key.provider_id;
    let key = key.key;
    let provider_credential=key.token.digest();
    let component_key = wire::ComponentKey {
        token: key.token.expose().into(),
        issued_at: None,
        expires_at: Some(prost_types::Timestamp { seconds:key.expires_at/1000,nanos:0 }),
        proactive_after: Some(prost_types::Timestamp {
            seconds: key.proactive_after / 1000,
            nanos: 0,
        }),
    };
    let component_key = wire::ProviderCredentials {
        provider_id: assigned_provider.clone(),
        key: Some(component_key),
    };
    let channel = super::endpoint(&endpoint)?.connect_lazy();
    let provider_endpoint = endpoint.clone();
    let provider = fixture.worker(stop.clone(), async move {
        stream_loop(
            channel,
            &provider_endpoint,
            crate::provider_auth::ProviderAuth::fixture(owner.expose().into()),
            crate::provider_auth::configuration("provider","Fixture",wire::ProviderKind::Kubernetes,None),
            component_key,
            Arc::new(Adapter::Kubernetes(Arc::new(adapter))),
            provider_stop,
        )
        .await
    });
    let route = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(route) = app.resolve_provider_route(&assigned_provider).await? {
                return Ok::<_, AppError>(route);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await??;
    let images = app.agent_profile_images(&user.token.digest(), None, 1, AcceptanceTime::System).await?;
    let CreationOutcome::Present(agent) = app
        .create_cloud_agent(
            &user.token.digest(),
            &chapchoo_service::CreateCloudAgent {
                team_id: team.id.clone(),
                request_id: "create".into(),
                authentication_id: authentication_id.clone(),
                provider_id: assigned_provider.clone(),
                name: "Fixture".into(),
                profile: chapchoo_service::CreateAgentProfile {
                    handle: "fixture-agent".into(),
                    image_id: images[0].id.clone(),
                    palette_key: "sage".into(),
                },
            },
            AcceptanceTime::System,
        )
        .await?
    else {
        return Err("Missing Agent".into());
    };
    assert_eq!(route.component.control_id, control.id);
    let delivery = chapchoo_rpc::PeerDelivery::new(app.clone());
    // Deleting a reserved but never-admitted preparation consumes existing
    // definitive non-allocation evidence, without any create/delete submission.
    let CreationOutcome::Present(unstarted) = app
        .create_cloud_agent(
            &user.token.digest(),
            &chapchoo_service::CreateCloudAgent {
                team_id: team.id.clone(),
                request_id: "never-started".into(),
                authentication_id: authentication_id.clone(),
                provider_id: assigned_provider.clone(),
                name: "Unstarted fixture".into(),
                profile: chapchoo_service::CreateAgentProfile {
                    handle: "unstarted-agent".into(),
                    image_id: images[0].id.clone(),
                    palette_key: "sage".into(),
                },
            },
            AcceptanceTime::System,
        )
        .await?
    else {
        return Err("Unstarted Agent missing".into());
    };
    let unstarted_source = chapchoo_service::ProviderSource {
        provider_id: &assigned_provider,
        control_id: &route.component.control_id,
        connection_id: &route.component.connection_id,
        credential: &provider_credential,
    };
    app.reserve_execution(
        &unstarted_source,
        ComputerRequest {
            computer_id: &unstarted.computer.id,
            request_id: "never-started",
        },
        &chapchoo_domain::NativeScope::kubernetes("fixture".into())?,
    )
    .await?;
    app.request_lifecycle(
        &user.token.digest(),
        &unstarted.id,
        &chapchoo_service::LifecycleRequest {
            request_id: "delete-never-started".into(),
            expected_request_id: "never-started".into(),
            action: chapchoo_domain::LifecycleAction::Delete,
        },
        AcceptanceTime::System,
    )
    .await?;
    connections.reconcile_once(&delivery).await?;
    assert!(
        app.agent(&user.token.digest(), &unstarted.id, AcceptanceTime::System)
            .await
            .is_err_and(|error| error.reason() == chapchoo_service::DomainReason::NotFound)
    );
    let observed = app
        .agent(&user.token.digest(), &agent.id, AcceptanceTime::System)
        .await?;
    assert_eq!(
        observed.computer.power,
        chapchoo_domain::ObservedPower::Running
    );
    // Repeated convergence is observation, never another creation submission.
    connections.reconcile_once(&delivery).await?;
    assert!(failures.lock().map_err(|_| "Violations lock")?.is_empty());
    assert_eq!(
        *created.lock().map_err(|_| "Calls lock")?,
        vec!["PersistentVolumeClaim", "Secret", "Pod"]
    );
    app.request_lifecycle(
        &user.token.digest(),
        &agent.id,
        &chapchoo_service::LifecycleRequest {
            request_id: "stop".into(),
            expected_request_id: "create".into(),
            action: chapchoo_domain::LifecycleAction::Stop,
        },
        AcceptanceTime::System,
    )
    .await?;
    let connector_listener = TcpListener::bind("127.0.0.1:0").await?;
    let connector_endpoint = format!("http://{}", connector_listener.local_addr()?);
    let connector_control = app.register_control(&connector_endpoint).await?;
    let connector_connections = ComponentConnectionServices::new(
        app.clone(),
        connector_control.id.clone(),
        Arc::new(std::sync::atomic::AtomicBool::new(true)),
    );
    let connector_auth = ComponentAuthenticationServices::new(app.clone(), connector_control.id.clone(), connector_connections.clone());
    let cleanup_app = app.clone();
    let cleanup_control = connector_control.id.clone();
    let cleanup_connections = connector_connections.clone();
    fixture.cleanup(async move {
        let primary = cleanup_app.drain_control(&cleanup_control).await.map_err(Into::into);
        let cleanup = cleanup_connections.drain().await.map_err(Into::into);
        test_support::completed(primary, cleanup)
    });
    let stopped_connector_server = fixture.shutdown();
    fixture.server(
        Server::builder()
            .add_service(connector_auth.connector_server())
            .add_service(connector_connections.connector_server())
            .serve_with_incoming_shutdown(TcpListenerStream::new(connector_listener), async {
                let _ = stopped_connector_server.await;
            }),
    );
    let snapshot = app
        .delivery_snapshot(
            Some(&user.token.digest()),
            ComputerRequest {
                computer_id: &agent.computer.id,
                request_id: "stop",
            },
            None,
        )
        .await?;
    let source = chapchoo_service::ProviderSource {
        provider_id: &assigned_provider,
        control_id: &route.component.control_id,
        connection_id: &route.component.connection_id,
        credential: &provider_credential,
    };
    let session = app
        .issue_connector_session_from_source(
            &source,
            snapshot
                .computer
                .current_execution_id
                .as_deref()
                .ok_or("Current execution")?,
            "recover-session",
            AcceptanceTime::System,
        )
        .await?;
    let connector_stop = CancellationToken::new();
    let connector_stopping = connector_stop.clone();
    let native_storage = tempfile::tempdir()?;
    let storage = chapchoo_harness::NativeStorage::open(native_storage.path())?;
    let connector = fixture.worker(connector_stop.clone(), async move {
        crate::connector::run(
            &connector_endpoint,
            session.id,
            session.initial_key,
            connector_stopping,
            storage,
            None,
            None,
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if app
                .resolve_connector_route(&agent.computer.id)
                .await?
                .is_some()
            {
                return Ok::<_, AppError>(());
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await??;
    let before = request_count.load(std::sync::atomic::Ordering::SeqCst);
    // Provider management defers while a different Control owns the Connector.
    connections.reconcile_once(&delivery).await?;
    assert_eq!(
        before,
        request_count.load(std::sync::atomic::Ordering::SeqCst)
    );
    let connector_delivery = chapchoo_rpc::PeerDelivery::new(app.clone());
    connector_connections
        .reconcile_once(&connector_delivery)
        .await?;
    let stopped = app
        .agent(&user.token.digest(), &agent.id, AcceptanceTime::System)
        .await?;
    assert_eq!(
        stopped.computer.power,
        chapchoo_domain::ObservedPower::Stopped
    );
    connector_stop.cancel();
    tokio::time::timeout(Duration::from_secs(10), connector).await??;
    let primary = app.drain_control(&connector_control.id).await.map_err(Into::into);
    let cleanup = connector_connections.drain().await.map_err(Into::into);
    test_support::completed(primary, cleanup)?;
    app.request_lifecycle(
        &user.token.digest(),
        &agent.id,
        &chapchoo_service::LifecycleRequest {
            request_id: "start".into(),
            expected_request_id: "stop".into(),
            action: chapchoo_domain::LifecycleAction::Start,
        },
        AcceptanceTime::System,
    )
    .await?;
    connections.reconcile_once(&delivery).await?;
    let restarted = app
        .agent(&user.token.digest(), &agent.id, AcceptanceTime::System)
        .await?;
    assert_eq!(
        restarted.computer.power,
        chapchoo_domain::ObservedPower::Running
    );
    app.request_lifecycle(
        &user.token.digest(),
        &agent.id,
        &chapchoo_service::LifecycleRequest {
            request_id: "restart".into(),
            expected_request_id: "start".into(),
            action: chapchoo_domain::LifecycleAction::Restart,
        },
        AcceptanceTime::System,
    )
    .await?;
    connections.reconcile_once(&delivery).await?;
    connections.reconcile_once(&delivery).await?;
    assert_eq!(
        app.agent(&user.token.digest(), &agent.id, AcceptanceTime::System)
            .await?
            .computer
            .power,
        chapchoo_domain::ObservedPower::Running
    );
    assert_eq!(
        created
            .lock()
            .map_err(|_| "Calls lock")?
            .iter()
            .filter(|kind| kind.as_str() == "PersistentVolumeClaim")
            .count(),
        1
    );
    let before_restoration = app
        .delivery_snapshot(
            Some(&user.token.digest()),
            ComputerRequest {
                computer_id: &agent.computer.id,
                request_id: "restart",
            },
            None,
        )
        .await?;
    let previous = before_restoration
        .computer
        .current_execution_id
        .ok_or("Current execution before restoration")?;
    let pod = before_restoration
        .resources
        .iter()
        .find(|r| r.kind() == chapchoo_domain::ManagedResourceKind::Pod && r.execution_id.as_deref() == Some(&previous))
        .ok_or("Current Pod")?;
    let pod_path = format!("/api/v1/namespaces/{}/pods/{}", pod.native().scope().as_str(), pod.native().name());
    substrate.lock().map_err(|_| "Substrate lock")?.remove(&pod_path).ok_or("Synthetic current Pod")?;
    let submissions = created.lock().map_err(|_| "Calls lock")?.len();
    connections.reconcile_once(&delivery).await?;
    connections.reconcile_once(&delivery).await?;
    assert!(created.lock().map_err(|_| "Calls lock")?.len() > submissions,
        "A fresh 404 must converge the running target");
    let restored = app
        .delivery_snapshot(
            Some(&user.token.digest()),
            ComputerRequest {
                computer_id: &agent.computer.id,
                request_id: "restart",
            },
            None,
        )
        .await?;
    assert!(
        restored
            .computer
            .current_execution_id
            .as_deref()
            .is_some_and(|id| id != previous)
    );
    assert_eq!(
        app.agent(&user.token.digest(), &agent.id, AcceptanceTime::System)
            .await?
            .computer
            .power,
        chapchoo_domain::ObservedPower::Running
    );
    assert_eq!(
        created
            .lock()
            .map_err(|_| "Calls lock")?
            .iter()
            .filter(|kind| kind.as_str() == "PersistentVolumeClaim")
            .count(),
        1
    );
    // A lost Stop completion followed by Start converges from current API absence.
    let old = restored.computer.current_execution_id.as_deref().ok_or("Restored execution")?;
    let old_pod = restored.resources.iter().find(|r|
        r.kind() == chapchoo_domain::ManagedResourceKind::Pod
            && r.execution_id.as_deref() == Some(old)).ok_or("Restored Pod")?;
    app.request_lifecycle(
        &user.token.digest(), &agent.id,
        &chapchoo_service::LifecycleRequest {
            request_id: "target-stop".into(), expected_request_id: "restart".into(),
            action: chapchoo_domain::LifecycleAction::Stop,
        }, AcceptanceTime::System,
    ).await?;
    app.report_lifecycle_issue(
        &source,
        ComputerRequest { computer_id: &agent.computer.id, request_id: "target-stop" },
        Some(old), chapchoo_domain::LifecyclePhase::Uncertain,
    ).await?;
    app.request_lifecycle(
        &user.token.digest(), &agent.id,
        &chapchoo_service::LifecycleRequest {
            request_id: "target-start".into(), expected_request_id: "target-stop".into(),
            action: chapchoo_domain::LifecycleAction::Start,
        }, AcceptanceTime::System,
    ).await?;
    substrate.lock().map_err(|_| "Substrate lock")?.remove(
        &format!("/api/v1/namespaces/{}/pods/{}", old_pod.native().scope().as_str(), old_pod.native().name())
    ).ok_or("Stopped Pod")?;
    connections.reconcile_once(&delivery).await?;
    connections.reconcile_once(&delivery).await?;
    let converged = app.agent(&user.token.digest(), &agent.id, AcceptanceTime::System).await?;
    assert_eq!(converged.computer.power, chapchoo_domain::ObservedPower::Running);
    assert_eq!(converged.computer.current_request_id, "target-stop");
    assert_eq!(created.lock().map_err(|_| "Calls lock")?.iter().filter(|kind| kind.as_str() == "PersistentVolumeClaim").count(), 1);
    // An accepted create with a lost response converges the same names/session.
    let CreationOutcome::Present(ambiguous) = app.create_cloud_agent(
        &user.token.digest(),
        &chapchoo_service::CreateCloudAgent {
            team_id: team.id.clone(), request_id: "ambiguous-create".into(),
            authentication_id: authentication_id.clone(),
            provider_id: assigned_provider.clone(), name: "Ambiguous".into(),
            profile: chapchoo_service::CreateAgentProfile {
                handle: "ambiguous-pod".into(), image_id: images[0].id.clone(),
                palette_key: "sage".into(),
            },
        }, AcceptanceTime::System,
    ).await? else { return Err("Ambiguous Agent".into()); };
    let unallocated = ComputerRequest { computer_id: &ambiguous.computer.id, request_id: "ambiguous-create" };
    let reserved = app.reserve_execution(&source, unallocated, &chapchoo_domain::NativeScope::kubernetes("fixture".into())?).await?;
    app.claim_execution_dispatch(&source, unallocated, &reserved.execution_id).await?;
    app.report_preparation_blocked(&source, unallocated, &reserved.execution_id).await?;
    let before_blocked = created.lock().map_err(|_| "Calls")?.len();
    connections.reconcile_once(&delivery).await?;
    let blocked = app.agent(&user.token.digest(), &ambiguous.id, AcceptanceTime::System).await?;
    assert_eq!(blocked.computer.progress.phase, chapchoo_domain::LifecyclePhase::Blocked);
    assert!(blocked.computer.preparation_retry_available);
    assert_eq!(created.lock().map_err(|_| "Calls")?.len(), before_blocked);
    app.retry_preparation(&user.token.digest(), &ambiguous.id, "retry-ambiguous", "ambiguous-create", AcceptanceTime::System).await?;
    lose_pod_response.store(true, std::sync::atomic::Ordering::SeqCst);
    connections.reconcile_once(&delivery).await?;
    let ambiguous_scope = ComputerRequest { computer_id: &ambiguous.computer.id, request_id: "retry-ambiguous" };
    let uncertain = app.delivery_snapshot(Some(&user.token.digest()), ambiguous_scope, None).await?;
    let candidate = uncertain.computer.current_execution_id.as_deref().ok_or("Candidate")?;
    assert_eq!(uncertain.computer.current_phase, "UNCERTAIN");
    assert!(pending_pod.lock().map_err(|_| "Pending Pod")?.is_some());
    connections.reconcile_once(&delivery).await?;
    let recovered = app.delivery_snapshot(Some(&user.token.digest()), ambiguous_scope, None).await?;
    assert_eq!(recovered.computer.current_execution_id.as_deref(), Some(candidate));
    assert_eq!(recovered.computer.current_phase, "COMPLETED");
    assert_eq!(recovered.computer.prepare_admitted_at, uncertain.computer.prepare_admitted_at);
    assert_eq!(recovered.computer.initial_start_dispatch_at, uncertain.computer.initial_start_dispatch_at);
    assert_eq!(substrate.lock().map_err(|_| "Substrate")?.values().filter(|object|
        object["kind"] == "Pod" && object["metadata"]["annotations"]["chapchoo.com/computer"].as_str() == Some(&ambiguous.computer.id)).count(), 1);
    // Once Kubernetes confirms the allocated Pod no longer exists, Stop is
    // complete independently of whether the original PVC can be used to start.
    app.request_lifecycle(&user.token.digest(), &ambiguous.id, &chapchoo_service::LifecycleRequest {
        request_id: "stop-before-storage-repair".into(), expected_request_id: "retry-ambiguous".into(),
        action: chapchoo_domain::LifecycleAction::Stop,
    }, AcceptanceTime::System).await?;
    let pvc_path = {
        let mut objects = substrate.lock().map_err(|_| "Substrate")?;
        let find = |kind: &str| objects.iter().find(|(_, o)| o["kind"] == kind
            && o["metadata"]["annotations"]["chapchoo.com/computer"] == ambiguous.computer.id)
            .map(|(path, _)| path.clone()).ok_or("Missing original native object");
        let pod = find("Pod")?;
        let pvc = find("PersistentVolumeClaim")?;
        objects.remove(&pod).ok_or("Current Pod")?;
        objects.get_mut(&pvc).ok_or("Original PVC")?["metadata"]["annotations"]["chapchoo.com/computer"] = json!("unverified");
        pvc
    };
    let before = created.lock().map_err(|_| "Calls")?.len();
    for _ in 0..2 {
        connections.reconcile_once(&delivery).await?;
        let result = app.agent(&user.token.digest(), &ambiguous.id, AcceptanceTime::System).await?;
        assert_eq!(result.computer.progress.phase, chapchoo_domain::LifecyclePhase::Completed,
            "An unrelated PVC verification error must not erase a positive Pod 404");
        assert_eq!(result.computer.power, chapchoo_domain::ObservedPower::Stopped);
        assert_eq!(result.computer.saved_environment, chapchoo_domain::SavedEnvironment::Unknown);
    }
    let start = |request: &str| chapchoo_service::LifecycleRequest {
        request_id: request.into(), expected_request_id: "stop-before-storage-repair".into(),
        action: chapchoo_domain::LifecycleAction::Start,
    };
    assert!(app.request_lifecycle(&user.token.digest(), &ambiguous.id,
        &start("before-repair"), AcceptanceTime::System).await.is_err());
    assert_eq!(created.lock().map_err(|_| "Calls")?.len(), before);
    substrate.lock().map_err(|_| "Substrate")?.get_mut(&pvc_path)
        .ok_or("Original PVC must be preserved")?["metadata"]["annotations"]["chapchoo.com/computer"] = json!(ambiguous.computer.id);
    connections.reconcile_once(&delivery).await?;
    app.request_lifecycle(&user.token.digest(), &ambiguous.id, &start("after-repair"), AcceptanceTime::System).await?;
    connections.reconcile_once(&delivery).await?;
    let restarted = app.agent(&user.token.digest(), &ambiguous.id, AcceptanceTime::System).await?;
    assert_eq!(restarted.computer.power, chapchoo_domain::ObservedPower::Running);
    app.request_lifecycle(&user.token.digest(), &ambiguous.id, &chapchoo_service::LifecycleRequest {
        request_id: "stop-during-ownership-repair".into(), expected_request_id: "after-repair".into(),
        action: chapchoo_domain::LifecycleAction::Stop,
    }, AcceptanceTime::System).await?;
    let pod_path = {
        let mut objects = substrate.lock().map_err(|_| "Substrate")?;
        let (path, pod) = objects.iter_mut().find(|(_, o)| o["kind"] == "Pod"
            && o["metadata"]["annotations"]["chapchoo.com/computer"] == ambiguous.computer.id)
            .ok_or("Original live Pod")?;
        pod["metadata"]["annotations"]["chapchoo.com/computer"] = json!("unverified");
        path.clone()
    };
    connections.reconcile_once(&delivery).await?;
    substrate.lock().map_err(|_| "Substrate")?.get_mut(&pod_path)
        .ok_or("Unverified Pod must not be deleted")?["metadata"]["annotations"]["chapchoo.com/computer"] = json!(ambiguous.computer.id);
    *delayed_finalizer.lock().map_err(|_| "Finalizer lock")? = Some((pod_path.clone(), None));
    let attempt = || -> Result<usize, AppError> {
        Ok(deleted.lock().map_err(|_| "Delete calls")?
            .get(&pod_path).copied().unwrap_or_default())
    };
    assert_eq!(attempt()?, 0, "Do not delete a Pod without verified ownership");
    assert_unverified_command_failed(
        &connections,
        &app,
        &assigned_provider,
        &user.token.digest(),
        ComputerRequest {
            computer_id: &ambiguous.computer.id,
            request_id: "stop-during-ownership-repair",
        },
    ).await?;
    connections.reconcile_once(&delivery).await?;
    let unverified = app.agent(&user.token.digest(), &ambiguous.id, AcceptanceTime::System).await?;
    assert_eq!(unverified.computer.current_request_id, "stop-during-ownership-repair");
    assert_eq!(unverified.computer.progress.phase, chapchoo_domain::LifecyclePhase::Uncertain);
    assert_eq!(attempt()?, 1, "Do not replay the possibly forwarded deletion");
    assert!(substrate.lock().map_err(|_| "Substrate")?.remove(&pod_path).is_some());
    *delayed_finalizer.lock().map_err(|_| "Finalizer lock")? = None;
    connections.reconcile_once(&delivery).await?;
    let stopped = app.agent(&user.token.digest(), &ambiguous.id, AcceptanceTime::System).await?;
    assert_eq!(stopped.computer.current_request_id, "stop-during-ownership-repair");
    assert_eq!(stopped.computer.progress.phase, chapchoo_domain::LifecyclePhase::Completed,
        "A read-only failure must not consume an undispatched retirement");
    assert_eq!(stopped.computer.power, chapchoo_domain::ObservedPower::Stopped);
    app.request_lifecycle(&user.token.digest(), &ambiguous.id, &chapchoo_service::LifecycleRequest {
        request_id: "delete-ambiguous".into(), expected_request_id: "stop-during-ownership-repair".into(),
        action: chapchoo_domain::LifecycleAction::Delete,
    }, AcceptanceTime::System).await?;
    connections.reconcile_once(&delivery).await?;
    assert!(app.agent(&user.token.digest(), &ambiguous.id, AcceptanceTime::System).await.is_err());
    // Accumulate more than one cleanup frame of historical execution resources.
    for _ in 0..16 {
        let snapshot = app
            .delivery_snapshot(
                Some(&user.token.digest()),
                ComputerRequest {
                    computer_id: &agent.computer.id,
                    request_id: "target-stop",
                },
                None,
            )
            .await?;
        let execution = snapshot
            .computer
            .current_execution_id
            .as_deref()
            .ok_or("Current execution")?;
        let pod = snapshot
            .resources
            .iter()
            .find(|r| r.kind() == chapchoo_domain::ManagedResourceKind::Pod && r.execution_id.as_deref() == Some(execution))
            .ok_or("Current Pod")?;
        {
            let mut objects = substrate.lock().map_err(|_| "Substrate lock")?;
            let object = objects
                .get_mut(&format!(
                    "/api/v1/namespaces/{}/pods/{}",
                    pod.native().scope().as_str(), pod.native().name()
                ))
                .ok_or("Synthetic current Pod")?;
            object["status"] = json!({"phase":"Succeeded","containerStatuses":[{"name":"computer-connector","image":"fixture","imageID":"fixture-id","ready":false,"restartCount":0,"state":{"terminated":{"containerID":"containerd://fixture","exitCode":0,"reason":"Completed","finishedAt":"2026-11-02T00:00:00Z"}}}]});
        }
        connections.reconcile_once(&delivery).await?;
        connections.reconcile_once(&delivery).await?;
    }
    let accumulated = app
        .delivery_snapshot(
            Some(&user.token.digest()),
            ComputerRequest {
                computer_id: &agent.computer.id,
                request_id: "target-stop",
            },
            None,
        )
        .await?;
    assert!(
        accumulated.resources.len() > 32,
        "Cleanup must span bounded frames"
    );
    let delayed_secret = accumulated
        .resources
        .iter()
        .find(|r| r.kind() == chapchoo_domain::ManagedResourceKind::BootstrapSecret)
        .ok_or("Historical Secret missing")?;
    *delayed_finalizer.lock().map_err(|_| "Finalizer lock")? = Some((
        format!(
            "/api/v1/namespaces/{}/secrets/{}",
            delayed_secret.native().scope().as_str(), delayed_secret.native().name()
        ),
        None,
    ));
    app.request_lifecycle(
        &user.token.digest(),
        &agent.id,
        &chapchoo_service::LifecycleRequest {
            request_id: "delete".into(),
            expected_request_id: "target-stop".into(),
            action: chapchoo_domain::LifecycleAction::Delete,
        },
        AcceptanceTime::System,
    )
    .await?;
    connections.reconcile_once(&delivery).await?;
    let pending = app
        .agent(&user.token.digest(), &agent.id, AcceptanceTime::System)
        .await?;
    assert_eq!(
        pending.computer.progress.phase,
        chapchoo_domain::LifecyclePhase::Uncertain
    );
    // The first accepted batch outlives its 10s response waiter. The elapsed
    // finalizer contract is 11s; fresh convergence observes that exact batch and
    // advances only the never-submitted remainder, without another DELETE.
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            connections.reconcile_once(&delivery).await?;
            if app
                .agent(&user.token.digest(), &agent.id, AcceptanceTime::System)
                .await
                .is_err_and(|error| error.reason() == chapchoo_service::DomainReason::NotFound)
            {
                return Ok::<(), AppError>(());
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await??;
    assert!(
        deleted
            .lock()
            .map_err(|_| "Deletion calls lock")?
            .values()
            .all(|count| *count == 1)
    );
    assert_eq!(
        app.agent(&user.token.digest(), &agent.id, AcceptanceTime::System)
            .await
            .err()
            .ok_or("Agent cleanup incomplete")?
            .reason(),
        chapchoo_service::DomainReason::NotFound
    );
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(10), provider).await??;
    Ok(())
    }).await
}
