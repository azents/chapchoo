//! Scoped request identity and result recovery after an outgoing row is gone.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OwnerInputEpoch {
    #[default]
    Legacy,
    Independent,
}

pub struct ConversationAdmissionStatus {
    pub acceptance: Option<ConversationInputReference>,
    pub expires_at: Option<i64>,
    pub lineage_id: Option<String>,
    pub disposition: ConversationAttemptDisposition,
    pub results: Vec<ConversationResultReference>,
    pub result_after: Option<i64>,
    pub replacement: Option<ConversationInputReference>,
}

pub struct IndependentInputKey<'a> {
    pub agent_id: &'a str,
    pub conversation_id: Option<&'a str>,
    pub request_id: &'a str,
}

#[derive(Clone, PartialEq)]
pub struct IndependentInputParent {
    pub conversation_id: Option<String>,
    pub request_id: String,
    pub operation_id: Option<String>,
    pub target: ConversationTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationAttemptDisposition {
    Sending,
    Failed(ConversationAttemptFailure),
    Closed,
    Delivered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationAttemptFailure {
    MissingDeliveryEvidence,
    AuthorizationLost,
    PreparationFailed,
    TransportUnavailable,
    AttachmentUnavailable,
}
impl ConversationAttemptFailure {
    pub(super) fn read(value: Option<&str>) -> Result<Self, StoreError> {
        Ok(match value {
            None | Some("MISSING_DELIVERY_EVIDENCE") => Self::MissingDeliveryEvidence,
            Some("AUTHORIZATION_LOST") => Self::AuthorizationLost,
            Some("PREPARATION_FAILED") => Self::PreparationFailed,
            Some("TRANSPORT_UNAVAILABLE") => Self::TransportUnavailable,
            Some("ATTACHMENT_UNAVAILABLE") => Self::AttachmentUnavailable,
            Some(_) => return Err(StoreError::Integrity),
        })
    }
}

pub struct ConversationResultReference {
    pub message_id: String,
    pub receipt_order: i64,
}

macro_rules! redact {
    ($($name:ty),+) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "([REDACTED])"))
            }
        }
    )+};
}
redact!(
    ConversationAdmissionStatus,
    IndependentInputParent,
    IndependentInputKey<'_>,
    ConversationResultReference
);

#[derive(diesel::QueryableByName)]
pub(super) struct AdmissionRow {
    #[diesel(sql_type = IdentitySql)]
    pub(super) id: EntityId,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    pub(super) conversation_id: Option<EntityId>,
    #[diesel(sql_type = Text)]
    pub(super) request_id: String,
    #[diesel(sql_type = Nullable<Text>)]
    pub(super) target_snapshot: Option<String>,
    #[diesel(sql_type = Nullable<Binary>)]
    pub(super) fingerprint: Option<Vec<u8>>,
    #[diesel(sql_type = Nullable<BigInt>)]
    pub(super) accepted_at: Option<i64>,
    #[diesel(sql_type = Nullable<BigInt>)]
    expires_at: Option<i64>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    pub(super) lineage_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    pub(super) replaces_admission_id: Option<EntityId>,
}

impl AdmissionRow {
    pub(super) fn lineage(&self) -> Option<String> {
        self.lineage_id
            .map(|id| id.to_dto(EntityKind::ConversationOperation))
    }

    pub(super) fn reference(&self) -> Result<Option<ConversationInputReference>, StoreError> {
        let Some(accepted_at) = self.accepted_at else {
            return Ok(None);
        };
        Ok(Some(ConversationInputReference {
            id: self.id.to_dto(EntityKind::ConversationOperation),
            conversation_id: self
                .conversation_id
                .ok_or(StoreError::Integrity)?
                .to_dto(EntityKind::Conversation),
            request_id: self.request_id.clone(),
            target: match &self.target_snapshot {
                Some(snapshot) => ConversationTarget::Snapshot(
                    SnapshotId::parse(snapshot.clone()).map_err(|_| StoreError::Integrity)?,
                ),
                None => ConversationTarget::NotStarted,
            },
            accepted_at,
        }))
    }
}

pub(super) fn fingerprint(draft: &AcceptConversationInput, uploads: &[String]) -> [u8; 32] {
    let conversation = draft.conversation_id.as_deref().unwrap_or_default();
    let target = draft.target.snapshot().map_or("", SnapshotId::as_str);
    let mut fields = vec![
        conversation.as_bytes(),
        target.as_bytes(),
        draft.text.as_str().as_bytes(),
    ];
    fields.extend(uploads.iter().map(String::as_bytes));
    chapchoo_crypto::payload_fingerprint("chat-input-v2", &fields)
}

macro_rules! find_admission {
    ($connection:expr, $dialect:expr, $owner:expr, $agent:expr, $conversation:expr, $request:expr) => {{
        let expected: Option<EntityId> = $conversation;
        diesel::sql_query($dialect.query(
            "SELECT * FROM chat_input_admissions
             WHERE owner_user_id=? AND agent_id=? AND request_id=?
               AND ((? AND first_send=TRUE) OR conversation_id=?)",
        ))
        .bind::<IdentitySql, _>($owner)
        .bind::<IdentitySql, _>($agent)
        .bind::<Text, _>($request)
        .bind::<diesel::sql_types::Bool, _>(expected.is_none())
        .bind::<Nullable<IdentitySql>, _>(expected)
        .get_result::<$crate::conversations::input_admissions::AdmissionRow>($connection)
        .await
        .optional()?
    }};
}
pub(super) use find_admission;

// Only an exact failed legacy row can enter the versioned recovery namespace.
macro_rules! map_legacy_input {
    ($connection:expr, $dialect:expr, $owner:expr, $agent:expr, $conversation:expr,
     $operation:expr, $request:expr, $snapshot:expr) => {{
        let conversation = $conversation;
        let operation = $operation;
        super::inputs::require_unambiguous_request_key!(
            $connection,
            $dialect,
            conversation,
            $request
        );
        let prior = diesel::sql_query($dialect.query(
            "SELECT i.* FROM conversation_inputs i
             JOIN conversations c ON c.id=i.conversation_id
             WHERE c.agent_id=? AND i.conversation_id=? AND i.id=? AND i.request_id=?
               AND i.queue_state='ERROR'
               AND NOT EXISTS (SELECT 1 FROM conversation_input_delivery d
                   WHERE d.operation_id=i.id AND d.delivery_state IN ('INSERTED','STEERED'))",
        ))
        .bind::<IdentitySql, _>($agent)
        .bind::<IdentitySql, _>(conversation)
        .bind::<IdentitySql, _>(operation)
        .bind::<Text, _>($request)
        .get_result::<super::inputs::InputRow>($connection)
        .await?
        .receipt()?;
        if prior.target.snapshot().map(SnapshotId::as_str) != $snapshot {
            return Err(StoreError::Conflict);
        }
        let fingerprint =
            chapchoo_crypto::payload_fingerprint("chat-legacy-input-v1", &[prior.id.as_bytes()]);
        diesel::sql_query($dialect.query(
            "INSERT INTO chat_input_admissions(
                 id,agent_id,owner_user_id,conversation_id,request_id,first_send,
                 target_snapshot,fingerprint,accepted_at,expires_at,lineage_id
             ) VALUES(?,?,?,?,?,FALSE,?,?,?,?,?)",
        ))
        .bind::<IdentitySql, _>(operation)
        .bind::<IdentitySql, _>($agent)
        .bind::<IdentitySql, _>($owner)
        .bind::<IdentitySql, _>(conversation)
        .bind::<Text, _>($request)
        .bind::<Nullable<Text>, _>($snapshot)
        .bind::<Binary, _>(fingerprint.as_slice())
        .bind::<BigInt, _>(prior.accepted_at)
        .bind::<BigInt, _>(
            prior
                .accepted_at
                .saturating_add(super::input_queue::INPUT_LIFETIME_MS),
        )
        .bind::<IdentitySql, _>(operation)
        .execute($connection)
        .await?;
    }};
}
pub(super) use map_legacy_input;

macro_rules! is_independent_admission {
    ($connection:expr, $dialect:expr, $conversation:expr, $operation:expr) => {{
        diesel::sql_query($dialect.query(
            "SELECT EXISTS(SELECT 1 FROM chat_input_admissions
               WHERE conversation_id=? AND id=? AND accepted_at IS NOT NULL) AS ready",
        ))
        .bind::<IdentitySql, _>($conversation)
        .bind::<IdentitySql, _>($operation)
        .get_result::<$crate::conversations::authority::InputReadiness>($connection)
        .await?
        .ready
    }};
}
pub(super) use is_independent_admission;

macro_rules! insert_closed_admission {
    ($connection:expr, $dialect:expr, $id:expr, $owner:expr, $agent:expr, $conversation:expr, $request:expr, $target:expr) => {{
        let conversation: Option<EntityId> = $conversation;
        if let Some(conversation) = conversation {
            // A closed key fences both namespaces from delayed admission.
            let reserved = diesel::sql_query($dialect.query(
                "INSERT INTO conversation_input_request_keys(conversation_id,request_id)
                 VALUES(?,?) ON CONFLICT(conversation_id,request_id) DO NOTHING",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<Text, _>($request)
            .execute($connection)
            .await?;
            if reserved != 1 {
                return Err(StoreError::Conflict);
            }
        }
        diesel::sql_query($dialect.query(
            "INSERT INTO chat_input_admissions(
                id,agent_id,owner_user_id,conversation_id,request_id,first_send,target_snapshot
             ) VALUES(?,?,?,?,?,?,?)",
        ))
        .bind::<IdentitySql, _>($id)
        .bind::<IdentitySql, _>($agent)
        .bind::<IdentitySql, _>($owner)
        .bind::<Nullable<IdentitySql>, _>(conversation)
        .bind::<Text, _>($request)
        .bind::<diesel::sql_types::Bool, _>(conversation.is_none())
        .bind::<Nullable<Text>, _>($target)
        .execute($connection)
        .await?;
    }};
}
pub(super) use insert_closed_admission;

macro_rules! recheck_input_owner {
    ($store:expr, $connection:expr, $dialect:expr, $actor:expr, $owner:expr) => {{
        let now = crate::directory::database_now!($connection, $dialect);
        let user = crate::models::admit_owner!($store, $connection, $dialect, $actor, now);
        if EntityId::from_dto(EntityKind::User, &user)? != $owner {
            return Err(StoreError::Unauthenticated);
        }
        now
    }};
}
pub(super) use recheck_input_owner;

impl Store {
    /// Read a request by its original scoped key. The receipt cursor is
    /// independent of both the outgoing row and the current Chat target.
    pub async fn independent_input_status(
        &self,
        actor: crate::OwnerAdmission<'_>,
        key: &IndependentInputKey<'_>,
        after: Option<i64>,
        now: i64,
    ) -> Result<Option<ConversationAdmissionStatus>, StoreError> {
        let (agent, conversation) = key.parse()?;
        let after = after.unwrap_or(0);
        if after < 0 {
            return Err(StoreError::InvalidInput);
        }
        #[derive(diesel::QueryableByName)]
        struct Outgoing {
            #[diesel(sql_type = Text)]
            queue_state: String,
            #[diesel(sql_type = Nullable<Text>)]
            failure_cause: Option<String>,
        }
        #[derive(diesel::QueryableByName)]
        struct ResultRow {
            #[diesel(sql_type = IdentitySql)]
            id: EntityId,
            #[diesel(sql_type = BigInt)]
            receipt_order: i64,
        }
        operation!(self, |connection, dialect| {
            let (owner, _) = super::authority::product_owner_context!(
                self, connection, dialect, actor, agent, now
            );
            recheck_input_owner!(self, connection, dialect, actor, owner);
            let Some(row) = find_admission!(
                connection,
                dialect,
                owner,
                agent,
                conversation,
                key.request_id
            ) else {
                return Ok(None);
            };
            let outgoing = diesel::sql_query(
                dialect
                    .query("SELECT queue_state,failure_cause FROM conversation_inputs WHERE id=?"),
            )
            .bind::<IdentitySql, _>(row.id)
            .get_result::<Outgoing>(connection)
            .await
            .optional()?;
            let results = diesel::sql_query(dialect.query(
                "SELECT m.id,m.receipt_order FROM conversation_messages m
                 WHERE m.conversation_id=? AND m.source_input_id=? AND m.role='USER'
                   AND m.receipt_order>? ORDER BY m.receipt_order LIMIT 25",
            ))
            .bind::<Nullable<IdentitySql>, _>(row.conversation_id)
            .bind::<IdentitySql, _>(row.id)
            .bind::<BigInt, _>(after)
            .load::<ResultRow>(connection)
            .await?;
            let disposition = match outgoing.as_ref() {
                Some(row) if row.queue_state == "PENDING" => {
                    ConversationAttemptDisposition::Sending
                }
                Some(row) if row.queue_state == "ERROR" => ConversationAttemptDisposition::Failed(
                    ConversationAttemptFailure::read(row.failure_cause.as_deref())?,
                ),
                Some(_) => return Err(StoreError::Integrity),
                None if !results.is_empty() => ConversationAttemptDisposition::Delivered,
                None => {
                    let first = diesel::sql_query(dialect.query(
                        "SELECT id,receipt_order FROM conversation_messages
                         WHERE conversation_id=? AND source_input_id=? AND role='USER'
                         ORDER BY receipt_order LIMIT 1",
                    ))
                    .bind::<Nullable<IdentitySql>, _>(row.conversation_id)
                    .bind::<IdentitySql, _>(row.id)
                    .get_result::<ResultRow>(connection)
                    .await
                    .optional()?;
                    if first.is_some() {
                        ConversationAttemptDisposition::Delivered
                    } else {
                        ConversationAttemptDisposition::Closed
                    }
                }
            };
            let result_after = (results.len() > 24).then(|| results[23].receipt_order);
            let replacement = diesel::sql_query(dialect.query(
                "SELECT * FROM chat_input_admissions
                 WHERE replaces_admission_id=? AND agent_id=? AND owner_user_id=?",
            ))
            .bind::<IdentitySql, _>(row.id)
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(owner)
            .get_result::<AdmissionRow>(connection)
            .await
            .optional()?
            .map(|replacement| replacement.reference())
            .transpose()?
            .flatten();
            Ok(Some(ConversationAdmissionStatus {
                acceptance: row.reference()?,
                expires_at: row.expires_at,
                lineage_id: row.lineage(),
                disposition,
                results: results
                    .into_iter()
                    .take(24)
                    .map(|result| ConversationResultReference {
                        message_id: result.id.to_dto(EntityKind::ConversationMessage),
                        receipt_order: result.receipt_order,
                    })
                    .collect(),
                result_after,
                replacement,
            }))
        })
    }

    /// Close an unadmitted key or remove its exact failed outgoing operation.
    /// A kept admission continues to authorize recovery of independently stored results.
    pub async fn close_independent_input(
        &self,
        actor: crate::OwnerAdmission<'_>,
        key: &IndependentInputKey<'_>,
        expected_operation: Option<&str>,
        target: &ConversationTarget,
        now: i64,
    ) -> Result<(), StoreError> {
        let (agent, conversation) = key.parse()?;
        let expected_operation = expected_operation
            .map(|id| EntityId::from_dto(EntityKind::ConversationOperation, id))
            .transpose()?;
        if conversation.is_none() && *target != ConversationTarget::NotStarted {
            return Err(StoreError::InvalidInput);
        }
        let requested_snapshot = target.snapshot().map(SnapshotId::as_str);
        operation!(self, notify_after events, |connection, dialect| {
            let (owner, _) = super::authority::product_owner_context!(
                self, connection, dialect, actor, agent, now
            );
            let now = recheck_input_owner!(self, connection, dialect, actor, owner);
            let mut admission = find_admission!(
                connection, dialect, owner, agent, conversation, key.request_id
            );
            if admission.is_none()
                && let Some((conversation, operation)) = conversation.zip(expected_operation)
            {
                map_legacy_input!(
                    connection, dialect, owner, agent, conversation, operation,
                    key.request_id, requested_snapshot
                );
                admission = find_admission!(
                    connection, dialect, owner, agent, Some(conversation), key.request_id
                );
            }
            if let Some(admission) = admission {
                if expected_operation.is_some_and(|expected| {
                    admission.accepted_at.is_none() || expected != admission.id
                }) || admission.target_snapshot.as_deref() != requested_snapshot
                {
                    return Err(StoreError::Conflict);
                }
                let Some(conversation) = admission.conversation_id else {
                    return Ok(());
                };
                let row = conversation!(connection, dialect, conversation);
                if row.agent_id != agent {
                    return Err(StoreError::NotFound);
                }
                let changed = diesel::sql_query(dialect.query(
                    "DELETE FROM conversation_inputs
                     WHERE conversation_id=? AND id=? AND queue_state='ERROR'",
                ))
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>(admission.id)
                .execute(connection)
                .await?;
                if changed == 1 {
                    events.push(chapchoo_changes::Change::Conversation(
                        conversation.to_dto(EntityKind::Conversation)
                    ));
                }
                return Ok(());
            }
            if expected_operation.is_some() {
                return Err(StoreError::NotFound);
            }
            if let Some(conversation) = conversation {
                let row = conversation!(connection, dialect, conversation);
                if row.agent_id != agent {
                    return Err(StoreError::NotFound);
                }
            }
            insert_closed_admission!(
                connection, dialect, EntityId::generate(now)?, owner, agent, conversation,
                key.request_id, requested_snapshot
            );
            events.push(chapchoo_changes::Change::Agent(key.agent_id.to_owned()));
            Ok(())
        })
    }
}

impl IndependentInputKey<'_> {
    fn parse(&self) -> Result<(EntityId, Option<EntityId>), StoreError> {
        request_id(self.request_id)?;
        let agent = EntityId::from_dto(EntityKind::Agent, self.agent_id)?;
        let conversation = self
            .conversation_id
            .map(|id| EntityId::from_dto(EntityKind::Conversation, id))
            .transpose()?;
        Ok((agent, conversation))
    }
}

impl IndependentInputParent {
    pub(super) fn parse(&self) -> Result<(Option<EntityId>, Option<EntityId>), StoreError> {
        request_id(&self.request_id)?;
        if self.conversation_id.is_none() && self.target != ConversationTarget::NotStarted {
            return Err(StoreError::InvalidInput);
        }
        Ok((
            self.conversation_id
                .as_deref()
                .map(|id| EntityId::from_dto(EntityKind::Conversation, id))
                .transpose()?,
            self.operation_id
                .as_deref()
                .map(|id| EntityId::from_dto(EntityKind::ConversationOperation, id))
                .transpose()?,
        ))
    }
}
