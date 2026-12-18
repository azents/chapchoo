//! Physical realtime ownership on one ordered App Server wire. The SDP and
//! stop messages are thread-scoped; cancellation of an RPC waiter is not a
//! retirement witness. No SDP payload is captured or formatted for output.
use crate::Error;
use serde_json::Value;
use std::collections::BTreeSet;
use tokio::sync::oneshot;
use zeroize::Zeroizing;

pub(super) const MAX_SDP: usize = 128 * 1024;
pub(super) type Answer = oneshot::Receiver<Zeroizing<String>>;
#[derive(Default)]
pub(super) struct Gate {
    used: BTreeSet<String>,
    active: Option<Call>,
    mixed_epoch: bool,
}
struct Call {
    id: String,
    started: bool,
    acknowledged: bool,
    closing: bool,
    terminal_item: bool,
    preparation_error: bool,
    stop_ack: bool,
    requested_close: bool,
    answer: Option<oneshot::Sender<Zeroizing<String>>>,
    retired: Option<tokio::sync::watch::Sender<bool>>,
    recording_error: bool,
}
impl Gate {
    /// Called while holding the same lock used by ingress. Only a known
    /// pre-publication rejection leaves the native epoch reusable.
    #[cfg(test)]
    fn begin<T>(
        &mut self,
        id: &str,
        enqueue: impl FnOnce() -> Result<T, Error>,
    ) -> Result<(T, Answer), Error> {
        self.begin_with_retirement(id, None, enqueue)
    }
    pub(super) fn begin_with_retirement<T>(
        &mut self,
        id: &str,
        retired: Option<tokio::sync::watch::Sender<bool>>,
        enqueue: impl FnOnce() -> Result<T, Error>,
    ) -> Result<(T, Answer), Error> {
        if self.active.is_some()
            || self.mixed_epoch
            || self.used.len() >= 65_536
            || self.used.contains(id)
            || !super::valid_key(id)
        {
            return Err(Error::NotAdmitted);
        }
        let (send, rx) = oneshot::channel();
        let pending = enqueue()?;
        if let Some(retirement) = &retired {
            retirement.send_replace(false);
        }
        self.used.insert(id.to_owned());
        self.active = Some(Call {
            id: id.to_owned(),
            started: false,
            acknowledged: false,
            closing: false,
            terminal_item: false,
            preparation_error: false,
            stop_ack: false,
            requested_close: false,
            answer: Some(send),
            retired,
            recording_error: false,
        });
        Ok((pending, rx))
    }
    pub(super) fn rejected(&mut self, id: &str) {
        if self
            .active
            .as_ref()
            .is_some_and(|call| call.id == id && !call.started && !call.closing)
        {
            self.complete(false);
        }
    }
    pub(super) fn acknowledged(&mut self, id: &str) {
        if let Some(call) = self.active.as_mut().filter(|c| c.id == id) {
            call.acknowledged = true;
        }
    }
    pub(super) fn stop<T>(
        &mut self,
        id: &str,
        enqueue: impl FnOnce() -> Result<T, Error>,
    ) -> Result<Option<T>, Error> {
        let Some(call) = self.active.as_mut().filter(|c| c.id == id) else {
            return Ok(None);
        };
        if self.mixed_epoch {
            return Err(Error::DeliveryUncertain);
        }
        // Only issue a thread-scoped stop after native admission; an explicit
        // start rejection must be able to release the epoch without a late stop.
        if !call.started && !call.acknowledged {
            return Err(Error::NotAdmitted);
        }
        if call.closing {
            return Ok(None);
        }
        let pending = enqueue()?;
        call.closing = true;
        call.answer.take();
        Ok(Some(pending))
    }
    pub(super) fn stop_rejected(&mut self, id: &str) {
        if let Some(call) = self.active.as_mut().filter(|c| c.id == id) {
            call.closing = false;
            call.requested_close = false;
            call.stop_ack = false;
        }
    }
    pub(super) fn stop_accepted(&mut self, id: &str) {
        if !self.mixed_epoch
            && let Some(call) = self.active.as_mut().filter(|c| c.id == id && c.closing)
        {
            call.stop_ack = true;
            if !call.started && call.preparation_error && call.requested_close {
                self.complete(false);
            }
        }
    }
    pub(super) fn observe(&mut self, method: &str, params: &Value) {
        let Some(call) = self.active.as_mut() else {
            return;
        };
        if self.mixed_epoch {
            return;
        }
        match method {
            "thread/realtime/started" => {
                if call.started
                    || params["realtimeSessionId"].as_str() != Some(&call.id)
                    || params["version"] != "v3"
                {
                    self.mixed_epoch = true;
                    call.answer.take();
                } else {
                    call.started = true;
                }
            }
            "thread/realtime/sdp" if call.started && !call.closing && !call.terminal_item => {
                if let Some(tx) = call.answer.take()
                    && let Some(sdp) = params["sdp"]
                        .as_str()
                        .filter(|s| !s.is_empty() && s.len() <= MAX_SDP)
                {
                    let _ = tx.send(Zeroizing::new(sdp.to_owned()));
                }
            }
            "thread/realtime/item/completed"
                if call.started
                    && params["item"]["type"] == "realtimeSessionClosed"
                    && params["item"]["realtimeSessionId"].as_str() == Some(&call.id) =>
            {
                call.terminal_item = true;
                call.answer.take();
            }
            "thread/realtime/closed" if call.terminal_item => {
                let recording_error = call.recording_error;
                self.complete(recording_error);
            }
            // 0.171.0 emits no session item if preparation fails before
            // `started`. Only the failed start and this wire's accepted stop
            // followed by a requested detach can retire that empty slot.
            "thread/realtime/closed"
                if !call.started
                    && call.preparation_error
                    && call.closing
                    && params["reason"] == "requested" =>
            {
                call.requested_close = true;
                if call.stop_ack {
                    self.complete(false);
                }
            }
            "thread/realtime/error" => {
                call.preparation_error = !call.started;
                call.recording_error = call.started;
                call.answer.take();
            }
            _ => {}
        }
    }

    fn complete(&mut self, uncertain: bool) {
        if let Some(call) = self.active.take()
            && let Some(retired) = call.retired
            && !uncertain
        {
            retired.send_replace(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn failed_preparation_requires_stop_acceptance_and_requested_detach() -> Result<(), Error> {
        for ack_first in [false, true] {
            let mut gate = Gate::default();
            let _old = gate.begin("failed", || Ok(()))?;
            gate.acknowledged("failed");
            gate.observe("thread/realtime/error", &json!({}));
            let closed =
                |g: &mut Gate| g.observe("thread/realtime/closed", &json!({"reason":"requested"}));
            closed(&mut gate); // Before stop: never a retirement witness.
            assert!(gate.stop("failed", || Ok(()))?.is_some());
            gate.observe(
                "thread/realtime/closed",
                &json!({"reason":"transport_closed"}),
            );
            if ack_first {
                gate.stop_accepted("failed");
            } else {
                closed(&mut gate);
            }
            assert!(gate.begin("next", || Ok(())).is_err());
            if ack_first {
                closed(&mut gate);
            } else {
                gate.stop_accepted("failed");
            }
            let _new = gate.begin("next", || Ok(()))?;
            gate.stop_accepted("failed");
            closed(&mut gate);
            assert!(
                gate.stop("failed", || Err::<(), _>(Error::Protocol))?
                    .is_none()
            );
            assert!(gate.begin("third", || Ok(())).is_err());
        }
        Ok(())
    }
    #[test]
    fn no_successor_until_identified_close_and_no_stale_stop() -> Result<(), Error> {
        let mut gate = Gate::default();
        let (_, mut answer) = gate.begin("first", || Ok(()))?;
        gate.observe("thread/realtime/sdp", &json!({"sdp":"too early"}));
        assert!(matches!(
            answer.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        gate.observe(
            "thread/realtime/started",
            &json!({"realtimeSessionId":"first","version":"v3"}),
        );
        gate.observe("thread/realtime/sdp", &json!({"sdp":"answer"}));
        assert!(answer.try_recv().is_ok_and(|s| s.as_str() == "answer"));
        assert!(gate.stop("first", || Ok(()))?.is_some());
        gate.observe("thread/realtime/closed", &json!({}));
        assert!(gate.begin("second", || Ok(())).is_err());
        gate.observe(
            "thread/realtime/item/completed",
            &json!({"item":{"type":"realtimeSessionClosed","realtimeSessionId":"first"}}),
        );
        assert!(gate.begin("second", || Ok(())).is_err());
        gate.observe("thread/realtime/closed", &json!({}));
        assert!(gate.begin("first", || Ok(())).is_err());
        let _second = gate.begin("second", || Ok(()))?;
        assert!(
            gate.stop("first", || Err::<(), _>(Error::Protocol))?
                .is_none()
        );
        Ok(())
    }
    #[test]
    fn abandoning_a_waiter_or_receiving_a_foreign_start_cannot_free_the_epoch() -> Result<(), Error>
    {
        let mut gate = Gate::default();
        let (_, rx) = gate.begin("expected", || Ok(()))?;
        drop(rx);
        assert!(gate.begin("other", || Ok(())).is_err());
        gate.observe(
            "thread/realtime/started",
            &json!({"realtimeSessionId":"foreign","version":"v3"}),
        );
        assert!(gate.stop("expected", || Ok(())).is_err());
        assert!(gate.begin("other", || Ok(())).is_err());
        Ok(())
    }
}
