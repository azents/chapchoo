use crate::support;

use base64::{Engine, engine::general_purpose::URL_SAFE};
use chapchoo_crypto::{
    BearerSecret, BootstrapProviderPermit, CredentialCipher, PasswordCost, RootKey,
};
use chapchoo_domain::{EmailAddress, Password};
use chapchoo_persistence::{Store, prepare_sqlite};
use chapchoo_protocol::computers::{
    self as wire, agents_client::AgentsClient, computers_client::ComputersClient,
    provider_catalog_client::ProviderCatalogClient,
    provider_inventory_client::ProviderInventoryClient,
};
use chapchoo_rpc::{ComputerServices, memory_transport};
use chapchoo_service::{
    AcceptanceTime, AccountsConfig, AccountsService, ComputerRequest, ComputersService,
    PasswordWork, ProviderCapabilities, ProviderSource, ResourceEvidence, ResourceReport,
    SessionPolicy,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tonic::{Code, Request, transport::Server};
type Error = Box<dyn std::error::Error + Send + Sync>;
fn auth<T>(value: T, token: &BearerSecret) -> Result<Request<T>, Error> {
    let mut r = Request::new(value);
    r.metadata_mut().insert(
        "authorization",
        format!("Bearer {}", token.expose()).parse()?,
    );
    Ok(r)
}
fn agent(value: wire::CreateAgentResult) -> Result<wire::Agent, Error> {
    match value.outcome {
        Some(wire::create_agent_result::Outcome::Agent(agent)) => Ok(agent),
        _ => Err("Expected live Agent".into()),
    }
}
async fn account(
    accounts: &AccountsService,
    admin: &BearerSecret,
    email: &str,
) -> Result<BearerSecret, Error> {
    let email = EmailAddress::parse(email)?;
    let now = AcceptanceTime::System.now()?;
    let grant = accounts
        .issue_signup_grant(&admin.digest(), &email, now)
        .await?;
    Ok(accounts
        .redeem_signup(
            &grant.proof,
            email,
            Password::parse("Aa1!fixture-user".into())?,
            AcceptanceTime::System,
            None,
        )
        .await?
        .token)
}
#[test]
fn domain_rpc_keeps_private_owner_authority_and_independent_admin_residual_inventory()
-> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("computers.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([37; 32]),
    )?)?);
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    let setup = BearerSecret::generate()?;
    tokio::runtime::Runtime::new()?.block_on(support::scope(async |fixture| {
        let store = Store::connect_sqlite(path, cipher).await?;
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
        let admin = accounts
            .initialize(
                &setup,
                EmailAddress::parse("admin@example.invalid")?,
                Password::parse("Aa1!fixture-admin".into())?,
                AcceptanceTime::System,
                None,
            )
            .await?
            .token;
        let user = account(&accounts, &admin, "user@example.invalid").await?;
        let foreign = account(&accounts, &admin, "foreign@example.invalid").await?;
        let foreign_team = accounts
            .list_teams(&foreign.digest(), AcceptanceTime::System.now()?)
            .await?
            .remove(0);
        let team = accounts
            .list_teams(&user.digest(), AcceptanceTime::System.now()?)
            .await?
            .remove(0);
        let authentication_service = Arc::new(chapchoo_service::AuthenticationService::new(
            store.clone(),
            Arc::new(support::authentication::Provider::default()),
            1,
        )?);
        let authentication =
            chapchoo_rpc::AuthenticationServices::new(authentication_service.clone());
        let stopped = fixture.shutdown();
        fixture.server(async move {
            let _ = stopped.await;
            authentication_service.close();
            authentication_service.finish().await
        });
        let app = Arc::new(ComputersService::new(store.clone()));
        assert!(
            app.register_control("https://control.example.invalid:50053")
                .await
                .is_err()
        );
        let proof = BootstrapProviderPermit::new("provider".into())?.authenticated();
        let key = app
            .exchange_bootstrap_provider(
                &proof,
                "Fixture",
                ProviderCapabilities {
                    create: true,
                    start: true,
                    stop: true,
                    restart: true,
                },
                &chapchoo_domain::ProviderSubstrate::Kubernetes,
                &format!(
                    "{}:key",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_millis()
                ),
                AcceptanceTime::System,
            )
            .await?;
        let control = app.register_control("http://127.0.0.1:1").await?;
        let prepared = app
            .prepare_provider_connection(&key.provider_id, &key.key.token.digest(), &control.id)
            .await?;
        app.admit_component_connection(&prepared).await?;
        let admission = Arc::new(AtomicBool::new(true));
        let services = ComputerServices::new(app.clone()).with_admission(admission.clone());
        let (channel, incoming) = memory_transport();
        let stopped = fixture.shutdown();
        fixture.server(
            Server::builder()
                .add_service(
                    chapchoo_rpc::AccountServices::new(Arc::new(accounts)).changes_server(),
                )
                .add_service(services.agents_server())
                .add_service(services.computers_server())
                .add_service(services.catalog_server())
                .add_service(services.inventory_server())
                .add_service(authentication.server())
                .serve_with_incoming_shutdown(incoming, async {
                    let _ = stopped.await;
                }),
        );
        let mut agents = AgentsClient::new(channel.clone());
        assert_eq!(
            agents
                .change_task(auth(wire::AgentTaskChange::default(), &user)?)
                .await
                .err()
                .ok_or("Owner task mutation accepted")?
                .code(),
            Code::PermissionDenied
        );
        assert_eq!(
            agents
                .control_task_execution(auth(wire::AgentTaskExecutionCommand::default(), &user)?)
                .await
                .err()
                .ok_or("Owner execution command accepted")?
                .code(),
            Code::PermissionDenied
        );
        let mut computers = ComputersClient::new(channel.clone());
        let mut catalog = ProviderCatalogClient::new(channel.clone());
        let mut inventory = ProviderInventoryClient::new(channel.clone());
        let choices = catalog
            .list(auth(wire::Page::default(), &user)?)
            .await?
            .into_inner();
        assert_eq!(choices.items.len(), 1);
        assert_eq!(
            inventory
                .list_providers(auth(wire::Page::default(), &user)?)
                .await
                .err()
                .ok_or("Non-admin inventory")?
                .code(),
            Code::PermissionDenied
        );
        let creation = wire::CreateAgentRequest {
            team_id: team.id.clone(),
            authentication_id: support::authentication::register_personal(
                &store,
                &user.digest(),
                AcceptanceTime::System.now()?,
            )
            .await?,
            request_id: "create".into(),
            environment: Some(wire::create_agent_request::Environment::ProviderId(
                key.provider_id.clone(),
            )),
            name: "Private Agent name".into(),
            handle: "private-agent".into(),
            profile_image_id: app
                .agent_profile_images(&user.digest(), None, 1, AcceptanceTime::System)
                .await?[0]
                .id
                .clone(),
            palette_key: "sage".into(),
        };
        let created = agent(
            agents
                .create(auth(creation.clone(), &user)?)
                .await?
                .into_inner(),
        )?;
        let replay = agent(
            agents
                .create(auth(creation.clone(), &user)?)
                .await?
                .into_inner(),
        )?;
        assert_eq!(created.id, replay.id);
        assert_eq!(
            created
                .authentication
                .as_ref()
                .ok_or("Missing creation selection")?
                .authentication_id,
            creation.authentication_id
        );
        use chapchoo_protocol::authentication as auth_wire;
        let mut authentications =
            auth_wire::authentications_client::AuthenticationsClient::new(channel.clone());
        let personal_scope = Some(auth_wire::Scope {
            owner: Some(auth_wire::scope::Owner::Personal(())),
        });
        let registered = authentications
            .register_key(auth(
                auth_wire::RegisterKeyRequest {
                    scope: personal_scope.clone(),
                    request_id: "register-auth".into(),
                    name: "Selected key".into(),
                    key: b"fixture-key".to_vec(),
                },
                &user,
            )?)
            .await?
            .into_inner();
        let Some(auth_wire::accepted_result::Result::Record(registered)) = registered.result else {
            return Err(Error::from("Missing credential identity"));
        };
        let selection = auth_wire::SelectAgentRequest {
            request_id: "select-auth".into(),
            agent_id: created.id.clone(),
            authentication_id: registered.authentication_id.clone(),
            expected: Some(auth_wire::ExpectedSelection {
                authentication_id: creation.authentication_id.clone(),
                request_id: creation.request_id.clone(),
            }),
        };
        assert_eq!(
            authentications
                .select_agent(auth(selection.clone(), &foreign)?)
                .await
                .err()
                .ok_or("Foreign Agent management")?
                .code(),
            Code::NotFound
        );
        let selected = authentications
            .select_agent(auth(selection.clone(), &user)?)
            .await?
            .into_inner();
        assert!(matches!(
            selected.result,
            Some(auth_wire::accepted_result::Result::Selection(_))
        ));
        assert_eq!(
            authentications
                .select_agent(auth(selection, &user)?)
                .await?
                .into_inner(),
            selected
        );
        let with_selection = agents
            .get(auth(
                wire::AgentRequest {
                    agent_id: created.id.clone(),
                },
                &user,
            )?)
            .await?
            .into_inner();
        let saved = with_selection
            .authentication
            .ok_or("Missing saved reference projection")?;
        assert_eq!(saved.authentication_id, registered.authentication_id);
        assert_eq!(saved.request_id, "select-auth");
        assert_eq!(with_selection.computer, created.computer);
        let in_use = authentications
            .delete(auth(
                auth_wire::DeleteRequest {
                    scope: personal_scope,
                    request_id: "delete-selected".into(),
                    authentication_id: registered.authentication_id,
                    expected_request_id: "register-auth".into(),
                },
                &user,
            )?)
            .await?
            .into_inner();
        assert!(matches!(
            in_use.outcome,
            Some(auth_wire::delete_result::Outcome::InUse(()))
        ));
        assert!(!created.profile_image_asset_key.is_empty());
        verify_agent_integrations(&mut agents, &created.id, &user, &foreign).await?;
        let scoped = wire::TeamAgentRequest {
            team_id: team.id.clone(),
            handle: created.handle.clone(),
        };
        assert_eq!(
            agents
                .get_in_team(auth(scoped.clone(), &user)?)
                .await?
                .into_inner()
                .id,
            created.id
        );
        for (scope, caller) in [
            (scoped.clone(), &foreign),
            (
                wire::TeamAgentRequest {
                    team_id: foreign_team.id.clone(),
                    ..scoped
                },
                &user,
            ),
        ] {
            assert_eq!(
                agents
                    .get_in_team(auth(scope, caller)?)
                    .await
                    .err()
                    .ok_or("Scoped private access")?
                    .code(),
                Code::NotFound
            );
        }
        use chapchoo_protocol::accounts::{
            ChangeScope, client_changes_client::ClientChangesClient,
        };
        let mut changes = ClientChangesClient::new(channel.clone());
        let mut owner = changes.watch(auth((), &user)?).await?.into_inner();
        let mut other = changes.watch(auth((), &foreign)?).await?.into_inner();
        for listener in [&mut owner, &mut other] {
            let first = listener.message().await?.ok_or("missing readiness")?;
            assert_eq!(first.scope(), ChangeScope::Ready);
            assert!(first.agent_ids.is_empty());
        }
        let edit = wire::UpdateAgentProfileRequest {
            agent_id: created.id.clone(),
            name: "Saved profile".into(),
            profile_image_id: created.profile_image_id.clone(),
            palette_key: "rose".into(),
            expected: Some(wire::ExpectedAgentProfile {
                name: created.name.clone(),
                profile_image_id: created.profile_image_id.clone(),
                palette_key: created.palette_key.clone(),
            }),
        };
        assert_eq!(
            agents
                .update_profile(auth(edit.clone(), &foreign)?)
                .await
                .err()
                .ok_or("Foreign edit")?
                .code(),
            Code::NotFound
        );
        let saved = agents
            .update_profile(auth(edit, &user)?)
            .await?
            .into_inner();
        assert_eq!(saved.name, "Saved profile");
        // The catalog barrier follows the committed edit. No sleep-based absence check.
        store.changes().publish(chapchoo_changes::Change::Catalog);
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let private = owner.message().await?.ok_or("missing agent hint")?;
            assert_eq!(private.scope(), ChangeScope::Agent);
            assert_eq!(
                private.agent_ids.as_slice(),
                std::slice::from_ref(&created.id)
            );
            for listener in [&mut owner, &mut other] {
                let next = listener.message().await?.ok_or("missing catalog change")?;
                assert_eq!(next.scope(), ChangeScope::Catalog);
                assert!(next.agent_ids.is_empty());
            }
            Ok::<_, Error>(())
        })
        .await??;
        drop((owner, other, changes));
        assert_eq!(saved.handle, created.handle);
        assert_eq!(saved.palette_key, "rose");
        let history = wire::CreationResultRequest {
            request_id: creation.request_id.clone(),
        };
        assert!(
            agents
                .creation_result(auth(history.clone(), &foreign)?)
                .await?
                .into_inner()
                .outcome
                .is_none()
        );
        assert!(matches!(
            agents.creation_result(auth(history.clone(), &user)?).await?.into_inner().outcome,
            Some(wire::historical_creation_result::Outcome::Present(ref value))
                if value.assigned_agent_id == created.id && value.team_id == team.id
        ));
        let request = wire::AgentRequest {
            agent_id: created.id.clone(),
        };
        assert_eq!(
            agents
                .get(auth(request.clone(), &foreign)?)
                .await
                .err()
                .ok_or("Foreign private Agent")?
                .code(),
            Code::NotFound
        );
        assert_eq!(
            agents
                .get(auth(request.clone(), &admin)?)
                .await
                .err()
                .ok_or("Admin private Agent access")?
                .code(),
            Code::NotFound
        );
        assert_eq!(
            computers
                .get(auth(request.clone(), &foreign)?)
                .await
                .err()
                .ok_or("Foreign Computer")?
                .code(),
            Code::NotFound
        );
        let retry = wire::PreparationRetryRequest {
            agent_id: created.id.clone(),
            request_id: "retry".into(),
            expected_request_id: "create".into(),
        };
        assert_eq!(
            computers
                .retry_preparation(auth(retry.clone(), &foreign)?)
                .await
                .err()
                .ok_or("Foreign preparation retry")?
                .code(),
            Code::NotFound
        );
        assert!(
            computers
                .retry_preparation(auth(retry, &user)?)
                .await
                .is_err(),
            "Preparation without positive safe evidence must not be retried"
        );
        let computer = created.computer.as_ref().ok_or("Missing Computer")?;
        assert_eq!(computer.power, wire::Power::Unknown as i32);
        assert_eq!(computer.connector, wire::Connectivity::Disconnected as i32);
        assert_eq!(computer.management, wire::Connectivity::Connected as i32);
        assert!(
            computer
                .actions
                .iter()
                .any(|a| a.action == wire::Action::Start as i32 && !a.available)
        );
        let scope = ComputerRequest {
            computer_id: &computer.id,
            request_id: "create",
        };
        let source = ProviderSource {
            provider_id: &key.provider_id,
            control_id: &control.id,
            connection_id: &prepared.owner().connection_id,
            credential: &key.key.token.digest(),
        };
        let execution = app
            .reserve_execution(
                &source,
                scope,
                &chapchoo_domain::NativeScope::kubernetes("fixture".into())?,
            )
            .await?;
        for resource in &execution.resources {
            app.report_resource(
                &source,
                scope,
                ResourceReport {
                    native: resource.native(),
                    execution_id: resource.execution_id.as_deref(),
                    evidence: ResourceEvidence::OwnedPresent {
                        identity: &chapchoo_domain::NativeIdentity::KubernetesObject(
                            chapchoo_domain::KubernetesUid::parse(format!(
                                "uid-{}",
                                resource.kind().as_str()
                            ))?,
                        ),
                    },
                },
            )
            .await?;
        }
        app.report_execution_running(&source, scope, &execution.execution_id)
            .await?;
        let running = computers
            .get(auth(request.clone(), &user)?)
            .await?
            .into_inner();
        assert_eq!(running.power, wire::Power::Running as i32);
        assert!(
            running
                .actions
                .iter()
                .any(|a| a.action == wire::Action::Stop as i32 && a.available)
        );
        assert_eq!(running.connector, wire::Connectivity::Disconnected as i32);
        let invalid = wire::LifecycleRequest {
            agent_id: created.id.clone(),
            request_id: "bad".into(),
            expected_request_id: "create".into(),
            action: 999,
        };
        assert_eq!(
            computers
                .request_lifecycle(auth(invalid, &user)?)
                .await
                .err()
                .ok_or("Invalid action")?
                .code(),
            Code::InvalidArgument
        );
        let list = inventory
            .list_computers(auth(
                wire::InventoryRequest {
                    provider_id: key.provider_id.clone(),
                    page: None,
                },
                &admin,
            )?)
            .await?
            .into_inner();
        assert_eq!(list.items.len(), 1);
        assert_eq!(list.items[0].power, running.power);
        assert_eq!(list.items[0].management, running.management);
        let page = inventory
            .list_resources(auth(
                wire::ResourcePage {
                    computer_id: computer.id.clone(),
                    limit: 1,
                    after: None,
                },
                &admin,
            )?)
            .await?
            .into_inner();
        assert_eq!(page.items.len(), 1);
        let later = inventory
            .list_resources(auth(
                wire::ResourcePage {
                    computer_id: computer.id.clone(),
                    limit: 20,
                    after: page.next_after,
                },
                &admin,
            )?)
            .await?
            .into_inner();
        assert_eq!(later.items.len(), 2);
        let deletion = wire::LifecycleRequest {
            agent_id: created.id.clone(),
            request_id: "delete".into(),
            expected_request_id: "create".into(),
            action: wire::Action::Delete as i32,
        };
        let deleting = computers
            .request_lifecycle(auth(deletion, &user)?)
            .await?
            .into_inner();
        assert!(
            deleting
                .computer
                .ok_or("Deleting Computer")?
                .force_remove_available
        );
        agents
            .force_remove(auth(
                wire::ForceRemoveRequest {
                    agent_id: created.id.clone(),
                    deletion_request_id: "delete".into(),
                },
                &user,
            )?)
            .await?;
        assert_eq!(
            agents
                .get(auth(request, &user)?)
                .await
                .err()
                .ok_or("Removed Agent remains")?
                .code(),
            Code::NotFound
        );
        let residual = inventory
            .list_computers(auth(
                wire::InventoryRequest {
                    provider_id: key.provider_id.clone(),
                    page: None,
                },
                &admin,
            )?)
            .await?
            .into_inner();
        assert!(residual.items[0].residual);
        assert_eq!(residual.items[0].id, computer.id);
        assert!(matches!(
            agents
                .create(auth(creation.clone(), &user)?)
                .await?
                .into_inner()
                .outcome,
            Some(wire::create_agent_result::Outcome::Removed(_))
        ));
        assert!(matches!(
            agents.creation_result(auth(history, &user)?).await?.into_inner().outcome,
            Some(wire::historical_creation_result::Outcome::Removed(ref value))
                if value.assigned_agent_id == created.id
        ));
        assert!(
            agents
                .list(auth(
                    wire::AgentListRequest {
                        team_id: foreign_team.id,
                        page: Some(wire::Page::default()),
                    },
                    &foreign,
                )?)
                .await?
                .into_inner()
                .items
                .is_empty()
        );
        assert_eq!(
            agents
                .list(auth(
                    wire::AgentListRequest {
                        team_id: team.id,
                        page: Some(wire::Page {
                            limit: 21,
                            after: None
                        }),
                    },
                    &user
                )?)
                .await
                .err()
                .ok_or("Unbounded page")?
                .code(),
            Code::InvalidArgument
        );
        verify_mac_assignment(
            &mut agents,
            creation,
            &user,
            &foreign,
            &store,
            &app,
            &control.id,
        )
        .await?;
        admission.store(false, Ordering::Release);
        assert_eq!(
            catalog
                .list(auth(wire::Page::default(), &user)?)
                .await
                .err()
                .ok_or("Closed admission")?
                .code(),
            Code::Unavailable
        );
        drop((agents, computers, catalog, inventory, channel));
        Ok(())
    }))
}

async fn verify_mac_assignment(
    agents: &mut AgentsClient<tonic::transport::Channel>,
    mut draft: wire::CreateAgentRequest,
    user: &BearerSecret,
    foreign: &BearerSecret,
    store: &Store,
    computers: &Arc<ComputersService>,
    control_id: &str,
) -> Result<(), Error> {
    use chapchoo_domain::{ConversationTarget, ConversationText};
    use chapchoo_persistence::{
        AcceptConversationInput, ConversationInputCandidate, ConversationInputQueueState,
        DirectoryPolicy, RetryConversationInput, StoreError,
    };
    use wire::{create_agent_request::Environment, create_agent_result::Outcome};

    let proof = BearerSecret::generate()?;
    let target = wire::MacComputerProof {
        protocol_epoch: 2,
        continuity_proof: proof.expose().into(),
        expected_computer_id: None,
    };
    let mut assignments = wire::MacAssignmentRequest {
        mac: Some(target.clone()),
        page: Some(wire::Page {
            limit: 1,
            after: None,
        }),
    };
    assert!(
        agents
            .list_mac_assignments(auth(assignments.clone(), user)?)
            .await?
            .into_inner()
            .items
            .is_empty()
    );

    draft.request_id = "mac-first".into();
    draft.handle = "mac-first".into();
    draft.environment = Some(Environment::Mac(target.clone()));
    let outcome = agents
        .create(auth(draft.clone(), user)?)
        .await?
        .into_inner()
        .outcome;
    let Some(Outcome::PreparingWorkspace(first)) = outcome else {
        return Err("Mac Agent creation must wait for workspace".into());
    };
    let computer = first.computer.ok_or("Missing Mac Computer")?;
    assert_eq!(computer.kind, i32::from(wire::ComputerKind::Local));
    assert!(computer.provider_id.is_none());
    let target = wire::MacComputerProof {
        expected_computer_id: Some(computer.id.clone()),
        ..target
    };
    assignments.mac = Some(target.clone());
    draft.environment = Some(Environment::Mac(target.clone()));
    assert!(matches!(
        agents.create(auth(draft.clone(), user)?).await?.into_inner().outcome,
        Some(Outcome::PreparingWorkspace(again)) if again.id == first.id
    ));
    let finish = wire::FinishMacWorkspaceRequest {
        agent_id: first.id.clone(),
        mac: Some(target.clone()),
        binding_secret: Some(vec![11; 32]),
    };
    assert_eq!(
        agents
            .finish_mac_workspace(auth(finish.clone(), foreign)?)
            .await
            .err()
            .ok_or("foreign account accepted a Mac assignment")?
            .code(),
        Code::NotFound,
    );
    let wrong_proof = wire::MacComputerProof {
        protocol_epoch: 2,
        continuity_proof: BearerSecret::generate()?.expose().into(),
        ..target.clone()
    };
    let wrong = wire::FinishMacWorkspaceRequest {
        mac: Some(wrong_proof),
        ..finish.clone()
    };
    assert_eq!(
        agents
            .finish_mac_workspace(auth(wrong, user)?)
            .await
            .err()
            .ok_or("different Mac accepted the workspace")?
            .code(),
        Code::NotFound,
    );
    assert_eq!(
        agents
            .finish_mac_workspace(auth(finish, user)?)
            .await?
            .into_inner()
            .id,
        first.id
    );
    assert_eq!(
        agent(
            agents
                .create(auth(draft.clone(), user)?)
                .await?
                .into_inner()
        )?
        .id,
        first.id
    );

    let legacy = wire::MacComputerProof {
        protocol_epoch: 0,
        ..target.clone()
    };
    assert_eq!(
        agents
            .list_mac_assignments(auth(
                wire::MacAssignmentRequest {
                    mac: Some(legacy),
                    ..assignments.clone()
                },
                user
            )?)
            .await
            .err()
            .ok_or("Legacy peer admitted")?
            .code(),
        Code::FailedPrecondition
    );
    let mut maintenance = wire::MacMaintenanceRequest {
        mac: Some(target.clone()),
        move_id: "move-1".into(),
        action: 1,
        participants: vec![wire::mac_maintenance_request::Participant {
            agent_id: first.id.clone(),
            execution_id: None,
        }],
    };
    for action in [1, 1, 2] {
        maintenance.action = action;
        let state = agents
            .mac_maintenance(auth(maintenance.clone(), user)?)
            .await?
            .into_inner();
        assert!(state.drained && state.released && !state.ended);
    }
    maintenance.action = 3;
    assert!(
        agents
            .mac_maintenance(auth(maintenance.clone(), user)?)
            .await?
            .into_inner()
            .ended
    );
    maintenance.action = 1;
    assert!(
        agents
            .mac_maintenance(auth(maintenance, user)?)
            .await?
            .into_inner()
            .ended
    );
    draft.request_id = "mac-second".into();
    draft.handle = "mac-second".into();
    let Some(Outcome::PreparingWorkspace(second)) = agents
        .create(auth(draft, user)?)
        .await?
        .into_inner()
        .outcome
    else {
        return Err("Missing second Mac Agent".into());
    };
    assert_ne!(second.id, first.id);
    assert_eq!(
        second.computer.ok_or("Missing second Mac Computer")?.id,
        computer.id
    );
    agents
        .finish_mac_workspace(auth(
            wire::FinishMacWorkspaceRequest {
                agent_id: second.id.clone(),
                mac: Some(target.clone()),
                binding_secret: Some(vec![12; 32]),
            },
            user,
        )?)
        .await?;

    let first_page = agents
        .list_mac_assignments(auth(assignments.clone(), user)?)
        .await?
        .into_inner();
    assert_eq!(first_page.items.len(), 1);
    assignments.page.as_mut().ok_or("Missing page")?.after = first_page.next_after;
    assert!(
        assignments
            .page
            .as_ref()
            .is_some_and(|page| page.after.is_some())
    );
    let next_page = agents
        .list_mac_assignments(auth(assignments, user)?)
        .await?
        .into_inner();
    assert_eq!(next_page.items.len(), 1);
    assert_ne!(first_page.items[0].agent_id, next_page.items[0].agent_id);

    let draft = AcceptConversationInput {
        agent_id: first.id.clone(),
        conversation_id: None,
        request_id: "mac-send".into(),
        target: ConversationTarget::NotStarted,
        text: ConversationText::parse("Retain the exact message".into())?,
    };
    let owner = user.digest();
    assert!(matches!(
        store
            .accept_conversation_input(&owner, &draft, AcceptanceTime::System.now()?)
            .await,
        Err(StoreError::InvalidTransition)
    ));

    let mut first_session = None;
    let mut first_connector = None;
    let mut first_reservation = None;
    for (agent_id, byte) in [(&first.id, 11), (&second.id, 12)] {
        let reserve = wire::ReserveMacExecutionRequest {
            agent_id: agent_id.clone(),
            mac: Some(target.clone()),
            binding_secret: vec![byte; 32],
            request_id: "first-execution".into(),
            expected_execution_id: None,
            recovery_execution_id: None,
        };
        let session = agents
            .reserve_mac_execution(auth(reserve.clone(), user)?)
            .await?
            .into_inner();
        assert_eq!(
            agents
                .reserve_mac_execution(auth(reserve.clone(), user)?)
                .await?
                .into_inner(),
            session
        );
        let mut recovery = reserve.clone();
        recovery.recovery_execution_id = Some(session.execution_id.clone());
        assert_eq!(
            agents
                .reserve_mac_execution(auth(recovery.clone(), user)?)
                .await?
                .into_inner(),
            session
        );
        recovery.request_id = "unaccepted-recovery".into();
        recovery.expected_execution_id = Some(session.execution_id.clone());
        assert!(
            agents
                .reserve_mac_execution(auth(recovery, user)?)
                .await
                .is_err()
        );
        let initial = BearerSecret::parse(session.initial_key)?;
        let key = computers
            .exchange_connector_key(
                &session.session_id,
                &initial.digest(),
                "exchange-mac",
                AcceptanceTime::System,
            )
            .await?;
        let prepared = computers
            .prepare_connector_connection(&session.session_id, &key.token.digest(), control_id)
            .await?;
        computers.admit_component_connection(&prepared).await?;
        if agent_id == &first.id {
            first_session = Some(session.execution_id);
            first_connector = Some((session.session_id, key.token, prepared));
            first_reservation = Some(reserve);
        }
    }
    assert!(
        computers
            .resolve_local_connector_route(&first.id)
            .await?
            .is_some()
    );
    assert!(
        computers
            .resolve_local_connector_route(&second.id)
            .await?
            .is_some()
    );
    let accepted = store
        .accept_conversation_input(&owner, &draft, AcceptanceTime::System.now()?)
        .await?;
    let candidate = ConversationInputCandidate {
        id: accepted.id.clone(),
        agent_id: first.id.clone(),
        conversation_id: accepted.conversation_id.clone(),
    };
    let (connector_session, key, prepared) = first_connector.ok_or("Missing first Connector")?;
    verify_mac_original_command_scope(
        computers,
        (prepared.owner(), &connector_session, &key),
        [&first.id, &second.id],
        &computer,
        first_session
            .as_deref()
            .ok_or("Missing original source execution")?,
    )
    .await?;

    assert!(
        store
            .close_connector_connection(&connector_session, &key.digest(), prepared.owner())
            .await?
    );
    assert!(
        store
            .claim_conversation_input(&candidate, DirectoryPolicy::default())
            .await?
            .is_none()
    );
    assert_eq!(
        store
            .accept_conversation_input(&owner, &draft, AcceptanceTime::System.now()?)
            .await?
            .id,
        accepted.id
    );
    let fresh = AcceptConversationInput {
        request_id: "mac-offline".into(),
        ..draft.clone()
    };
    assert!(matches!(
        store
            .accept_conversation_input(&owner, &fresh, AcceptanceTime::System.now()?)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    assert!(
        computers
            .resolve_local_connector_route(&second.id)
            .await?
            .is_some()
    );

    let reconnected = computers
        .prepare_connector_connection(&connector_session, &key.digest(), control_id)
        .await?;
    computers.admit_component_connection(&reconnected).await?;
    let claimed = store
        .claim_conversation_input(&candidate, DirectoryPolicy::default())
        .await?
        .ok_or("Same execution could not reclaim waiting message")?;
    assert_eq!(claimed.receipt.text, draft.text);
    let mut release = wire::ReleaseMacExecutionRequest {
        agent_id: first.id.clone(),
        mac: Some(target),
        execution_id: first_session.ok_or("Missing first execution")?,
        app_server_exited: false,
    };
    agents
        .release_mac_execution(auth(release.clone(), user)?)
        .await?;
    assert_eq!(
        store
            .conversation_input_queue_state(&accepted.conversation_id, &accepted.id)
            .await?,
        ConversationInputQueueState::Error
    );
    assert!(
        store
            .conversation_input_failed_for_owner(&accepted.conversation_id, &accepted.id)
            .await?
    );
    let retry = RetryConversationInput {
        agent_id: first.id.clone(),
        conversation_id: accepted.conversation_id.clone(),
        original_input_id: accepted.id.clone(),
        original_request_id: accepted.request_id.clone(),
        target: ConversationTarget::NotStarted,
        request_id: "mac-retry".into(),
    };
    assert!(matches!(
        store
            .retry_failed_conversation_input(&owner, &retry, AcceptanceTime::System.now()?)
            .await,
        Err(StoreError::InvalidTransition)
    ));
    release.app_server_exited = true;
    let wrong_agent = wire::ReleaseMacExecutionRequest {
        agent_id: second.id.clone(),
        ..release.clone()
    };
    let failure = agents.release_mac_execution(auth(wrong_agent, user)?).await;
    assert_eq!(
        failure
            .err()
            .ok_or("Accepted another Agent's exit confirmation")?
            .code(),
        Code::NotFound
    );
    for _ in 0..2 {
        agents
            .release_mac_execution(auth(release.clone(), user)?)
            .await?;
    }
    let late_reservation = agents
        .reserve_mac_execution(auth(
            first_reservation
                .clone()
                .ok_or("Missing first reservation")?,
            user,
        )?)
        .await;
    assert_eq!(
        late_reservation
            .err()
            .ok_or("Retired request was accepted")?
            .code(),
        tonic::Code::AlreadyExists
    );
    assert!(
        computers
            .resolve_local_connector_route(&first.id)
            .await?
            .is_none()
    );
    assert!(
        computers
            .resolve_local_connector_route(&second.id)
            .await?
            .is_some()
    );
    let successor = agents
        .reserve_mac_execution(auth(
            wire::ReserveMacExecutionRequest {
                request_id: "second-execution".into(),
                ..first_reservation.ok_or("Missing successor Mac proof")?
            },
            user,
        )?)
        .await?
        .into_inner();
    assert_ne!(successor.execution_id, release.execution_id);
    let key = computers
        .exchange_connector_key(
            &successor.session_id,
            &BearerSecret::parse(successor.initial_key)?.digest(),
            "exchange-successor",
            AcceptanceTime::System,
        )
        .await?;
    let connected = computers
        .prepare_connector_connection(&successor.session_id, &key.token.digest(), control_id)
        .await?;
    computers.admit_component_connection(&connected).await?;
    assert!(
        store
            .claim_conversation_input(&candidate, DirectoryPolicy::default())
            .await?
            .is_none()
    );
    let retried = store
        .retry_failed_conversation_input(&owner, &retry, AcceptanceTime::System.now()?)
        .await?
        .into_receipt();
    assert_ne!(retried.id, accepted.id);
    assert_eq!(retried.text, accepted.text);
    store
        .logout_session(&owner, AcceptanceTime::System.now()?)
        .await?;
    assert!(
        computers
            .resolve_local_connector_route(&second.id)
            .await?
            .is_none()
    );
    Ok(())
}

async fn verify_mac_original_command_scope(
    computers: &Arc<ComputersService>,
    source: (&chapchoo_service::ConnectionOwner, &str, &BearerSecret),
    agents: [&str; 2],
    computer: &wire::Computer,
    execution: &str,
) -> Result<(), Error> {
    use chapchoo_protocol::{control, conversations};
    use chapchoo_rpc::{ComponentAuthenticationServices, ComponentConnectionServices};
    let (route, session, key) = source;
    let [first, second] = agents;
    support::scope(async |fixture| {
        let streams = ComponentConnectionServices::new(
            computers.clone(),
            route.control_id.clone(),
            Arc::new(AtomicBool::new(true)),
        );
        let authentication = ComponentAuthenticationServices::new(
            computers.clone(),
            route.control_id.clone(),
            streams,
        );
        let (channel, incoming) = memory_transport();
        let stop = fixture.shutdown();
        fixture.server(
            Server::builder()
                .add_service(authentication.connector_server())
                .serve_with_incoming_shutdown(incoming, async {
                    let _ = stop.await;
                }),
        );
        let mut connector =
            control::connector_authentication_client::ConnectorAuthenticationClient::new(channel);
        let source = control::ConnectorConnectionCheck {
            session_id: session.into(),
            instance_id: route.control_id.clone(),
            connection_id: route.connection_id.clone(),
        };
        for (agent, allowed) in [(first, true), (second, false)] {
            let command = control::ConnectorCommandCheck {
                source: Some(source.clone()),
                command: Some(control::ConnectorCommand {
                    identity: Some(control::CallIdentity {
                        connection_id: route.connection_id.clone(),
                        request_id: computer.request_id.clone(),
                        call_id: "fixture-probe".into(),
                    }),
                    computer: Some(control::ComputerContext {
                        computer_id: computer.id.clone(),
                        request_id: computer.request_id.clone(),
                        execution_id: execution.into(),
                    }),
                    remaining_ms: 1000,
                    operation: Some(control::connector_command::Operation::ReadSharedOriginal(
                        control::ReadSharedOriginal {
                            scope: Some(conversations::ChatOriginalRequest {
                                scope: Some(conversations::MessageScope {
                                    agent_id: agent.into(),
                                    ..Default::default()
                                }),
                                probe: true,
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                    )),
                }),
            };
            assert_eq!(
                connector
                    .check_command(auth(command.clone(), key)?)
                    .await
                    .is_ok(),
                allowed
            );
            let mut captions = command;
            captions
                .command
                .as_mut()
                .ok_or("Missing command")?
                .operation = Some(control::connector_command::Operation::CallCaptions(
                conversations::CallCaptionRead {
                    agent_id: agent.into(),
                    ..Default::default()
                },
            ));
            assert_eq!(
                connector.check_command(auth(captions, key)?).await.is_ok(),
                allowed
            );
        }
        Ok(())
    })
    .await
}

async fn verify_agent_integrations(
    agents: &mut wire::agents_client::AgentsClient<tonic::transport::Channel>,
    agent_id: &str,
    owner: &BearerSecret,
    stranger: &BearerSecret,
) -> Result<(), Error> {
    use wire::{
        agent_integration::Settings, agent_integration_change_request::Change,
        agent_mcp_connection_draft::Authentication, test_mcp_connection_result::Outcome,
    };
    let page = wire::AgentIntegrationListRequest {
        agent_id: agent_id.into(),
        after: None,
    };
    let connection = wire::AgentMcpConnectionDraft {
        // Saving local syntax is allowed; the actual connection test must deny it.
        endpoint: "https://127.0.0.1:1/mcp".into(),
        authentication: Some(Authentication::ReplaceBearer(
            "synthetic-rpc-mcp-token".into(),
        )),
    };
    assert!(!format!("{connection:?}").contains("synthetic-rpc-mcp-token"));
    let add = wire::AgentIntegrationChangeRequest {
        agent_id: agent_id.into(),
        request_id: "add-fixture-mcp".into(),
        change: Some(Change::CreateMcp(wire::AgentMcpDraft {
            display_name: "Fixture MCP".into(),
            connection: Some(connection.clone()),
        })),
    };
    let test = wire::TestMcpConnectionRequest {
        agent_id: agent_id.into(),
        integration_id: None,
        connection: Some(connection.clone()),
    };
    assert_eq!(
        agents
            .test_mcp_connection(auth(test.clone(), stranger)?)
            .await
            .err()
            .ok_or("Foreign test should not admit I/O")?
            .code(),
        Code::NotFound,
    );
    assert_eq!(
        agents
            .test_mcp_connection(auth(test, owner)?)
            .await?
            .into_inner()
            .outcome,
        Some(Outcome::Failure(
            wire::McpConnectionTestFailure::DestinationDenied.into()
        )),
    );
    assert!(
        agents
            .list_integrations(auth(page.clone(), owner)?)
            .await?
            .into_inner()
            .items
            .is_empty()
    );
    let receipt = agents
        .change_integration(auth(add.clone(), owner)?)
        .await?
        .into_inner();
    assert_eq!(
        receipt.action,
        i32::from(wire::AgentIntegrationAction::Create)
    );
    let lookup = wire::AgentIntegrationResultRequest {
        agent_id: agent_id.into(),
        request_id: add.request_id,
    };
    assert_eq!(
        agents
            .integration_result(auth(lookup, owner)?)
            .await?
            .into_inner()
            .receipt
            .as_ref(),
        Some(&receipt),
    );
    assert_eq!(
        agents
            .list_integrations(auth(page.clone(), stranger)?)
            .await
            .err()
            .ok_or("Foreign integration listing")?
            .code(),
        Code::NotFound,
    );
    let saved = agents
        .list_integrations(auth(page.clone(), owner)?)
        .await?
        .into_inner();
    assert_eq!(saved.items.len(), 1);
    assert_eq!(saved.items[0].id, receipt.integration_id);
    assert_eq!(
        saved.items[0].settings,
        Some(Settings::Mcp(wire::AgentMcpSettings {
            endpoint: connection.endpoint,
            has_bearer: true
        })),
    );
    let remove = wire::AgentIntegrationChangeRequest {
        agent_id: agent_id.into(),
        request_id: "delete-fixture-mcp".into(),
        change: Some(Change::DeleteIntegrationId(receipt.integration_id)),
    };
    let deleted = agents
        .change_integration(auth(remove.clone(), owner)?)
        .await?
        .into_inner();
    assert_eq!(
        deleted.action,
        i32::from(wire::AgentIntegrationAction::Delete)
    );
    assert_eq!(
        agents
            .change_integration(auth(remove, owner)?)
            .await?
            .into_inner(),
        deleted
    );
    assert!(
        agents
            .list_integrations(auth(page, owner)?)
            .await?
            .into_inner()
            .items
            .is_empty()
    );
    Ok(())
}
