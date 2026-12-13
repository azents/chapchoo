use super::*;
use crate::grant::{installation, sign};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};

fn phone() -> Result<EcdsaKeyPair, Status> {
    let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
    let rng = SystemRandom::new();
    let bytes = EcdsaKeyPair::generate_pkcs8(alg, &rng).map_err(|_| unavailable())?;
    EcdsaKeyPair::from_pkcs8(alg, bytes.as_ref(), &rng).map_err(|_| unavailable())
}
fn registry(devices: Devices) -> Result<Registry, Status> {
    Registry::open(
        [4; 65],
        "Mac".into(),
        "local".into(),
        "team".into(),
        devices,
        Box::new(|_| Ok(())),
    )
}
fn signature(phone: &EcdsaKeyPair, scope: &Id, nonce: &[u8]) -> Result<Vec<u8>, Status> {
    sign(
        phone,
        &[
            b"chapchoo.relay.device.v1\0".as_slice(),
            &[9; 32],
            scope,
            nonce,
        ]
        .concat(),
    )
}
fn request(
    reg: &Registry,
    phone: &EcdsaKeyPair,
    invite: &Invitation,
) -> Result<(Arc<Endpoint>, DeviceProof), Status> {
    let lane = invite.lane.as_slice().try_into().map_err(|_| denied())?;
    let endpoint = reg.endpoint(lane, Binding::fixture())?;
    let key = installation(phone)?;
    let digest = hash(&[
        b"chapchoo.relay.invite.v1\0",
        &reg.installation,
        &lane,
        &invite.secret,
        &key,
        &hash(&[b"Mac"]),
        &hash(&[b"Phone"]),
    ]);
    Ok((
        endpoint,
        DeviceProof {
            public_key: key.to_vec(),
            signature: signature(phone, &digest, &[3; 32])?,
            secret: invite.secret.clone(),
            name: "Phone".into(),
            registration: vec![],
        },
    ))
}

async fn pair(reg: &Registry, phone: &EcdsaKeyPair) -> Result<Session, Status> {
    let invitation = reg.invite("https://example.test".into())?;
    let (endpoint, request) = request(reg, phone, &invitation)?;
    let Decision::Pending(wait, _) = endpoint.claim(request.clone(), [3; 32])? else {
        return Err(denied());
    };
    assert!(endpoint.claim(request, [3; 32]).is_err());
    assert!(reg.comparison()?.is_some_and(|(_, code)| code.len() == 6));
    assert!(reg.approve(&[0; 32]).is_err());
    reg.approve(&invitation.lane)?;
    assert!(reg.approve(&invitation.lane).is_err());
    assert!(endpoint.authorize().is_err());
    wait.await.map_err(|_| denied())
}
async fn reconnect(
    reg: &Registry,
    phone: &EcdsaKeyPair,
    session: &Session,
) -> Result<(Arc<Endpoint>, Session), Status> {
    let endpoint = reg.endpoint(
        session.lane.as_slice().try_into().map_err(|_| denied())?,
        Binding::fixture(),
    )?;
    let nonce = endpoint
        .begin(Request::new(Hello {}))
        .await?
        .into_inner()
        .nonce;
    let request = DeviceProof {
        public_key: installation(phone)?.to_vec(),
        signature: signature(
            phone,
            session
                .registration
                .as_slice()
                .try_into()
                .map_err(|_| denied())?,
            &nonce,
        )?,
        registration: session.registration.clone(),
        ..Default::default()
    };
    let result = endpoint
        .prove(Request::new(request.clone()))
        .await?
        .into_inner();
    assert!(endpoint.prove(Request::new(request)).await.is_err());
    Ok((endpoint, result))
}

#[tokio::test]
async fn replacement_pause_and_revocation_are_scoped_to_the_authenticated_registration()
-> Result<(), Status> {
    let reg = registry(Devices::default())?;
    let first = phone()?;
    let second = phone()?;
    let old = pair(&reg, &first).await?;
    let (stale, _) = reconnect(&reg, &first, &old).await?;
    let other = pair(&reg, &second).await?;
    stale.authorize()?;
    let (active, _) = reconnect(&reg, &second, &other).await?;
    assert!(reconnect(&reg, &second, &old).await.is_err());
    let new = pair(&reg, &first).await?;
    assert!(stale.authorize().is_err());
    active.authorize()?;
    reg.remove(
        new.registration
            .as_slice()
            .try_into()
            .map_err(|_| denied())?,
    )?;
    active.authorize()?;
    reg.enable(false)?;
    assert!(reconnect(&reg, &second, &other).await.is_err());
    reg.enable(true)?;
    assert!(active.authorize().is_err());
    let restarted = registry(reg.devices()?)?;
    reconnect(&restarted, &second, &other)
        .await?
        .0
        .authorize()?;
    for revoked in [old, new] {
        let (blocked, evidence) = reconnect(&restarted, &first, &revoked).await?;
        assert!(blocked.authorize().is_err());
        assert!(evidence.removed && evidence.account_id.is_empty() && evidence.team_id.is_empty());
    }
    Ok(())
}

#[tokio::test]
async fn cancellation_expiry_and_storage_failure_never_authorize() -> Result<(), Status> {
    let reg = registry(Devices::default())?;
    let key = phone()?;
    for case in 0..3 {
        let invite = reg.invite("https://example.test".into())?;
        let (endpoint, proof) = request(&reg, &key, &invite)?;
        let mut altered = proof.clone();
        altered.name = "Other".into();
        assert!(endpoint.claim(altered, [3; 32]).is_err());
        let Decision::Pending(wait, _) = endpoint.claim(proof, [3; 32])? else {
            return Err(denied());
        };
        match case {
            0 => reg.cancel(&invite.lane)?,
            1 => reg.lock()?.pending.as_mut().ok_or_else(denied)?.deadline = Instant::now(),
            _ => reg.lock()?.save = Box::new(|_| Err(unavailable())),
        }
        assert!(reg.approve(&invite.lane).is_err());
        reg.cancel(&invite.lane)?;
        assert!(wait.await.is_err());
        assert!(!reg.devices()?.enabled);
    }
    Ok(())
}
