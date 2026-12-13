//! Per-call placement. Every lane is scoped to one installation and one
//! rendezvous. Routing values never authenticate a phone.
use crate::grant::{Id, Public, denied, hash, installation, route, sign};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chapchoo_protocol::relay::{
    Admission, Grant, HostRequest, Renewal, Route, Ticket, placement_client::PlacementClient,
};
use prost::Message;
use ring::signature::EcdsaKeyPair;
use tonic::{Request, Status, transport::Channel};

pub const ROUTE: &str = "x-chapchoo-route";
pub const OPEN: &str = "x-chapchoo-open-bin";

pub(crate) fn routing<T>(request: &Request<T>) -> Result<Id, Status> {
    let mut headers = request.metadata().get_all(ROUTE).iter();
    let value = headers.next().ok_or_else(denied)?;
    if headers.next().is_some() {
        return Err(denied());
    }
    let id: Id = URL_SAFE_NO_PAD
        .decode(value.as_bytes())
        .map_err(|_| denied())?
        .try_into()
        .map_err(|_| denied())?;
    Ok(id)
}
pub fn routed<T>(id: &Id, body: T) -> Result<Request<T>, Status> {
    let mut request = Request::new(body);
    request.metadata_mut().insert(
        ROUTE,
        URL_SAFE_NO_PAD.encode(id).parse().map_err(|_| denied())?,
    );
    Ok(request)
}

pub(crate) fn host_bytes(route: &Id, challenge: &Id) -> Id {
    hash(&[b"chapchoo.relay.host.v1\0", route, challenge])
}

pub(crate) fn renewal_bytes(route: &Id, binding: &Id, grant: &Grant) -> Id {
    hash(&[
        b"chapchoo.relay.renew.v1\0",
        route,
        binding,
        &grant.signature,
    ])
}

pub fn open_request<T>(
    id: &Id,
    binding: Id,
    proof: Vec<u8>,
    data: T,
) -> Result<Request<T>, Status> {
    let mut request = routed(id, data)?;
    let bytes = Admission {
        binding: binding.to_vec(),
        host_proof: proof,
    }
    .encode_to_vec();
    request
        .metadata_mut()
        .insert_bin(OPEN, tonic::metadata::MetadataValue::from_bytes(&bytes));
    Ok(request)
}

pub fn ticket(value: Ticket) -> Result<Id, Status> {
    value.binding.try_into().map_err(|_| denied())
}

pub async fn locate(channel: Channel, id: &Id) -> Result<Id, Status> {
    let response = PlacementClient::new(channel)
        .locate(routed(id, Route { id: id.to_vec() })?)
        .await?;
    ticket(response.into_inner())
}

pub async fn host<T>(
    channel: Channel,
    key: &EcdsaKeyPair,
    lane: Id,
    grant: Option<Grant>,
    data: T,
) -> Result<Request<T>, Status> {
    let public: Public = installation(key)?;
    let id = route(&public, &lane);
    let request = HostRequest {
        installation: public.to_vec(),
        lane: lane.to_vec(),
        grant,
    };
    let nonce = ticket(
        PlacementClient::new(channel)
            .challenge(routed(&id, request)?)
            .await?
            .into_inner(),
    )?;
    open_request(&id, nonce, sign(key, &host_bytes(&id, &nonce))?, data)
}

pub async fn renew(
    channel: Channel,
    id: &Id,
    binding: Id,
    key: &EcdsaKeyPair,
    grant: Grant,
) -> Result<(), Status> {
    let request = Renewal {
        binding: binding.to_vec(),
        host_proof: sign(key, &renewal_bytes(id, &binding, &grant))?,
        grant: Some(grant),
    };
    let updated = PlacementClient::new(channel)
        .renew(routed(id, request)?)
        .await?;
    if ticket(updated.into_inner())? != binding {
        return Err(denied());
    }
    Ok(())
}
