//! Single-process rendezvous or shared ephemeral placement across brokers.
mod handoff;
mod pool;
use crate::{
    carrier::{CHUNK_LIMIT, MESSAGE_LIMIT},
    grant::{Authority, Id, Public, denied, route, seconds, unavailable, verify},
    placement::{OPEN, host_bytes, renewal_bytes, routing},
};
use chapchoo_protocol::relay::{
    Admission, Chunk, HostRequest, Renewal, Route, Ticket, placement_server::Placement,
    relay_server::Relay,
};
use futures_util::stream;
use prost::Message;
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    collections::HashMap,
    fmt,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, oneshot, watch},
    time::Instant,
};
use tokio_stream::{Stream, StreamExt};
use tonic::{Request, Response, Status, Streaming};

const CHALLENGE_LIFE: Duration = Duration::from_secs(30);
const CAPACITY: usize = 1024;
pub const BINDING: &str = "x-chapchoo-binding-bin";
type Incoming = Output;
type Peer = oneshot::Receiver<Incoming>;
type Output = Pin<Box<dyn Stream<Item = Result<Chunk, Status>> + Send>>;
type Lifetime = Option<(u64, Instant)>;

fn limit(expiry: u64) -> Result<Lifetime, Status> {
    let wall = UNIX_EPOCH
        .checked_add(Duration::from_secs(expiry))
        .ok_or_else(denied)?;
    let instant = Instant::now();
    let duration = wall
        .duration_since(SystemTime::now())
        .map_err(|_| denied())?;
    Ok(Some((
        expiry,
        instant.checked_add(duration).ok_or_else(denied)?,
    )))
}
fn expired(deadline: Lifetime) -> bool {
    deadline
        .is_some_and(|(wall, at)| Instant::now() >= at || !seconds().is_ok_and(|now| now < wall))
}
fn random() -> Result<Id, Status> {
    let mut value = [0; 32];
    SystemRandom::new()
        .fill(&mut value)
        .map_err(|_| unavailable())?;
    Ok(value)
}

struct Pending {
    route: Id,
    installation: Public,
    lifetime: Lifetime,
    until: Instant,
}
struct Slot {
    opened: Instant,
    binding: Id,
    installation: Public,
    lifetime: watch::Sender<Lifetime>,
    waiting: Option<(Peer, oneshot::Sender<Incoming>)>,
    endpoints: HashMap<Id, handoff::Handle>,
    capacity: Arc<OwnedSemaphorePermit>,
}

#[derive(Default)]
struct Table {
    draining: bool,
    counters: Counts,
    pending: HashMap<Id, Pending>,
    active: HashMap<Id, Slot>,
}

/// No keys, request data or per-route labels may enter operator output.
#[derive(Debug, Clone, Copy, Default)]
pub struct Counts {
    pub active: usize,
    pub occupied: usize,
    /// Local handler leases, including any finishing detach. A distributed
    /// route can have its two handlers on different processes.
    pub pooled_legs: usize,
    pub pending: usize,
    pub matches: u64,
    pub rejected_opens: u64,
    pub placement_misses: u64,
    pub expired: u64,
    pub disconnected: u64,
    pub match_millis: u64,
}

#[derive(Clone)]
pub struct Broker {
    pool: Option<pool::Pool>,
    capacity: Arc<Semaphore>,
    authority: Option<Authority>,
    table: Arc<Mutex<Table>>,
}
impl Default for Broker {
    fn default() -> Self {
        Self {
            pool: None,
            capacity: Arc::new(Semaphore::new(CAPACITY)),
            authority: None,
            table: Arc::default(),
        }
    }
}

impl fmt::Debug for Broker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Broker").finish_non_exhaustive()
    }
}

impl Broker {
    pub fn official(authority: Authority) -> Self {
        Self {
            authority: Some(authority),
            ..Self::default()
        }
    }

    pub fn counts(&self) -> Result<Counts, Status> {
        let table = self.lock()?;
        Ok(Counts {
            active: table.active.len(),
            occupied: CAPACITY - self.capacity.available_permits(),
            pooled_legs: self.pool.as_ref().map_or(0, pool::Pool::occupied),
            pending: table.pending.len(),
            ..table.counters
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Table>, Status> {
        let mut table = self.table.lock().map_err(|_| unavailable())?;
        if table.draining {
            return Err(unavailable());
        }
        let now = Instant::now();
        table.pending.retain(|_, p| p.until > now);
        let before = table.active.len();
        table
            .active
            .retain(|_, slot| !expired(*slot.lifetime.borrow()));
        table.counters.expired += (before - table.active.len()) as u64;
        Ok(table)
    }

    /// Stop admission behind the ingress before removing the active view.
    pub fn drain(&self) -> Result<(), Status> {
        let mut table = self.lock()?;
        table.draining = true;
        if let Some(pool) = &self.pool {
            pool.drain();
        }
        table.pending.clear();
        table.active.clear();
        Ok(())
    }

    fn register(
        &self,
        id: Id,
        nonce: Id,
        proof: &[u8],
        incoming: Incoming,
    ) -> Result<Lane, Status> {
        let mut table = self.lock()?;
        let pending = table.pending.remove(&nonce).ok_or_else(unavailable)?;
        if pending.route != id {
            return Err(denied());
        }
        verify(&pending.installation, &host_bytes(&id, &nonce), proof)?;
        let binding = random()?;
        let (tx, peer) = oneshot::channel();
        let (lifetime, validity) = watch::channel(pending.lifetime);
        if expired(pending.lifetime) || Instant::now() >= pending.until {
            return Err(denied());
        }
        // A retired response may still be blocked by HTTP/2 flow control.
        // Charge it until BOTH bodies release their last stream references.
        let capacity = Arc::new(
            self.capacity
                .clone()
                .try_acquire_owned()
                .map_err(|_| full())?,
        );
        let (to_phone, phone) = oneshot::channel();
        table.pending.retain(|_, p| p.route != id);
        table.active.insert(
            id,
            Slot {
                opened: Instant::now(),
                binding,
                installation: pending.installation,
                lifetime,
                waiting: Some((phone, tx)),
                endpoints: HashMap::new(),
                capacity: capacity.clone(),
            },
        );
        let mut lane = Lane::new(self.clone(), id, binding, validity, peer, capacity);
        lane.unmatched = Some((incoming, to_phone));
        Ok(lane)
    }

    fn join(&self, id: Id, binding: Id, incoming: Incoming) -> Result<Lane, Status> {
        let mut table = self.lock()?;
        let slot = table
            .active
            .get_mut(&id)
            .filter(|slot| slot.binding == binding)
            .ok_or_else(unavailable)?;
        let (peer, sender) = slot.waiting.take().ok_or_else(unavailable)?;
        let capacity = slot.capacity.clone();
        sender.send(incoming).map_err(|_| unavailable())?;
        let elapsed = u64::try_from(slot.opened.elapsed().as_millis()).unwrap_or(u64::MAX);
        let validity = slot.lifetime.subscribe();
        table.counters.matches += 1;
        table.counters.match_millis = table.counters.match_millis.saturating_add(elapsed);
        Ok(Lane::new(
            self.clone(),
            id,
            binding,
            validity,
            peer,
            capacity,
        ))
    }
}

fn full() -> Status {
    Status::resource_exhausted("Relay capacity reached")
}
fn response(binding: Id) -> Response<Ticket> {
    Response::new(Ticket {
        binding: binding.to_vec(),
    })
}

#[tonic::async_trait]
impl Placement for Broker {
    async fn challenge(&self, request: Request<HostRequest>) -> Result<Response<Ticket>, Status> {
        let id = routing(&request)?;
        let body = request.into_inner();
        let installation: Public = body.installation.try_into().map_err(|_| denied())?;
        let lane: Id = body.lane.try_into().map_err(|_| denied())?;
        if route(&installation, &lane) != id {
            return Err(denied());
        }
        let lifetime = match (&self.authority, body.grant) {
            (Some(authority), Some(grant)) => {
                limit(authority.verify(&installation, &grant, seconds()?)?)?
            }
            (None, None) => None,
            _ => return Err(denied()),
        };
        if let Some(pool) = &self.pool {
            return pool
                .challenge(id, installation, lifetime.map_or(0, |(wall, _)| wall))
                .await;
        }
        let nonce = random()?;
        let mut table = self.lock()?;
        if table.pending.len() >= CAPACITY {
            return Err(full());
        }
        table.pending.insert(
            nonce,
            Pending {
                route: id,
                installation,
                lifetime,
                until: Instant::now() + CHALLENGE_LIFE,
            },
        );
        Ok(response(nonce))
    }

    async fn locate(&self, request: Request<Route>) -> Result<Response<Ticket>, Status> {
        let id = routing(&request)?;
        if request.get_ref().id != id {
            return Err(denied());
        }
        if let Some(pool) = &self.pool {
            return pool.locate(id).await;
        }
        let mut table = self.lock()?;
        let Some(slot) = table.active.get(&id).filter(|s| s.waiting.is_some()) else {
            table.counters.placement_misses += 1;
            return Err(unavailable());
        };
        Ok(response(slot.binding))
    }

    async fn renew(&self, request: Request<Renewal>) -> Result<Response<Ticket>, Status> {
        let id = routing(&request)?;
        let body = request.into_inner();
        let authority = self.authority.as_ref().ok_or_else(denied)?;
        if let Some(pool) = &self.pool {
            return pool.renew(id, authority, body).await;
        }
        let grant = body.grant.ok_or_else(denied)?;
        let mut table = self.lock()?;
        let slot = table
            .active
            .get_mut(&id)
            .filter(|s| body.binding == s.binding)
            .ok_or_else(unavailable)?;
        let expires = authority.verify(&slot.installation, &grant, seconds()?)?;
        verify(
            &slot.installation,
            &renewal_bytes(&id, &slot.binding, &grant),
            &body.host_proof,
        )?;
        let old = *slot.lifetime.borrow();
        if expired(old) || old.is_none_or(|(wall, _)| wall >= expires) {
            return Err(denied());
        }
        slot.lifetime.send_replace(limit(expires)?);
        Ok(response(slot.binding))
    }
}

#[tonic::async_trait]
impl Relay for Broker {
    type OpenStream = Output;
    async fn open(&self, request: Request<Streaming<Chunk>>) -> Result<Response<Output>, Status> {
        let response = match &self.pool {
            Some(pool) => pool.open(request).await,
            None => self.dispatch(request).await,
        };
        if response.is_err()
            && let Ok(mut table) = self.table.lock()
        {
            table.counters.rejected_opens += 1;
        }
        response
    }
}

impl Broker {
    fn admit(&self, request: Request<Incoming>) -> Result<Lane, Status> {
        let id = routing(&request)?;
        let (binding, proof) = admission(request.metadata())?;
        let lane = if proof.is_empty() {
            self.join(id, binding, request.into_inner())?
        } else {
            self.register(id, binding, &proof, request.into_inner())?
        };
        Ok(lane)
    }
}

fn admission(metadata: &tonic::metadata::MetadataMap) -> Result<(Id, Vec<u8>), Status> {
    let mut all = metadata.get_all_bin(OPEN).iter();
    let bytes = all
        .next()
        .ok_or_else(denied)?
        .to_bytes()
        .map_err(|_| denied())?;
    if all.next().is_some() || bytes.len() > 256 {
        return Err(denied());
    }
    let info = Admission::decode(bytes).map_err(|_| denied())?;
    let binding = info.binding.try_into().map_err(|_| denied())?;
    Ok((binding, info.host_proof))
}

fn output(lane: Lane) -> Output {
    Box::pin(stream::try_unfold(lane, |mut lane| async move {
        let frame = lane.receive().await?;
        Ok(frame.map(|chunk| (chunk, lane)))
    }))
}

fn opened(binding: Id, output: Output) -> Response<Output> {
    let mut response = Response::new(output);
    response.metadata_mut().insert_bin(
        BINDING,
        tonic::metadata::MetadataValue::from_bytes(&binding),
    );
    response
}

struct Lane {
    broker: Broker,
    id: Id,
    binding: Id,
    validity: watch::Receiver<Lifetime>,
    waiting: Peer,
    peer: Option<Incoming>,
    unmatched: Option<(Incoming, oneshot::Sender<Incoming>)>,
    capacity: Arc<OwnedSemaphorePermit>,
}
impl Lane {
    fn new(
        broker: Broker,
        id: Id,
        binding: Id,
        validity: watch::Receiver<Lifetime>,
        waiting: Peer,
        capacity: Arc<OwnedSemaphorePermit>,
    ) -> Self {
        Self {
            broker,
            id,
            binding,
            validity,
            waiting,
            peer: None,
            unmatched: None,
            capacity,
        }
    }
    async fn next_frame(&mut self) -> Result<Option<Chunk>, Status> {
        if self.peer.is_none() {
            // A host is the inner TLS server. It has no legal application
            // bytes to send before the phone joins and sends ClientHello.
            let remote = if let Some((host, _)) = &mut self.unmatched {
                tokio::select! {
                    biased;
                    joined = &mut self.waiting => joined,
                    _ = host.next() => return Err(unavailable()),
                }
            } else {
                (&mut self.waiting).await
            }
            .map_err(|_| unavailable())?;
            if let Some((host, sender)) = self.unmatched.take() {
                sender.send(host).map_err(|_| unavailable())?;
            }
            self.peer = Some(remote);
        }
        self.peer
            .as_mut()
            .ok_or_else(unavailable)?
            .next()
            .await
            .transpose()
            .map_err(|_| unavailable())
    }

    async fn receive(&mut self) -> Result<Option<Chunk>, Status> {
        let mut validity = self.validity.clone();
        loop {
            let deadline = *validity.borrow_and_update();
            if expired(deadline) {
                return Err(denied());
            }
            let limit = async {
                if let Some((_, at)) = deadline {
                    tokio::time::sleep_until(at).await;
                } else {
                    std::future::pending::<()>().await;
                }
            };
            tokio::select! {
                biased;
                changed = validity.changed() => { changed.map_err(|_| unavailable())?; }
                () = limit => return Err(denied()),
                frame = self.next_frame() => {
                    let frame = frame?;
                    if frame.as_ref().is_some_and(|f| {
                        f.data.is_empty() || f.data.len() > CHUNK_LIMIT || f.encoded_len() > MESSAGE_LIMIT
                    }) {
                        return Err(Status::invalid_argument("Invalid carrier frame"));
                    }
                    if validity.has_changed().is_err() || expired(*validity.borrow()) {
                        return Err(unavailable());
                    }
                    return Ok(frame);
                }
            }
        }
    }
}
impl Drop for Lane {
    fn drop(&mut self) {
        if let Ok(mut table) = self.broker.table.lock()
            && table
                .active
                .get(&self.id)
                .is_some_and(|s| s.binding == self.binding)
        {
            if expired(*self.validity.borrow()) {
                table.counters.expired += 1;
            } else {
                table.counters.disconnected += 1;
            }
            table.active.remove(&self.id);
        }
    }
}
