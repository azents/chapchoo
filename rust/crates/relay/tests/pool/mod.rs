//! Live recovery against independent Broker objects and one disposable Redis.
use super::{
    Broker, Channel, Chunk, Endpoint, Failure, Id, JoinSet, PlacementServer, RelayClient,
    RelayServer, SEGMENT, Server, TcpListenerStream, installation, placement, resume_leg, route,
    support,
};
use chapchoo_relay::grant::{Authority, Issuer, enroll, seconds};
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::time::Duration;
use tokio::{net::TcpListener, sync::mpsc, time::timeout};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Streaming, metadata::MetadataValue};

type Tasks = JoinSet<Result<(), tonic::transport::Error>>;

async fn replica(broker: Broker, tasks: &mut Tasks) -> Result<Channel, Failure> {
    let port: u16 = std::env::var("CHAPCHOO_TEST_RELAY_REDIS_PORT")?.parse()?;
    // The change-notification fixture checks that database zero remains empty.
    let broker = broker.with_redis(&format!("redis://127.0.0.1:{port}/1"))?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let endpoint = Endpoint::from_shared(format!("http://{}", listener.local_addr()?))?;
    let router = Server::builder()
        .add_service(PlacementServer::new(broker.clone()))
        .add_service(RelayServer::new(broker));
    tasks.spawn(router.serve_with_incoming(TcpListenerStream::new(listener)));
    Ok(endpoint.connect().await?)
}

struct Leg {
    token: Id,
    send: mpsc::Sender<Chunk>,
    receive: Streaming<Chunk>,
}

impl Leg {
    async fn open(
        channel: Channel,
        mut request: Request<ReceiverStream<Chunk>>,
        send: mpsc::Sender<Chunk>,
    ) -> Result<Self, Failure> {
        request
            .metadata_mut()
            .insert_bin(SEGMENT, MetadataValue::from_bytes(&[1]));
        let response = RelayClient::new(channel).open(request).await?;
        let bytes = response
            .metadata()
            .get_bin(SEGMENT)
            .ok_or("no key")?
            .to_bytes()?;
        let token = bytes[..32].try_into()?;
        Ok(Self {
            token,
            send,
            receive: response.into_inner(),
        })
    }
    async fn send(&self, data: &[u8]) -> Result<(), Failure> {
        self.send
            .send(Chunk {
                data: data.to_vec(),
            })
            .await?;
        Ok(())
    }
    async fn expect(&mut self, data: &[u8]) -> Result<(), Failure> {
        assert_eq!(
            self.receive.message().await?.ok_or("unexpected end")?.data,
            data
        );
        Ok(())
    }
}

#[tokio::test]
#[ignore = "requires the disposable Redis fixture in check-change-loss.sh"]
async fn recover_on_new_replicas_with_lost_acks_and_late_close() -> Result<(), Failure> {
    timeout(Duration::from_secs(20), async {
        let mut tasks = Tasks::new();
        let a = replica(Broker::default(), &mut tasks).await?;
        let b = replica(Broker::default(), &mut tasks).await?;
        let key = support::test_key()?;
        let lane = [31; 32];
        let id = route(&installation(&key)?, &lane);
        let (send, rx) = mpsc::channel(8);
        let request = placement::host(a.clone(), &key, lane, None, ReceiverStream::new(rx)).await?;
        let mut mac = Leg::open(b.clone(), request, send).await?;
        let binding = placement::locate(a.clone(), &id).await?;
        let (send, rx) = mpsc::channel(8);
        let request = placement::open_request(&id, binding, vec![], ReceiverStream::new(rx))?;
        let phone = Leg::open(a.clone(), request, send).await?;
        assert_ne!(mac.token, phone.token);
        phone.send(b"sent").await?;
        mac.expect(b"sent").await?;
        let token = phone.token;
        drop(phone);
        // The unacknowledged reply stays available while the phone is absent.
        mac.send(b"reply").await?;
        mac.expect(b"").await?;
        let c = replica(Broker::default(), &mut tasks).await?;
        assert!(resume_leg(c.clone(), &id, &binding, 0, 1).await.is_err());
        assert!(resume_leg(c.clone(), &id, &token, 2, 1).await.is_err());
        let (send, receive, accepted) = resume_leg(c.clone(), &id, &token, 0, 1).await?;
        assert_eq!(accepted, 1);
        let mut phone = Leg {
            token,
            send,
            receive,
        };
        phone.expect(b"reply").await?;
        assert!(resume_leg(b.clone(), &id, &token, 0, 1).await.is_err());
        // Supersede a still-open call. Late cleanup cannot retire its successor.
        let d = replica(Broker::default(), &mut tasks).await?;
        let (send, receive, accepted) = resume_leg(d.clone(), &id, &mac.token, 1, 1).await?;
        assert_eq!(accepted, 1);
        let host_token = mac.token;
        assert!(mac.receive.message().await?.is_none());
        drop(mac);
        let mut mac = Leg {
            token: host_token,
            send,
            receive,
        };
        phone.send(b"").await?;
        phone.send(b"next").await?;
        mac.expect(b"next").await?;
        phone.expect(b"").await?;
        drop(mac);
        drop(phone);
        let (send, receive, count) = resume_leg(a, &id, &token, 1, 2).await?;
        assert_eq!(count, 2);
        let mut phone = Leg {
            token,
            send,
            receive,
        };
        let (send, receive, count) = resume_leg(b, &id, &host_token, 2, 2).await?;
        assert_eq!(count, 1);
        let mut mac = Leg {
            token: host_token,
            send,
            receive,
        };
        mac.send(b"after both").await?;
        phone.expect(b"after both").await?;
        mac.expect(b"").await?;
        let detached = tokio::time::Instant::now();
        drop(phone);
        // The live host may refresh its own lease only. Wait for server EOF.
        assert!(mac.receive.message().await?.is_none());
        assert!(detached.elapsed() >= Duration::from_millis(9900));
        assert!(resume_leg(c, &id, &token, 2, 3).await.is_err());
        tasks.shutdown().await;
        Ok::<_, Failure>(())
    })
    .await?
}

#[tokio::test]
#[ignore = "requires the disposable Redis fixture in check-change-loss.sh"]
async fn renew_and_expire_across_replicas() -> Result<(), Failure> {
    let mut tasks = Tasks::new();
    let signer = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).map_err(|_| "signing")?;
    let policy = Authority {
        issuer: signer.public_key().as_ref().try_into()?,
        audience: [3; 32],
    };
    let issuer = Issuer::new(signer, policy.audience, Duration::from_secs(5))?;
    let key = support::test_key()?;
    let lane = [19; 32];
    let id = route(&installation(&key)?, &lane);
    let a = replica(Broker::official(policy.clone()), &mut tasks).await?;
    let b = replica(Broker::official(policy.clone()), &mut tasks).await?;
    let now = seconds()?;
    let grant = issuer.issue_at(enroll(&key, &policy.audience)?, now - 2)?;
    let (send, rx) = mpsc::channel(8);
    let request =
        placement::host(a.clone(), &key, lane, Some(grant), ReceiverStream::new(rx)).await?;
    let mut mac = Leg::open(b.clone(), request, send).await?;
    let binding = placement::locate(a.clone(), &id).await?;
    let next = issuer.issue_at(enroll(&key, &policy.audience)?, now)?;
    placement::renew(a.clone(), &id, binding, &key, next.clone()).await?;
    assert!(placement::renew(b, &id, binding, &key, next).await.is_err());
    assert!(
        timeout(Duration::from_secs(8), mac.receive.message())
            .await??
            .is_none()
    );
    assert!(seconds()? >= now + 5);
    assert!(resume_leg(a, &id, &mac.token, 0, 1).await.is_err());
    tasks.shutdown().await;
    Ok(())
}

#[tokio::test]
#[ignore = "requires the disposable Redis fixture in check-change-loss.sh"]
async fn legacy_phone_and_resumable_host_exchange_multiple_windows() -> Result<(), Failure> {
    timeout(Duration::from_secs(10), async {
        let mut tasks = Tasks::new();
        let a = replica(Broker::default(), &mut tasks).await?;
        let b = replica(Broker::default(), &mut tasks).await?;
        let key = support::test_key()?;
        let lane = [71; 32];
        let id = route(&installation(&key)?, &lane);
        let (send, rx) = mpsc::channel(8);
        let request = placement::host(a.clone(), &key, lane, None, ReceiverStream::new(rx)).await?;
        let mut mac = Leg::open(a, request, send).await?;
        let binding = placement::locate(b.clone(), &id).await?;
        let (tx, rx) = mpsc::channel(8);
        let request = placement::open_request(&id, binding, vec![], ReceiverStream::new(rx))?;
        let response = RelayClient::new(b).open(request).await?;
        assert!(!response.metadata().contains_key(SEGMENT));
        let mut phone = response.into_inner();
        for i in 0..24 {
            tx.send(Chunk { data: vec![i] }).await?;
            mac.expect(&[i]).await?;
            mac.send(b"").await?;
            mac.send(&[i]).await?;
            assert_eq!(phone.message().await?.ok_or("ended")?.data, vec![i]);
            mac.expect(b"").await?;
        }
        drop(tx);
        drop(phone);
        assert!(mac.receive.message().await?.is_none());
        tasks.shutdown().await;
        Ok::<_, Failure>(())
    })
    .await?
}
