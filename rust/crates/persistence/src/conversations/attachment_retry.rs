//! Private retry eligibility and exact retirement of expired pending bytes.
use super::{attachment_pickup::pending_manifest, *};
use crate::directory::database_now;
use diesel::QueryableByName;

const RETENTION_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// A read-only snapshot for the configured adapter. It grants no authority
/// to enqueue work and does not attest that any bytes still exist.
pub struct AttachmentRetryPlan {
    request: RetryConversationInput,
    expires_at: i64,
    members: Vec<PendingAttachment>,
}

#[derive(Debug)]
pub enum AttachmentRetryDisposition {
    Existing(ConversationInputReceipt),
    Verify(AttachmentRetryPlan),
    /// The text retry operation must independently qualify the input.
    Text,
}

impl fmt::Debug for AttachmentRetryPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttachmentRetryPlan([REDACTED])")
    }
}

impl AttachmentRetryPlan {
    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }

    pub fn members(&self) -> &[PendingAttachment] {
        &self.members
    }
}

#[derive(diesel::QueryableByName)]
struct Failure {
    #[diesel(sql_type=BigInt)]
    retained_since: i64,
}

#[derive(diesel::QueryableByName)]
struct InputId {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
}

#[derive(diesel::QueryableByName)]
struct RetainedRetry {
    #[diesel(embed)]
    input: super::inputs::InputRow,
    #[diesel(sql_type=IdentitySql)]
    retry_of_input: EntityId,
    #[diesel(sql_type=Text)]
    retry_of_request: String,
}

struct RetryIds {
    agent: EntityId,
    conversation: EntityId,
    original: EntityId,
}

impl RetryIds {
    fn parse(draft: &RetryConversationInput) -> Result<Self, StoreError> {
        request_id(&draft.request_id)?;
        request_id(&draft.original_request_id)?;
        if draft.request_id == draft.original_request_id {
            return Err(StoreError::InvalidInput);
        }
        Ok(Self {
            agent: EntityId::from_dto(EntityKind::Agent, &draft.agent_id)?,
            conversation: EntityId::from_dto(EntityKind::Conversation, &draft.conversation_id)?,
            original: EntityId::from_dto(
                EntityKind::ConversationOperation,
                &draft.original_input_id,
            )?,
        })
    }
}

macro_rules! recover_retry {
    ($connection:ident, $dialect:ident, $draft:expr, $ids:expr) => {{
        let RetryIds { conversation, original, .. } = $ids;
        let draft = $draft;
        if super::input_admissions::is_independent_admission!($connection, $dialect, conversation, original) {
            return Err(StoreError::Conflict);
        }
        super::inputs::require_unambiguous_request_key!(
            $connection, $dialect, conversation, &draft.request_id
        );
        let retry = diesel::sql_query($dialect.query(
            "SELECT id,conversation_id,request_id,target_snapshot,submitted_text,accepted_at,
                    replaces_input_id AS retry_of_input,attachment_retry_of_request AS retry_of_request
             FROM conversation_inputs
             WHERE conversation_id=? AND request_id=? AND attachment_retry_of_request IS NOT NULL
             UNION ALL
             SELECT m.source_input_id,m.conversation_id,m.source_input_request_id,r.target_snapshot,
                    m.body,m.original_accepted_at,r.retry_of_input,r.retry_of_request
             FROM chat_attachment_input_receipts r JOIN conversation_messages m ON m.id=r.message_id
             WHERE m.conversation_id=? AND m.source_input_request_id=? AND r.retry_of_request IS NOT NULL",
        ))
        .bind::<IdentitySql, _>(conversation)
        .bind::<Text, _>(&draft.request_id)
        .bind::<IdentitySql, _>(conversation)
        .bind::<Text, _>(&draft.request_id)
        .load::<RetainedRetry>($connection)
        .await?;
        match retry.len() {
            0 => None,
            1 => {
                let retry = retry.into_iter().next().ok_or(StoreError::Integrity)?;
                let receipt = retry.input.receipt()?;
                if retry.retry_of_input != original
                    || retry.retry_of_request != draft.original_request_id
                    || receipt.target != draft.target
                {
                    return Err(StoreError::Conflict);
                }
                Some(receipt)
            }
            _ => return Err(StoreError::Integrity),
        }
    }};
}

macro_rules! lock_owner {
    ($store:expr, $connection:ident, $dialect:ident, $actor:expr, $agent:expr, $conversation:expr) => {{
        let now = database_now!($connection, $dialect);
        let owner = super::authority::product_owned_agent!(
            $store,
            $connection,
            $dialect,
            $actor,
            $agent,
            now
        );
        let row = conversation!($connection, $dialect, $conversation);
        if row.agent_id != $agent {
            return Err(StoreError::NotFound);
        }
        let now = database_now!($connection, $dialect);
        let _ = crate::models::admit_owner!($store, $connection, $dialect, $actor, now);
        (owner, row)
    }};
}

macro_rules! lock_retry {
    ($store:expr, $connection:ident, $dialect:ident, $actor:expr, $draft:expr, $ids:expr, $owner:ident, $row:ident) => {{
        let connection = &mut *$connection;
        let dialect = $dialect;
        let actor = $actor;
        let draft = $draft;
        let RetryIds {
            agent,
            conversation,
            original,
        } = $ids;
        if $owner.desired_state == "DELETING" {
            return Err(StoreError::InvalidTransition);
        }
        input_reads::matches(
            &$row,
            &ConversationInputScope {
                agent_id: &draft.agent_id,
                conversation_id: &draft.conversation_id,
                target: &draft.target,
            },
            agent,
        )?;
        // Only an explicit owner retry may replace a failed pickup.
        // Preserve the original evidence until the replacement commits.
        const FAILED: &str =
            "SELECT COALESCE(attachment_non_delivery_at,accepted_at) AS retained_since
                FROM conversation_inputs WHERE conversation_id=? AND id=? AND request_id=?
                AND queue_state='ERROR' AND (attachment_non_delivery_at IS NOT NULL OR EXISTS (
                    SELECT 1 FROM conversation_input_delivery d
                    WHERE d.operation_id=conversation_inputs.id AND d.delivery_state='POSSIBLE'
                ))";
        let sql = match dialect {
            Dialect::Postgres => format!("{FAILED} FOR UPDATE"),
            Dialect::Sqlite => FAILED.to_owned(),
        };
        let failure = diesel::sql_query(dialect.query(&sql))
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(original)
            .bind::<Text, _>(&draft.original_request_id)
            .get_result::<Failure>(connection)
            .await
            .optional()?
            .ok_or(StoreError::InvalidTransition)?;
        let now = database_now!(connection, dialect);
        let _ = crate::models::admit_owner!($store, connection, dialect, actor, now);
        let expires_at = failure.retained_since.saturating_add(RETENTION_MS);
        if now < failure.retained_since || now >= expires_at {
            return Err(StoreError::InvalidTransition);
        }
        let members = pending_manifest!(connection, dialect, conversation, original);
        if members.is_empty() {
            return Err(StoreError::InvalidTransition);
        }
        (now, expires_at, members)
    }};
}

impl Store {
    /// A concurrent exact commit is observed under the same owner lock, before
    /// any attempt to read or measure the old input's attachments.
    pub async fn attachment_retry_disposition<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        draft: &RetryConversationInput,
    ) -> Result<AttachmentRetryDisposition, StoreError> {
        let ids = RetryIds::parse(draft)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let (owner, row) = lock_owner!(
                self,
                connection,
                dialect,
                actor,
                ids.agent,
                ids.conversation
            );
            if let Some(receipt) = recover_retry!(connection, dialect, draft, ids) {
                return Ok(AttachmentRetryDisposition::Existing(receipt));
            }
            if super::attachments::input_uploads!(connection, dialect, ids.original).is_empty() {
                return Ok(AttachmentRetryDisposition::Text);
            }
            let (_, expires_at, members) =
                lock_retry!(self, connection, dialect, actor, draft, ids, owner, row);
            Ok(AttachmentRetryDisposition::Verify(AttachmentRetryPlan {
                request: draft.clone(),
                expires_at,
                members,
            }))
        })
    }

    /// Recover exact accepted Retry without pending bytes or a live Computer.
    /// Both possible receipt representations are read in one database snapshot.
    pub async fn recover_attachment_retry<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        draft: &RetryConversationInput,
    ) -> Result<Option<ConversationInputReceipt>, StoreError> {
        let ids = RetryIds::parse(draft)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let _ = lock_owner!(
                self,
                connection,
                dialect,
                actor,
                ids.agent,
                ids.conversation
            );
            Ok(recover_retry!(connection, dialect, draft, ids))
        })
    }

    /// Qualify the private owner and lock the input before reading its ordered
    /// representations. Acceptance repeats these checks after byte I/O.
    pub async fn plan_attachment_retry(
        &self,
        actor: &SecretDigest,
        draft: &RetryConversationInput,
    ) -> Result<AttachmentRetryPlan, StoreError> {
        let ids = RetryIds::parse(draft)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let (owner, row) = lock_owner!(
                self,
                connection,
                dialect,
                actor,
                ids.agent,
                ids.conversation
            );
            let (_, expires_at, members) =
                lock_retry!(self, connection, dialect, actor, draft, ids, owner, row);
            Ok(AttachmentRetryPlan {
                request: draft.clone(),
                expires_at,
                members,
            })
        })
    }

    /// Commit the exact plan and independent whole-set observation. This does
    /// not apply today's upload limits or create an unbound ownership interval.
    pub async fn commit_attachment_retry<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        plan: &AttachmentRetryPlan,
        measured: &[StagedAttachment],
    ) -> Result<ConversationInputAdmission, StoreError> {
        self.commit_configured_attachment_retry(actor, plan, measured, None)
            .await
    }

    /// An exact prior receipt remains recoverable; a new Hosted Retry must
    /// still qualify at commit after the whole-set observation.
    pub async fn commit_live_hosted_attachment_retry(
        &self,
        actor: &SecretDigest,
        plan: &AttachmentRetryPlan,
        measured: &[StagedAttachment],
        overrides: &crate::BlobOverrides,
    ) -> Result<ConversationInputAdmission, StoreError> {
        self.commit_configured_attachment_retry(actor, plan, measured, Some(overrides))
            .await
    }

    async fn commit_configured_attachment_retry<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        plan: &AttachmentRetryPlan,
        measured: &[StagedAttachment],
        overrides: Option<&crate::BlobOverrides>,
    ) -> Result<ConversationInputAdmission, StoreError> {
        let draft = &plan.request;
        let ids = RetryIds::parse(draft)?;
        let RetryIds {
            conversation,
            original,
            ..
        } = ids;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let (owner, row) =
                lock_owner!(self, connection, dialect, actor, ids.agent, conversation);
            if let Some(receipt) = recover_retry!(connection, dialect, draft, ids) {
                return Ok(ConversationInputAdmission::Existing(receipt));
            }
            let (now, expires_at, members) =
                lock_retry!(self, connection, dialect, actor, draft, ids, owner, row);
            if expires_at != plan.expires_at
                || members != plan.members
                || !super::attachment_pickup::matches_manifest(&members, measured)
            {
                return Err(StoreError::Conflict);
            }
            let old = diesel::sql_query(
                dialect.query("SELECT * FROM conversation_inputs WHERE conversation_id=? AND id=?"),
            )
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(original)
            .get_result::<super::inputs::InputRow>(connection)
            .await?
            .receipt()?;
            if old.target.snapshot().is_some() && old.target != draft.target {
                return Err(StoreError::Conflict);
            }
            if let Some(overrides) = overrides {
                if !super::attachment_original::hosted_target!(
                    connection,
                    dialect,
                    owner.computer_id,
                    ids.agent
                ) {
                    return Err(StoreError::InvalidTransition);
                }
                crate::blob_settings::require_blob_admission!(
                    connection,
                    dialect,
                    &self.cipher,
                    overrides,
                    None
                );
            }
            let actor = match actor {
                crate::OwnerAdmission::Session(digest) => {
                    super::waiting::QueueSubmission::Session(digest)
                }
                crate::OwnerAdmission::Local(local) => {
                    super::waiting::QueueSubmission::Local(self.local_owner_identity(local)?)
                }
            };
            let id = EntityId::generate(now)?;
            super::waiting::insert_waiting_input!(
                connection,
                dialect,
                id,
                conversation,
                actor,
                owner.computer_id,
                ids.agent,
                &draft.request_id,
                draft.target.snapshot().map(SnapshotId::as_str),
                old.text.as_str(),
                now,
                Some(original)
            );
            diesel::sql_query(
                dialect.query(
                    "UPDATE conversation_inputs SET attachment_retry_of_request=? WHERE id=?",
                ),
            )
            .bind::<Text, _>(&draft.original_request_id)
            .bind::<IdentitySql, _>(id)
            .execute(connection)
            .await?;
            let rebound = diesel::sql_query(dialect.query(
                "UPDATE chat_attachments SET input_id=? WHERE conversation_id=? AND input_id=?",
            ))
            .bind::<IdentitySql, _>(id)
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(original)
            .execute(connection)
            .await?;
            if rebound != members.len() {
                return Err(StoreError::Integrity);
            }
            let deleted = diesel::sql_query(
                dialect.query("DELETE FROM conversation_inputs WHERE conversation_id=? AND id=?"),
            )
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(original)
            .execute(connection)
            .await?;
            if deleted != 1 {
                return Err(StoreError::Integrity);
            }
            super::work::accept_reply_work!(connection, dialect, conversation, id, now);
            Ok(ConversationInputAdmission::Accepted(
                ConversationInputReceipt {
                    id: id.to_dto(EntityKind::ConversationOperation),
                    conversation_id: draft.conversation_id.clone(),
                    request_id: draft.request_id.clone(),
                    target: draft.target.clone(),
                    text: old.text,
                    accepted_at: now,
                    lineage_id: None,
                },
            ))
        })
    }

    /// Bounded retirement of expired pending bytes only. Keep the failed item,
    /// ordered attachments, and independently owned previews.
    pub async fn expire_failed_attachment_bytes(&self, limit: i64) -> Result<usize, StoreError> {
        if !(1..=1000).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let cutoff = database_now!(connection, dialect).saturating_sub(RETENTION_MS);
            const CANDIDATES: &str = "SELECT i.id FROM conversation_inputs i
                WHERE i.queue_state='ERROR' AND i.attachment_non_delivery_at<=?
                AND NOT EXISTS(SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=i.id)
                AND EXISTS(SELECT 1 FROM chat_attachments a JOIN chat_attachment_objects o
                    ON o.attachment_id=a.id AND o.namespace='PENDING' WHERE a.input_id=i.id)
                ORDER BY i.attachment_non_delivery_at,i.id LIMIT ?";
            let sql = match dialect {
                Dialect::Postgres => format!("{CANDIDATES} FOR UPDATE OF i SKIP LOCKED"),
                Dialect::Sqlite => CANDIDATES.to_owned(),
            };
            let candidates = diesel::sql_query(dialect.query(&sql))
                .bind::<BigInt, _>(cutoff)
                .bind::<BigInt, _>(limit)
                .load::<InputId>(connection)
                .await?;
            let mut retired = 0_usize;
            for input in candidates {
                // Requalify the locked owner under a fresh database snapshot.
                // The shared delete trigger persists each exact key.
                retired += diesel::sql_query(dialect.query(
                    "DELETE FROM chat_attachment_objects WHERE namespace='PENDING' AND attachment_id IN (
                        SELECT a.id FROM chat_attachments a JOIN conversation_inputs i ON i.id=a.input_id
                        WHERE i.id=? AND i.queue_state='ERROR' AND i.attachment_non_delivery_at<=?
                        AND NOT EXISTS(SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=i.id))",
                ))
                .bind::<IdentitySql, _>(input.id)
                .bind::<BigInt, _>(cutoff)
                .execute(connection)
                .await?;
            }
            Ok(retired)
        })
    }
}
