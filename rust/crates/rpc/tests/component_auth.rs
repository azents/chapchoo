#[path = "component_auth/answer_wire.rs"]
mod answer_wire;
#[path = "component_auth/attachment_pickup_wire.rs"]
mod attachment_pickup_wire;
#[path = "component_auth/attachment_preview.rs"]
mod attachment_preview;
#[path = "component_auth/attachment_preview_wire.rs"]
mod attachment_preview_wire;
#[path = "component_auth/attachment_send_wire.rs"]
mod attachment_send_wire;
#[path = "component_auth/attachment_upload.rs"]
mod attachment_upload;
#[path = "component_auth/authentication_wire.rs"]
mod authentication_wire;
#[path = "component_auth/capture.rs"]
mod capture;
#[path = "component_auth/input_owner.rs"]
mod input_owner;
#[path = "component_auth/input_wire.rs"]
mod input_wire;
#[path = "component_auth/native_state.rs"]
mod native_state;
#[path = "component_auth/owner_input.rs"]
mod owner_input;
#[path = "component_auth/owner_messages.rs"]
mod owner_messages;
#[path = "component_auth/owner_records.rs"]
mod owner_records;
mod support;

use base64::{Engine, engine::general_purpose::URL_SAFE};
use chapchoo_crypto::{
    BearerSecret, BootstrapProviderPermit, CredentialCipher, PasswordCost, RootKey,
};
use chapchoo_domain::{EmailAddress, Password};
use chapchoo_persistence::{Store, prepare_sqlite};
use chapchoo_protocol::accounts::{
    UpdateComputerDisplaySettingsRequest, installation_client::InstallationClient,
    update_computer_display_settings_request::StartDelay,
};
use chapchoo_protocol::computers::{AgentRequest, computers_client::ComputersClient};
use chapchoo_protocol::control::{
    self as wire, connector_authentication_client::ConnectorAuthenticationClient,
    connector_connection_client::ConnectorConnectionClient,
    provider_authentication_client::ProviderAuthenticationClient,
};
use chapchoo_rpc::{
    AccountServices, ComponentAuthenticationServices, ComponentConnectionServices, ComputerServices,
};
use chapchoo_service::{
    AcceptanceTime, AccountsConfig, AccountsService, ComputersService, CreationOutcome,
    PasswordWork, ProviderSource, SessionPolicy,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use tokio::{net::TcpListener, sync::mpsc};
use tokio_stream::wrappers::{ReceiverStream, TcpListenerStream};
use tonic::{Code, Request, transport::Server};
type TestError = Box<dyn std::error::Error + Send + Sync>;
fn authenticated<T>(body: T, token: &str) -> Result<Request<T>, TestError> {
    let mut request = Request::new(body);
    request
        .metadata_mut()
        .insert("authorization", format!("Bearer {token}").parse()?);
    Ok(request)
}
async fn open_connector(
    client: &mut ConnectorConnectionClient<tonic::transport::Channel>,
    session_id: &str,
    key: &str,
) -> Result<
    (
        mpsc::Sender<wire::ConnectorFrame>,
        tonic::Streaming<wire::ControlFrame>,
        wire::Connected,
    ),
    TestError,
> {
    let (sender, receiver) = mpsc::channel(8);
    sender
        .send(wire::ConnectorFrame {
            payload: Some(wire::connector_frame::Payload::Hello(
                wire::ConnectorHello {
                    session_id: session_id.into(),
                    voice_context_version: 0,
                    independent_input_version: 0,
                    work_session_version: 0,
                },
            )),
        })
        .await?;
    let mut stream = client
        .open(authenticated(ReceiverStream::new(receiver), key)?)
        .await?
        .into_inner();
    let frame = tokio::time::timeout(Duration::from_secs(5), stream.message())
        .await??
        .ok_or("Missing Connector acceptance")?;
    let Some(wire::control_frame::Payload::Connected(connected)) = frame.payload else {
        return Err("Expected Connector acceptance".into());
    };
    Ok((sender, stream, connected))
}
fn exchange_request(
    request: &str,
    proof: &str,
) -> Result<wire::ProviderAuthenticationRequest, TestError> {
    static START: std::sync::OnceLock<std::time::SystemTime> = std::sync::OnceLock::new();
    let now = START
        .get_or_init(std::time::SystemTime::now)
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    Ok(wire::ProviderAuthenticationRequest {
        configuration: Some(wire::ProviderConfiguration {
            registration_key: "provider".into(),
            name: "Fixture".into(),
            capabilities: Some(wire::ProviderCapabilities {
                create: true,
                start: true,
                stop: true,
                restart: true,
            }),
            kind: wire::ProviderKind::Kubernetes as i32,
            docker_daemon_id: None,
        }),
        request_id: format!("{now}:{request}"),
        evidence: Some(
            wire::provider_authentication_request::Evidence::BootstrapCredential(proof.into()),
        ),
    })
}

#[test]
fn component_credential_rpc_preserves_owner_bootstrap_and_operational_roles()
-> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("component-rpc.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([9; 32]),
    )?)?);
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let owner = cipher.issue_provider_bootstrap("provider")?;
    let setup = BearerSecret::generate()?;
    tokio::runtime::Runtime::new()?.block_on(support::scope(async |fixture| {
        let store = Store::connect_sqlite(path, cipher.clone()).await?;
        let app = Arc::new(ComputersService::new(store.clone()));
        let accounts = Arc::new(AccountsService::new(
            store.clone(),
            PasswordWork::new(1, PasswordCost::new(10)?)?,
            None,
            AccountsConfig {
                general_web_url: "http://localhost:3000".into(),
                setup_proof: Some(setup.digest()),
                session_policy: SessionPolicy::default(),
            },
        )?);
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let endpoint = format!("http://{}", listener.local_addr()?);
        let control = app.register_control(&endpoint).await?;
        let admission = Arc::new(AtomicBool::new(true));
        let connections =
            ComponentConnectionServices::new(app.clone(), control.id.clone(), admission.clone());
        let core = Arc::new(chapchoo_service::ConversationService::new(store.clone()));
        let (execution_authentication, model_provider) =
            support::authentication::execution(fixture, store.clone())?;
        let captured = chapchoo_rpc::ConversationCaptureServices::new(
            core.clone(),
            admission.clone(),
            execution_authentication,
        );
        let processor = Arc::new(chapchoo_rpc::ConversationControlProcessor::new(
            app.clone(),
            core.clone(),
            chapchoo_rpc::PeerDelivery::new(app.clone()),
            admission.clone(),
        ));
        let services = ComponentAuthenticationServices::new(
            app.clone(),
            control.id.clone(),
            connections.clone(),
        )
        .with_admission(admission.clone())
        .with_provider_authenticator(Arc::new(chapchoo_rpc::ProviderAuthenticator::new(
            chapchoo_rpc::ProviderBootstrapConfig {
                secret_key_provider_ids: vec!["provider".into()],
                ..Default::default()
            },
            cipher.clone(),
            None,
        )?));
        let stopped = fixture.shutdown();
        fixture.server(
            Server::builder()
                .add_service(services.provider_server())
                .add_service(services.connector_server())
                .add_service(connections.connector_server())
                .add_service(AccountServices::new(accounts.clone()).installation_server())
                .add_service(ComputerServices::new(app.clone()).computers_server())
                .serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
                    let _ = stopped.await;
                }),
        );
        let mut provider = ProviderAuthenticationClient::connect(endpoint.clone()).await?;
        let mut connector = ConnectorAuthenticationClient::connect(endpoint.clone()).await?;
        let mut connection_client = ConnectorConnectionClient::connect(endpoint.clone()).await?;
        let first = provider
            .exchange(exchange_request("issue", owner.expose())?)
            .await?
            .into_inner();
        let repeated = provider
            .exchange(exchange_request("issue", owner.expose())?)
            .await?
            .into_inner();
        assert_eq!(first.provider_id, repeated.provider_id);
        let provider_id = first.provider_id;
        let first = first.key.ok_or("Missing Provider key")?;
        let repeated = repeated.key.ok_or("Missing recovered Provider key")?;
        assert!(first.token == repeated.token);
        assert_eq!(first.expires_at, repeated.expires_at);
        assert_eq!(
            provider
                .exchange(exchange_request("self-rotate", &first.token)?)
                .await
                .err()
                .ok_or("Expected owner-role rejection")?
                .code(),
            Code::PermissionDenied
        );
        let mut invalid = exchange_request("wrong-id", owner.expose())?;
        if let Some(config) = invalid.configuration.as_mut() {
            config.registration_key = "foreign-provider".into();
        }
        assert_eq!(
            provider
                .exchange(invalid)
                .await
                .err()
                .ok_or("Expected scope rejection")?
                .code(),
            Code::PermissionDenied
        );
        let mut missing = exchange_request("no-proof", owner.expose())?;
        missing.evidence = None;
        assert_eq!(
            provider
                .exchange(missing)
                .await
                .err()
                .ok_or("Expected public Trust rejection")?
                .code(),
            Code::PermissionDenied
        );
        let expiry = first.expires_at.as_ref().ok_or("Missing expiry")?;
        let issued = first.issued_at.as_ref().ok_or("Missing issuance")?;
        let refresh = first.proactive_after.as_ref().ok_or("Missing renewal")?;
        assert_eq!(expiry.seconds - issued.seconds, 900);
        assert_eq!(refresh.seconds - issued.seconds, 300);
        let token = BearerSecret::parse(first.token.clone())?;
        // A controlled admitted-route fixture supplies stream ownership. This
        // test verifies credential RPC, not the pending component stream adapter.
        let prepared = app
            .prepare_provider_connection(&provider_id, &token.digest(), &control.id)
            .await?;
        app.admit_component_connection(&prepared).await?;
        provider
            .check_connection(authenticated(
                wire::ProviderConnectionCheck {
                    provider_id: provider_id.clone(),
                    instance_id: control.id.clone(),
                    connection_id: prepared.owner().connection_id.clone(),
                },
                &first.token,
            )?)
            .await?;
        let user = accounts
            .initialize(
                &setup,
                EmailAddress::parse("owner@example.invalid")?,
                Password::parse("Aa1!owner".into())?,
                AcceptanceTime::System,
                None,
            )
            .await?;
        // Account key-management authority remains scoped to USER-owned Providers.
        assert_eq!(
            provider
                .rotate_key(authenticated(
                    wire::ProviderKeyRequest {
                        provider_id: provider_id.clone(),
                        request_id: format!(
                            "{}:account-cannot-manage-system",
                            AcceptanceTime::System.now()?
                        ),
                    },
                    user.token.expose()
                )?)
                .await
                .err()
                .ok_or("Account adopted system Provider")?
                .code(),
            Code::PermissionDenied,
        );
        assert_eq!(
            provider
                .revoke_key(authenticated(
                    wire::ProviderKeyRequest {
                        provider_id: provider_id.clone(),
                        request_id: format!(
                            "{}:component-cannot-revoke",
                            AcceptanceTime::System.now()?
                        ),
                    },
                    &first.token
                )?)
                .await
                .err()
                .ok_or("Operational token gained owner rights")?
                .code(),
            Code::Unauthenticated,
        );
        let created = app
            .create_cloud_agent(
                &user.token.digest(),
                &chapchoo_service::CreateCloudAgent {
                    team_id: accounts
                        .list_teams(&user.token.digest(), AcceptanceTime::System.now()?)
                        .await?
                        .remove(0)
                        .id,
                    request_id: "create".into(),
                    authentication_id: support::authentication::register_personal(
                        &store,
                        &user.token.digest(),
                        AcceptanceTime::System.now()?,
                    )
                    .await?,
                    provider_id: provider_id.clone(),
                    name: "Fixture".into(),
                    profile: chapchoo_service::CreateAgentProfile {
                        handle: "auth-agent".into(),
                        image_id: app
                            .agent_profile_images(
                                &user.token.digest(),
                                None,
                                1,
                                AcceptanceTime::System,
                            )
                            .await?[0]
                            .id
                            .clone(),
                        palette_key: "sage".into(),
                    },
                },
                AcceptanceTime::System,
            )
            .await?;
        let CreationOutcome::Present(created) = created else {
            return Err("Expected created Agent".into());
        };
        let source = ProviderSource {
            provider_id: &provider_id,
            control_id: &control.id,
            connection_id: &prepared.owner().connection_id,
            credential: &token.digest(),
        };
        let execution = app
            .reserve_execution(
                &source,
                chapchoo_service::ComputerRequest {
                    computer_id: &created.computer.id,
                    request_id: "create",
                },
                &chapchoo_domain::NativeScope::kubernetes("fixture".into())?,
            )
            .await?;
        let mut admin = InstallationClient::connect(endpoint.clone()).await?;
        let mut computers = ComputersClient::connect(endpoint.clone()).await?;
        let agent_request = || {
            authenticated(
                AgentRequest {
                    agent_id: created.id.clone(),
                },
                user.token.expose(),
            )
        };
        let update = |expected_revision, start_delay| {
            authenticated(
                UpdateComputerDisplaySettingsRequest {
                    expected_revision: Some(expected_revision),
                    start_delay: Some(start_delay),
                },
                user.token.expose(),
            )
        };
        app.mark_start_dispatched(
            &source,
            chapchoo_service::ComputerRequest {
                computer_id: &created.computer.id,
                request_id: "create",
            },
            &execution.execution_id,
        )
        .await?;
        let before = admin
            .computer_display_settings(authenticated((), user.token.expose())?)
            .await?
            .into_inner();
        assert_eq!(before.start_delay_ms, 300_000);
        let long = admin
            .update_computer_display_settings(update(before.revision, StartDelay::SetMs(i64::MAX))?)
            .await?
            .into_inner();
        assert!(
            !computers
                .get(agent_request()?)
                .await?
                .into_inner()
                .start_delayed
        );
        let short = admin
            .update_computer_display_settings(update(long.revision, StartDelay::SetMs(1))?)
            .await?
            .into_inner();
        let dispatched = app
            .agent(&user.token.digest(), &created.id, AcceptanceTime::System)
            .await?
            .computer
            .progress
            .initial_start_dispatch_ms
            .ok_or("Missing first dispatch")?;
        // A positive threshold is observable after the first clock tick.
        tokio::time::timeout(Duration::from_secs(1), async {
            while AcceptanceTime::System.now()? <= dispatched {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            Ok::<(), TestError>(())
        })
        .await??;
        let delayed = computers.get(agent_request()?).await?.into_inner();
        assert!(delayed.start_delayed);
        assert_eq!(delayed.request_id, "create");
        let cleared = admin
            .update_computer_display_settings(update(short.revision, StartDelay::Clear(()))?)
            .await?
            .into_inner();
        assert_eq!(cleared.start_delay_ms, before.start_delay_ms);
        let bootstrap = provider
            .issue_connector_session(authenticated(
                wire::ConnectorSessionRequest {
                    provider_id: provider_id.clone(),
                    execution_id: execution.execution_id,
                    request_id: "session".into(),
                    connection_id: prepared.owner().connection_id.clone(),
                },
                &first.token,
            )?)
            .await?
            .into_inner();
        let exchanged = connector
            .exchange(authenticated(
                wire::ConnectorKeyRequest {
                    session_id: bootstrap.session_id.clone(),
                    request_id: "exchange".into(),
                },
                &bootstrap.initial_key,
            )?)
            .await?
            .into_inner();
        assert_eq!(
            connector
                .refresh(authenticated(
                    wire::ConnectorKeyRequest {
                        session_id: bootstrap.session_id.clone(),
                        request_id: "wrong-role".into()
                    },
                    &bootstrap.initial_key
                )?)
                .await
                .err()
                .ok_or("Expected bootstrap-role rejection")?
                .code(),
            Code::Unauthenticated
        );
        let failed = open_connector(
            &mut connection_client,
            &bootstrap.session_id,
            &bootstrap.initial_key,
        )
        .await
        .err()
        .ok_or("Bootstrap opened an operational stream")?;
        assert_eq!(
            failed
                .downcast_ref::<tonic::Status>()
                .map(|value| value.code()),
            Some(Code::Unauthenticated)
        );
        let (frames, mut stream, connected) = open_connector(
            &mut connection_client,
            &bootstrap.session_id,
            &exchanged.token,
        )
        .await?;
        let operational = BearerSecret::parse(exchanged.token.clone())?.digest();
        let connector_source = chapchoo_persistence::ConnectorSource {
            session_id: &bootstrap.session_id,
            control_id: &connected.instance_id,
            connection_id: &connected.connection_id,
            credential: &operational,
        };
        assert!(
            store
                .record_connector_mount_sample(&connector_source, "fixture-pod", &[1; 20])
                .await
                .is_err()
        );
        let pod = execution
            .resources
            .iter()
            .find(|item| item.kind() == chapchoo_domain::ManagedResourceKind::Pod)
            .ok_or("Missing fixture Pod")?;
        let identity = chapchoo_domain::NativeIdentity::KubernetesObject(
            chapchoo_domain::KubernetesUid::parse("fixture-pod".into())?,
        );
        store
            .report_resource(
                &source,
                chapchoo_persistence::ComputerRequest {
                    computer_id: &created.computer.id,
                    request_id: "create",
                },
                chapchoo_persistence::ResourceReport {
                    native: pod.native(),
                    execution_id: pod.execution_id.as_deref(),
                    evidence: chapchoo_persistence::ResourceEvidence::OwnedPresent {
                        identity: &identity,
                    },
                },
            )
            .await?;
        assert!(
            store
                .record_connector_mount_sample(&connector_source, "different-pod", &[1; 20])
                .await
                .is_err()
        );
        store
            .record_connector_mount_sample(&connector_source, "fixture-pod", &[1; 20])
            .await?;
        let other_route = chapchoo_persistence::ConnectorSource {
            connection_id: &prepared.owner().connection_id,
            ..connector_source
        };
        assert!(matches!(
            store
                .record_connector_mount_sample(&other_route, "fixture-pod", &[2; 20])
                .await,
            Err(chapchoo_persistence::StoreError::Conflict)
        ));
        connector
            .check_connection(authenticated(
                wire::ConnectorConnectionCheck {
                    session_id: bootstrap.session_id.clone(),
                    instance_id: connected.instance_id.clone(),
                    connection_id: connected.connection_id.clone(),
                },
                &exchanged.token,
            )?)
            .await?;
        let accepted = input_owner::exercise(&store, &user.token.digest(), &created).await?;
        owner_input::seed(
            &store,
            &user.token.digest(),
            &created,
            &accepted.conversation_id,
        )
        .await?;
        let input_service = Arc::new(chapchoo_service::ConversationInputService::new(
            store.clone(),
            processor.clone(),
            4,
        )?);
        let owner_rpc = chapchoo_rpc::ConversationServices::new(
            core.clone(),
            input_service.clone(),
            Arc::new(chapchoo_service::ConversationStopService::new(
                store.clone(),
                processor.clone(),
            )?),
            Arc::new(chapchoo_service::ConversationAnswerService::new(
                core,
                processor.clone(),
            )?),
            admission.clone(),
        );
        {
            use chapchoo_protocol::conversations::{
                self as chat, conversations_server::Conversations,
            };
            let live = owner_rpc.clone().require_independent_inputs();
            let reply = live
                .retry_input(authenticated(
                    chat::OwnerRetryInput {
                        original_request_id: "owner-large-input".into(),
                        request_id: "obsolete-wire-retry".into(),
                        ..Default::default()
                    },
                    user.token.expose(),
                )?)
                .await;
            assert_eq!(
                reply
                    .err()
                    .ok_or("Live writer admitted a legacy Retry")?
                    .code(),
                Code::FailedPrecondition,
            );
        }
        let owner_cleanup = owner_rpc.clone();
        let owner_stopped = fixture.shutdown();
        fixture.server(async move {
            let _ = owner_stopped.await;
            owner_cleanup.finish().await
        });
        let capture_listener = TcpListener::bind("127.0.0.1:0").await?;
        let capture_endpoint = format!("http://{}", capture_listener.local_addr()?);
        let capture_stopped = fixture.shutdown();
        let (uploads, upload_storage) =
            attachment_upload::services(store.clone(), directory.path(), admission.clone())?;
        let transfer = chapchoo_rpc::ConnectorAttachmentServices::new(
            chapchoo_service::ConnectorAttachmentData::new(
                store.clone(),
                chapchoo_service::AttachmentByteStore::Filesystem(upload_storage.clone()),
                std::num::NonZeroUsize::MIN,
                Duration::from_secs(10),
            )
            .ok_or("Invalid attachment transfer fixture")?,
            admission.clone(),
        );
        let (tools, previews) = attachment_preview_wire::services(
            store.clone(),
            upload_storage.clone(),
            admission.clone(),
        )?;
        let tools_cleanup = tools.clone();
        let tools_stopped = fixture.shutdown();
        fixture.server(async move {
            let _ = tools_stopped.await;
            tools_cleanup.finish().await
        });
        let captured = captured.with_attachment_pickup();
        fixture.server(
            Server::builder()
                .add_service(captured.server())
                .add_service(
                    captured
                        .attachment_pickup_server()
                        .ok_or("Missing pickup fixture")?,
                )
                .add_service(owner_rpc.server())
                .add_service(uploads.server())
                .add_service(transfer.server())
                .add_service(tools.server())
                .add_service(previews.server())
                .serve_with_incoming_shutdown(TcpListenerStream::new(capture_listener), async {
                    let _ = capture_stopped.await;
                }),
        );
        capture::exercise(
            capture::Context {
                store: &store,
                owner: &user.token.digest(),
                agent: &created,
                endpoint: &capture_endpoint,
                source: chapchoo_protocol::conversations::CaptureSource {
                    session_id: bootstrap.session_id.clone(),
                    control_id: connected.instance_id.clone(),
                    connection_id: connected.connection_id.clone(),
                },
                key: &exchanged.token,
                user_key: user.token.expose(),
            },
            &input_service,
        )
        .await?;
        let unrelated_email = EmailAddress::parse("unrelated@example.invalid")?;
        let unrelated_grant = accounts
            .issue_signup_grant(
                &user.token.digest(),
                &unrelated_email,
                AcceptanceTime::System.now()?,
            )
            .await?;
        let unrelated = accounts
            .redeem_signup(
                &unrelated_grant.proof,
                unrelated_email,
                Password::parse("Aa1!fixture-user".into())?,
                AcceptanceTime::System,
                None,
            )
            .await?;
        attachment_upload::exercise(
            &capture::Context {
                store: &store,
                owner: &user.token.digest(),
                agent: &created,
                endpoint: &capture_endpoint,
                source: chapchoo_protocol::conversations::CaptureSource {
                    session_id: bootstrap.session_id.clone(),
                    control_id: connected.instance_id.clone(),
                    connection_id: connected.connection_id.clone(),
                },
                key: &exchanged.token,
                user_key: user.token.expose(),
            },
            directory.path(),
            &upload_storage,
            uploads,
            processor,
            unrelated.token.expose(),
        )
        .await
        .map_err(|error| format!("Attachment upload fixture: {error}"))?;
        authentication_wire::exercise(
            &capture::Context {
                store: &store,
                owner: &user.token.digest(),
                agent: &created,
                endpoint: &capture_endpoint,
                source: chapchoo_protocol::conversations::CaptureSource {
                    session_id: bootstrap.session_id.clone(),
                    control_id: connected.instance_id.clone(),
                    connection_id: connected.connection_id.clone(),
                },
                key: &exchanged.token,
                user_key: user.token.expose(),
            },
            &model_provider,
            &upload_storage,
            directory.path(),
            &bootstrap.execution_id,
        )
        .await
        .map_err(|error| format!("Execution authentication and preview fixture: {error}"))?;
        let proof = BootstrapProviderPermit::new("provider".into())?.authenticated();
        store
            .revoke_provider_key(
                chapchoo_persistence::ProviderOwner::System(&proof),
                "provider",
                &format!("{}:revoke", AcceptanceTime::System.now()?),
                AcceptanceTime::System.now()?,
            )
            .await?;
        // Operational Connector refresh is independent of Provider authority.
        let refreshed = connector
            .refresh(authenticated(
                wire::ConnectorKeyRequest {
                    session_id: bootstrap.session_id.clone(),
                    request_id: "refresh".into(),
                },
                &exchanged.token,
            )?)
            .await?
            .into_inner();
        assert!(refreshed.token != exchanged.token);
        frames
            .send(wire::ConnectorFrame {
                payload: Some(wire::connector_frame::Payload::Heartbeat(wire::Heartbeat {
                    connection_id: connected.connection_id.clone(),
                    // Optional data cannot alter admission of this valid route.
                    saved_mount: Some(wire::ConnectorSavedMount {
                        pod_uid: "fixture-pod".into(),
                        ext4_root: vec![0; 20],
                    }),
                })),
            })
            .await?;
        let heartbeat = tokio::time::timeout(Duration::from_secs(5), stream.message())
            .await??
            .ok_or("Connector disconnected with Provider revocation")?;
        assert!(matches!(
            heartbeat.payload,
            Some(wire::control_frame::Payload::Heartbeat(_))
        ));
        let calls = connections.clone();
        let computer_id = created.computer.id.clone();
        let execution_id = bootstrap.execution_id.clone();
        let target = connected.clone();
        let pending = fixture.call(async move {
            calls
                .invoke_connector(
                    &computer_id,
                    &wire::ExpectedOwner {
                        instance_id: target.instance_id,
                        connection_id: target.connection_id.clone(),
                    },
                    wire::ConnectorCommand {
                        identity: Some(wire::CallIdentity {
                            request_id: "create".into(),
                            call_id: "connector-call".into(),
                            connection_id: target.connection_id,
                        }),
                        computer: Some(wire::ComputerContext {
                            computer_id: computer_id.clone(),
                            request_id: "create".into(),
                            execution_id,
                        }),
                        remaining_ms: 5_000,
                        operation: Some(wire::connector_command::Operation::Observe(
                            wire::ObserveConnector {},
                        )),
                    },
                    tokio::time::Instant::now() + Duration::from_secs(5),
                )
                .await
        });
        let command = tokio::time::timeout(Duration::from_secs(5), stream.message())
            .await??
            .ok_or("Missing Connector command")?;
        let Some(wire::control_frame::Payload::Connector(command)) = command.payload else {
            return Err("Expected Connector command".into());
        };
        frames
            .send(wire::ConnectorFrame {
                payload: Some(wire::connector_frame::Payload::Result(
                    wire::ConnectorResult {
                        identity: command.identity,
                        execution_id: bootstrap.execution_id.clone(),
                        ready: true,
                        admitted: None,
                        staged_attachments: None,
                        shared_original: None,
                        voice_answer_sdp: None,
                        voice_adapter_unsupported: false,
                        call_captions: None,
                    },
                )),
            })
            .await?;
        assert!(
            pending
                .await?
                .result
                .ok_or("Missing Connector reply")?
                .ready
        );
        let replacement = provider
            .exchange(exchange_request("replacement", owner.expose())?)
            .await?
            .into_inner();
        assert_eq!(replacement.provider_id, provider_id);
        let replacement = replacement.key.ok_or("Missing replacement key")?;
        let replacement_token = BearerSecret::parse(replacement.token.clone())?;
        let replacement_connection = app
            .prepare_provider_connection(&provider_id, &replacement_token.digest(), &control.id)
            .await?;
        app.admit_component_connection(&replacement_connection)
            .await?;
        provider
            .revoke_connector_session(authenticated(
                wire::RevokeConnectorSessionRequest {
                    provider_id: provider_id.clone(),
                    session_id: bootstrap.session_id.clone(),
                    request_id: "revoke-session".into(),
                    connection_id: replacement_connection.owner().connection_id.clone(),
                },
                &replacement.token,
            )?)
            .await?;
        assert_eq!(
            connector
                .refresh(authenticated(
                    wire::ConnectorKeyRequest {
                        session_id: bootstrap.session_id,
                        request_id: "revoked-refresh".into()
                    },
                    &refreshed.token
                )?)
                .await
                .err()
                .ok_or("Expected revoked session")?
                .code(),
            Code::Unauthenticated
        );
        let _ = frames
            .send(wire::ConnectorFrame {
                payload: Some(wire::connector_frame::Payload::Heartbeat(wire::Heartbeat {
                    connection_id: connected.connection_id,
                    saved_mount: None,
                })),
            })
            .await;
        let closed = tokio::time::timeout(Duration::from_secs(5), stream.message()).await?;
        assert!(closed.is_err() || matches!(closed, Ok(None)));
        admission.store(false, Ordering::Release);
        assert_eq!(
            provider
                .exchange(exchange_request("drained", owner.expose())?)
                .await
                .err()
                .ok_or("Expected admission rejection")?
                .code(),
            Code::Unavailable
        );
        app.drain_control(&control.id).await?;
        connections.drain().await?;
        app.withdraw_drained_control_connections(&control.id)
            .await?;
        Ok::<(), TestError>(())
    }))
}

#[test]
fn standalone_trust_is_private_bound_and_prohibitable() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("internal-trust.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([19; 32]),
    )?)?);
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    tokio::runtime::Runtime::new()?.block_on(support::scope(async |fixture| {
        let store = Store::connect_sqlite(path, cipher.clone()).await?;
        let app = Arc::new(ComputersService::new(store));
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let endpoint = format!("http://{}", listener.local_addr()?);
        let control = app.register_control(&endpoint).await?;
        let connections = ComponentConnectionServices::new(
            app.clone(),
            control.id.clone(),
            Arc::new(AtomicBool::new(true)),
        );
        let auth = Arc::new(chapchoo_rpc::ProviderAuthenticator::new(
            chapchoo_rpc::ProviderBootstrapConfig {
                trust_provider_ids: vec!["provider".into()],
                ..Default::default()
            },
            cipher.clone(),
            None,
        )?);
        let services = ComponentAuthenticationServices::new(
            app.clone(),
            control.id.clone(),
            connections.clone(),
        )
        .with_provider_authenticator(auth);
        let stopped = fixture.shutdown();
        fixture.server(
            Server::builder()
                .add_service(services.provider_server())
                .serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
                    let _ = stopped.await;
                }),
        );
        let (channel, incoming) = chapchoo_rpc::memory_transport();
        let stopped = fixture.shutdown();
        fixture.server(
            Server::builder()
                .add_service(services.internal_provider_server("provider".into()))
                .serve_with_incoming_shutdown(incoming, async {
                    let _ = stopped.await;
                }),
        );
        let mut public = ProviderAuthenticationClient::connect(endpoint).await?;
        let mut internal = ProviderAuthenticationClient::new(channel);
        let request = |id: &str, request_id: &str| {
            let mut request = exchange_request(request_id, "unused")?;
            request.evidence = None;
            if let Some(config) = request.configuration.as_mut() {
                config.registration_key = id.to_owned();
            }
            Ok::<_, TestError>(request)
        };
        assert_eq!(
            public
                .exchange(request("provider", "public")?)
                .await
                .err()
                .ok_or("Public Trust admitted")?
                .code(),
            Code::PermissionDenied
        );
        let first = internal
            .exchange(request("provider", "internal")?)
            .await?
            .into_inner();
        let recovered = internal
            .exchange(request("provider", "internal")?)
            .await?
            .into_inner();
        assert_eq!(first.provider_id, recovered.provider_id);
        let first = first.key.ok_or("Missing first key")?;
        let recovered = recovered.key.ok_or("Missing recovered key")?;
        assert_eq!(first.token, recovered.token);
        assert_eq!(first.expires_at, recovered.expires_at);
        assert_eq!(
            internal
                .exchange(request("foreign", "wrong-id")?)
                .await
                .err()
                .ok_or("Internal channel changed identity")?
                .code(),
            Code::PermissionDenied
        );
        let deny =
            ComponentAuthenticationServices::new(
                app.clone(),
                control.id.clone(),
                connections.clone(),
            )
            .with_provider_authenticator(Arc::new(
                chapchoo_rpc::ProviderAuthenticator::new(Default::default(), cipher, None)?,
            ));
        let (channel, incoming) = chapchoo_rpc::memory_transport();
        let stopped = fixture.shutdown();
        fixture.server(
            Server::builder()
                .add_service(deny.internal_provider_server("provider".into()))
                .serve_with_incoming_shutdown(incoming, async {
                    let _ = stopped.await;
                }),
        );
        let mut prohibited = ProviderAuthenticationClient::new(channel);
        assert_eq!(
            prohibited
                .exchange(request("provider", "prohibited")?)
                .await
                .err()
                .ok_or("Prohibited Trust admitted")?
                .code(),
            Code::PermissionDenied
        );
        drop(public);
        drop(internal);
        drop(prohibited);
        app.drain_control(&control.id).await?;
        connections.drain().await?;
        app.withdraw_drained_control_connections(&control.id)
            .await?;
        Ok::<(), TestError>(())
    }))
}
