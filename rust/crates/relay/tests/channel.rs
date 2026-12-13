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

use chapchoo_protocol::{
    accounts::client_installation_client::ClientInstallationClient,
    relay::{
        DeviceProof, Hello, pairing_client::PairingClient, placement_server::PlacementServer,
        relay_client::RelayClient, relay_server::RelayServer,
    },
};
use chapchoo_relay::{
    broker::Broker,
    grant::{Id, hash, installation, route, sign},
    inner::Identity,
    pairing::{Devices, Registry},
    placement,
};
use tokio_stream::wrappers::TcpListenerStream;
use tonic::transport::{Channel, Endpoint, Server};

struct Fixture {
    outer: Channel,
    host: Arc<Identity>,
    roots: rustls::RootCertStore,
    registry: Registry,
}
impl Fixture {
    async fn open(
        &self,
        lane: Id,
        tasks: &mut JoinSet<Result<(), Failure>>,
    ) -> Result<(Channel, Id), Failure> {
        let host = self.host.clone();
        let registry = self.registry.clone();
        let outer = self.outer.clone();
        tasks.spawn(async move {
            host.serve(outer, &registry, lane, None, support::account_routes())
                .await?;
            Ok(())
        });
        let route = route(&self.host.public, &lane);
        let binding = loop {
            match placement::locate(self.outer.clone(), &route).await {
                Ok(target) => break target,
                Err(status) if status.code() == tonic::Code::Unavailable => {
                    tokio::task::yield_now().await
                }
                Err(status) => return Err(status.into()),
            }
        };
        let (tx, rx) = channel();
        let response = RelayClient::new(self.outer.clone())
            .open(placement::open_request(&route, binding, Vec::new(), rx)?)
            .await?;
        let (client, socket) = duplex(32768);
        tasks.spawn(async move { Ok(pump(socket, response.into_inner(), tx).await?) });
        let mut config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(self.roots.clone())
        .with_no_client_auth();
        config.alpn_protocols = vec![b"h2".to_vec()];
        let tls = TlsConnector::from(Arc::new(config))
            .connect("mac.chapchoo.com".try_into()?, client)
            .await?;
        let exporter = tls.get_ref().1.export_keying_material(
            [0; 32],
            b"EXPORTER-Channel-Binding",
            Some(&[]),
        )?;
        let mut stream = Some(tls);
        let inner = Endpoint::from_static("http://mac.chapchoo.com")
            .connect_with_connector(tower::service_fn(move |_| {
                std::future::ready(
                    stream
                        .take()
                        .map(hyper_util::rt::TokioIo::new)
                        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotConnected)),
                )
            }))
            .await?;
        Ok((inner, exporter))
    }
}

#[tokio::test]
async fn pairing_then_fresh_channel_proof_and_revocation() -> Result<(), Failure> {
    timeout(Duration::from_secs(15), async {
        let mut tasks = JoinSet::<Result<(), Failure>>::new();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let url = format!("http://{}", listener.local_addr()?);
        tasks.spawn(async move {
            let broker = Broker::default();
            Server::builder()
                .add_service(PlacementServer::new(broker.clone()))
                .add_service(RelayServer::new(broker))
                .serve_with_incoming(TcpListenerStream::new(listener))
                .await?;
            Ok(())
        });
        let der = Identity::generate()?;
        let host = Arc::new(Identity::load(&der)?);
        let root = rcgen::CertificateParams::new(vec!["mac.chapchoo.com".to_owned()])?
            .self_signed(&rcgen::KeyPair::try_from(der.as_slice())?)?;
        let mut roots = rustls::RootCertStore::empty();
        roots.add(root.der().clone())?;
        let registry = Registry::open(
            host.public,
            "Mac".into(),
            "local".into(),
            "team".into(),
            Devices::default(),
            Box::new(|_| Ok(())),
        )?;
        let invitation = registry.invite(url.clone())?;
        let fixture = Fixture {
            outer: Endpoint::from_shared(url)?.connect().await?,
            host,
            registry,
            roots,
        };
        let (inner, exporter) = fixture
            .open(invitation.lane.as_slice().try_into()?, &mut tasks)
            .await?;
        let mut account = ClientInstallationClient::new(inner.clone());
        assert_eq!(
            account
                .get_fingerprint(())
                .await
                .err()
                .ok_or("unverified access")?
                .code(),
            tonic::Code::PermissionDenied
        );
        let mut pairing = PairingClient::new(inner);
        let nonce = pairing.begin(Hello {}).await?.into_inner().nonce;
        let phone = support::test_key()?;
        let public_key = installation(&phone)?.to_vec();
        let digest = hash(&[
            b"chapchoo.relay.invite.v1\0",
            &fixture.host.public,
            &invitation.lane,
            &invitation.secret,
            &public_key,
            &hash(&[b"Mac"]),
            &hash(&[b"Phone"]),
        ]);
        let proof = |exporter: &Id, id: &[u8], nonce: &[u8]| {
            sign(
                &phone,
                &[
                    b"chapchoo.relay.device.v1\0".as_slice(),
                    exporter,
                    id,
                    nonce,
                ]
                .concat(),
            )
        };
        let mut changed = fixture.registry.changes()?;
        let claim = pairing.prove(DeviceProof {
            public_key: public_key.clone(),
            secret: invitation.secret,
            signature: proof(&exporter, &digest, &nonce)?,
            name: "Phone".into(),
            ..Default::default()
        });
        let approve = async {
            changed.changed().await?;
            fixture.registry.approve(&invitation.lane)?;
            Ok::<_, Failure>(())
        };
        let (response, approved) = tokio::join!(claim, approve);
        approved?;
        let session = response?.into_inner();
        // Reconstruct the identifiers without relying on the approval response.
        let lane = hash(&[b"chapchoo.relay.lane.v1\0", &digest]);
        let registration = hash(&[b"chapchoo.relay.registration.v1\0", &digest]);
        assert_eq!(session.lane, lane);
        assert_eq!(session.registration, registration);
        assert!(account.get_fingerprint(()).await.is_err());
        let (inner, exporter) = fixture.open(lane, &mut tasks).await?;
        let mut pairing = PairingClient::new(inner.clone());
        let nonce = pairing.begin(Hello {}).await?.into_inner().nonce;
        pairing
            .prove(DeviceProof {
                public_key,
                signature: proof(&exporter, &registration, &nonce)?,
                registration: registration.to_vec(),
                ..Default::default()
            })
            .await?;
        let mut account = ClientInstallationClient::new(inner);
        assert_eq!(
            account.get_fingerprint(()).await?.into_inner().fingerprint,
            [41; 16]
        );
        fixture
            .registry
            .remove(session.registration.as_slice().try_into()?)?;
        assert!(account.get_fingerprint(()).await.is_err());
        tasks.shutdown().await;
        Ok::<_, Failure>(())
    })
    .await?
}

const SEGMENT: &str = "x-chapchoo-segment-bin";

async fn resume_phone(
    channel: Channel,
    id: &Id,
    token: &Id,
    received: u64,
    generation: u64,
) -> Result<
    (
        tokio::sync::mpsc::Sender<Chunk>,
        tonic::Streaming<Chunk>,
        u64,
    ),
    Failure,
> {
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let mut request = placement::routed(id, tokio_stream::wrappers::ReceiverStream::new(rx))?;
    let bytes = [
        token.as_slice(),
        &received.to_be_bytes(),
        &generation.to_be_bytes(),
    ]
    .concat();
    request
        .metadata_mut()
        .insert_bin(SEGMENT, tonic::metadata::MetadataValue::from_bytes(&bytes));
    let response = RelayClient::new(channel).open(request).await?;
    let header = response
        .metadata()
        .get_bin(SEGMENT)
        .ok_or("no offset")?
        .to_bytes()?;
    assert_eq!(&header[..32], token);
    Ok((
        tx,
        response.into_inner(),
        u64::from_be_bytes(header[32..].try_into()?),
    ))
}

#[tokio::test]
async fn lost_ack_and_interrupted_delivery_preserve_one_ordered_lane() -> Result<(), Failure> {
    timeout(Duration::from_secs(8), async {
        let mut tasks = JoinSet::new();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let url = format!("http://{}", listener.local_addr()?);
        let broker = Broker::default();
        let router = Server::builder()
            .add_service(PlacementServer::new(broker.clone()))
            .add_service(RelayServer::new(broker.clone()));
        tasks.spawn(router.serve_with_incoming(TcpListenerStream::new(listener)));
        let ch = Endpoint::from_shared(url)?.connect().await?;
        let host = support::test_key()?;
        let lane = [34; 32];
        let id = route(&installation(&host)?, &lane);
        let (mut mac, socket) = duplex(32768);
        let host_ch = ch.clone();
        let mut pumps = JoinSet::new();
        pumps.spawn(async move {
            chapchoo_relay::host::carry(host_ch, &host, lane, None, socket).await
        });
        let binding = loop {
            match placement::locate(ch.clone(), &id).await {
                Ok(binding) => break binding,
                Err(err) if err.code() == tonic::Code::Unavailable => {
                    tokio::task::yield_now().await
                }
                Err(err) => return Err(err.into()),
            }
        };
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let mut request = placement::open_request(
            &id,
            binding,
            vec![],
            tokio_stream::wrappers::ReceiverStream::new(rx),
        )?;
        request
            .metadata_mut()
            .insert_bin(SEGMENT, tonic::metadata::MetadataValue::from_bytes(&[1]));
        let response = RelayClient::new(ch.clone()).open(request).await?;
        let header = response
            .metadata()
            .get_bin(SEGMENT)
            .ok_or("no token")?
            .to_bytes()?;
        let token: Id = header[..32].try_into()?;
        assert_ne!(token, binding);
        tx.send(Chunk { data: vec![23] }).await?;
        assert_eq!(mac.read_u8().await?, 23);
        // Drop the stream without consuming the ACK. The next handshake
        // must report acceptance without sending that byte a second time.
        drop(response);
        drop(tx);
        assert!(resume_phone(ch.clone(), &id, &binding, 0, 1).await.is_err());
        let (tx, mut rx, accepted) = resume_phone(ch.clone(), &id, &token, 0, 1).await?;
        assert_eq!(accepted, 1);
        mac.write_all(&[31]).await?;
        assert_eq!(rx.message().await?.ok_or("closed")?.data, [31]);
        mac.write_all(&[32]).await?;
        assert_eq!(rx.message().await?.ok_or("closed")?.data, [32]);
        // Only 31 reached the consumer. Fence the first attempt while
        // it is still alive and resume at 32. Reject an obsolete attempt.
        let (new_tx, mut new_rx, accepted) = resume_phone(ch.clone(), &id, &token, 1, 2).await?;
        assert_eq!(accepted, 1);
        assert!(resume_phone(ch.clone(), &id, &token, 1, 1).await.is_err());
        assert_eq!(new_rx.message().await?.ok_or("lost record")?.data, [32]);
        let _ = tx.send(Chunk { data: vec![99] }).await;
        new_tx.send(Chunk::default()).await?;
        new_tx.send(Chunk { data: vec![24] }).await?;
        assert_eq!(mac.read_u8().await?, 24);
        assert_eq!(broker.counts()?.matches, 1);
        broker.drain()?;
        assert!(resume_phone(ch, &id, &token, 2, 3).await.is_err());
        Ok::<_, Failure>(())
    })
    .await?
}
