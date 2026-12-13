//! Ephemeral shared placement and ordered transport. Each active call uses
//! one RESP3 connection for atomic requests and lossy wakeups on its route.
use super::{Broker, CAPACITY, Output, admission, full, opened, random, response};
use crate::{
    carrier::CHUNK_LIMIT,
    grant::{Authority, Id, Public, denied, hash, seconds, unavailable, verify},
    placement::{OPEN, host_bytes, renewal_bytes, routing},
    segment::{self, GRACE, HEADER, WINDOW},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chapchoo_protocol::relay::{Chunk, Renewal, Ticket};
use redis::{
    AsyncConnectionConfig, Client, Cmd, IntoConnectionInfo, ProtocolVersion, PushInfo,
    aio::MultiplexedConnection, cmd,
};
use std::{collections::VecDeque, sync::Arc, time::Duration};
use tokio::{
    sync::{Semaphore, broadcast, mpsc, watch},
    time::{self, MissedTickBehavior},
};
use tokio_stream::{StreamExt, wrappers::ReceiverStream};
use tonic::{Request, Response, Status, Streaming, metadata::MetadataValue};

const HEARTBEAT: Duration = Duration::from_secs(1);
const LEASE_MS: u128 = GRACE.as_millis() + HEARTBEAT.as_millis() * 2;
const SCRIPT: &str = include_str!("pool.lua");

#[derive(Clone)]
pub(super) struct Pool {
    client: Client,
    prefix: Arc<str>,
    stopping: watch::Sender<bool>,
    capacity: Arc<Semaphore>,
    placement: Arc<Semaphore>,
}

impl Broker {
    /// Use a dedicated, volatile Redis deployment. Never log the URL.
    pub fn with_redis(mut self, url: &str) -> Result<Self, Status> {
        let info = url.into_connection_info().map_err(|_| denied())?;
        let settings = info
            .redis_settings()
            .clone()
            .set_protocol(ProtocolVersion::RESP3);
        let client = Client::open(info.set_redis_settings(settings)).map_err(|_| denied())?;
        let scope = match &self.authority {
            Some(policy) => URL_SAFE_NO_PAD.encode(hash(&[&policy.issuer, &policy.audience])),
            None => "self".to_owned(),
        };
        self.pool = Some(Pool {
            client,
            prefix: format!("chapchoo:{{relay-v1-{scope}}}").into(),
            stopping: watch::channel(false).0,
            capacity: Arc::new(Semaphore::new(CAPACITY * 2)),
            placement: Arc::new(Semaphore::new(CAPACITY)),
        });
        Ok(self)
    }
}

struct Route {
    conn: MultiplexedConnection,
    wake: broadcast::Receiver<PushInfo>,
    sha: String,
    lane: String,
    prefix: Arc<str>,
}

type Reply = Vec<Vec<u8>>;

impl Route {
    fn challenge_key(&self, nonce: &Id) -> String {
        format!("{}:challenge:{}", self.lane, URL_SAFE_NO_PAD.encode(nonce))
    }

    fn command(&self, op: &str, nonce: Option<&Id>) -> Cmd {
        let mut c = cmd("EVALSHA");
        c.arg(&self.sha)
            .arg(4)
            .arg(&self.lane)
            .arg(format!("{}:live", self.prefix))
            .arg(format!("{}:pending", self.prefix))
            .arg(nonce.map_or_else(|| self.lane.clone(), |n| self.challenge_key(n)))
            .arg(op);
        c
    }

    async fn run(&mut self, command: &Cmd) -> Result<Reply, Status> {
        let result: Reply = command
            .query_async(&mut self.conn)
            .await
            .map_err(|_| unavailable())?;
        match result.first().map(Vec::as_slice) {
            Some(b"ok") => Ok(result),
            Some(b"full") => Err(full()),
            Some(b"denied" | b"stale") => Err(denied()),
            _ => Err(unavailable()),
        }
    }

    async fn host(&mut self, key: &str) -> Result<Public, Status> {
        cmd("HGET")
            .arg(key)
            .arg("host")
            .query_async::<Vec<u8>>(&mut self.conn)
            .await
            .map_err(|_| unavailable())?
            .try_into()
            .map_err(|_| unavailable())
    }
}

impl Pool {
    pub(super) fn occupied(&self) -> usize {
        CAPACITY * 2 - self.capacity.available_permits()
    }

    pub(super) fn drain(&self) {
        self.stopping.send_replace(true);
    }

    async fn route(&self, id: &Id) -> Result<Route, Status> {
        if *self.stopping.borrow() {
            return Err(unavailable());
        }
        let (tx, wake) = broadcast::channel(1);
        let config = AsyncConnectionConfig::new()
            .set_connection_timeout(Some(Duration::from_secs(2)))
            .set_response_timeout(Some(Duration::from_secs(2)))
            .set_push_sender(tx);
        let mut conn = self
            .client
            .get_multiplexed_async_connection_with_config(&config)
            .await
            .map_err(|_| unavailable())?;
        let sha = cmd("SCRIPT")
            .arg("LOAD")
            .arg(SCRIPT)
            .query_async(&mut conn)
            .await
            .map_err(|_| unavailable())?;
        Ok(Route {
            conn,
            wake,
            sha,
            prefix: self.prefix.clone(),
            lane: format!("{}:lane:{}", self.prefix, URL_SAFE_NO_PAD.encode(id)),
        })
    }

    pub(super) async fn challenge(
        &self,
        id: Id,
        host: Public,
        expiry: u64,
    ) -> Result<Response<Ticket>, Status> {
        let _placement = self.placement.try_acquire().map_err(|_| full())?;
        let mut route = self.route(&id).await?;
        let nonce = random()?;
        let mut c = route.command("challenge", Some(&nonce));
        route.run(c.arg(host.as_slice()).arg(expiry)).await?;
        Ok(response(nonce))
    }

    pub(super) async fn locate(&self, id: Id) -> Result<Response<Ticket>, Status> {
        let _placement = self.placement.try_acquire().map_err(|_| full())?;
        let mut route = self.route(&id).await?;
        let result = route.run(&route.command("locate", None)).await?;
        Ok(response(binding(&result)?))
    }

    pub(super) async fn renew(
        &self,
        id: Id,
        authority: &Authority,
        renewal: Renewal,
    ) -> Result<Response<Ticket>, Status> {
        let _placement = self.placement.try_acquire().map_err(|_| full())?;
        let mut route = self.route(&id).await?;
        let owner = route.host(&route.lane.clone()).await?;
        let grant = renewal.grant.ok_or_else(denied)?;
        let expiry = authority.verify(&owner, &grant, seconds()?)?;
        let binding = renewal.binding.try_into().map_err(|_| denied())?;
        verify(
            &owner,
            &renewal_bytes(&id, &binding, &grant),
            &renewal.host_proof,
        )?;
        let mut c = route.command("renew", None);
        route
            .run(c.arg(binding.as_slice()).arg(owner.as_slice()).arg(expiry))
            .await?;
        Ok(response(binding))
    }

    pub(super) async fn open(
        &self,
        request: Request<Streaming<Chunk>>,
    ) -> Result<Response<Output>, Status> {
        let permit = self
            .capacity
            .clone()
            .try_acquire_owned()
            .map_err(|_| full())?;
        // A disconnected HTTP/2 body and its final Redis transition can
        // finish in either order. Keep capacity charged through both.
        let transfer_permit = Arc::new(permit);
        let permit = transfer_permit.clone();
        let mut stopping = self.stopping.subscribe();
        let id = routing(&request)?;
        let mut route = self.route(&id).await?;
        let leg = route.attach(id, request.metadata()).await?;
        route
            .conn
            .subscribe(format!("{}{}", route.lane, leg.side))
            .await
            .map_err(|_| unavailable())?;
        if *stopping.borrow_and_update() {
            return Err(unavailable());
        }
        let (tx, rx) = mpsc::channel(WINDOW * 2);
        let owner = Arc::new(());
        let valid = Arc::downgrade(&owner);
        let output = ReceiverStream::new(rx).take_while(move |_| {
            let _permit = &permit;
            valid.strong_count() > 0
        });
        let mut response = opened(leg.binding, Box::pin(output));
        if let Some(token) = leg.token {
            response.metadata_mut().insert_bin(
                HEADER,
                MetadataValue::from_bytes(&segment::handshake(&token, leg.accepted)),
            );
        }
        tokio::spawn(async move {
            let result = tokio::select! {
                _ = stopping.changed() => Err(unavailable()),
                result = route.transfer(&leg, request.into_inner(), &tx) => result,
            };
            drop(owner);
            let grace = if leg.token.is_some() && result.as_ref().is_err_and(segment::transient) {
                GRACE.as_millis()
            } else {
                0
            };
            let mut c = leg.command(&route, "detach");
            // On process or Redis loss the lease also expires independently.
            let _ = route.run(c.arg(grace)).await;
            drop(transfer_permit);
        });
        Ok(response)
    }
}

fn binding(reply: &Reply) -> Result<Id, Status> {
    reply
        .get(1)
        .ok_or_else(unavailable)?
        .as_slice()
        .try_into()
        .map_err(|_| unavailable())
}

struct Leg {
    side: &'static str,
    binding: Id,
    generation: u64,
    token: Option<Id>,
    accepted: u64,
}

impl Leg {
    fn command(&self, route: &Route, op: &str) -> Cmd {
        let mut c = route.command(op, None);
        c.arg(self.binding.as_slice())
            .arg(self.side)
            .arg(self.generation.to_be_bytes().as_slice());
        c
    }
}

impl Route {
    async fn attach(
        &mut self,
        id: Id,
        metadata: &tonic::metadata::MetadataMap,
    ) -> Result<Leg, Status> {
        let header = segment::header(metadata)?;
        let (token, generation, result) = match header.as_deref() {
            None | Some([1]) => {
                let token = header.map(|_| random()).transpose()?;
                let key = token.map(|v| hash(&[&v])).unwrap_or_default();
                let (ticket, proof) = admission(metadata)?;
                let mut c = if proof.is_empty() {
                    let mut c = self.command("join", None);
                    c.arg(ticket.as_slice());
                    c
                } else {
                    let owner = self.host(&self.challenge_key(&ticket)).await?;
                    verify(&owner, &host_bytes(&id, &ticket), &proof)?;
                    let mut c = self.command("host", Some(&ticket));
                    c.arg(owner.as_slice()).arg(random()?.as_slice());
                    c
                };
                let result = self
                    .run(
                        c.arg(key.as_slice())
                            .arg(0u64.to_be_bytes().as_slice())
                            .arg(LEASE_MS),
                    )
                    .await?;
                (token, 0, result)
            }
            Some(bytes) if bytes.len() == 48 && !metadata.contains_key(OPEN) => {
                let (token, offset) = segment::parse(&bytes[..40])?;
                let generation = u64::from_be_bytes(bytes[40..].try_into().map_err(|_| denied())?);
                // Redis Lua uses doubles for sequence arithmetic.
                if offset > (1 << 53) - 1 {
                    return Err(denied());
                }
                let mut c = self.command("resume", None);
                let result = self
                    .run(
                        c.arg(hash(&[&token]).as_slice())
                            .arg(&bytes[40..])
                            .arg(offset)
                            .arg(LEASE_MS),
                    )
                    .await?;
                (Some(token), generation, result)
            }
            _ => return Err(denied()),
        };
        let side = match result.get(2).map(Vec::as_slice) {
            Some(b"h") => "h",
            Some(b"p") => "p",
            _ => return Err(unavailable()),
        };
        let accepted = result
            .get(3)
            .and_then(|n| std::str::from_utf8(n).ok())
            .and_then(|s| s.parse().ok())
            .ok_or_else(unavailable)?;
        Ok(Leg {
            side,
            token,
            generation,
            binding: binding(&result)?,
            accepted,
        })
    }
}

impl Route {
    async fn transfer(
        &mut self,
        leg: &Leg,
        mut incoming: Streaming<Chunk>,
        tx: &mpsc::Sender<Result<Chunk, Status>>,
    ) -> Result<(), Status> {
        let mut heartbeat = time::interval(HEARTBEAT);
        heartbeat.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut staged = VecDeque::<Chunk>::new();
        let mut blocked = false;
        let mut legacy_acks = 0;
        let negotiated = leg.token.is_some();
        loop {
            let mut ack = false;
            tokio::select! {
                biased;
                () = tx.closed() => return Err(unavailable()),
                _ = heartbeat.tick() => {}
                () = std::future::ready(()), if legacy_acks > 0 => {
                    legacy_acks -= 1;
                    ack = true;
                }
                () = std::future::ready(()), if !blocked && !staged.is_empty() => {}
                record = incoming.message(), if negotiated || staged.len() < WINDOW => {
                    let chunk = record?.ok_or_else(unavailable)?;
                    if negotiated && chunk.data.is_empty() {
                        ack = true;
                    } else if chunk.data.is_empty() || chunk.data.len() > CHUNK_LIMIT || staged.len() == WINDOW {
                        return Err(denied());
                    } else {
                        staged.push_back(chunk);
                    }
                }
                notice = self.wake.recv() => {
                    if matches!(notice, Err(broadcast::error::RecvError::Closed)) {
                        return Err(unavailable());
                    }
                }
            }
            let mut c = leg.command(self, "step");
            c.arg(LEASE_MS);
            if ack {
                c.arg("ack").arg("");
            } else if let Some(frame) = staged.front() {
                c.arg("data").arg(frame.data.as_slice());
            } else {
                c.arg("poll").arg("");
            }
            // Reserve one output slot for a possible ACK. Slow consumers
            // retain at most one window on each side of the shared queue.
            let room = tx.capacity().saturating_sub(1).min(WINDOW);
            let reply = self.run(c.arg(WINDOW).arg(room)).await?;
            if !ack && !staged.is_empty() {
                blocked = reply.get(1).is_none_or(|v| v != b"1");
                if !blocked {
                    staged.pop_front();
                    if negotiated {
                        tx.try_send(Ok(Chunk::default()))
                            .map_err(|_| unavailable())?;
                    }
                }
            }
            for data in reply.into_iter().skip(2) {
                tx.try_send(Ok(Chunk { data })).map_err(|_| unavailable())?;
                if !negotiated {
                    legacy_acks += 1;
                }
            }
        }
    }
}
