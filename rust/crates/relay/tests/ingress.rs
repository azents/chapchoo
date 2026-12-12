use chapchoo_protocol::relay::{
    Chunk, Grant, entitlements_client::EntitlementsClient, relay_client::RelayClient,
};
use chapchoo_relay::{
    broker::BINDING,
    carrier::CHUNK_LIMIT,
    grant::{Authority, Id, Issuer, enroll, installation, route, seconds},
    placement::{host, locate, open_request, renew},
};
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, Ed25519KeyPair, KeyPair},
};
use std::{error::Error, time::Duration};
use tokio::{sync::mpsc, time::timeout};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Streaming, transport::Channel};
type Failure = Box<dyn Error + Send + Sync>;

fn key() -> Result<EcdsaKeyPair, Failure> {
    let rng = SystemRandom::new();
    let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
    let bytes = EcdsaKeyPair::generate_pkcs8(alg, &rng).map_err(|_| "test key")?;
    EcdsaKeyPair::from_pkcs8(alg, bytes.as_ref(), &rng).map_err(|_| "test key".into())
}

#[test]
fn proof_scope_expiry_and_signature() -> Result<(), Failure> {
    let signer = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).map_err(|_| "signing")?;
    let policy = Authority {
        issuer: signer.public_key().as_ref().try_into()?,
        audience: [3; 32],
    };
    let issuer = Issuer::new(signer, policy.audience, Duration::from_secs(100))?;
    let mac = key()?;
    let owner = installation(&mac)?;
    assert!(issuer.issue_at(enroll(&mac, &[2; 32])?, 100).is_err());
    let mut grant = issuer.issue_at(enroll(&mac, &policy.audience)?, 100)?;
    assert_eq!(policy.verify(&owner, &grant, 100)?, 200);
    assert!(policy.verify(&owner, &grant, 99).is_err());
    assert!(policy.verify(&owner, &grant, 200).is_err());
    assert!(policy.verify(&installation(&key()?)?, &grant, 123).is_err());
    let mut wrong = policy.clone();
    wrong.audience[0] ^= 1;
    assert!(wrong.verify(&owner, &grant, 123).is_err());
    grant.expires_at += 1;
    assert!(policy.verify(&owner, &grant, 123).is_err());
    Ok(())
}

struct Side {
    tx: mpsc::Sender<Chunk>,
    rx: Streaming<Chunk>,
    binding: Id,
}
async fn owner(
    endpoint: Channel,
    key: &EcdsaKeyPair,
    lane: Id,
    grant: Option<Grant>,
) -> Result<Side, Failure> {
    let (tx, rx) = mpsc::channel(2);
    let request = host(endpoint.clone(), key, lane, grant, ReceiverStream::new(rx)).await?;
    let response = RelayClient::new(endpoint).open(request).await?;
    let binding = response
        .metadata()
        .get_bin(BINDING)
        .ok_or("missing binding")?
        .to_bytes()?
        .as_ref()
        .try_into()?;
    Ok(Side {
        tx,
        rx: response.into_inner(),
        binding,
    })
}
async fn join(endpoint: Channel, id: Id, binding: Id) -> Result<Side, Failure> {
    let (tx, rx) = mpsc::channel(2);
    let request = open_request(&id, binding, Vec::new(), ReceiverStream::new(rx))?;
    Ok(Side {
        tx,
        rx: RelayClient::new(endpoint).open(request).await?.into_inner(),
        binding,
    })
}
async fn transfer(from: &Side, to: &mut Side, marker: u8) -> Result<(), Failure> {
    let data = vec![marker; CHUNK_LIMIT];
    from.tx.send(Chunk { data: data.clone() }).await?;
    let frame = to.rx.message().await?.ok_or("closed")?;
    assert!(frame.data == data);
    Ok(())
}
async fn closed(side: &mut Side) -> Result<(), Failure> {
    assert!(!matches!(
        timeout(Duration::from_secs(12), side.rx.message()).await?,
        Ok(Some(_))
    ));
    Ok(())
}

#[cfg(unix)]
mod ingress {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::{
        fs,
        net::TcpListener,
        path::Path,
        process::{Child, Command, Stdio},
    };
    use tokio::{net::TcpStream, time::sleep};
    use tonic::transport::{Certificate, ClientTlsConfig, Endpoint};
    struct Process {
        child: Child,
        port: u16,
    }
    impl Drop for Process {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
    fn port() -> Result<u16, Failure> {
        Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
    }
    async fn start(mut command: Command, port: u16) -> Result<Process, Failure> {
        let mut process = Process {
            child: command.stdin(Stdio::null()).spawn()?,
            port,
        };
        timeout(Duration::from_secs(8), async {
            loop {
                if process.child.try_wait()?.is_some() {
                    return Err("service exited before readiness".into());
                }
                if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                    return Ok::<_, Failure>(());
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await??;
        Ok(process)
    }
    async fn backend(root: &Path, role: &str) -> Result<Process, Failure> {
        listen_on(root, role, port()?).await
    }
    async fn listen_on(root: &Path, role: &str, listen: u16) -> Result<Process, Failure> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_chapchoo-relay"));
        command
            .current_dir(root)
            .env_clear()
            .env("CHAPCHOO_RELAY_ROLE", role)
            .env("CHAPCHOO_RELAY_LISTEN", format!("127.0.0.1:{listen}"));
        if role != "self-hosted" {
            command.env("CHAPCHOO_RELAY_AUDIENCE_FILE", "audience");
        }
        if role == "issuer" {
            command
                .env("CHAPCHOO_RELAY_SIGNING_FILE", "signer")
                .env("CHAPCHOO_RELAY_VALIDITY_SECONDS", "6");
        } else if role == "official" {
            command.env("CHAPCHOO_RELAY_VERIFY_FILE", "verifier");
        }
        start(command, listen).await
    }
    fn pem(kind: &str, der: &[u8]) -> Result<String, Failure> {
        let mut text = format!("-----BEGIN {kind}-----\n");
        for line in STANDARD.encode(der).as_bytes().chunks(64) {
            text.push_str(std::str::from_utf8(line)?);
            text.push('\n');
        }
        Ok(format!("{text}-----END {kind}-----\n"))
    }
    async fn ingress(root: &Path, servers: &[&Process]) -> Result<(Process, Endpoint), Failure> {
        let listen = port()?;
        let config = include_str!("../../../../infra/relay/nginx.conf.template")
            .replace(
                "@MEMBERS@",
                &servers
                    .iter()
                    .map(|s| format!("server 127.0.0.1:{} max_fails=0;", s.port))
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
            .replace("@LISTEN@", &format!("127.0.0.1:{listen}"));
        let file = format!("{listen}.conf");
        fs::write(root.join(&file), config)?;
        let mut cmd = Command::new("nginx");
        cmd.arg("-p")
            .arg(root)
            .arg("-c")
            .arg(file)
            .arg("-e")
            .arg("stderr")
            .arg("-g")
            .arg("daemon off; master_process off;")
            .env_clear()
            .env("PATH", std::env::var_os("PATH").ok_or("no path")?);
        let process = start(cmd, listen).await?;
        let endpoint = Endpoint::from_shared(format!("https://127.0.0.1:{listen}"))?.tls_config(
            ClientTlsConfig::new()
                .domain_name("relay.test")
                .ca_certificate(Certificate::from_pem(fs::read(root.join("tls.crt"))?)),
        )?;
        Ok((process, endpoint))
    }
    fn keys(root: &Path) -> Result<(), Failure> {
        let tls = rcgen::generate_simple_self_signed(vec!["relay.test".into()])?;
        fs::write(root.join("tls.crt"), pem("CERTIFICATE", tls.cert.der())?)?;
        fs::write(
            root.join("tls.key"),
            pem("PRIVATE KEY", &tls.signing_key.serialize_der())?,
        )?;
        let signer = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| "issuer")?;
        let issuer = Ed25519KeyPair::from_pkcs8(signer.as_ref()).map_err(|_| "issuer")?;
        fs::write(root.join("signer"), signer.as_ref())?;
        fs::write(root.join("verifier"), issuer.public_key().as_ref())?;
        fs::write(root.join("audience"), [3; 32])?;
        Ok(())
    }

    async fn terminate(process: &mut Process) -> Result<(), Failure> {
        assert!(
            Command::new("kill")
                .arg("-TERM")
                .arg(process.child.id().to_string())
                .status()?
                .success()
        );
        timeout(Duration::from_secs(9), async {
            loop {
                if let Some(status) = process.child.try_wait()? {
                    assert!(status.success());
                    return Ok::<(), Failure>(());
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await??;
        Ok(())
    }

    async fn stall(side: &Side) {
        let flood = async {
            while side
                .tx
                .send(Chunk {
                    data: vec![7; CHUNK_LIMIT],
                })
                .await
                .is_ok()
            {}
        };
        assert!(timeout(Duration::from_millis(250), flood).await.is_err());
    }

    async fn relocation(root: &Path) -> Result<(), Failure> {
        let mac = key()?;
        let id = route(&installation(&mac)?, &[1; 32]);
        let other = route(&installation(&mac)?, &[2; 32]);
        let mut a = backend(root, "self-hosted").await?;
        let mut b = backend(root, "self-hosted").await?;
        let (proxy, endpoint) = ingress(root, &[&a, &b]).await?;
        let host = endpoint.connect().await?;
        let phone = endpoint.connect().await?;
        let mut half = owner(host.clone(), &mac, [1; 32], None).await?;
        assert_eq!(locate(phone.clone(), &id).await?, half.binding);
        drop(half.tx);
        assert!(!matches!(
            timeout(Duration::from_secs(5), half.rx.message()).await?,
            Ok(Some(_))
        ));
        assert!(locate(phone.clone(), &id).await.is_err());
        let mut stale = owner(host.clone(), &mac, [1; 32], None).await?;
        let mut active = owner(host.clone(), &mac, [1; 32], None).await?;
        closed(&mut stale).await?;
        assert!(join(phone.clone(), id, stale.binding).await.is_err());
        let current = locate(phone.clone(), &id).await?;
        assert_eq!(current, active.binding);
        let mut client = join(phone.clone(), id, current).await?;
        assert!(join(phone.clone(), id, current).await.is_err());
        transfer(&active, &mut client, 9).await?;
        transfer(&client, &mut active, 10).await?;
        let mut second = owner(host.clone(), &mac, [2; 32], None).await?;
        let peer = join(phone.clone(), other, second.binding).await?;
        // Backpressure on the first lane must not block a different phone.
        stall(&active).await;
        transfer(&peer, &mut second, 11).await?;
        // Probe each member directly. Exactly one must own this live lane
        // across HTTP/2 connections. Both must reject stale admission.
        let third = route(&installation(&mac)?, &[9; 32]);
        let pending = owner(host.clone(), &mac, [9; 32], None).await?;
        let mut owners = 0;
        for backend in [&a, &b] {
            let member = Endpoint::from_shared(format!("http://127.0.0.1:{}", backend.port))?
                .connect()
                .await?;
            if let Ok(ticket) = locate(member.clone(), &third).await {
                assert_eq!(ticket, pending.binding);
                owners += 1;
            }
            assert!(join(member, id, stale.binding).await.is_err());
        }
        assert_eq!(owners, 1);
        tokio::try_join!(terminate(&mut a), terminate(&mut b))?;
        closed(&mut active).await?;
        drop(proxy);
        let replacement = backend(root, "self-hosted").await?;
        let (_new, next) = ingress(root, &[&replacement]).await?;
        assert!(join(next.connect().await?, id, current).await.is_err());
        let mac = owner(next.connect().await?, &mac, [1; 32], None).await?;
        let mut phone = join(next.connect().await?, id, mac.binding).await?;
        transfer(&mac, &mut phone, 12).await?;
        Ok(())
    }

    async fn official(root: &Path) -> Result<(), Failure> {
        let mac = key()?;
        let lane = [4; 32];
        let id = route(&installation(&mac)?, &lane);
        let signer = backend(root, "issuer").await?;
        let service = backend(root, "official").await?;
        let (_issuer, issue) = ingress(root, &[&signer]).await?;
        let (_proxy, endpoint) = ingress(root, &[&service]).await?;
        let mut client = EntitlementsClient::new(issue.connect().await?);
        let grant = client.issue(enroll(&mac, &[3; 32])?).await?.into_inner();
        let ch = endpoint.connect().await?;
        assert!(owner(ch.clone(), &mac, lane, None).await.is_err());
        assert!(
            owner(ch.clone(), &key()?, lane, Some(grant.clone()))
                .await
                .is_err()
        );
        let active = owner(ch.clone(), &mac, lane, Some(grant.clone())).await?;
        let mut peer = join(endpoint.connect().await?, id, active.binding).await?;
        while seconds()? < grant.issued_at + 3 {
            sleep(Duration::from_millis(40)).await;
        }
        let updated = client.issue(enroll(&mac, &[3; 32])?).await?.into_inner();
        renew(ch.clone(), &id, active.binding, &mac, updated.clone()).await?;
        let signer_port = signer.port;
        drop(signer);
        assert!(client.issue(enroll(&mac, &[3; 32])?).await.is_err());
        let mut alternate = owner(ch.clone(), &mac, [6; 32], Some(updated.clone())).await?;
        let alternate_id = route(&installation(&mac)?, &[6; 32]);
        let stalled = join(endpoint.connect().await?, alternate_id, alternate.binding).await?;
        stall(&alternate).await;
        while seconds()? < grant.expires_at {
            sleep(Duration::from_millis(40)).await;
        }
        transfer(&active, &mut peer, 20).await?;
        closed(&mut peer).await?;
        closed(&mut alternate).await?;
        drop(stalled);
        assert!(owner(ch.clone(), &mac, lane, Some(updated)).await.is_err());
        // The same enabled host must recover from an issuer outage with no
        // relay restart, manual grant replacement or RPC replay.
        let authority = Authority {
            audience: [3; 32],
            issuer: fs::read(root.join("verifier"))?
                .try_into()
                .map_err(|_| "verifier")?,
        };
        let (tx, mut rx) = tokio::sync::watch::channel(None);
        let issuer = issue.connect().await?;
        let refresh = chapchoo_relay::host::refresh(issuer, &authority, &mac, tx);
        let exercise = async {
            let _restored = listen_on(root, "issuer", signer_port).await?;
            rx.changed().await?;
            let (socket, mut local) = tokio::io::duplex(1024);
            let carry =
                chapchoo_relay::host::carry(ch.clone(), &mac, lane, Some(rx.clone()), socket);
            let observe = async {
                use tokio::io::AsyncReadExt;
                let binding = loop {
                    if let Ok(binding) = locate(ch.clone(), &id).await {
                        break binding;
                    }
                    sleep(Duration::from_millis(25)).await;
                };
                let phone = join(ch.clone(), id, binding).await?;
                let first = rx.borrow().clone().ok_or("missing grant")?;
                rx.changed().await?;
                while seconds()? < first.expires_at {
                    sleep(Duration::from_millis(25)).await;
                }
                phone.tx.send(Chunk { data: vec![42] }).await?;
                assert_eq!(local.read_u8().await?, 42);
                Ok::<_, Failure>(())
            };
            tokio::select! {
                result=carry=>{result?; Err::<(), Failure>("host stopped during renewal".into())}
                result=observe=>result,
            }
        };
        tokio::select! {
            result=refresh=>{result?; return Err("grant refresh ended".into());}
            result=exercise=>result?,
        }
        drop(alternate);
        Ok(())
    }

    #[tokio::test]
    #[ignore = "runs with nginx in the relay acceptance job"]
    async fn tls_routing_and_expiration() -> Result<(), Failure> {
        let root = tempfile::tempdir()?;
        keys(root.path())?;
        timeout(Duration::from_secs(60), async {
            relocation(root.path()).await?;
            official(root.path()).await
        })
        .await?
    }
}
