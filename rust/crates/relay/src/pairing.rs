//! Mac-local authority. A placement binding cannot create an account session.
use crate::{
    binding::Binding,
    grant::{Id, Public, denied, hash, seconds, unavailable},
};
use chapchoo_protocol::relay::{
    Challenge, DeviceProof, Hello, Invitation, Session, pairing_server::Pairing,
};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{oneshot, watch};
use tonic::{Request, Response, Status};

fn random() -> Result<Id, Status> {
    let mut value = [0; 32];
    SystemRandom::new()
        .fill(&mut value)
        .map_err(|_| unavailable())?;
    Ok(value)
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 128 && !name.chars().any(char::is_control)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    key: Vec<u8>,
    pub registration: Id,
    pub lane: Id,
    pub removed: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Devices {
    pub enabled: bool,
    pub phones: Vec<Device>,
}

pub struct Comparison {
    pub name: String,
    pub digits: String,
    decision: oneshot::Sender<Session>,
    key: Public,
    attempt: Id,
}

struct Pending {
    invitation: Invitation,
    deadline: Instant,
    claimant: Option<Comparison>,
}

impl Pending {
    fn fresh(&self) -> bool {
        self.deadline > Instant::now()
            && seconds().is_ok_and(|now| now < self.invitation.expires_at)
    }
}

type Save = Box<dyn Fn(&Devices) -> Result<(), Status> + Send + Sync>;

struct State {
    devices: Devices,
    pending: Option<Pending>,
    save: Save,
    changed: watch::Sender<()>,
    epoch: u64,
}

impl State {
    fn commit(&mut self, devices: Devices) -> Result<(), Status> {
        (self.save)(&devices)?;
        self.devices = devices;
        self.changed.send_replace(());
        Ok(())
    }
}

#[derive(Clone)]
pub struct Registry {
    state: Arc<Mutex<State>>,
    installation: Public,
    mac: String,
    account: String,
    team: String,
}

macro_rules! private_debug{
    ($($ty:ty),+) => {$(
        impl fmt::Debug for $ty {
            fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{
                f.debug_struct(stringify!($ty)).finish_non_exhaustive()
            }
        }
    )+}
}
private_debug!(Registry, Device, Devices, Comparison, Endpoint);

impl Registry {
    pub fn open(
        installation: Public,
        mac: String,
        account: String,
        team: String,
        devices: Devices,
        save: Save,
    ) -> Result<Self, Status> {
        if !valid_name(&mac) || account.is_empty() || team.is_empty() {
            return Err(denied());
        }
        Ok(Self {
            state: Arc::new(Mutex::new(State {
                devices,
                pending: None,
                save,
                changed: watch::channel(()).0,
                epoch: 0,
            })),
            installation,
            mac,
            account,
            team,
        })
    }
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, State>, Status> {
        self.state.lock().map_err(|_| unavailable())
    }
    pub fn changes(&self) -> Result<watch::Receiver<()>, Status> {
        Ok(self.lock()?.changed.subscribe())
    }
    pub fn devices(&self) -> Result<Devices, Status> {
        Ok(self.lock()?.devices.clone())
    }
    pub fn invite(&self, relay: String) -> Result<Invitation, Status> {
        let mut state = self.lock()?;
        let invitation = Invitation {
            relay,
            installation: self.installation.to_vec(),
            lane: random()?.to_vec(),
            secret: random()?.to_vec(),
            expires_at: seconds()? + 120,
        };
        state.pending = Some(Pending {
            invitation: invitation.clone(),
            deadline: Instant::now() + Duration::from_secs(120),
            claimant: None,
        });
        state.changed.send_replace(());
        Ok(invitation)
    }
    pub fn invitation(&self) -> Result<Option<Invitation>, Status> {
        Ok(self
            .lock()?
            .pending
            .as_ref()
            .filter(|p| p.fresh())
            .map(|p| p.invitation.clone()))
    }
    pub fn comparison(&self) -> Result<Option<(String, String)>, Status> {
        Ok(self
            .lock()?
            .pending
            .as_ref()
            .filter(|p| p.fresh())
            .and_then(|p| p.claimant.as_ref())
            .filter(|c| !c.decision.is_closed())
            .map(|c| (c.name.clone(), c.digits.clone())))
    }
    pub fn cancel(&self, lane: &[u8]) -> Result<(), Status> {
        let mut state = self.lock()?;
        if state
            .pending
            .as_ref()
            .is_some_and(|p| p.invitation.lane == lane)
        {
            state.pending = None;
            state.changed.send_replace(());
        }
        Ok(())
    }
    pub fn approve(&self, lane: &[u8]) -> Result<(), Status> {
        let mut state = self.lock()?;
        if !state.pending.as_ref().is_some_and(|p| {
            p.fresh()
                && p.invitation.lane == lane
                && p.claimant.as_ref().is_some_and(|c| !c.decision.is_closed())
        }) {
            return Err(denied());
        }
        let claimant = state
            .pending
            .take()
            .and_then(|p| p.claimant)
            .ok_or_else(denied)?;
        state.changed.send_replace(());
        let mut devices = state.devices.clone();
        for device in &mut devices.phones {
            if device.key == claimant.key {
                device.removed = true;
            }
        }
        let device = Device {
            name: claimant.name,
            key: claimant.key.to_vec(),
            // Both peers can locate the single committed decision even if
            // the approval reply was lost. Neither value grants access.
            registration: hash(&[b"chapchoo.relay.registration.v1\0", &claimant.attempt]),
            lane: hash(&[b"chapchoo.relay.lane.v1\0", &claimant.attempt]),
            removed: false,
        };
        let session = self.session(&device);
        devices.phones.push(device);
        devices.enabled = true;
        state.commit(devices)?;
        claimant.decision.send(session).map_err(|_| unavailable())
    }
    pub fn enable(&self, enabled: bool) -> Result<(), Status> {
        let mut state = self.lock()?;
        let mut devices = state.devices.clone();
        devices.enabled = enabled;
        state.commit(devices)?;
        if !enabled {
            state.pending = None;
            state.epoch = state.epoch.wrapping_add(1);
        }
        Ok(())
    }
    pub fn remove(&self, registration: Id) -> Result<(), Status> {
        let mut state = self.lock()?;
        let mut devices = state.devices.clone();
        let device = devices
            .phones
            .iter_mut()
            .find(|d| d.registration == registration && !d.removed)
            .ok_or_else(denied)?;
        device.removed = true;
        state.commit(devices)
    }
    fn session(&self, device: &Device) -> Session {
        Session {
            registration: device.registration.to_vec(),
            lane: device.lane.to_vec(),
            removed: device.removed,
            account_id: if device.removed {
                String::new()
            } else {
                self.account.clone()
            },
            team_id: if device.removed {
                String::new()
            } else {
                self.team.clone()
            },
        }
    }
    pub fn endpoint(&self, lane: Id, binding: Binding) -> Result<Arc<Endpoint>, Status> {
        Ok(Arc::new(Endpoint {
            registry: self.clone(),
            lane,
            binding,
            epoch: self.lock()?.epoch,
            proof: Mutex::new(Proof::New),
        }))
    }
}

enum Proof {
    New,
    Issued(Id),
    Pending,
    Spent,
    Authorized(Id),
}

pub struct Endpoint {
    registry: Registry,
    lane: Id,
    binding: Binding,
    epoch: u64,
    proof: Mutex<Proof>,
}

impl Endpoint {
    pub(super) fn authenticated(&self) -> Result<bool, Status> {
        Ok(matches!(
            *self.proof.lock().map_err(|_| unavailable())?,
            Proof::Authorized(_)
        ))
    }
    pub fn authorize(&self) -> Result<(), Status> {
        self.authorized_registration().map(|_| ())
    }
    pub(super) fn authorized_registration(&self) -> Result<Id, Status> {
        let state = self.registry.lock()?;
        let Proof::Authorized(id) = *self.proof.lock().map_err(|_| unavailable())? else {
            return Err(denied());
        };
        if state.epoch != self.epoch
            || !state.devices.enabled
            || !state
                .devices
                .phones
                .iter()
                .any(|d| d.registration == id && d.lane == self.lane && !d.removed)
        {
            return Err(denied());
        }
        Ok(id)
    }

    fn claim(&self, request: DeviceProof, nonce: Id) -> Result<Decision, Status> {
        let key: Public = request
            .public_key
            .as_slice()
            .try_into()
            .map_err(|_| denied())?;
        let signature = request
            .signature
            .as_slice()
            .try_into()
            .map_err(|_| denied())?;
        let mut state = self.registry.lock()?;
        if self.epoch != state.epoch {
            return Err(denied());
        }
        if !request.registration.is_empty() {
            let device = state
                .devices
                .phones
                .iter()
                .find(|d| {
                    d.lane == self.lane
                        && d.registration.as_slice() == request.registration
                        && d.key == key
                })
                .ok_or_else(denied)?;
            if !state.devices.enabled
                || !self
                    .binding
                    .verifies(&key, &device.registration, &nonce, signature)
            {
                return Err(denied());
            }
            if !device.removed {
                *self.proof.lock().map_err(|_| unavailable())? =
                    Proof::Authorized(device.registration);
                state.changed.send_replace(());
            }
            return Ok(Decision::Known(self.registry.session(device)));
        }
        let pending = state.pending.as_mut().ok_or_else(denied)?;
        if !pending.fresh()
            || pending.claimant.is_some()
            || pending.invitation.lane != self.lane
            || request.secret != pending.invitation.secret
            || !valid_name(&request.name)
        {
            return Err(denied());
        }
        let digest = hash(&[
            b"chapchoo.relay.invite.v1\0",
            &self.registry.installation,
            &self.lane,
            &request.secret,
            &key,
            &hash(&[self.registry.mac.as_bytes()]),
            &hash(&[request.name.as_bytes()]),
        ]);
        if !self.binding.verifies(&key, &digest, &nonce, signature) {
            return Err(denied());
        }
        let code = hash(&[b"chapchoo.relay.compare.v1\0", &digest, &nonce, signature]);
        let digits = u32::from_be_bytes([code[0], code[1], code[2], code[3]]) % 1_000_000;
        let (decision, wait) = oneshot::channel();
        *self.proof.lock().map_err(|_| unavailable())? = Proof::Pending;
        pending.claimant = Some(Comparison {
            name: request.name,
            digits: format!("{digits:06}"),
            decision,
            key,
            attempt: digest,
        });
        let deadline = pending.deadline;
        state.changed.send_replace(());
        Ok(Decision::Pending(wait, deadline))
    }
}

enum Decision {
    Known(Session),
    Pending(oneshot::Receiver<Session>, Instant),
}

struct ClaimGuard<'a>(&'a Endpoint);
impl Drop for ClaimGuard<'_> {
    fn drop(&mut self) {
        let _ = self.0.registry.cancel(&self.0.lane);
    }
}

#[tonic::async_trait]
impl Pairing for Endpoint {
    async fn begin(&self, _request: Request<Hello>) -> Result<Response<Challenge>, Status> {
        let mut proof = self.proof.lock().map_err(|_| unavailable())?;
        if !matches!(*proof, Proof::New) {
            return Err(denied());
        }
        let nonce = random()?;
        *proof = Proof::Issued(nonce);
        Ok(Response::new(Challenge {
            nonce: nonce.to_vec(),
            mac_name: self.registry.mac.clone(),
        }))
    }
    async fn prove(&self, request: Request<DeviceProof>) -> Result<Response<Session>, Status> {
        let nonce = {
            let mut proof = self.proof.lock().map_err(|_| unavailable())?;
            if !matches!(*proof, Proof::Issued(_)) {
                return Err(denied());
            }
            let Proof::Issued(nonce) = std::mem::replace(&mut *proof, Proof::Spent) else {
                return Err(denied());
            };
            nonce
        };
        let session = match self.claim(request.into_inner(), nonce)? {
            Decision::Known(session) => session,
            Decision::Pending(wait, deadline) => {
                let _claim = ClaimGuard(self);
                tokio::time::timeout_at(deadline.into(), wait)
                    .await
                    .map_err(|_| Status::deadline_exceeded("Invitation expired"))?
                    .map_err(|_| denied())?
            }
        };
        Ok(Response::new(session))
    }
    async fn cancel(&self, _request: Request<Hello>) -> Result<Response<Hello>, Status> {
        if matches!(
            *self.proof.lock().map_err(|_| unavailable())?,
            Proof::Pending
        ) {
            self.registry.cancel(&self.lane)?;
        }
        Ok(Response::new(Hello {}))
    }
}

#[cfg(test)]
mod tests;
