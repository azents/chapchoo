mod support;
use chapchoo_protocol::relay::Chunk;
use chapchoo_relay::carrier::{CHUNK_LIMIT, channel, pump};

use std::{sync::Arc, time::Duration};
use support::Failure;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, duplex},
    task::JoinSet,
    time::timeout,
};
use tokio_rustls::TlsConnector;

#[tokio::test]
async fn inner_client_rpc_through_two_open_calls() -> Result<(), Failure> {
    timeout(Duration::from_secs(10), async {
        let mut tasks = JoinSet::new();
        let (phone, transport) = duplex(32 * 1024);
        let mac = support::tunnel(transport, &mut tasks).await?;
        let (acceptor, key) = support::tls()?;
        let mut roots = rustls::RootCertStore::empty();
        roots.add(key.cert.der().clone())?;
        let mut config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(roots)
        .with_no_client_auth();
        config.alpn_protocols = vec![b"h2".to_vec()];
        let dial = TlsConnector::from(Arc::new(config));
        let (client, server) = tokio::try_join!(
            dial.connect("relay.test".try_into()?, phone),
            acceptor.accept(mac)
        )?;
        support::client_rpc(client, server, &mut tasks).await?;
        tasks.shutdown().await;
        Ok::<_, Failure>(())
    })
    .await?
}

#[tokio::test]
async fn duplex_progress_beyond_flow_control_windows() -> Result<(), Failure> {
    timeout(Duration::from_secs(10), async {
        let mut tasks = JoinSet::new();
        let (phone, transport) = duplex(8192);
        let mac = support::tunnel(transport, &mut tasks).await?;
        let (mut a, mut b) = tokio::io::split(phone);
        let (mut c, mut d) = tokio::io::split(mac);
        let request: Vec<u8> = (0u8..=255).cycle().take(1024 * 1024 + 3).collect();
        let response = vec![91; 1024 * 1024 + 5];
        let mut at_mac = vec![0; request.len()];
        let mut at_phone = vec![0; response.len()];
        tokio::try_join!(
            b.write_all(&request),
            d.write_all(&response),
            a.read_exact(&mut at_phone),
            c.read_exact(&mut at_mac)
        )?;
        assert_eq!(at_mac, request);
        assert_eq!(at_phone, response);
        tasks.shutdown().await;
        Ok::<_, Failure>(())
    })
    .await?
}

#[tokio::test]
async fn malformed_chunks_and_closed_endpoint_retire_the_bridge() -> Result<(), Failure> {
    for size in [0, CHUNK_LIMIT + 1] {
        let (transport, _reader) = duplex(1);
        let (tx, _rx) = channel();
        let status = pump(
            transport,
            tokio_stream::once(Ok(Chunk {
                data: vec![0; size],
            })),
            tx,
        )
        .await
        .err()
        .ok_or("bad frame accepted")?;
        assert_eq!(status.code(), tonic::Code::InvalidArgument);
    }
    let (transport, _reader) = duplex(1);
    let (tx, rx) = channel();
    drop(rx);
    let result = timeout(
        Duration::from_secs(1),
        pump(transport, tokio_stream::pending(), tx),
    )
    .await?;
    assert!(result.is_err());
    Ok(())
}
