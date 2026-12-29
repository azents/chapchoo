//! Peer retry decisions are tested independently of component stream behavior.
use crate::support;

use base64::{Engine, engine::general_purpose::URL_SAFE};
use chapchoo_crypto::{BootstrapProviderPermit, CredentialCipher, RootKey};
use chapchoo_persistence::{Store, prepare_sqlite};
use chapchoo_protocol::control::{
    self as wire,
    peer_relay_server::{PeerRelay, PeerRelayServer},
};
use chapchoo_rpc::{PeerDelivery, memory_transport};
use chapchoo_service::{AcceptanceTime, ComputersService, ProviderCapabilities};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::Instant;
use tonic::{Request, Response, Status, transport::Server};
type Error = Box<dyn std::error::Error + Send + Sync>;
#[derive(Debug, Clone)]
struct Probe {
    calls: Arc<Mutex<Vec<wire::ProviderInvocation>>>,
    lose_initial_result: bool,
}
#[tonic::async_trait]
impl PeerRelay for Probe {
    async fn converge_provider(
        &self,
        _request: Request<wire::ProviderConvergence>,
    ) -> Result<Response<wire::ProviderInvocationResult>, Status> {
        Err(Status::unimplemented("Probe only"))
    }
    async fn invoke_provider(
        &self,
        request: Request<wire::ProviderInvocation>,
    ) -> Result<Response<wire::ProviderInvocationResult>, Status> {
        let mut calls = self
            .calls
            .lock()
            .map_err(|_| Status::internal("Probe lock failed"))?;
        calls.push(request.into_inner());
        if self.lose_initial_result && calls.len() == 1 {
            return Err(Status::unavailable("Injected transport-style failure"));
        }
        Ok(Response::new(wire::ProviderInvocationResult {
            outcome: if calls.len() == 1 {
                wire::ForwardingOutcome::NotOwner
            } else {
                wire::ForwardingOutcome::Completed
            } as i32,
            result: None,
        }))
    }
    async fn invoke_connector(
        &self,
        _request: Request<wire::ConnectorInvocation>,
    ) -> Result<Response<wire::ConnectorInvocationResult>, Status> {
        Err(Status::unimplemented("Probe only"))
    }
}
#[test]
fn exact_non_owner_allows_retry_and_lost_result_does_not_block_independent_work()
-> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("retry.sqlite");
    let cipher = Arc::new(CredentialCipher::new(RootKey::parse(
        URL_SAFE.encode([35; 32]),
    )?)?);
    prepare_sqlite(
        &path,
        &cipher,
        chapchoo_domain::DisplaySettings::parse("en", "UTC", "en-US"),
    )?;
    tokio::runtime::Runtime::new()?.block_on(support::scope(async |fixture| {
        let app = Arc::new(ComputersService::new(
            Store::connect_sqlite(path, cipher).await?,
        ));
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
        for lose_initial_result in [false, true] {
            let probe = Probe {
                calls: Arc::new(Mutex::new(vec![])),
                lose_initial_result,
            };
            let calls = probe.calls.clone();
            let (channel, incoming) = memory_transport();
            let stopped = fixture.shutdown();
            fixture.server(
                Server::builder()
                    .add_service(PeerRelayServer::new(probe))
                    .serve_with_incoming_shutdown(incoming, async {
                        let _ = stopped.await;
                    }),
            );
            let delivery = PeerDelivery::new(app.clone());
            delivery.register_local(control.id.clone(), channel)?;
            let request = |request_id: &str| wire::ProviderInvocation {
                provider_id: key.provider_id.clone(),
                command: Some(wire::ProviderCommand {
                    identity: Some(wire::CallIdentity {
                        request_id: request_id.into(),
                        call_id: "replaced".into(),
                        connection_id: String::new(),
                    }),
                    remaining_ms: 10_000,
                    ..Default::default()
                }),
                ..Default::default()
            };
            let result = delivery
                .provider(
                    request("stable-request"),
                    Instant::now() + Duration::from_secs(5),
                )
                .await?;
            if lose_initial_result {
                assert_eq!(result.outcome, wire::ForwardingOutcome::Failed as i32);
                assert!(result.result.is_none());
                assert_eq!(calls.lock().map_err(|_| "Probe lock failed")?.len(), 1);
                let independent = delivery
                    .provider(
                        request("independent-request"),
                        Instant::now() + Duration::from_secs(5),
                    )
                    .await?;
                assert_eq!(
                    independent.outcome,
                    wire::ForwardingOutcome::Completed as i32
                );
            } else {
                assert_eq!(result.outcome, wire::ForwardingOutcome::Completed as i32);
            }
            {
                let calls = calls.lock().map_err(|_| "Probe lock failed")?;
                assert_eq!(calls.len(), 2);
                let first = calls[0]
                    .command
                    .as_ref()
                    .and_then(|c| c.identity.as_ref())
                    .ok_or("First identity")?;
                let second = calls[1]
                    .command
                    .as_ref()
                    .and_then(|c| c.identity.as_ref())
                    .ok_or("Second identity")?;
                assert_eq!(first.request_id, "stable-request");
                assert_eq!(first.connection_id, prepared.owner().connection_id);
                assert_eq!(second.connection_id, prepared.owner().connection_id);
                if lose_initial_result {
                    assert_eq!(second.request_id, "independent-request");
                } else {
                    assert_eq!(first.request_id, second.request_id);
                    assert_ne!(first.call_id, second.call_id);
                    assert!(
                        calls[1]
                            .command
                            .as_ref()
                            .ok_or("Second command")?
                            .remaining_ms
                            <= calls[0]
                                .command
                                .as_ref()
                                .ok_or("First command")?
                                .remaining_ms
                    );
                }
            }
            drop(delivery);
        }
        Ok(())
    }))
}
