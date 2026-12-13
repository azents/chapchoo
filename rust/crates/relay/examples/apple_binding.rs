//! Run via swift/tools/relay-probe/check.sh with a disposable peer.
#[path = "../tests/support/mod.rs"]
mod support;
use base64::{Engine, engine::general_purpose::STANDARD};
use chapchoo_relay::binding::Binding;
use sha2::{Digest, Sha256};
use std::{env, process::Stdio, time::Duration};
use support::Failure;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional, duplex, join},
    net::TcpListener,
    process::Command,
    task::JoinSet,
    time::timeout,
};

#[tokio::main]
async fn main() -> Result<(), Failure> {
    timeout(Duration::from_secs(40), run()).await?
}

async fn run() -> Result<(), Failure> {
    let probe = env::args_os().nth(1).ok_or("missing probe executable")?;
    let (acceptor, identity) = support::tls()?;
    let pin = Sha256::digest(identity.signing_key.public_key_raw());
    let mut previous = None;
    // Hold both fields constant to isolate channel replay.
    let registration = [26; 32];
    let challenge = [18; 32];
    for valid_pin in [false, true, true] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let mut child = Command::new(&probe)
            .arg(listener.local_addr()?.port().to_string())
            .arg(STANDARD.encode(if valid_pin { pin } else { [0; 32].into() }))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        // Polling Child::wait closes any attached stdin, including in select.
        let mut input = child.stdin.take().ok_or("missing probe input")?;
        let mut tasks = JoinSet::new();
        let (phone, _) = tokio::select! {
            result = listener.accept() => result?,
            status = child.wait() => return Err(format!("Apple client exited early: {}",status?).into()),
        };
        let wire = support::tunnel(phone, &mut tasks).await?;
        let handshake = acceptor.accept(wire).await;
        if !valid_pin {
            assert!(handshake.is_err());
            assert_eq!(child.wait().await?.code(), Some(6));
            tasks.shutdown().await;
            continue;
        }
        let mac = handshake?;
        let binding = Binding::established(mac.get_ref().1)?;
        let mut output = child.stdout.take().ok_or("missing probe output")?;
        let mut public = [0; 65];
        let mut signature = [0; 64];
        // Start the proof only after both endpoints have established TLS.
        let exchange = async {
            input.write_all(&challenge).await?;
            output.read_exact(&mut public).await?;
            output.read_exact(&mut signature).await?;
            Ok::<_, std::io::Error>(())
        };
        if let Err(error) = exchange.await {
            drop(input);
            let status = child.wait().await;
            return Err(format!("Apple binding proof failed: {error}; peer: {status:?}").into());
        }
        assert!(binding.verifies(&public, &registration, &challenge, &signature));
        assert!(!binding.verifies(&public, &[0; 32], &challenge, &signature));
        assert!(!binding.verifies(&public, &registration, &[0; 32], &signature));
        if let Some((key, proof)) = previous {
            assert!(!binding.verifies(&key, &registration, &challenge, &proof));
        }
        previous = Some((public, signature));
        // Keep the pipe reader alive until the peer sees EOF on stdin. Dropping
        // both halves with tonic can break the last write of an HTTP/2 frame.
        let (client, mut bridge) = duplex(64 * 1024);
        let mut pipes = join(&mut output, &mut input);
        tokio::select! {
            result = support::client_rpc(client, mac, &mut tasks) => result?,
            transfer = copy_bidirectional(&mut bridge, &mut pipes) => {
                transfer?;
                return Err("Apple bridge closed before the fingerprint response".into());
            }
        }
        drop(input);
        tokio::io::copy(&mut output, &mut tokio::io::sink()).await?;
        let status = child.wait().await?;
        tasks.shutdown().await;
        if !status.success() {
            return Err(format!("Apple endpoint failed: {status}").into());
        }
    }
    Ok(())
}
