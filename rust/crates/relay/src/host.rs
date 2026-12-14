//! Endpoint lifecycle. The installation owner runs the grant refresher once.
//! Each lane independently follows successful renewals while pumping data.
use crate::{
    broker::BINDING,
    carrier::{self, MESSAGE_LIMIT},
    grant::{Authority, Id, denied, enroll, installation, route, seconds, unavailable},
    placement, segment,
};
use chapchoo_protocol::relay::{
    Grant, entitlements_client::EntitlementsClient, relay_client::RelayClient,
};
use ring::signature::EcdsaKeyPair;
use std::time::Duration;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::watch,
    time::{sleep, timeout},
};
use tonic::{Status, transport::Channel};

const RPC_BUDGET: Duration = Duration::from_secs(10);

/// Callers can restore a previously verified grant. An unreachable issuer
/// never extends validity and does not interrupt an unexpired connection.
pub async fn refresh(
    issuer: Channel,
    authority: &Authority,
    key: &EcdsaKeyPair,
    current: watch::Sender<Option<Grant>>,
) -> Result<(), Status> {
    let public = installation(key)?;
    let mut delay = Duration::from_secs(1);
    loop {
        let now = seconds()?;
        let valid = current
            .borrow()
            .clone()
            .filter(|grant| authority.verify(&public, grant, now).is_ok());
        let remaining = if let Some(ref grant) = valid {
            let remaining = grant.expires_at - now;
            let renew_before = ((grant.expires_at - grant.issued_at) / 3).max(1);
            if remaining > renew_before {
                tokio::select! {
                    ()=current.closed()=>return Ok(()),
                    ()=sleep(Duration::from_secs(remaining-renew_before))=>continue,
                }
            }
            Duration::from_secs(remaining)
        } else {
            current.send_if_modified(|old| old.take().is_some());
            RPC_BUDGET
        };
        let mut client = EntitlementsClient::new(issuer.clone()).max_decoding_message_size(1024);
        let request = client.issue(enroll(key, &authority.audience)?);
        let response = tokio::select! {
            ()=current.closed()=>return Ok(()),
            result=timeout(remaining.min(RPC_BUDGET),request)=>result,
        };
        let now = seconds()?;
        if let Ok(Ok(response)) = response {
            let grant = response.into_inner();
            if authority.verify(&public, &grant, now).is_ok()
                && valid
                    .as_ref()
                    .is_none_or(|previous| previous.expires_at < grant.expires_at)
            {
                current.send_replace(Some(grant));
                delay = Duration::from_secs(1);
                continue;
            }
        }
        let budget = valid.as_ref().map_or(delay, |grant| {
            Duration::from_secs(grant.expires_at.saturating_sub(now))
        });
        tokio::select! {
            ()=current.closed()=>return Ok(()),
            ()=sleep(delay.min(budget))=>{},
        }
        delay = (delay * 2).min(Duration::from_secs(30));
    }
}

pub async fn carry(
    channel: Channel,
    key: &EcdsaKeyPair,
    lane: Id,
    grants: Option<watch::Receiver<Option<Grant>>>,
    socket: impl AsyncRead + AsyncWrite + Unpin,
) -> Result<(), Status> {
    let mut grants = grants;
    let grant = match &mut grants {
        None => None,
        Some(current) => Some(current.borrow_and_update().clone().ok_or_else(denied)?),
    };
    let id = route(&installation(key)?, &lane);
    let (out, stream) = carrier::channel();
    let response = timeout(RPC_BUDGET, async {
        let mut request = placement::host(channel.clone(), key, lane, grant, stream).await?;
        request.metadata_mut().insert_bin(
            segment::HEADER,
            tonic::metadata::MetadataValue::from_bytes(&[1]),
        );
        RelayClient::new(channel.clone())
            .max_decoding_message_size(MESSAGE_LIMIT)
            .open(request)
            .await
    })
    .await
    .map_err(|_| unavailable())??;
    let binding: Id = response
        .metadata()
        .get_bin(BINDING)
        .ok_or_else(unavailable)?
        .to_bytes()
        .map_err(|_| unavailable())?
        .as_ref()
        .try_into()
        .map_err(|_| unavailable())?;
    let forward = async {
        match segment::header(response.metadata())? {
            None => carrier::pump(socket, response.into_inner(), out).await,
            Some(header) => {
                let (token, offset) = segment::parse(&header)?;
                if offset != 0 {
                    return Err(denied());
                }
                segment::connect(
                    channel.clone(),
                    id,
                    token,
                    socket,
                    response.into_inner(),
                    out.0,
                )
                .await
            }
        }
    };
    let Some(mut current) = grants else {
        return forward.await;
    };
    tokio::pin!(forward);
    let renewals = async {
        loop {
            current.changed().await.map_err(|_| unavailable())?;
            let next = current.borrow_and_update().clone().ok_or_else(denied)?;
            timeout(
                RPC_BUDGET,
                placement::renew(channel.clone(), &id, binding, key, next),
            )
            .await
            .map_err(|_| unavailable())??;
        }
    };
    tokio::select! {
        result=&mut forward=>result,
        result=renewals=>result,
    }
}
