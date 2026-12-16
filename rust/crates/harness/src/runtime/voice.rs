//! Exact native signaling only: callers keep the product admission and must
//! retire the same call on expiry, failure, hang-up or interrupted negotiation.
use super::*;
use std::{future::Future, pin::Pin};
use zeroize::Zeroizing;

pub(super) type Pending = Pin<Box<dyn Future<Output = Result<Zeroizing<String>, Error>> + Send>>;
pub(super) struct Operation {
    target: NativeTextTarget,
    owner: NativeAuthenticationBinding,
    session: String,
    offer: Zeroizing<String>,
    lifetime: oneshot::Receiver<()>,
    reply: oneshot::Sender<Result<Pending, Error>>,
}
impl Operation {
    pub(super) fn apply(self, state: &State) {
        let thread = state
            .live
            .as_ref()
            .filter(|l| {
                !state.blocked && !l.protocol.is_finished() && l._authentication == self.owner
            })
            .and_then(|l| l.session.as_ref())
            .ok_or(Error::NotAdmitted)
            .and_then(|s| match s {
                Session::AppServer(t) => Ok(t),
                Session::Acp(_) => Err(Error::UnsupportedVoiceAdapter),
            });
        if !self.reply.is_closed() {
            let _ = self.reply.send(
                thread
                    .and_then(|t| t.offer(&self.target, self.session, &self.offer, self.lifetime)),
            );
        }
    }
}
impl NativeHandle {
    /// Does not create a thread, change credentials or enqueue a Chat input.
    pub async fn exchange_voice_offer(
        &self,
        target: NativeTextTarget,
        owner: NativeAuthenticationBinding,
        session: String,
        offer: Zeroizing<String>,
        lifetime: oneshot::Receiver<()>,
    ) -> Result<Zeroizing<String>, Error> {
        if offer.is_empty() || offer.len() > 128 * 1024 {
            return Err(Error::NotAdmitted);
        }
        let (tx, rx) = oneshot::channel();
        self.sender
            .try_send(Command::Voice(Operation {
                target,
                owner,
                session,
                offer,
                lifetime,
                reply: tx,
            }))
            .map_err(|_| Error::NotAdmitted)?;
        let pending = rx.await.map_err(|_| Error::DeliveryUncertain)??;
        pending.await
    }
}
