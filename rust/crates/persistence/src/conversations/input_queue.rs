//! Consumer liveness and error state belong only to the current outgoing row.
use super::*;

pub(crate) const INPUT_LIFETIME_MS: i64 = 300_000;

// The caller holds the queue lock and has already fenced any new grant.
// A sealed preparation stays recoverable from the original evidence.
macro_rules! close_failed_input {
    ($cx:expr,$dialect:expr,$id:expr,$now:expr) => {{
        diesel::sql_query($dialect.query(
            "UPDATE conversation_input_preparation SET preparation_state='FAILED',failure_kind='BEFORE_NATIVE_LAUNCH'
             WHERE operation_id=? AND preparation_state='POSSIBLE'
               AND NOT EXISTS(SELECT 1 FROM project_instruction_evidence WHERE operation_id=?)
               AND NOT EXISTS(SELECT 1 FROM conversation_input_delivery WHERE operation_id=?)"
        )).bind::<IdentitySql,_>($id).bind::<IdentitySql,_>($id).bind::<IdentitySql,_>($id).execute($cx).await?;
        diesel::sql_query($dialect.query(
            "UPDATE conversation_inputs SET attachment_non_delivery_at=? WHERE id=? AND queue_state='ERROR'
               AND attachment_non_delivery_at IS NULL
               AND EXISTS(SELECT 1 FROM chat_attachments a WHERE a.input_id=conversation_inputs.id)
               AND NOT EXISTS(SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=conversation_inputs.id)"
        )).bind::<BigInt,_>($now).bind::<IdentitySql,_>($id).execute($cx).await?;
    }}
}
pub(super) use close_failed_input;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationInputQueueState {
    Absent,
    Pending,
    Error,
}
#[derive(diesel::QueryableByName)]
pub(super) struct QueueRow {
    #[diesel(sql_type=BigInt)]
    pub(super) accepted_at: i64,
    #[diesel(sql_type=Text)]
    pub(super) queue_state: String,
    #[diesel(sql_type=BigInt)]
    pub(super) consumer_expires_at: i64,
    #[diesel(sql_type=diesel::sql_types::Bool)]
    pub(super) readiness_waiting: bool,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    pub(super) consumer_claim_id: Option<EntityId>,
}
impl QueueRow {
    pub(super) fn deadline(&self) -> i64 {
        self.accepted_at.saturating_add(INPUT_LIFETIME_MS)
    }
    pub(super) fn state(&self) -> Result<ConversationInputQueueState, StoreError> {
        match self.queue_state.as_str() {
            "PENDING" => Ok(ConversationInputQueueState::Pending),
            "ERROR" => Ok(ConversationInputQueueState::Error),
            _ => Err(StoreError::Integrity),
        }
    }
}
fn queue_ids(conversation: &str, input: &str) -> Result<(EntityId, EntityId), StoreError> {
    Ok((
        EntityId::from_dto(EntityKind::Conversation, conversation)?,
        EntityId::from_dto(EntityKind::ConversationOperation, input)?,
    ))
}
macro_rules! require_consumer {
    ($connection:expr,$dialect:expr,$input:expr,$claim:expr) => {{
        let claim = EntityId::from_dto(EntityKind::ConversationOperation, $claim)?;
        let query = match $dialect {
            Dialect::Postgres => "SELECT accepted_at,queue_state,consumer_expires_at,readiness_waiting,consumer_claim_id FROM conversation_inputs WHERE id=? FOR UPDATE",
            Dialect::Sqlite => "SELECT accepted_at,queue_state,consumer_expires_at,readiness_waiting,consumer_claim_id FROM conversation_inputs WHERE id=?",
        };
        let row = diesel::sql_query($dialect.query(query))
            .bind::<IdentitySql, _>($input)
            .get_result::<$crate::conversations::input_queue::QueueRow>($connection).await?;
        let now = crate::directory::database_now!($connection, $dialect);
        if row.state()? != $crate::conversations::input_queue::ConversationInputQueueState::Pending
            || row.consumer_expires_at <= now || row.deadline() <= now
            || row.readiness_waiting
            || row.consumer_claim_id != Some(claim)
        {
            return Err(StoreError::InvalidTransition);
        }
        #[derive(diesel::QueryableByName)]
        struct SessionCount { #[diesel(sql_type=BigInt)] n: i64 }
        let session = diesel::sql_query($dialect.query("SELECT CAST(count(*) AS BIGINT) AS n FROM conversation_inputs i JOIN auth_sessions s ON s.id=i.submitting_session_id WHERE i.id=? AND s.revoked_at IS NULL AND s.expires_at>?"))
            .bind::<IdentitySql,_>($input).bind::<BigInt,_>(now).get_result::<SessionCount>($connection).await?;
        if session.n != 1 {
            diesel::sql_query($dialect.query($crate::conversations::waiting::LOCAL_QUEUE_OWNER))
                .bind::<IdentitySql,_>($input)
                .get_result::<$crate::models::UserId>($connection)
                .await.optional()?.ok_or(StoreError::Unauthenticated)?;
        }
    }};
}
pub(super) use require_consumer;
impl Store {
    /// Queue failure does not prove non-delivery or grant Retry authority.
    pub async fn conversation_input_failed_for_owner(
        &self,
        conversation: &str,
        input: &str,
    ) -> Result<bool, StoreError> {
        let (conversation, input) = queue_ids(conversation, input)?;
        operation!(self, |connection, dialect| {
            #[derive(diesel::QueryableByName)]
            struct Failure {
                #[diesel(sql_type = diesel::sql_types::Bool)]
                failed: bool,
            }
            let result = diesel::sql_query(dialect.query(
                "SELECT EXISTS(
                    SELECT 1 FROM conversation_inputs i
                    WHERE i.conversation_id=? AND i.id=? AND i.queue_state='ERROR'
                     AND (i.accepted_at<=? OR NOT EXISTS(
                        SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=i.id
                        AND i.mac_execution_id IS NOT NULL AND d.attachment_pickup_key IS NULL
                        AND d.delivery_state IN ('POSSIBLE','INSERTED','STEERED')
                    ))
                ) AS failed",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(input)
            .bind::<BigInt, _>(
                crate::directory::database_now!(connection, dialect)
                    .saturating_sub(INPUT_LIFETIME_MS),
            )
            .get_result::<Failure>(connection)
            .await?;
            Ok(result.failed)
        })
    }

    /// Internal accepted-consumer observation, not public reader authority.
    pub async fn conversation_input_queue_state(
        &self,
        conversation: &str,
        input: &str,
    ) -> Result<ConversationInputQueueState, StoreError> {
        let (conversation, input) = queue_ids(conversation, input)?;
        operation!(self, |connection, dialect| {
            let row = diesel::sql_query(dialect.query(
                "SELECT accepted_at,queue_state,consumer_expires_at,readiness_waiting,consumer_claim_id FROM conversation_inputs WHERE conversation_id=? AND id=?",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(input)
            .get_result::<QueueRow>(connection).await.optional()?;
            row.map_or(Ok(ConversationInputQueueState::Absent), |row| row.state())
        })
    }
    /// An attempt error is not a claim that native execution rolled back.
    /// Exact old IDs cannot modify a replacement or recreate a consumed row.
    pub async fn fail_conversation_input(
        &self,
        conversation: &str,
        input: &str,
    ) -> Result<(), StoreError> {
        let (conversation, input) = queue_ids(conversation, input)?;
        operation!(self, notify Conversation(conversation.to_dto(EntityKind::Conversation)), |connection, dialect| {
            diesel::sql_query(dialect.query(
                "UPDATE conversation_inputs SET queue_state='ERROR' WHERE conversation_id=? AND id=? AND queue_state='PENDING'",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(input)
            .execute(connection).await?;
            Ok(())
        })
    }
    /// Existing recovery never renews. Lock before reading DB time so a lock
    /// wait cannot revive a lease that expired while the caller was waiting.
    pub async fn renew_conversation_input_consumer(
        &self,
        conversation: &str,
        input: &str,
        claim: &str,
        policy: crate::DirectoryPolicy,
    ) -> Result<ConversationInputQueueState, StoreError> {
        let (conversation, input) = queue_ids(conversation, input)?;
        let claim = EntityId::from_dto(EntityKind::ConversationOperation, claim)?;
        operation!(self, |connection, dialect| {
            let query = match dialect {
                Dialect::Postgres => {
                    "SELECT accepted_at,queue_state,consumer_expires_at,readiness_waiting,consumer_claim_id FROM conversation_inputs WHERE conversation_id=? AND id=? FOR UPDATE"
                }
                Dialect::Sqlite => {
                    "SELECT accepted_at,queue_state,consumer_expires_at,readiness_waiting,consumer_claim_id FROM conversation_inputs WHERE conversation_id=? AND id=?"
                }
            };
            let row = diesel::sql_query(dialect.query(query))
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>(input)
                .get_result::<QueueRow>(connection)
                .await
                .optional()?;
            let Some(row) = row else {
                return Ok(ConversationInputQueueState::Absent);
            };
            if row.consumer_claim_id != Some(claim) || row.readiness_waiting {
                return Ok(ConversationInputQueueState::Absent);
            }
            if row.state()? != ConversationInputQueueState::Pending {
                return row.state();
            }
            let now = crate::directory::database_now!(connection, dialect);
            if row.consumer_expires_at <= now || row.deadline() <= now {
                return Ok(ConversationInputQueueState::Absent);
            }
            let expires = policy.expiry(now, true)?.min(row.deadline());
            diesel::sql_query(
                dialect.query("UPDATE conversation_inputs SET consumer_expires_at=? WHERE id=?"),
            )
            .bind::<BigInt, _>(expires)
            .bind::<IdentitySql, _>(input)
            .execute(connection)
            .await?;
            Ok(ConversationInputQueueState::Pending)
        })
    }
    /// Independent of browser requests; expiry never replays an input, cancels
    /// a native task or creates deleted-item history.
    /// The caller advances the directory watermark only on successful commit.
    pub async fn sweep_expirations(&self, since: i64) -> Result<i64, StoreError> {
        let input_expirations = operation!(self, notify_after events, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            // A crashed owner cannot publish withdrawal. Match the database
            // clock used by Computer projections, even after Watch recovers.
            #[derive(diesel::QueryableByName)]
            struct DirectoryExpiry {
                #[diesel(sql_type=diesel::sql_types::Bool)]
                expired: bool,
            }
            let expiry = diesel::sql_query(dialect.query(
                "SELECT EXISTS (
                    SELECT 1 FROM (
                        SELECT expires_at AS deadline FROM provider_connections
                        UNION ALL SELECT expires_at FROM connector_connections
                        UNION ALL SELECT expires_at FROM control_instances
                        UNION ALL SELECT expires_at FROM provider_keys
                        UNION ALL SELECT previous_valid_until FROM provider_keys
                    ) deadlines WHERE deadline>? AND deadline<=?
                ) AS expired",
            )).bind::<BigInt,_>(since).bind::<BigInt,_>(now)
                .get_result::<DirectoryExpiry>(connection).await?;
            if expiry.expired {
                events.push(chapchoo_changes::Change::Catalog);
            }
            #[derive(diesel::QueryableByName)]
            struct Expired {
                #[diesel(sql_type=IdentitySql)]
                id: EntityId,
            }
            // Keep the last sequence as a fence against stale samples.
            let inactive = diesel::sql_query(dialect.query(
                "UPDATE conversation_chat_activity SET activity=NULL,integration_id=NULL WHERE activity IS NOT NULL AND expires_at<=? RETURNING conversation_id AS id",
            )).bind::<BigInt,_>(now).load::<Expired>(connection).await?;
            for row in inactive {
                events.push(chapchoo_changes::Change::Conversation(row.id.to_dto(EntityKind::Conversation)));
            }
            let query = match dialect {
                Dialect::Postgres => {
                    "SELECT id FROM conversation_inputs WHERE queue_state='PENDING' AND ((readiness_waiting=FALSE AND consumer_expires_at<=?) OR accepted_at<=?) ORDER BY accepted_at,id LIMIT 32 FOR UPDATE SKIP LOCKED"
                }
                Dialect::Sqlite => {
                    "SELECT id FROM conversation_inputs WHERE queue_state='PENDING' AND ((readiness_waiting=FALSE AND consumer_expires_at<=?) OR accepted_at<=?) ORDER BY accepted_at,id LIMIT 32"
                }
            };
            let expired = diesel::sql_query(dialect.query(query))
                .bind::<BigInt, _>(now)
                .bind::<BigInt,_>(now.saturating_sub(INPUT_LIFETIME_MS))
                .load::<Expired>(connection)
                .await?;
            // Re-read facts in a new statement after ownership locks; a native
            // grant committed during a lock wait must never look pre-attempt.
            for row in expired {
                let now = crate::directory::database_now!(connection, dialect);
                if let Some(expired) = diesel::sql_query(dialect.query(
                    "UPDATE conversation_inputs SET queue_state='ERROR',readiness_waiting=FALSE,wake_predecessor=NULL,
                       failure_cause=COALESCE(failure_cause,'MISSING_DELIVERY_EVIDENCE'),
                       consumer_claim_id=CASE WHEN EXISTS(SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=conversation_inputs.id AND d.delivery_state='POSSIBLE') THEN consumer_claim_id ELSE NULL END,consumer_expires_at=0
                     WHERE id=? AND queue_state='PENDING' AND accepted_at<=? RETURNING conversation_id AS id"
                )).bind::<IdentitySql,_>(row.id).bind::<BigInt,_>(now.saturating_sub(INPUT_LIFETIME_MS))
                   .get_result::<Expired>(connection).await.optional()? {
                    close_failed_input!(connection,dialect,row.id,now);
                    events.push(chapchoo_changes::Change::Conversation(expired.id.to_dto(EntityKind::Conversation)));
                    continue;
                }
                if let Some(expired) = diesel::sql_query(dialect.query(
                "UPDATE conversation_inputs SET
                    readiness_waiting=CASE
                      WHEN (submitting_session_id IS NOT NULL OR submitting_local_user_id IS NOT NULL)
                       AND NOT EXISTS(SELECT 1 FROM conversation_input_preparation p WHERE p.operation_id=conversation_inputs.id)
                       AND NOT EXISTS(SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=conversation_inputs.id)
                      THEN TRUE ELSE FALSE END,
                    queue_state=CASE
                      WHEN (submitting_session_id IS NULL AND submitting_local_user_id IS NULL)
                       OR EXISTS(SELECT 1 FROM conversation_input_preparation p WHERE p.operation_id=conversation_inputs.id)
                       OR EXISTS(SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=conversation_inputs.id)
                      THEN 'ERROR' ELSE 'PENDING' END,
                    consumer_claim_id=CASE WHEN EXISTS(SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=conversation_inputs.id AND d.delivery_state='POSSIBLE') THEN consumer_claim_id ELSE NULL END,consumer_expires_at=0
                 WHERE id=? AND queue_state='PENDING' AND readiness_waiting=FALSE AND consumer_expires_at<=? RETURNING conversation_id AS id",
            )).bind::<IdentitySql,_>(row.id).bind::<BigInt, _>(now).get_result::<Expired>(connection).await.optional()? {
                    close_failed_input!(connection,dialect,row.id,now);
                    events.push(chapchoo_changes::Change::Conversation(expired.id.to_dto(EntityKind::Conversation)));
                }
            }
            Ok(now)
        });
        let startup_expirations = self.sweep_startup_expirations().await;
        let retired_publications = self.retire_drained_input_publications().await;
        let watermark = input_expirations?;
        startup_expirations?;
        retired_publications?;
        Ok(watermark)
    }
}
