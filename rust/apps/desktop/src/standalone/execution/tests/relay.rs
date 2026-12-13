//! Runs only inside the isolated Swift release test driver.
use super::*;
use crate::standalone::remote::client::Client;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chapchoo_protocol::relay::{placement_server::PlacementServer, relay_server::RelayServer};
use chapchoo_relay::{
    broker::Broker,
    grant::route,
    inner::Identity,
    pairing::{Devices, Registry},
    placement,
};
use prost::Message;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::transport::{Certificate, ClientTlsConfig, Endpoint, Server, ServerTlsConfig};

#[tokio::test]
#[ignore = "requires the disposable iOS relay simulator driver"]
async fn simulator_relay_peer() -> TestResult {
    // Tonic's server builder needs an explicit choice in the desktop graph,
    // which links both rustls providers. The relay client uses ring.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let directory = std::path::PathBuf::from(std::env::var("CHAPCHOO_RELAY_TEST_DIR")?);
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("mac");
    let host = Arc::new(Host::open_installation(installation(&root).await?).await?);
    agent(&host, "first-agent").await?;
    agent(&host, "second-agent").await?;
    let identity = Arc::new(Identity::load(&Identity::generate()?)?);
    let registry = Registry::open(
        identity.public,
        "Test Mac".into(),
        host.account.clone(),
        host.team.clone(),
        Devices::default(),
        Box::new(|_| Ok(())),
    )?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let url = format!("https://{}", listener.local_addr()?);
    let credentials = tonic::transport::Identity::from_pem(
        std::fs::read(directory.join("leaf.pem"))?,
        std::fs::read(directory.join("leaf.key"))?,
    );
    let outer = Server::builder().tls_config(ServerTlsConfig::new().identity(credentials))?;
    let broker = Broker::default();
    let server = tokio::spawn(async move {
        let mut outer = outer;
        outer
            .add_service(PlacementServer::new(broker.clone()))
            .add_service(RelayServer::new(broker))
            .serve_with_incoming(TcpListenerStream::new(listener))
            .await
    });
    let channel =
        Endpoint::from_shared(url.clone())?
            .tls_config(ClientTlsConfig::new().ca_certificate(Certificate::from_pem(
                std::fs::read(directory.join("ca.pem"))?,
            )))?
            .connect()
            .await?;
    let invitation = registry.invite(url)?;
    let client = Client(host.clone());
    let listen = |lane| -> TestResult<_> {
        let key = identity.clone();
        let registry = registry.clone();
        let channel = channel.clone();
        let routes = client.routes()?;
        Ok(tokio::spawn(async move {
            key.serve(channel, &registry, lane, None, routes).await
        }))
    };
    let lane = invitation.lane.as_slice().try_into()?;
    let initial = listen(lane)?;
    let mut changes = registry.changes()?;
    let lookup = route(&identity.public, &lane);
    tokio::time::timeout(Duration::from_secs(10), async {
        while placement::locate(channel.clone(), &lookup).await.is_err() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await?;
    std::fs::write(
        directory.join("scan.tmp"),
        format!(
            "chapchoo://pair/v1/{}",
            URL_SAFE_NO_PAD.encode(invitation.encode_to_vec())
        ),
    )?;
    std::fs::rename(directory.join("scan.tmp"), directory.join("scan"))?;
    tokio::time::timeout(Duration::from_secs(120), async {
        while registry.comparison()?.is_none() {
            changes.changed().await?;
        }
        let (phone, digits) = registry.comparison()?.ok_or("No comparison")?;
        assert_eq!(phone, "Test iPhone");
        std::fs::write(directory.join("digits"), digits)?;
        registry.approve(&invitation.lane)?;
        let device = registry.devices()?.phones.pop().ok_or("No registration")?;
        // Exercise approval arriving before the dedicated placement.
        tokio::time::sleep(Duration::from_secs(1)).await;
        let connection = listen(device.lane)?;
        while !directory.join("finish").exists() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        connection.abort();
        Ok::<(), chapchoo::AppError>(())
    })
    .await??;
    initial.abort();
    server.abort();
    host.shutdown().await;
    Ok(())
}
