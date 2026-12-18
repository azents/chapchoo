//! Exact native signaling only: callers keep the product admission and must
//! retire the same call on expiry, failure, hang-up or interrupted negotiation.
use super::*;
use std::{future::Future, pin::Pin};
use zeroize::Zeroizing;

pub(super) type Pending = Pin<Box<dyn Future<Output = Result<Zeroizing<String>, Error>> + Send>>;

pub struct NativeVoiceContext {
    pub prompt: String,
    pub items: Vec<NativeVoiceItem>,
}

impl std::fmt::Debug for NativeVoiceContext {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("NativeVoiceContext([REDACTED])")
    }
}

#[derive(serde::Serialize)]
pub struct NativeVoiceItem {
    pub role: NativeVoiceRole,
    pub text: String,
}

impl std::fmt::Debug for NativeVoiceItem {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("NativeVoiceItem([REDACTED])")
    }
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NativeVoiceRole {
    Developer,
    User,
    Assistant,
}

pub(super) struct Operation {
    target: NativeTextTarget,
    owner: NativeAuthenticationBinding,
    session: String,
    offer: Zeroizing<String>,
    context: NativeVoiceContext,
    retired: tokio::sync::watch::Sender<bool>,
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
            let result = thread.and_then(|t| {
                t.checked_voice_offer(
                    self.target,
                    self.session,
                    self.offer,
                    self.context,
                    self.lifetime,
                    self.retired.clone(),
                )
            });
            if result.is_err() {
                self.retired.send_replace(true);
            }
            let _ = self.reply.send(result);
        } else {
            self.retired.send_replace(true);
        }
    }
}
impl NativeHandle {
    /// Does not create a thread, change credentials or enqueue a Chat input.
    #[allow(
        clippy::too_many_arguments,
        reason = "The exact native call has independent media, context and retirement inputs"
    )]
    pub async fn exchange_voice_offer(
        &self,
        target: NativeTextTarget,
        owner: NativeAuthenticationBinding,
        session: String,
        offer: Zeroizing<String>,
        context: NativeVoiceContext,
        lifetime: oneshot::Receiver<()>,
        retired: tokio::sync::watch::Sender<bool>,
    ) -> Result<Zeroizing<String>, Error> {
        if offer.is_empty()
            || offer.len() > 128 * 1024
            || context.prompt.trim().is_empty()
            || context.items.len() > 128
            || context
                .items
                .iter()
                .map(|item| item.text.len().div_ceil(4))
                .sum::<usize>()
                > 8192
        {
            retired.send_replace(true);
            return Err(Error::NotAdmitted);
        }
        let (tx, rx) = oneshot::channel();
        if self
            .sender
            .try_send(Command::Voice(Operation {
                target,
                owner,
                session,
                offer,
                context,
                lifetime,
                retired: retired.clone(),
                reply: tx,
            }))
            .is_err()
        {
            retired.send_replace(true);
            return Err(Error::NotAdmitted);
        }
        let pending = rx.await.map_err(|_| Error::DeliveryUncertain)??;
        pending.await
    }
}
