//! Loopback-only backend for a TLS terminating HTTP/2 ingress. The issuer
//! and the forwarding service run separately and never share private keys.
use chapchoo_protocol::relay::{
    entitlements_server::EntitlementsServer, placement_server::PlacementServer,
    relay_server::RelayServer,
};
use chapchoo_relay::{
    broker::Broker,
    carrier::MESSAGE_LIMIT,
    grant::{Authority, Id, Issuer},
};
use ring::signature::Ed25519KeyPair;
use std::{env, fs, io, net::SocketAddr, time::Duration};
use tonic::transport::Server;
use zeroize::Zeroizing;

fn invalid() -> io::Error {
    io::Error::other("Invalid relay configuration")
}
fn value(key: &str) -> io::Result<String> {
    env::var(key).map_err(|_| invalid())
}
fn fixed(path: &str) -> io::Result<Id> {
    fs::read(value(path)?)
        .map_err(|_| invalid())?
        .try_into()
        .map_err(|_| invalid())
}

async fn shutdown() -> io::Result<()> {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            _=term.recv()=>Ok(()),
            result=tokio::signal::ctrl_c()=>result,
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let address: SocketAddr = value("CHAPCHOO_RELAY_LISTEN")?
        .parse()
        .map_err(|_| invalid())?;
    if !address.ip().is_loopback() {
        return Err(invalid().into());
    }
    let mut server = Server::builder()
        .max_concurrent_streams(128)
        .initial_stream_window_size(64 * 1024)
        .initial_connection_window_size(1024 * 1024)
        .http2_keepalive_interval(Some(Duration::from_secs(30)))
        .http2_keepalive_timeout(Some(Duration::from_secs(10)));
    let role = value("CHAPCHOO_RELAY_ROLE")?;
    let audience = || fixed("CHAPCHOO_RELAY_AUDIENCE_FILE");
    if role == "issuer" {
        let der =
            Zeroizing::new(fs::read(value("CHAPCHOO_RELAY_SIGNING_FILE")?).map_err(|_| invalid())?);
        let key = Ed25519KeyPair::from_pkcs8(&der).map_err(|_| invalid())?;
        let seconds = value("CHAPCHOO_RELAY_VALIDITY_SECONDS")?
            .parse()
            .map_err(|_| invalid())?;
        let issuer = Issuer::new(key, audience()?, Duration::from_secs(seconds))?;
        server
            .add_service(EntitlementsServer::new(issuer).max_decoding_message_size(1024))
            .serve_with_shutdown(address, async {
                let _ = shutdown().await;
            })
            .await?;
    } else {
        let broker = match role.as_str() {
            "official" => Broker::official(Authority {
                audience: audience()?,
                issuer: fixed("CHAPCHOO_RELAY_VERIFY_FILE")?,
            }),
            "self-hosted" => Broker::default(),
            _ => return Err(invalid().into()),
        };
        let broker = match env::var("CHAPCHOO_RELAY_REDIS_URL") {
            Ok(url) => broker.with_redis(&url).map_err(|_| invalid())?,
            Err(env::VarError::NotPresent) => broker,
            Err(env::VarError::NotUnicode(_)) => return Err(invalid().into()),
        };
        let router = server
            .add_service(PlacementServer::new(broker.clone()).max_decoding_message_size(1024))
            .add_service(
                RelayServer::new(broker.clone())
                    .max_encoding_message_size(MESSAGE_LIMIT)
                    .max_decoding_message_size(MESSAGE_LIMIT),
            );
        let (drained, mut stopping) = tokio::sync::oneshot::channel();
        let serving = router.serve_with_shutdown(address, async move {
            let stop = shutdown();
            tokio::pin!(stop);
            loop {
                tokio::select! {
                    _ = &mut stop => break,
                    () = tokio::time::sleep(Duration::from_secs(60)) => {
                        if let Ok(counts) = broker.counts() {
                            use std::io::Write;
                            let _ = writeln!(io::stderr(), "relay {counts:?}");
                        }
                    }
                }
            }
            let _ = broker.drain();
            let _ = drained.send(());
        });
        tokio::pin!(serving);
        tokio::select! {
            result = &mut serving => result?,
            _ = &mut stopping => {
                // HTTP/2 flow control may prevent graceful trailers forever.
                if let Ok(result) = tokio::time::timeout(Duration::from_secs(5), serving).await {
                    result?;
                }
            }
        }
    }
    Ok(())
}
