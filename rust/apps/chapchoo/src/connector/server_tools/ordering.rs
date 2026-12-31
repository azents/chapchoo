//! In-memory input-receipt fences, scoped to one actual native launch.
use super::*;
use chapchoo_harness::{CaptureLog, NativeAuthenticationBinding, NativeTextTarget};
use std::{collections::BTreeMap, sync::Weak, time::Duration};
use tokio::sync::watch;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Pending,
    Recorded,
    Failed,
    Journalled(u64),
}
#[derive(Default)]
struct Pending {
    closed: bool,
    inputs: BTreeMap<String, Input>,
    publication_target: PublicationTarget,
    journal: Option<CaptureLog>,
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
pub(in crate::connector) struct Wait {
    active: Vec<watch::Receiver<Outcome>>,
    owner: Arc<Owner>,
    journal: Option<CaptureLog>,
    journal_cut: Option<u64>,
}
fn same_owner(one: &NativeAuthenticationBinding, two: &NativeAuthenticationBinding) -> bool {
    one.agent_id == two.agent_id
        && one.conversation_id == two.conversation_id
        && one.operation_id == two.operation_id
        && one.execution_id == two.execution_id
        && one.authentication_id == two.authentication_id
}

async fn journal_has_pending(
    journal: &CaptureLog,
    execution: &str,
    through: u64,
    exact: Arc<[u64]>,
) -> Result<bool, AppError> {
    let journal = journal.clone();
    let execution = execution.to_owned();
    Ok(tokio::task::spawn_blocking(move || {
        journal.pending_input_dependencies(&execution, through, &exact)
    })
    .await??)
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
    pub(in crate::connector) async fn input_report_pending(
        &self,
        binding: &NativeAuthenticationBinding,
    ) -> Result<bool, AppError> {
        let owner = lock(&self.0).as_ref().and_then(Weak::upgrade);
        let Some(owner) = owner.filter(|owner| same_owner(&owner.binding, binding)) else {
            return Ok(false);
        };
        let journal = {
            let pending = lock(&owner.pending);
            if pending.closed {
                return Ok(false);
            }
            if pending.inputs.values().any(|input| input.attempting) {
                return Ok(true);
            }
            pending.journal.clone()
        };
        let Some(journal) = journal else {
            return Ok(false);
        };
        journal_has_pending(
            &journal,
            &owner.binding.execution_id,
            u64::MAX,
            Arc::from([]),
        )
        .await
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
    pub(super) fn bind_target(&self, target: NativeTextTarget, journal: Option<CaptureLog>) {
        let mut pending = lock(&self.pending);
        match &pending.publication_target {
            PublicationTarget::Unbound if !pending.closed => {
                pending.publication_target = PublicationTarget::Verified(target);
                pending.journal = journal;
            }
            PublicationTarget::Verified(saved) if *saved != target => {
                pending.publication_target = PublicationTarget::Withdrawn;
            }
            _ => {}
        }
    }

    #[cfg(test)]
    pub(super) fn bind_verified_target(&self, target: NativeTextTarget) {
        self.bind_target(target, None);
    }

    #[cfg(test)]
    pub(super) fn waiting(&self) -> bool {
        lock(&self.pending)
            .inputs
            .values()
            .any(|input| input.outcome.receiver_count() > 0)
    }
    pub(in crate::connector) fn snapshot(self: &Arc<Self>) -> Result<Wait, AppError> {
        let pending = lock(&self.pending);
        if pending.closed {
            return Err("Input receipt publication failed; tool call was not submitted".into());
        }
        Ok(Wait {
            active: pending
                .inputs
                .values()
                .map(|input| input.outcome.subscribe())
                .collect(),
            owner: self.clone(),
            journal: pending.journal.clone(),
            journal_cut: pending
                .journal
                .as_ref()
                .and_then(CaptureLog::input_insertion_cut),
        })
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
        let execution = &self.owner.binding.execution_id;
        let through = match (&self.journal, self.journal_cut) {
            (Some(journal), None) => {
                let journal = journal.clone();
                tokio::task::spawn_blocking(move || journal.initial_input_insertion_cut()).await??
            }
            (_, cut) => cut.unwrap_or(0),
        };
        let mut exact = Vec::new();
        for mut receiver in self.active {
            loop {
                let outcome = *receiver.borrow_and_update();
                match outcome {
                    Outcome::Recorded => break,
                    Outcome::Journalled(sequence) => {
                        exact.push(sequence);
                        break;
                    }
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
        if let Some(journal) = self.journal
            && (through != 0 || !exact.is_empty())
        {
            let exact: Arc<[u64]> = Arc::from(exact);
            loop {
                if lock(&self.owner.pending).closed {
                    return Err("Input receipt owner lost".into());
                }
                if !journal_has_pending(&journal, execution, through, exact.clone()).await? {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        if lock(&self.owner.pending).closed {
            return Err("Input receipt owner lost".into());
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

    pub(in crate::connector) async fn settle_independent(
        &mut self,
        marker: &str,
    ) -> Result<bool, AppError> {
        let journal = lock(&self.owner.pending).journal.clone();
        let Some(journal) = journal else {
            return Ok(false);
        };
        let operation = self.id.clone();
        let execution = self.owner.binding.execution_id.clone();
        let marker = marker.to_owned();
        let sequence = tokio::task::spawn_blocking(move || {
            journal.first_input_insertion(&execution, &operation, &marker)
        })
        .await??;
        let Some(sequence) = sequence else {
            return Ok(false);
        };
        let mut pending = lock(&self.owner.pending);
        if let Some(input) = pending.inputs.remove(&self.id) {
            input.outcome.send_replace(if pending.closed {
                Outcome::Failed
            } else {
                Outcome::Journalled(sequence)
            });
        }
        self.recorded = true;
        Ok(true)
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
    async fn journal_fences_tools_after_the_invocation_releases_its_slot() -> Result<(), AppError> {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};

        let temporary = tempfile::tempdir()?;
        let storage = chapchoo_harness::NativeStorage::open(temporary.path())?;
        let capture = CaptureLog::create(&storage)?;
        let native_session = chapchoo_domain::NativeConversationId::parse("thread".into())?;
        capture.bind_native(&native_session)?;
        assert_eq!(capture.initial_input_insertion_cut()?, 0);
        let binding = binding("setup");
        let ordering = Ordering::default();
        let owner = ordering.open(binding.clone());
        owner.bind_target(
            NativeTextTarget {
                snapshot: capture.snapshot()?,
                native_session,
            },
            Some(capture.clone()),
        );
        let mut ticket = ordering.begin(&binding, "earlier")?;
        ticket.attempting(true);
        let during_invocation = owner.snapshot()?;
        let mut journal = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(
                storage
                    .root()
                    .join("capture/current/input-insertions.jsonl"),
            )?;
        for (operation, execution) in [
            ("later", "execution"),
            ("earlier", "execution"),
            ("retired", "retired-execution"),
        ] {
            writeln!(
                journal,
                "{}",
                serde_json::json!({
                    "kind":"Publication",
                    "publication":{
                        "agent_id":"agent", "conversation_id":"conversation",
                        "execution_id":execution, "operation_id":operation, "marker":operation
                    },
                    "expected_turn":"ordinary-turn"
                })
            )?;
            writeln!(
                journal,
                "{}",
                serde_json::json!({
                    "kind":"Observation", "marker":operation, "turn":"ordinary-turn", "item":operation
                })
            )?;
        }
        journal.sync_all()?;
        drop(journal);

        assert!(!ticket.settle_independent("wrong-marker").await?);
        // The durable event can arrive even when the SDK reply was lost.
        assert!(ticket.settle_independent("earlier").await?);
        drop(ticket);
        let after_invocation = owner.snapshot()?;
        let _new_invocations = (0..32)
            .map(|index| ordering.begin(&binding, &format!("new-{index}")))
            .collect::<Result<Vec<_>, _>>()?;
        let mut during = pin!(during_invocation.ready());
        let mut after = pin!(after_invocation.ready());
        assert!(
            tokio::time::timeout(Duration::from_millis(150), during.as_mut())
                .await
                .is_err()
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(150), after.as_mut())
                .await
                .is_err()
        );
        assert!(ordering.input_report_pending(&binding).await?);
        let page = capture.pending_input_insertions(Some("execution"), 0, None)?;
        assert_eq!(page.entries.len(), 2);
        assert_eq!(page.entries[1].publication.operation_id, "earlier");
        capture.acknowledge_input_insertion(&page.entries[1])?;
        tokio::time::timeout(Duration::from_secs(3), during).await??;
        assert!(
            tokio::time::timeout(Duration::from_millis(150), after.as_mut())
                .await
                .is_err()
        );
        assert_eq!(page.entries[0].publication.operation_id, "later");
        capture.acknowledge_input_insertion(&page.entries[0])?;
        tokio::time::timeout(Duration::from_secs(3), after).await??;
        assert!(!ordering.input_report_pending(&binding).await?);
        drop(_new_invocations);
        let retired = owner.snapshot()?;
        owner.close();
        assert!(retired.ready().await.is_err());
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
