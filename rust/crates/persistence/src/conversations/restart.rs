//! A standalone installation can offer interrupted Work once on cold open.
//! The durable handoff boundary is the new launch's captured idle observation.
//! Another process cannot rediscover the previous running turn after this point.
use super::*;
use std::{
    collections::BTreeMap,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default)]
pub(crate) struct Restarts(OnceLock<BTreeMap<EntityId, Offer>>);

struct Offer {
    previous: Interrupted,
    operation: EntityId,
    claimed: AtomicBool,
    used: AtomicBool,
}

#[derive(diesel::QueryableByName)]
pub(super) struct Interrupted {
    #[diesel(sql_type = IdentitySql)]
    pub(super) agent_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    pub(super) conversation_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    pub(super) execution_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    pub(super) authentication_id: EntityId,
    #[diesel(sql_type = Text)]
    pub(super) source_snapshot: String,
    #[diesel(sql_type = Text)]
    pub(super) native_session_id: String,
    #[diesel(sql_type = Text)]
    pub(super) work_id: String,
    #[diesel(sql_type = Text)]
    pub(super) goal_key: String,
    #[diesel(sql_type = BigInt)]
    pub(super) last_input: i64,
}

// Retain identifiers only. A new input, a Stop or a changed goal invalidates
// the offer even if the next native launch uses the same thread.
const CANDIDATES: &str = "SELECT a.id AS agent_id,n.conversation_id,n.execution_id,d.authentication_id,
        n.source_snapshot,n.native_session_id,n.work_id,w.goal_key,
        (SELECT MAX(receipt_order) FROM conversation_messages WHERE conversation_id=n.conversation_id AND role='USER') AS last_input
 FROM standalone_installations i JOIN agents a ON a.computer_id=i.computer_id AND a.owner_user_id=i.user_id
 JOIN standalone_agent_workspaces p ON p.agent_id=a.id AND p.state='READY'
 JOIN agent_conversations ac ON ac.agent_id=a.id
 JOIN conversations c ON c.id=ac.conversation_id AND c.source_state='READY'
 JOIN conversation_native_state n ON n.conversation_id=c.id AND n.source_snapshot=c.source_snapshot AND n.native_session_id=c.native_session_id
 JOIN conversation_native_details d ON d.conversation_id=c.id AND d.authentication_id IS NOT NULL
 JOIN conversation_work_items w ON w.conversation_id=c.id AND w.reply_ready=TRUE
 JOIN conversation_goals g ON g.conversation_id=c.id AND g.goal_key=w.goal_key AND g.disposition='active'
 WHERE i.user_id=? AND n.foreground='RUNNING'
 AND EXISTS(SELECT 1 FROM conversation_messages m WHERE m.conversation_id=c.id AND m.role='USER')
 AND EXISTS(SELECT 1 FROM conversation_messages m WHERE m.conversation_id=c.id AND m.received_at>=?)
 AND NOT EXISTS(SELECT 1 FROM conversation_continuation_counts k WHERE k.conversation_id=c.id AND k.admissions>=?)
 AND NOT EXISTS(SELECT 1 FROM conversation_stops s WHERE s.conversation_id=c.id AND s.execution_id=n.execution_id AND s.work_id=n.work_id AND s.stop_state<>'REJECTED')
 AND NOT EXISTS(SELECT 1 FROM conversation_requests r WHERE r.conversation_id=c.id AND r.execution_id=n.execution_id AND r.is_open=TRUE)
 AND NOT EXISTS(SELECT 1 FROM conversation_inputs u WHERE u.conversation_id=c.id AND u.queue_state='PENDING' AND u.deleted_at IS NULL)
 AND NOT EXISTS(SELECT 1 FROM agent_task_dispatches t WHERE t.conversation_id=c.id AND t.execution_id=n.execution_id AND t.accepted_work=n.work_id AND t.ended_at IS NULL)";

impl Store {
    /// Call under the desktop installation lock, before accepting any new input.
    pub async fn interrupted_local_work(
        &self,
        owner: &crate::LocalOwner,
        now: i64,
    ) -> Result<Vec<String>, StoreError> {
        let user = self.local_owner_identity(owner)?;
        if self.restarts.0.get().is_some() {
            return Ok(Vec::new());
        }
        let mut connection = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        let rows = diesel::sql_query(CANDIDATES)
            .bind::<IdentitySql, _>(user)
            .bind::<BigInt, _>(now.saturating_sub(86_400_000))
            .bind::<BigInt, _>(continuation::AUTOMATIC_ADMISSION_LIMIT)
            .load::<Interrupted>(&mut *connection)
            .await?;
        let mut offers = BTreeMap::new();
        for previous in rows {
            offers.insert(
                previous.agent_id,
                Offer {
                    previous,
                    operation: EntityId::generate(now)?,
                    claimed: AtomicBool::new(false),
                    used: AtomicBool::new(false),
                },
            );
        }
        let agents = offers
            .keys()
            .map(|id| id.to_dto(EntityKind::Agent))
            .collect();
        Ok(if self.restarts.0.set(offers).is_ok() {
            agents
        } else {
            Vec::new()
        })
    }

    pub fn local_restart_operation(
        &self,
        owner: &crate::LocalOwner,
        agent: &str,
    ) -> Result<Option<String>, StoreError> {
        self.local_owner_identity(owner)?;
        let id = EntityId::from_dto(EntityKind::Agent, agent)?;
        Ok(self
            .restarts
            .0
            .get()
            .and_then(|offers| offers.get(&id))
            .filter(|offer| !offer.claimed.swap(true, Ordering::AcqRel))
            .map(|offer| offer.operation.to_dto(EntityKind::ConversationOperation)))
    }
}

impl Restarts {
    pub(super) fn take(&self, agent: EntityId, operation: EntityId) -> Option<&Interrupted> {
        let offer = self.0.get()?.get(&agent)?;
        (offer.operation == operation
            && AtomicBool::load(&offer.claimed, Ordering::Acquire)
            && !offer.used.swap(true, Ordering::AcqRel))
        .then_some(&offer.previous)
    }
}

pub(super) const CHARGE: &str = "INSERT INTO conversation_continuation_counts(conversation_id,admissions)
             SELECT n.conversation_id,1 FROM conversation_native_state n
             JOIN conversation_launch_captures l ON l.operation_id=? AND l.source_snapshot=n.source_snapshot
             JOIN conversation_work_items w ON w.conversation_id=n.conversation_id AND w.goal_key=? AND w.reply_ready=TRUE
             JOIN conversation_goals g ON g.conversation_id=w.conversation_id AND g.goal_key=w.goal_key AND g.disposition='active'
             WHERE n.conversation_id=? AND n.execution_id=? AND n.foreground='IDLE' AND n.ordinal>l.retained_ordinal
               AND n.source_snapshot=? AND n.native_session_id=?
               AND (SELECT MAX(receipt_order) FROM conversation_messages WHERE conversation_id=n.conversation_id AND role='USER')=?
               AND NOT EXISTS(SELECT 1 FROM conversation_inputs u WHERE u.conversation_id=n.conversation_id AND u.queue_state='PENDING' AND u.deleted_at IS NULL)
               AND NOT EXISTS(SELECT 1 FROM conversation_stops s WHERE s.conversation_id=n.conversation_id AND s.execution_id=? AND s.work_id=? AND s.stop_state<>'REJECTED')
               AND NOT EXISTS(SELECT 1 FROM conversation_requests r WHERE r.conversation_id=n.conversation_id AND r.execution_id=n.execution_id AND r.is_open=TRUE)
             ON CONFLICT(conversation_id) DO UPDATE SET admissions=conversation_continuation_counts.admissions+1
               WHERE conversation_continuation_counts.admissions<?";

// The ordinary model-start transaction already holds the conversation lock,
// checks the live Connector, selection and launch, and records the reservation.
macro_rules! admit_restart {
    ($store:expr,$cx:expr,$dialect:expr,$route:expr,$binding:expr,$conversation:expr,$launch:expr,$operation:expr,$draft:expr) => {{
        let Some(previous) = $route
            .local_agent_id
            .and_then(|agent| $store.restarts.take(agent, $operation))
        else {
            return Err(StoreError::InvalidTransition);
        };
        if previous.conversation_id != $conversation
            || previous.execution_id == $route._execution_id
            || previous.authentication_id != $binding.authentication_id
            || previous.source_snapshot != $draft.target.snapshot.as_str()
            || previous.native_session_id != $draft.target.native_session.as_str()
            || !$draft.capable
            || crate::conversations::goals::current_projection!($cx, $dialect, $conversation)
                .is_none()
        {
            return Err(StoreError::InvalidTransition);
        }
        let charged = diesel::sql_query($dialect.query(crate::conversations::restart::CHARGE))
            .bind::<IdentitySql, _>($launch)
            .bind::<Text, _>(&previous.goal_key)
            .bind::<IdentitySql, _>($conversation)
            .bind::<IdentitySql, _>($route._execution_id)
            .bind::<Text, _>(&previous.source_snapshot)
            .bind::<Text, _>(&previous.native_session_id)
            .bind::<BigInt, _>(previous.last_input)
            .bind::<IdentitySql, _>(previous.execution_id)
            .bind::<Text, _>(&previous.work_id)
            .bind::<BigInt, _>(crate::conversations::continuation::AUTOMATIC_ADMISSION_LIMIT)
            .execute($cx)
            .await?;
        if charged != 1 {
            return Err(StoreError::InvalidTransition);
        }
    }};
}
pub(super) use admit_restart;

#[cfg(test)]
mod tests;
