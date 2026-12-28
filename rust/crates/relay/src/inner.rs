//! One TLS connection, one authorization state, no local listener.
use crate::{
    binding::Binding,
    grant::{Id, Public, installation, unavailable},
    host::carry,
    pairing::{Endpoint, Registry},
};
use chapchoo_protocol::relay::{AuthenticatedPairing, Grant, pairing_server::PairingServer};
use hyper::{server::conn::http2, service::service_fn};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair},
};
use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
use std::{fmt, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::watch,
    time::timeout,
};
use tokio_rustls::TlsAcceptor;
use tonic::{Status, service::Routes, transport::Channel};
use tower::ServiceExt;
use zeroize::Zeroizing;

pub struct Identity {
    key: EcdsaKeyPair,
    acceptor: TlsAcceptor,
    pub public: Public,
}
impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity").finish_non_exhaustive()
    }
}
impl Identity {
    pub fn generate() -> Result<Zeroizing<Vec<u8>>, Status> {
        let der =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
                .map_err(|_| unavailable())?;
        Ok(Zeroizing::new(der.as_ref().to_vec()))
    }
    pub fn load(bytes: &[u8]) -> Result<Self, Status> {
        let key = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            bytes,
            &SystemRandom::new(),
        )
        .map_err(|_| unavailable())?;
        let public = installation(&key)?;
        let signer = rcgen::KeyPair::try_from(bytes).map_err(|_| unavailable())?;
        let cert = rcgen::CertificateParams::new(vec!["mac.chapchoo.com".to_owned()])
            .map_err(|_| unavailable())?
            .self_signed(&signer)
            .map_err(|_| unavailable())?;
        let mut config =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_protocol_versions(&[&rustls::version::TLS13])
                .map_err(|_| unavailable())?
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert.der().clone()],
                    PrivatePkcs8KeyDer::from(bytes.to_vec()).into(),
                )
                .map_err(|_| unavailable())?;
        config.alpn_protocols = vec![b"h2".to_vec()];
        config.send_tls13_tickets = 0;
        Ok(Self {
            key,
            public,
            acceptor: TlsAcceptor::from(Arc::new(config)),
        })
    }
    pub fn signer(&self) -> &EcdsaKeyPair {
        &self.key
    }

    /// Only the explicitly composed local Client routes can follow admission.
    /// Terminate the entire transport on invalidation, including streaming reads.
    pub async fn serve(
        &self,
        channel: Channel,
        registry: &Registry,
        lane: Id,
        grants: Option<watch::Receiver<Option<Grant>>>,
        client: Routes,
    ) -> Result<(), Status> {
        let (wire, socket) = tokio::io::duplex(32768);
        let inner = async {
            let mut socket = BufReader::new(socket);
            // An unpaired host may wait indefinitely. Bound the handshake
            // once a joining peer starts sending its TLS records.
            if socket
                .fill_buf()
                .await
                .map_err(|_| unavailable())?
                .is_empty()
            {
                return Err(unavailable());
            }
            let tls = timeout(Duration::from_secs(15), self.acceptor.accept(socket))
                .await
                .map_err(|_| unavailable())?
                .map_err(|_| unavailable())?;
            let mut changes = registry.changes()?;
            let endpoint = registry.endpoint(
                lane,
                Binding::established(tls.get_ref().1).map_err(|_| unavailable())?,
            )?;
            let pairing = Routes::new(
                PairingServer::from_arc(endpoint.clone()).max_decoding_message_size(2048),
            )
            .prepare();
            let guard = endpoint.clone();
            let service = service_fn(move |mut request: hyper::Request<hyper::body::Incoming>| {
                let routes = if request.uri().path().starts_with("/chapchoo.relay.Pairing/") {
                    Ok(pairing.clone())
                } else {
                    guard.authorized_registration().map(|id| {
                        request.extensions_mut().insert(AuthenticatedPairing(id));
                        client.clone()
                    })
                };
                async move {
                    match routes {
                        Ok(routes) => routes.oneshot(request).await,
                        Err(status) => Ok(status.into_http()),
                    }
                }
            });
            let mut builder = http2::Builder::new(TokioExecutor::new());
            builder
                .timer(TokioTimer::new())
                .keep_alive_interval(Duration::from_secs(25))
                .keep_alive_timeout(Duration::from_secs(10))
                .max_concurrent_streams(32);
            let connection = builder.serve_connection(TokioIo::new(tls), service);
            tokio::pin!(connection);
            let authority = monitor(&endpoint, &mut changes);
            tokio::select! {
                result=&mut connection=>result.map_err(|_|unavailable()),
                result=authority=>result,
            }
        };
        tokio::select! {
            result=carry(channel,&self.key,lane,grants,wire)=>result,
            result=inner=>result,
        }
    }
}

async fn monitor(endpoint: &Endpoint, changes: &mut watch::Receiver<()>) -> Result<(), Status> {
    timeout(Duration::from_secs(130), async {
        while !endpoint.authenticated()? {
            changes.changed().await.map_err(|_| unavailable())?;
        }
        Ok::<_, Status>(())
    })
    .await
    .map_err(|_| unavailable())??;
    loop {
        endpoint.authorize()?;
        changes.changed().await.map_err(|_| unavailable())?;
    }
}
