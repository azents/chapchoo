//! One installation-scoped Redis connection per process. Subscribe, discover
//! existing epochs, then establish a baseline for each before admitting reads.
use crate::{
    Change, Continuity, Epoch, Gap, Hub,
    hub::{CAPACITY, Owner, WRITE_LEASE},
};
use redis::{
    AsyncConnectionConfig, Client, IntoConnectionInfo, Msg, ProtocolVersion, PushInfo, PushKind,
    aio::MultiplexedConnection, cmd,
};
use serde::{Deserialize, Serialize};
use std::{
    future::Future,
    time::{Duration, Instant},
};
use tokio::{
    sync::broadcast,
    time::{self, MissedTickBehavior},
};

const BEAT: Duration = Duration::from_secs(1);
const DEADLINE: Duration = Duration::from_secs(6);
const MAX_WRITERS: usize = 256;
const MAX_FRAME: usize = 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    epoch: Epoch,
    sequence: u64,
    change: Option<Change>,
}

struct Session {
    socket: MultiplexedConnection,
    inbox: broadcast::Receiver<PushInfo>,
    topic: String,
    prefix: String,
    epoch: Epoch,
    sequence: u64,
}

impl Hub {
    /// The caller supervises the returned future and cancels it on shutdown.
    /// Redis URLs carry credentials and must never enter diagnostics.
    pub fn redis(
        url: &str,
        installation: [u8; 16],
    ) -> Result<(Self, impl Future<Output = ()> + use<>), Gap> {
        let info = url.into_connection_info().map_err(|_| Gap::Lost)?;
        let settings = info
            .redis_settings()
            .clone()
            .set_protocol(ProtocolVersion::RESP3);
        let client = Client::open(info.set_redis_settings(settings)).map_err(|_| Gap::Lost)?;
        let (hub, owner, mut pending) = Self::distributed();
        let topic = format!(
            "chapchoo.{:032x}.changes",
            u128::from_be_bytes(installation)
        );
        Ok((hub, async move {
            let mut delay = Duration::from_millis(250);
            loop {
                let started = Instant::now();
                tokio::select! {
                    () = owner.closed() => return,
                    _ = cycle(&client, &topic, &owner, &mut pending) => {}
                }
                owner.send_replace(None);
                // Recovery re-reads authority. Do not replay a stale backlog.
                pending = pending.resubscribe();
                if started.elapsed() >= DEADLINE {
                    delay = Duration::from_millis(250);
                }
                tokio::select! {
                    () = owner.closed() => return,
                    () = time::sleep(delay) => {}
                }
                delay = (delay * 2).min(Duration::from_secs(5));
            }
        }))
    }
}

async fn cycle(
    client: &Client,
    topic: &str,
    owner: &Owner,
    pending: &mut broadcast::Receiver<Change>,
) -> Result<(), Gap> {
    let (tx, inbox) = broadcast::channel(CAPACITY);
    let config = AsyncConnectionConfig::new()
        .set_connection_timeout(Some(DEADLINE))
        .set_response_timeout(Some(DEADLINE / 2))
        .set_push_sender(tx);
    let mut socket = client
        .get_multiplexed_async_connection_with_config(&config)
        .await
        .map_err(|_| Gap::Lost)?;
    let mut epoch = [0; 16];
    getrandom::fill(&mut epoch).map_err(|_| Gap::Lost)?;
    let prefix = format!("{topic}.writer.");
    let presence = format!("{prefix}{:032x}", u128::from_be_bytes(epoch));
    socket.subscribe(topic).await.map_err(|_| Gap::Lost)?;
    socket.subscribe(presence).await.map_err(|_| Gap::Lost)?;
    let mut session = Session {
        socket,
        inbox,
        topic: topic.to_owned(),
        prefix,
        epoch,
        sequence: 0,
    };
    let mut ack = Instant::now();
    session.send(None).await?;
    let mut health = session.discover().await?;
    // A writer that disappeared immediately before discovery can still
    // hold its last successful acknowledgement. Process incoming frames
    // during that interval, but admit no initial snapshot until it expires.
    let mut discovered = Instant::now();
    let mut tick = time::interval(BEAT);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut serving = false;
    loop {
        if !serving && discovered.elapsed() >= WRITE_LEASE && health.ready(Instant::now())? {
            owner.send_replace(Some((broadcast::channel(CAPACITY).0, ack)));
            serving = true;
        }
        tokio::select! {
            _ = tick.tick() => {
                ack = Instant::now();
                session.send(None).await?;
                // Preserve the subscription generation on a normal beat.
                owner.send_if_modified(|slot| {
                    if let Some((_, last)) = slot { *last = ack; }
                    false
                });
            }
            hint = pending.recv() => {
                session.send(Some(hint.map_err(|_|Gap::Overflow)?)).await?;
            }
            message = session.inbox.recv() => {
                let push = message.map_err(|_|Gap::Overflow)?;
                if push.kind == PushKind::Subscribe { continue; }
                let frame = session.decode(push)?;
                if let Err(gap) = health.observe(Instant::now(),frame.epoch,frame.sequence) {
                    if gap != Gap::Expired { return Err(gap); }
                    owner.send_replace(None);
                    serving = false;
                    health = session.discover().await?;
                    discovered = Instant::now();
                    continue;
                }
                if serving && frame.sequence == 0 {
                    // A returning publisher may have committed during an outage.
                    owner.send_replace(Some((broadcast::channel(CAPACITY).0, ack)));
                }
                if let Some(change) = frame.change
                    && let Some((fanout, _)) = owner.borrow().as_ref() {
                    let _ = fanout.send(change);
                }
            }
        }
        if health.check(Instant::now()).is_err() {
            // Keep our publisher alive when a peer vanishes. Retiring our own
            // epoch here would make every healthy peer restart in turn.
            owner.send_replace(None);
            serving = false;
            health = session.discover().await?;
            discovered = Instant::now();
        }
    }
}

impl Session {
    async fn discover(&mut self) -> Result<Continuity, Gap> {
        let names: Vec<String> = cmd("PUBSUB")
            .arg("CHANNELS")
            .arg(format!("{}*", self.prefix))
            .query_async(&mut self.socket)
            .await
            .map_err(|_| Gap::Lost)?;
        let mut writers = Vec::new();
        for name in names {
            let raw = name.strip_prefix(&self.prefix).ok_or(Gap::Lost)?;
            if raw.len() != 32 || writers.len() >= MAX_WRITERS {
                return Err(Gap::Overflow);
            }
            writers.push(
                u128::from_str_radix(raw, 16)
                    .map_err(|_| Gap::Lost)?
                    .to_be_bytes(),
            );
        }
        if !writers.contains(&self.epoch) {
            return Err(Gap::Lost);
        }
        Continuity::subscribed(Instant::now(), DEADLINE, MAX_WRITERS, writers)
    }

    fn decode(&self, push: PushInfo) -> Result<Frame, Gap> {
        let message = Msg::from_push_info(push).ok_or(Gap::Lost)?;
        let bytes = message.get_payload_bytes();
        if message.get_channel_name() != self.topic || bytes.len() > MAX_FRAME {
            return Err(Gap::Lost);
        }
        serde_json::from_slice(bytes).map_err(|_| Gap::Lost)
    }

    async fn send(&mut self, change: Option<Change>) -> Result<(), Gap> {
        let bytes = serde_json::to_vec(&Frame {
            epoch: self.epoch,
            sequence: self.sequence,
            change,
        })
        .map_err(|_| Gap::Lost)?;
        if bytes.len() > MAX_FRAME {
            return Err(Gap::Overflow);
        }
        let count: usize = cmd("PUBLISH")
            .arg(&self.topic)
            .arg(bytes)
            .query_async(&mut self.socket)
            .await
            .map_err(|_| Gap::Lost)?;
        if count == 0 {
            return Err(Gap::Lost);
        }
        self.sequence = self.sequence.checked_add(1).ok_or(Gap::Sequence)?;
        Ok(())
    }
}
