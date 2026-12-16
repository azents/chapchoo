//! In-memory input-receipt fences, scoped to one actual native launch.
use super::*;
use chapchoo_harness::{NativeAuthenticationBinding, NativeTextTarget};
use std::{collections::BTreeMap, sync::Weak};
use tokio::sync::watch;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Pending,
    Recorded,
    Failed,
}
#[derive(Default)]
struct Pending {
    closed: bool,
    inputs: BTreeMap<String, Input>,
    publication_target: PublicationTarget,
}
#[derive(Default)]
enum PublicationTarget {
    #[default]
    Unbound,
    Verified(NativeTextTarget),
    Withdrawn,
}
struct Input {
    outcome: watch::Sender<Outcome>,
    attempting: bool,
}
pub(in crate::connector) struct Owner {
    binding: NativeAuthenticationBinding,
    pending: Mutex<Pending>,
}
#[derive(Clone, Default)]
pub(in crate::connector) struct Ordering(Arc<Mutex<Option<Weak<Owner>>>>);
pub(in crate::connector) struct Ticket {
    owner: Arc<Owner>,
    id: String,
    recorded: bool,
}
pub(in crate::connector) struct Wait(Vec<watch::Receiver<Outcome>>);
fn same_owner(one: &NativeAuthenticationBinding, two: &NativeAuthenticationBinding) -> bool {
    one.agent_id == two.agent_id
        && one.conversation_id == two.conversation_id
        && one.operation_id == two.operation_id
        && one.execution_id == two.execution_id
        && one.authentication_id == two.authentication_id
}
impl Ordering {
    pub(in crate::connector) fn open(&self, binding: NativeAuthenticationBinding) -> Arc<Owner> {
        let owner = Arc::new(Owner {
            binding,
            pending: Mutex::new(Pending::default()),
        });
        let mut current = lock(&self.0);
        if let Some(previous) = current.as_ref().and_then(Weak::upgrade) {
            previous.close();
        }
        *current = Some(Arc::downgrade(&owner));
        owner
    }
    pub(in crate::connector) fn begin(
        &self,
        binding: &NativeAuthenticationBinding,
        id: &str,
    ) -> Result<Ticket, AppError> {
        let owner = lock(&self.0)
            .as_ref()
            .and_then(Weak::upgrade)
            .ok_or("Native publication owner is absent")?;
        if !same_owner(&owner.binding, binding) {
            return Err("Native publication owner changed".into());
        }
        {
            let mut pending = lock(&owner.pending);
            if pending.closed || pending.inputs.len() >= 32 || pending.inputs.contains_key(id) {
                return Err("Native publication ordering is unavailable".into());
            }
            pending.inputs.insert(
                id.into(),
                Input {
                    outcome: watch::channel(Outcome::Pending).0,
                    attempting: false,
                },
            );
        }
        Ok(Ticket {
            owner,
            id: id.into(),
            recorded: false,
        })
    }

    // An already dispatched prompt may finish before its receipt reaches
    // Control. Do not fence on tickets parked behind this same ending.
    pub(in crate::connector) fn input_report_pending(
        &self,
        binding: &NativeAuthenticationBinding,
    ) -> bool {
        let owner = lock(&self.0).as_ref().and_then(Weak::upgrade);
        owner
            .filter(|owner| same_owner(&owner.binding, binding))
            .is_some_and(|owner| {
                let pending = lock(&owner.pending);
                !pending.closed && pending.inputs.values().any(|input| input.attempting)
            })
    }
}
impl Owner {
    pub(super) fn voice_launch(&self, recipient: &Recipient) -> Option<String> {
        let pending = lock(&self.pending);
        (!pending.closed
            && self.binding.agent_id == recipient.agent_id
            && self.binding.conversation_id == recipient.conversation_id)
            .then(|| self.binding.operation_id.clone())
    }

    pub(super) fn with_attachment_target<T>(
        &self,
        recipient: &Recipient,
        use_target: impl FnOnce(&NativeAuthenticationBinding, &NativeTextTarget) -> T,
    ) -> Option<T> {
        let pending = lock(&self.pending);
        if pending.closed
            || self.binding.agent_id != recipient.agent_id
            || self.binding.conversation_id != recipient.conversation_id
        {
            return None;
        }
        let PublicationTarget::Verified(target) = &pending.publication_target else {
            return None;
        };
        Some(use_target(&self.binding, target))
    }

    /// Separately from text ordering: an owner that has not finished binding
    /// its native target cannot prepare files. A retarget attempt permanently
    /// invalidates this owner's attachment target.
    pub(super) fn bind_verified_target(&self, target: NativeTextTarget) {
        let mut pending = lock(&self.pending);
        match &pending.publication_target {
            PublicationTarget::Unbound if !pending.closed => {
                pending.publication_target = PublicationTarget::Verified(target);
            }
            PublicationTarget::Verified(saved) if *saved != target => {
                pending.publication_target = PublicationTarget::Withdrawn;
            }
            _ => {}
        }
    }

    #[cfg(test)]
    pub(super) fn waiting(&self) -> bool {
        lock(&self.pending)
            .inputs
            .values()
            .any(|input| input.outcome.receiver_count() > 0)
    }
    pub(in crate::connector) fn snapshot(&self) -> Result<Wait, AppError> {
        let pending = lock(&self.pending);
        if pending.closed {
            return Err("Input receipt publication failed; tool call was not submitted".into());
        }
        Ok(Wait(
            pending
                .inputs
                .values()
                .map(|input| input.outcome.subscribe())
                .collect(),
        ))
    }
    pub(super) fn close(&self) {
        let mut pending = lock(&self.pending);
        pending.closed = true;
        pending.publication_target = PublicationTarget::Withdrawn;
        for input in pending.inputs.values() {
            input.outcome.send_replace(Outcome::Failed);
        }
    }
}
impl Wait {
    pub(in crate::connector) async fn ready(self) -> Result<(), AppError> {
        for mut receiver in self.0 {
            loop {
                let outcome = *receiver.borrow_and_update();
                match outcome {
                    Outcome::Recorded => break,
                    Outcome::Failed => {
                        return Err(
                            "Input receipt publication failed; tool call was not submitted".into(),
                        );
                    }
                    Outcome::Pending => receiver
                        .changed()
                        .await
                        .map_err(|_| "Input receipt owner lost")?,
                }
            }
        }
        Ok(())
    }
}
impl Ticket {
    pub(in crate::connector) fn attempting(&self, attempting: bool) {
        if let Some(input) = lock(&self.owner.pending).inputs.get_mut(&self.id) {
            input.attempting = attempting;
        }
    }

    pub(in crate::connector) fn recorded(&mut self) {
        let mut pending = lock(&self.owner.pending);
        if let Some(input) = pending.inputs.remove(&self.id) {
            input.outcome.send_replace(if pending.closed {
                Outcome::Failed
            } else {
                Outcome::Recorded
            });
        }
        self.recorded = true;
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        if !self.recorded
            && let Some(input) = lock(&self.owner.pending).inputs.remove(&self.id)
        {
            input.outcome.send_replace(Outcome::Failed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Waker},
    };
    fn binding(id: &str) -> NativeAuthenticationBinding {
        NativeAuthenticationBinding {
            agent_id: "agent".into(),
            conversation_id: "conversation".into(),
            operation_id: id.into(),
            execution_id: "execution".into(),
            authentication_id: "authentication".into(),
            source: [1; 24],
        }
    }
    #[test]
    fn verified_attachment_target_cannot_retarget_or_survive_replacement() -> Result<(), AppError> {
        let ordering = Ordering::default();
        let first = ordering.open(binding("first"));
        let target = |snapshot: &str| {
            Ok::<_, AppError>(NativeTextTarget {
                snapshot: chapchoo_domain::SnapshotId::parse(snapshot.into())?,
                native_session: chapchoo_domain::NativeConversationId::parse("native".into())?,
            })
        };
        let original = target("first-capture")?;
        assert!(matches!(
            lock(&first.pending).publication_target,
            PublicationTarget::Unbound
        ));
        first.bind_verified_target(original.clone());
        first.bind_verified_target(original.clone());
        assert!(matches!(
            &lock(&first.pending).publication_target,
            PublicationTarget::Verified(bound) if *bound == original
        ));
        first.bind_verified_target(target("different-capture")?);
        first.bind_verified_target(original.clone());
        assert!(matches!(
            lock(&first.pending).publication_target,
            PublicationTarget::Withdrawn
        ));
        // Attachment target withdrawal is independent of text-only ordering.
        assert!(first.snapshot().is_ok());
        let next = ordering.open(binding("next"));
        next.bind_verified_target(original.clone());
        let successor = ordering.open(binding("successor"));
        next.bind_verified_target(original);
        assert!(matches!(
            lock(&next.pending).publication_target,
            PublicationTarget::Withdrawn
        ));
        assert!(next.snapshot().is_err());
        assert!(matches!(
            lock(&successor.pending).publication_target,
            PublicationTarget::Unbound
        ));
        Ok(())
    }
    #[tokio::test]
    async fn publication_waits_for_exact_ack_without_waiting_for_future_inputs()
    -> Result<(), AppError> {
        let ordering = Ordering::default();
        let binding = binding("first");
        let owner = ordering.open(binding.clone());
        let mut first = ordering.begin(&binding, "input")?;
        let mut waiting = pin!(owner.snapshot()?.ready());
        assert!(
            waiting
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        let _later = ordering.begin(&binding, "later-input")?;
        first.recorded();
        waiting.await?;
        assert!(!owner.waiting());
        Ok(())
    }
    #[tokio::test]
    async fn failed_or_retired_owner_fails_closed_and_old_ack_cannot_open_successor()
    -> Result<(), AppError> {
        let ordering = Ordering::default();
        let old_binding = binding("old");
        let old = ordering.open(old_binding.clone());
        let mut old_ticket = ordering.begin(&old_binding, "same-id")?;
        let old_wait = old.snapshot()?;
        let next_binding = binding("next");
        let next = ordering.open(next_binding.clone());
        let next_ticket = ordering.begin(&next_binding, "same-id")?;
        let mut next_wait = pin!(next.snapshot()?.ready());
        old_ticket.recorded();
        assert!(old_wait.ready().await.is_err());
        assert!(ordering.begin(&old_binding, "stale").is_err());
        assert!(
            next_wait
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        drop(next_ticket);
        assert!(next_wait.await.is_err());
        let mut retry = ordering.begin(&next_binding, "manual-retry")?;
        let retry_wait = next.snapshot()?;
        retry.recorded();
        retry_wait.ready().await?;
        next.close();
        assert!(next.snapshot().is_err());
        Ok(())
    }
}
