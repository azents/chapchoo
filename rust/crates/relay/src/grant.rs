//! Capacity admission only. No account or device authorization lives here.
use chapchoo_protocol::relay::{Enrollment, Grant, entitlements_server::Entitlements};
use ring::{
    digest::{SHA256, digest},
    rand::SystemRandom,
    signature::{
        ECDSA_P256_SHA256_FIXED, ED25519, EcdsaKeyPair, Ed25519KeyPair, KeyPair, UnparsedPublicKey,
    },
};
use std::{
    fmt,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tonic::{Request, Response, Status};

pub type Id = [u8; 32];
pub type Public = [u8; 65];

pub(crate) fn denied() -> Status {
    Status::permission_denied("Invalid relay admission")
}
pub(crate) fn unavailable() -> Status {
    Status::unavailable("Relay operation unavailable")
}

pub fn seconds() -> Result<u64, Status> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| unavailable())?
        .as_secs())
}

pub fn hash(parts: &[&[u8]]) -> Id {
    let mut id = [0; 32];
    id.copy_from_slice(digest(&SHA256, &parts.concat()).as_ref());
    id
}

pub fn route(key: &Public, lane: &Id) -> Id {
    hash(&[b"chapchoo.relay.route.v1\0", key, lane])
}

pub fn installation(key: &EcdsaKeyPair) -> Result<Public, Status> {
    key.public_key().as_ref().try_into().map_err(|_| denied())
}

pub fn sign(key: &EcdsaKeyPair, bytes: &[u8]) -> Result<Vec<u8>, Status> {
    Ok(key
        .sign(&SystemRandom::new(), bytes)
        .map_err(|_| unavailable())?
        .as_ref()
        .to_vec())
}

pub(crate) fn verify(key: &Public, bytes: &[u8], proof: &[u8]) -> Result<(), Status> {
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, key)
        .verify(bytes, proof)
        .map_err(|_| denied())
}

fn enroll_bytes(key: &Public, audience: &Id) -> Vec<u8> {
    [b"chapchoo.relay.enroll.v1\0".as_slice(), audience, key].concat()
}

pub fn enroll(key: &EcdsaKeyPair, audience: &Id) -> Result<Enrollment, Status> {
    let public = installation(key)?;
    Ok(Enrollment {
        installation: public.to_vec(),
        signature: sign(key, &enroll_bytes(&public, audience))?,
    })
}

fn signed(grant: &Grant) -> Vec<u8> {
    [
        b"chapchoo.relay.grant.v1\0".as_slice(),
        &grant.audience,
        &grant.installation,
        &grant.issued_at.to_be_bytes(),
        &grant.expires_at.to_be_bytes(),
    ]
    .concat()
}

#[derive(Clone)]
pub struct Authority {
    pub audience: Id,
    pub issuer: Id,
}

impl fmt::Debug for Authority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Authority").finish_non_exhaustive()
    }
}

impl Authority {
    pub fn verify(&self, key: &Public, grant: &Grant, now: u64) -> Result<u64, Status> {
        if grant.installation != *key
            || grant.audience != self.audience
            || grant.issued_at > now
            || grant.expires_at <= now
        {
            return Err(denied());
        }
        UnparsedPublicKey::new(&ED25519, self.issuer)
            .verify(&signed(grant), &grant.signature)
            .map_err(|_| denied())?;
        Ok(grant.expires_at)
    }
}

pub struct Issuer {
    signing: Ed25519KeyPair,
    audience: Id,
    validity: Duration,
}
impl fmt::Debug for Issuer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Issuer").finish_non_exhaustive()
    }
}

impl Issuer {
    pub fn new(signing: Ed25519KeyPair, audience: Id, validity: Duration) -> Result<Self, Status> {
        if validity.as_secs() == 0 {
            return Err(denied());
        }
        Ok(Self {
            signing,
            audience,
            validity,
        })
    }

    pub fn issue_at(&self, request: Enrollment, now: u64) -> Result<Grant, Status> {
        let key: Public = request
            .installation
            .as_slice()
            .try_into()
            .map_err(|_| denied())?;
        verify(
            &key,
            &enroll_bytes(&key, &self.audience),
            &request.signature,
        )?;
        let mut grant = Grant {
            installation: request.installation,
            audience: self.audience.to_vec(),
            issued_at: now,
            expires_at: now
                .checked_add(self.validity.as_secs())
                .ok_or_else(denied)?,
            signature: Vec::new(),
        };
        grant.signature = self.signing.sign(&signed(&grant)).as_ref().to_vec();
        Ok(grant)
    }
}

#[tonic::async_trait]
impl Entitlements for Issuer {
    async fn issue(&self, request: Request<Enrollment>) -> Result<Response<Grant>, Status> {
        self.issue_at(request.into_inner(), seconds()?)
            .map(Response::new)
    }
}
