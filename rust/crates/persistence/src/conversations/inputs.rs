use super::*;

macro_rules! completed_local_input {
    ($connection:expr, $dialect:expr, $conversation:expr, $request:expr) => {{
        #[derive(diesel::QueryableByName)]
        struct Completed {
            #[diesel(sql_type = diesel::sql_types::Bool)]
            present: bool,
        }
        diesel::sql_query($dialect.query(
            "SELECT EXISTS (SELECT 1 FROM conversation_messages
                 WHERE conversation_id=? AND source_input_request_id=? AND role='USER') AS present",
        ))
        .bind::<IdentitySql, _>($conversation)
        .bind::<Text, _>($request)
        .get_result::<Completed>($connection)
        .await?
        .present
    }};
}
pub(super) use completed_local_input;

/// A delivered text input's immutable message owns its request ID. Recover
/// the result with a scoped read rather than admitting the operation again.
macro_rules! fence_completed_local_input {
    ($connection:expr, $dialect:expr, $actor:expr, $conversation:expr, $request:expr) => {
        if matches!($actor, crate::OwnerAdmission::Local(_))
            && $crate::conversations::inputs::completed_local_input!(
                $connection,
                $dialect,
                $conversation,
                $request
            )
        {
            return Err(StoreError::Conflict);
        }
    };
}
pub(super) use fence_completed_local_input;

macro_rules! require_unambiguous_request_key {
    ($connection:expr, $dialect:expr, $conversation:expr, $request:expr) => {{
        #[derive(diesel::QueryableByName)]
        struct Ambiguous {
            #[diesel(sql_type = diesel::sql_types::Bool)]
            present: bool,
        }
        let ambiguous = diesel::sql_query($dialect.query(
            "SELECT EXISTS (SELECT 1 FROM conversation_input_request_keys
             WHERE conversation_id=? AND request_id=? AND operation_id IS NULL) AS present",
        ))
        .bind::<IdentitySql, _>($conversation)
        .bind::<Text, _>($request)
        .get_result::<Ambiguous>($connection)
        .await?;
        if ambiguous.present {
            return Err(StoreError::Conflict);
        }
    }};
}
pub(super) use require_unambiguous_request_key;

#[derive(Clone)]
pub struct AcceptConversationInput {
    pub agent_id: String,
    pub conversation_id: Option<String>,
    pub request_id: String,
    pub target: ConversationTarget,
    pub text: ConversationText,
}
#[derive(Clone)]
pub struct ConversationInputReceipt {
    pub id: String,
    pub conversation_id: String,
    pub request_id: String,
    pub target: ConversationTarget,
    pub text: ConversationText,
    pub accepted_at: i64,
}
impl ConversationInputReceipt {
    pub fn expires_at(&self) -> i64 {
        self.accepted_at
            .saturating_add(super::input_queue::INPUT_LIFETIME_MS)
    }
}
/// Bounded acceptance metadata; status reads never load the submitted text.
pub struct ConversationInputReference {
    pub id: String,
    pub conversation_id: String,
    pub request_id: String,
    pub target: ConversationTarget,
    pub accepted_at: i64,
}
impl fmt::Debug for ConversationInputReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConversationInputReference([REDACTED])")
    }
}
#[derive(diesel::QueryableByName)]
pub(super) struct InputReferenceRow {
    #[diesel(sql_type=IdentitySql)]
    pub(super) id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    pub(super) conversation_id: EntityId,
    #[diesel(sql_type=Text)]
    pub(super) request_id: String,
    #[diesel(sql_type=Nullable<Text>)]
    pub(super) target_snapshot: Option<String>,
    #[diesel(sql_type=BigInt)]
    pub(super) accepted_at: i64,
}
impl InputReferenceRow {
    pub(super) fn reference(self) -> Result<ConversationInputReference, StoreError> {
        Ok(ConversationInputReference {
            id: self.id.to_dto(EntityKind::ConversationOperation),
            conversation_id: self.conversation_id.to_dto(EntityKind::Conversation),
            request_id: self.request_id,
            target: match self.target_snapshot {
                Some(snapshot) => ConversationTarget::Snapshot(
                    SnapshotId::parse(snapshot).map_err(|_| StoreError::Integrity)?,
                ),
                None => ConversationTarget::NotStarted,
            },
            accepted_at: self.accepted_at,
        })
    }
}
pub enum ConversationInputAdmission {
    Accepted(ConversationInputReceipt),
    Existing(ConversationInputReceipt),
}
impl ConversationInputAdmission {
    pub fn into_receipt(self) -> ConversationInputReceipt {
        match self {
            Self::Accepted(receipt) | Self::Existing(receipt) => receipt,
        }
    }
}
impl fmt::Debug for ConversationInputAdmission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConversationInputAdmission([REDACTED])")
    }
}
impl fmt::Debug for AcceptConversationInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AcceptConversationInput([REDACTED])")
    }
}
impl fmt::Debug for ConversationInputReceipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConversationInputReceipt([REDACTED])")
    }
}
#[derive(diesel::QueryableByName)]
pub(super) struct InputRow {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    conversation_id: EntityId,
    #[diesel(sql_type=Text)]
    request_id: String,
    #[diesel(sql_type=Nullable<Text>)]
    target_snapshot: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    submitted_text: Option<String>,
    #[diesel(sql_type=BigInt)]
    accepted_at: i64,
}
impl InputRow {
    pub(super) fn receipt(self) -> Result<ConversationInputReceipt, StoreError> {
        Ok(ConversationInputReceipt {
            id: self.id.to_dto(EntityKind::ConversationOperation),
            conversation_id: self.conversation_id.to_dto(EntityKind::Conversation),
            request_id: self.request_id,
            target: match self.target_snapshot {
                Some(snapshot) => ConversationTarget::Snapshot(
                    SnapshotId::parse(snapshot).map_err(|_| StoreError::Integrity)?,
                ),
                None => ConversationTarget::NotStarted,
            },
            text: ConversationText::parse(
                self.submitted_text.ok_or(StoreError::InvalidTransition)?,
            )
            .map_err(|_| StoreError::Integrity)?,
            accepted_at: self.accepted_at,
        })
    }
}

impl Store {
    /// Reports whether opening Chat must wait for explicit input admission.
    pub async fn has_local_pending_input(
        &self,
        owner: &crate::LocalOwner,
        agent_id: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        #[derive(diesel::QueryableByName)]
        struct Pending {
            #[diesel(sql_type = diesel::sql_types::Bool)]
            present: bool,
        }
        operation!(self, |connection, dialect| {
            let _ = super::authority::product_owned_agent!(
                self,
                connection,
                dialect,
                owner.into(),
                agent,
                now
            );
            let pending = diesel::sql_query(dialect.query(
                "SELECT EXISTS(SELECT 1 FROM conversation_inputs i
                 JOIN agent_conversations a ON a.conversation_id=i.conversation_id
                 WHERE a.agent_id=? AND i.queue_state='PENDING' AND i.deleted_at IS NULL) AS present",
            ))
            .bind::<IdentitySql, _>(agent)
            .get_result::<Pending>(connection)
            .await?;
            Ok(pending.present)
        })
    }

    /// Recover the exact local input ID even after transient delivery rows are removed.
    pub async fn local_conversation_input_id(
        &self,
        owner: &crate::LocalOwner,
        agent_id: &str,
        conversation_id: &str,
        request: &str,
        now: i64,
    ) -> Result<Option<String>, StoreError> {
        request_id(request)?;
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let id = EntityId::from_dto(EntityKind::Conversation, conversation_id)?;
        operation!(self, |connection, dialect| {
            let _ = super::authority::product_owned_agent!(
                self,
                connection,
                dialect,
                owner.into(),
                agent,
                now
            );
            if conversation!(connection, dialect, id).agent_id != agent {
                return Err(StoreError::NotFound);
            }
            require_unambiguous_request_key!(connection, dialect, id, request);
            #[derive(diesel::QueryableByName)]
            struct Accepted {
                #[diesel(sql_type = IdentitySql)]
                input_id: EntityId,
            }
            let accepted = diesel::sql_query(dialect.query(
                "SELECT id AS input_id FROM conversation_inputs WHERE conversation_id=? AND request_id=?
                 UNION
                 SELECT source_input_id AS input_id FROM conversation_messages
                 WHERE conversation_id=? AND source_input_request_id=? AND role='USER' AND source_input_id IS NOT NULL",
            ))
            .bind::<IdentitySql, _>(id)
            .bind::<Text, _>(request)
            .bind::<IdentitySql, _>(id)
            .bind::<Text, _>(request)
            .load::<Accepted>(connection)
            .await?;
            match accepted.as_slice() {
                [] => Ok(None),
                [accepted] => Ok(Some(
                    accepted.input_id.to_dto(EntityKind::ConversationOperation),
                )),
                _ => Err(StoreError::Integrity),
            }
        })
    }

    pub async fn local_conversation_input_completed(
        &self,
        owner: &crate::LocalOwner,
        agent_id: &str,
        conversation_id: &str,
        request: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        request_id(request)?;
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let id = EntityId::from_dto(EntityKind::Conversation, conversation_id)?;
        operation!(self, |connection, dialect| {
            let _ = super::authority::product_owned_agent!(
                self,
                connection,
                dialect,
                owner.into(),
                agent,
                now
            );
            let row = conversation!(connection, dialect, id);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            Ok(completed_local_input!(connection, dialect, id, request))
        })
    }

    pub async fn conversation_input_reference<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        agent_id: &str,
        conversation_id: &str,
        request: &str,
        now: i64,
    ) -> Result<Option<ConversationInputReference>, StoreError> {
        request_id(request)?;
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let id = EntityId::from_dto(EntityKind::Conversation, conversation_id)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let _ = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            let row = conversation!(connection, dialect, id);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            require_unambiguous_request_key!(connection, dialect, id, request);
            let pending = diesel::sql_query(dialect.query(
                "SELECT id,conversation_id,request_id,target_snapshot,accepted_at FROM conversation_inputs WHERE conversation_id=? AND request_id=?",
            ))
            .bind::<IdentitySql, _>(id)
            .bind::<Text, _>(request)
            .get_result::<InputReferenceRow>(connection)
            .await
            .optional()?;
            let retained = match pending {
                Some(pending) => Some(pending),
                None => diesel::sql_query(dialect.query(
                    "SELECT m.source_input_id AS id,m.conversation_id,m.source_input_request_id AS request_id,r.target_snapshot,m.original_accepted_at AS accepted_at FROM conversation_messages m JOIN chat_attachment_input_receipts r ON r.message_id=m.id WHERE m.conversation_id=? AND m.source_input_request_id=? AND m.role='USER'",
                ))
                .bind::<IdentitySql, _>(id)
                .bind::<Text, _>(request)
                .get_result::<InputReferenceRow>(connection)
                .await
                .optional()?,
            };
            retained.map(InputReferenceRow::reference).transpose()
        })
    }
    /// Persist product acceptance only. No forwarding/native success is implied.
    pub async fn accept_conversation_input(
        &self,
        actor: &SecretDigest,
        draft: &AcceptConversationInput,
        now: i64,
    ) -> Result<ConversationInputReceipt, StoreError> {
        Ok(self
            .admit_conversation_input(actor, draft, now)
            .await?
            .into_receipt())
    }
    /// Distinguish durable acceptance from receipt recovery without starting
    /// native work; the dispatcher separately claims an accepted FIFO head.
    pub async fn admit_conversation_input(
        &self,
        actor: &SecretDigest,
        draft: &AcceptConversationInput,
        now: i64,
    ) -> Result<ConversationInputAdmission, StoreError> {
        self.admit_conversation_input_with_uploads(actor, draft, &[], now)
            .await
    }

    /// Admit the text and complete ordered set through the same queue boundary.
    pub async fn admit_conversation_input_with_uploads(
        &self,
        actor: &SecretDigest,
        draft: &AcceptConversationInput,
        upload_ids: &[String],
        now: i64,
    ) -> Result<ConversationInputAdmission, StoreError> {
        self.admit_qualified_conversation_input(actor, draft, upload_ids, now, None)
            .await
    }

    /// Hosted admission checks the saved allocation after exact recovery, not
    /// the presence of a live Connector.
    pub async fn admit_qualified_conversation_input(
        &self,
        actor: &SecretDigest,
        draft: &AcceptConversationInput,
        upload_ids: &[String],
        now: i64,
        hosted_enabled: Option<bool>,
    ) -> Result<ConversationInputAdmission, StoreError> {
        self.admit_configured_input(actor.into(), draft, upload_ids, now, hosted_enabled, None)
            .await
    }

    pub async fn admit_live_hosted_conversation_input(
        &self,
        actor: &SecretDigest,
        draft: &AcceptConversationInput,
        upload_ids: &[String],
        now: i64,
        overrides: &crate::BlobOverrides,
    ) -> Result<ConversationInputAdmission, StoreError> {
        self.admit_configured_input(
            actor.into(),
            draft,
            upload_ids,
            now,
            Some(true),
            Some(overrides),
        )
        .await
    }

    pub async fn admit_local_conversation_input(
        &self,
        owner: &crate::LocalOwner,
        draft: &AcceptConversationInput,
        now: i64,
    ) -> Result<ConversationInputAdmission, StoreError> {
        self.admit_configured_input(owner.into(), draft, &[], now, None, None)
            .await
    }

    pub async fn admit_local_input_with_uploads(
        &self,
        owner: &crate::LocalOwner,
        draft: &AcceptConversationInput,
        upload_ids: &[String],
        now: i64,
    ) -> Result<ConversationInputAdmission, StoreError> {
        self.admit_configured_input(owner.into(), draft, upload_ids, now, None, None)
            .await
    }

    async fn admit_configured_input(
        &self,
        actor: crate::OwnerAdmission<'_>,
        draft: &AcceptConversationInput,
        upload_ids: &[String],
        now: i64,
        hosted_enabled: Option<bool>,
        overrides: Option<&crate::BlobOverrides>,
    ) -> Result<ConversationInputAdmission, StoreError> {
        request_id(&draft.request_id)?;
        let agent = EntityId::from_dto(EntityKind::Agent, &draft.agent_id)?;
        let expected = draft
            .conversation_id
            .as_deref()
            .map(|id| EntityId::from_dto(EntityKind::Conversation, id))
            .transpose()?;
        if !upload_ids.is_empty() && expected.is_none() {
            return Err(StoreError::InvalidInput);
        }
        let uploads = super::attachments::parse_uploads(upload_ids)?;
        operation!(self, notify Agent(draft.agent_id), |connection, dialect| {
            let owner = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            let current = diesel::sql_query(dialect.query("SELECT c.* FROM conversations c JOIN agent_conversations a ON a.conversation_id=c.id AND a.agent_id=c.agent_id WHERE a.agent_id=?"))
                .bind::<IdentitySql,_>(agent).get_result::<ConversationRow>(connection).await.optional()?;
            let row = match current {
                Some(row) => row,
                None => {
                    if expected.is_some() || draft.target != ConversationTarget::NotStarted {
                        return Err(StoreError::NotFound);
                    }
                    if owner.desired_state == "DELETING" {
                        return Err(StoreError::InvalidTransition);
                    }
                    let id = EntityId::generate(now)?;
                    diesel::sql_query(dialect.query("INSERT INTO conversations(id,agent_id,source_state,created_at) VALUES(?,?,'NOT_STARTED',?)"))
                        .bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(agent).bind::<BigInt,_>(now).execute(connection).await?;
                    diesel::sql_query(dialect.query(
                        "INSERT INTO agent_conversations(agent_id,conversation_id) VALUES(?,?)",
                    ))
                    .bind::<IdentitySql, _>(agent)
                    .bind::<IdentitySql, _>(id)
                    .execute(connection)
                    .await?;
                    conversation!(connection, dialect, id)
                }
            };
            if expected.is_some_and(|expected| expected != row.id) {
                return Err(StoreError::Conflict);
            }
            require_unambiguous_request_key!(connection, dialect, row.id, &draft.request_id);
            let previous = diesel::sql_query(dialect.query(
                "SELECT * FROM conversation_inputs WHERE conversation_id=? AND request_id=?",
            ))
            .bind::<IdentitySql, _>(row.id)
            .bind::<Text, _>(&draft.request_id)
            .get_result::<InputRow>(connection)
            .await
            .optional()?;
            if let Some(previous) = previous {
                let bound = super::attachments::input_uploads!(connection, dialect, previous.id);
                let previous = previous.receipt()?;
                if previous.target != draft.target
                    || previous.text != draft.text
                    || bound != uploads
                {
                    return Err(StoreError::Conflict);
                }
                return Ok(ConversationInputAdmission::Existing(previous));
            }
            let retained = diesel::sql_query(dialect.query(
                "SELECT m.source_input_id AS id,m.conversation_id,m.source_input_request_id AS request_id,r.target_snapshot,m.body AS submitted_text,m.original_accepted_at AS accepted_at FROM conversation_messages m JOIN chat_attachment_input_receipts r ON r.message_id=m.id WHERE m.conversation_id=? AND m.source_input_request_id=? AND m.role='USER'",
            ))
            .bind::<IdentitySql, _>(row.id)
            .bind::<Text, _>(&draft.request_id)
            .get_result::<InputRow>(connection)
            .await
            .optional()?;
            if let Some(retained) = retained {
                let bound = diesel::sql_query(dialect.query(
                    "SELECT a.id FROM chat_attachments a JOIN conversation_messages m ON m.id=a.message_id WHERE a.conversation_id=? AND m.source_input_id=? ORDER BY a.ordinal",
                ))
                .bind::<IdentitySql, _>(row.id)
                .bind::<IdentitySql, _>(retained.id)
                .load::<super::attachments::BoundUpload>(connection)
                .await?
                .into_iter()
                .map(|row| row.id)
                .collect::<Vec<_>>();
                let retained = retained.receipt()?;
                if bound.is_empty() {
                    return Err(StoreError::Integrity);
                }
                if retained.target != draft.target
                    || retained.text != draft.text
                    || bound != uploads
                {
                    return Err(StoreError::Conflict);
                }
                return Ok(ConversationInputAdmission::Existing(retained));
            }
            fence_completed_local_input!(connection, dialect, actor, row.id, &draft.request_id);
            crate::computers::require_available!(connection,dialect,owner.computer_id);
            if !uploads.is_empty() {
                match hosted_enabled {
                    Some(false) => return Err(StoreError::InvalidTransition),
                    Some(true)
                        if !super::attachment_original::hosted_target!(
                            connection,
                            dialect,
                            owner.computer_id,
                            agent
                        ) =>
                    {
                        return Err(StoreError::InvalidTransition);
                    }
                    _ => {}
                }
                if let Some(overrides) = overrides {
                    crate::blob_settings::require_blob_admission!(
                        connection,
                        dialect,
                        &self.cipher,
                        overrides,
                        None
                    );
                }
            }
            let source = row.source()?;
            let joins_startup = if draft.target.matches(&source)
                || matches!((&draft.target, &source),
                    (ConversationTarget::Snapshot(expected), ConversationSource::Loading { snapshot, .. }) if expected == snapshot)
            {
                true
            } else if draft.target != ConversationTarget::NotStarted
                || matches!(source, ConversationSource::NotStarted)
            {
                false
            } else {
                #[derive(diesel::QueryableByName)]
                struct InputCount {
                    #[diesel(sql_type=BigInt)]
                    n: i64,
                }
                let inputs = diesel::sql_query(dialect.query(
                    "SELECT CAST(count(*) AS BIGINT) AS n FROM conversation_inputs WHERE conversation_id=? AND target_snapshot IS NULL",
                ))
                .bind::<IdentitySql, _>(row.id)
                .get_result::<InputCount>(connection)
                .await?;
                let execution_id = super::authority::current_agent_execution!(
                    connection,
                    dialect,
                    owner.computer_id,
                    agent
                )
                .ok_or(StoreError::InvalidTransition)?;
                let snapshot = row.source_snapshot.clone();
                let native = row.native_session_id.clone();
                let startup = diesel::sql_query(dialect.query(
                    "SELECT CAST(count(*) AS BIGINT) AS n FROM conversation_startups WHERE conversation_id=? AND ((preparation_state='READY' AND ready_snapshot=? AND ready_native_session=?) OR (preparation_state='POSSIBLE' AND execution_id=? AND ? IN ('LOADING','READY') AND (fresh_native_allowed=FALSE OR ?='LOADING')))",
                ))
                .bind::<IdentitySql, _>(row.id)
                .bind::<Nullable<Text>, _>(snapshot.as_deref())
                .bind::<Nullable<Text>, _>(native.as_deref())
                .bind::<IdentitySql, _>(execution_id)
                .bind::<Text, _>(&row.source_state)
                .bind::<Text, _>(&row.source_state)
                .get_result::<InputCount>(connection)
                .await?;
                inputs.n > 0 || startup.n > 0
            };
            if owner.desired_state == "DELETING" || !joins_startup {
                return Err(StoreError::InvalidTransition);
            }
            if expected.is_none() && draft.target != ConversationTarget::NotStarted {
                return Err(StoreError::InvalidInput);
            }
            let now = if uploads.is_empty() {
                now
            } else {
                super::attachments::validate_input_uploads!(
                    self,
                    connection,
                    dialect,
                    actor,
                    row.id,
                    &uploads,
                    draft.text.as_str()
                )
            };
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
                row.id,
                actor,
                owner.computer_id,
                agent,
                &draft.request_id,
                draft.target.snapshot().map(SnapshotId::as_str),
                draft.text.as_str(),
                now,
                None::<EntityId>
            );
            for (ordinal, upload) in uploads.iter().enumerate() {
                let ordinal = i64::try_from(ordinal).map_err(|_| StoreError::InvalidInput)?;
                let changed = diesel::sql_query(dialect.query(
                    "UPDATE chat_attachments SET input_id=?,ordinal=? WHERE id=? AND conversation_id=? AND input_id IS NULL AND message_id IS NULL",
                ))
                .bind::<IdentitySql, _>(id)
                .bind::<BigInt, _>(ordinal)
                .bind::<IdentitySql, _>(*upload)
                .bind::<IdentitySql, _>(row.id)
                .execute(connection)
                .await?;
                if changed != 1 {
                    return Err(StoreError::Conflict);
                }
            }
            super::work::accept_reply_work!(connection, dialect, row.id, id, now);
            Ok(ConversationInputAdmission::Accepted(
                ConversationInputReceipt {
                    id: id.to_dto(EntityKind::ConversationOperation),
                    conversation_id: row.id.to_dto(EntityKind::Conversation),
                    request_id: draft.request_id.clone(),
                    target: draft.target.clone(),
                    text: draft.text.clone(),
                    accepted_at: now,
                },
            ))
        })
    }

    /// Absence is not evidence of native non-delivery and never resubmits work.
    pub async fn conversation_input(
        &self,
        actor: &SecretDigest,
        agent_id: &str,
        conversation_id: &str,
        request: &str,
        now: i64,
    ) -> Result<Option<ConversationInputReceipt>, StoreError> {
        request_id(request)?;
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let id = EntityId::from_dto(EntityKind::Conversation, conversation_id)?;
        operation!(self, |connection, dialect| {
            let _ = owned_agent!(connection, dialect, actor, agent, now);
            let row = conversation!(connection, dialect, id);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            diesel::sql_query(dialect.query(
                "SELECT * FROM conversation_inputs WHERE conversation_id=? AND request_id=?",
            ))
            .bind::<IdentitySql, _>(id)
            .bind::<Text, _>(request)
            .get_result::<InputRow>(connection)
            .await
            .optional()?
            .map(InputRow::receipt)
            .transpose()
        })
    }
}
