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
    action: Action,
}
enum Action {
    Start(Zeroizing<String>, oneshot::Sender<Result<Pending, Error>>),
    End(oneshot::Sender<Result<(), Error>>),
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
            .and_then(|s| match s {
                Session::AppServer(t) => Some(t),
                _ => None,
            });
        match self.action {
            Action::Start(sdp, tx) => {
                if !tx.is_closed() {
                    let _ = tx.send(
                        thread
                            .ok_or(Error::NotAdmitted)
                            .and_then(|t| t.offer(&self.target, self.session, &sdp)),
                    );
                }
            }
            Action::End(tx) => {
                let _ = tx.send(
                    thread
                        .ok_or(Error::NotAdmitted)
                        .and_then(|t| t.end_voice(&self.target, &self.session)),
                );
            }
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
                action: Action::Start(offer, tx),
            }))
            .map_err(|_| Error::NotAdmitted)?;
        let pending = rx.await.map_err(|_| Error::DeliveryUncertain)??;
        pending.await
    }
    /// ACK means stop was enqueued or this generation was already inactive.
    /// Only a scoped close witness admits a subsequent native start.
    pub async fn retire_voice(
        &self,
        target: NativeTextTarget,
        owner: NativeAuthenticationBinding,
        session: String,
    ) -> Result<(), Error> {
        let (tx, rx) = oneshot::channel();
        self.sender
            .try_send(Command::Voice(Operation {
                target,
                owner,
                session,
                action: Action::End(tx),
            }))
            .map_err(|_| Error::NotAdmitted)?;
        rx.await.map_err(|_| Error::DeliveryUncertain)?
    }
}
