//! An isolated single pair. No product enrollment or routing.
use chapchoo_protocol::accounts::{
    InstallationFingerprint,
    client_installation_client::ClientInstallationClient,
    client_installation_server::{ClientInstallation, ClientInstallationServer},
};
use chapchoo_protocol::relay::{
    Chunk,
    relay_client::RelayClient,
    relay_server::{Relay, RelayServer},
};
use chapchoo_relay::carrier::{MESSAGE_LIMIT, channel, pump};
use hyper_util::rt::TokioIo;
use std::io;
use std::{error::Error, sync::Arc};
use tokio::{
    io::{AsyncRead, AsyncWrite, DuplexStream, duplex},
    net::TcpListener,
    sync::{Mutex, oneshot},
    task::JoinSet,
};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::{
    Request, Response, Status, Streaming,
    transport::{Endpoint, Server},
};

pub type Failure = Box<dyn Error + Send + Sync>;
type Waiting = (Streaming<Chunk>, oneshot::Sender<Streaming<Chunk>>);
#[derive(Default)]
struct Pair(Mutex<Option<Waiting>>);

#[tonic::async_trait]
impl Relay for Pair {
    type OpenStream = Streaming<Chunk>;

    async fn open(
        &self,
        request: Request<Streaming<Chunk>>,
    ) -> Result<Response<Self::OpenStream>, Status> {
        let mut slot = self.0.lock().await;
        let input = request.into_inner();
        if let Some((other, peer)) = slot.take() {
            peer.send(input)
                .map_err(|_| Status::cancelled("peer left"))?;
            return Ok(Response::new(other));
        }
        let (tx, rx) = oneshot::channel();
        *slot = Some((input, tx));
        drop(slot);
        rx.await
            .map(Response::new)
            .map_err(|_| Status::cancelled("peer left"))
    }
}

pub async fn tunnel(
    phone: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    tasks: &mut JoinSet<Result<(), Failure>>,
) -> Result<DuplexStream, Failure> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let endpoint = Endpoint::from_shared(format!("http://{}", listener.local_addr()?))?;
    tasks.spawn(async move {
        Server::builder()
            .add_service(
                RelayServer::new(Pair::default())
                    .max_decoding_message_size(MESSAGE_LIMIT)
                    .max_encoding_message_size(MESSAGE_LIMIT),
            )
            .serve_with_incoming(TcpListenerStream::new(listener))
            .await?;
        Ok(())
    });
    let (apple, apple_rx) = channel();
    let (host, host_rx) = channel();
    let mut left =
        RelayClient::new(endpoint.connect().await?).max_decoding_message_size(MESSAGE_LIMIT);
    let mut right =
        RelayClient::new(endpoint.connect().await?).max_decoding_message_size(MESSAGE_LIMIT);
    let (a, b) = tokio::try_join!(left.open(apple_rx), right.open(host_rx))?;
    let (transport, app) = duplex(64 * 1024);
    tasks.spawn(async move { Ok(pump(phone, a.into_inner(), apple).await?) });
    tasks.spawn(async move { Ok(pump(transport, b.into_inner(), host).await?) });
    Ok(app)
}

pub fn tls() -> Result<
    (
        tokio_rustls::TlsAcceptor,
        rcgen::CertifiedKey<rcgen::KeyPair>,
    ),
    Failure,
> {
    let identity = rcgen::generate_simple_self_signed(vec!["relay.test".into()])?;
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .with_no_client_auth()
    .with_single_cert(
        vec![identity.cert.der().clone()],
        rustls::pki_types::PrivatePkcs8KeyDer::from(identity.signing_key.serialize_der()).into(),
    )?;
    config.alpn_protocols = vec![b"h2".to_vec()];
    Ok((Arc::new(config).into(), identity))
}

struct Identity;

#[tonic::async_trait]
impl ClientInstallation for Identity {
    async fn get_fingerprint(
        &self,
        _: Request<()>,
    ) -> Result<Response<InstallationFingerprint>, Status> {
        Ok(Response::new(InstallationFingerprint {
            fingerprint: vec![41; 16],
        }))
    }
}

pub async fn client_rpc(
    client: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    server: tokio_rustls::server::TlsStream<DuplexStream>,
    tasks: &mut JoinSet<Result<(), Failure>>,
) -> Result<(), Failure> {
    tasks.spawn(async move {
        Server::builder()
            .add_service(ClientInstallationServer::new(Identity))
            .serve_with_incoming(
                tokio_stream::once(Ok::<_, io::Error>(server)).chain(tokio_stream::pending()),
            )
            .await?;
        Ok(())
    });
    let mut channel = Some(client);
    let conn = Endpoint::from_static("http://relay.test")
        .connect_with_connector(tower::service_fn(move |_| {
            std::future::ready(
                channel
                    .take()
                    .map(TokioIo::new)
                    .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected)),
            )
        }))
        .await?;
    let reply = ClientInstallationClient::new(conn)
        .get_fingerprint(())
        .await?
        .into_inner();
    assert_eq!(reply.fingerprint, [41; 16]);
    Ok(())
}
