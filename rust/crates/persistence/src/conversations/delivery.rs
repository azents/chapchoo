//! Durable evidence gates native forwarding; lookup never grants a second effect.

use super::*;
mod independent_text;

#[derive(Clone, PartialEq, Eq)]
pub struct ConversationDeliveryTarget {
    pub snapshot: SnapshotId,
    pub native_session: NativeConversationId,
}
#[derive(Clone, PartialEq, Eq)]
pub enum ConversationInputOutcome {
    Inserted { native_message_id: String },
    Steered,
    Failed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationInputReportAcknowledgement {
    Recorded,
    Closed,
}
#[derive(Clone, PartialEq, Eq)]
pub enum ConversationInputDelivery {
    PossibleForwarding,
    Known(ConversationInputOutcome),
}
pub enum ConversationForwardingAdmission {
    /// Only this result authorizes the operation owner to cross the boundary.
    Granted(ConversationForwardingGrant),
    Existing(ConversationInputDelivery),
    EarlierReadyInput,
}
pub struct ConversationForwardingGrant {
    pub execution_id: String,
    pub connector_session_id: String,
}
pub struct ConversationOperationForwarding<'a> {
    pub agent_id: &'a str,
    pub conversation_id: &'a str,
    pub operation_id: &'a str,
    pub target: &'a ConversationDeliveryTarget,
}
/// Stable identity assigned before the producer reports a verified insertion.
pub enum NativeInputEvent<'a> {
    Item(&'a str),
    JournalEntry(&'a str),
}
pub struct IndependentTextInsertion<'a> {
    pub publication_id: &'a str,
    pub event: NativeInputEvent<'a>,
}
pub struct IndependentAttachmentInsertion<'a> {
    pub insertion: IndependentTextInsertion<'a>,
    pub stage_call_id: &'a str,
    pub originals: &'a [PickedUpOriginal<'a>],
}
enum ForwardingKind<'a> {
    LegacyText,
    IndependentText,
    Attachment(&'a AttachmentForwardingStage<'a>),
}
pub struct ConversationInputChunk {
    pub bytes: Vec<u8>,
    pub total_bytes: u32,
    pub offset: u32,
}
/// Positive native pickup of an attachment-bearing input, not a queue ACK.
pub struct AttachmentPickupCompletion<'a> {
    pub claim_id: &'a str,
    pub stage_call_id: &'a str,
    pub inserted_native_message_id: &'a str,
    pub originals: &'a [PickedUpOriginal<'a>],
}

/// Connector-observed reference. The tokens must come from the opened staged
/// original on a qualified profile, not from the path or content digest.
pub struct PickedUpOriginal<'a> {
    pub attachment_id: &'a str,
    pub path: &'a str,
    pub identity_kind: &'a str,
    pub volume_identity: &'a [u8],
    pub file_identity: &'a [u8],
}
pub struct AttachmentForwardingStage<'a> {
    pub call_id: &'a str,
    pub verification: &'a super::VerifiedAttachmentPickup,
    pub measured: &'a [super::StagedAttachment],
    pub require_live_hosted_mount: bool,
}
#[derive(diesel::QueryableByName)]
struct InputChunkRow {
    #[diesel(sql_type=Nullable<Binary>)]
    bytes: Option<Vec<u8>>,
    #[diesel(sql_type=BigInt)]
    total_bytes: i64,
}
macro_rules! safe_debug {
    ($($name:ty),+)=>{$(impl fmt::Debug for $name {
        fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result { f.write_str(concat!(stringify!($name),"([REDACTED])")) }
    })+};
}
safe_debug!(
    ConversationDeliveryTarget,
    ConversationInputOutcome,
    ConversationInputDelivery,
    ConversationForwardingAdmission,
    ConversationForwardingGrant,
    ConversationOperationForwarding<'_>,
    ConversationInputChunk,
    NativeInputEvent<'_>,
    IndependentTextInsertion<'_>,
    IndependentAttachmentInsertion<'_>,
    AttachmentPickupCompletion<'_>,
    PickedUpOriginal<'_>,
    AttachmentForwardingStage<'_>
);

pub(super) fn valid_stage_call_id(stage: &str) -> bool {
    !stage.is_empty()
        && stage.len() <= 128
        && stage
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub(super) fn pickup_key(
    connector: (&str, &str, &str),
    draft: &ConversationOperationForwarding<'_>,
    execution: EntityId,
    claim: &str,
    stage: &str,
) -> Result<String, StoreError> {
    let _ = EntityId::from_dto(EntityKind::ConversationOperation, claim)?;
    if !valid_stage_call_id(stage) {
        return Err(StoreError::InvalidInput);
    }
    let (session, control, connection) = connector;
    let key = serde_json::to_string(&[
        claim,
        stage,
        session,
        control,
        connection,
        &execution.to_dto(EntityKind::Execution),
        draft.target.snapshot.as_str(),
        draft.target.native_session.as_str(),
    ])
    .map_err(|_| StoreError::InvalidInput)?;
    if key.len() > 4096 {
        return Err(StoreError::InvalidInput);
    }
    Ok(key)
}

#[derive(diesel::QueryableByName)]
struct DeliveryRow {
    #[diesel(sql_type=IdentitySql)]
    execution_id: EntityId,
    #[diesel(sql_type=Text)]
    source_snapshot: String,
    #[diesel(sql_type=Text)]
    native_session_id: String,
    #[diesel(sql_type=Text)]
    delivery_state: String,
    #[diesel(sql_type=Nullable<Text>)]
    native_message_id: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    attachment_pickup_key: Option<String>,
}
#[derive(diesel::QueryableByName)]
struct RetainedPickup {
    #[diesel(sql_type=IdentitySql)]
    message_id: EntityId,
    #[diesel(sql_type=Nullable<Text>)]
    pickup_key: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    native_message_id: Option<String>,
}
#[derive(diesel::QueryableByName)]
struct TextGrant {
    #[diesel(sql_type=IdentitySql)]
    publication_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    execution_id: EntityId,
    #[diesel(sql_type=Text)]
    source_snapshot: String,
    #[diesel(sql_type=Text)]
    native_session_id: String,
    #[diesel(sql_type=Text)]
    request_id: String,
    #[diesel(sql_type=BigInt)]
    accepted_at: i64,
    #[diesel(sql_type=diesel::sql_types::Bool)]
    awaiting_first_result: bool,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    first_message_id: Option<EntityId>,
}

#[derive(diesel::QueryableByName)]
struct InputResultRow {
    #[diesel(sql_type=IdentitySql)]
    operation_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    message_id: EntityId,
}
#[derive(diesel::QueryableByName)]
struct RetainedOriginal {
    #[diesel(sql_type=IdentitySql)]
    attachment_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    computer_id: EntityId,
    #[diesel(sql_type=Text)]
    original_path: String,
    #[diesel(sql_type=Text)]
    identity_kind: String,
    #[diesel(sql_type=Binary)]
    volume_identity: Vec<u8>,
    #[diesel(sql_type=Binary)]
    file_identity: Vec<u8>,
}
#[derive(diesel::QueryableByName)]
pub(super) struct RouteSession {
    #[diesel(sql_type=IdentitySql)]
    pub(super) session_id: EntityId,
}
macro_rules! dispatch_route {
    ($connection:expr,$dialect:expr,$expected:expr,$computer:expr$(,$agent:expr)?)=>{{
        let expected=$expected;
        if expected.component.control_id!=expected.control.id { return Err(StoreError::InvalidInput); }
        let credential=SecretDigest::from_bytes(expected.component.credential_hash.as_slice().try_into().map_err(|_|StoreError::Integrity)?);
        let session=diesel::sql_query($dialect.query("SELECT session_id FROM connector_connections WHERE computer_id=? AND control_id=? AND connection_id=?"))
            .bind::<IdentitySql,_>($computer)
            .bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::ControlInstance,&expected.component.control_id)?)
            .bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::Connection,&expected.component.connection_id)?)
            .get_result::<$crate::conversations::delivery::RouteSession>($connection).await.optional()?.ok_or(StoreError::Conflict)?;
        let session_id=session.session_id.to_dto(EntityKind::ConnectorSession);
        // Dispatch uses a resolved route digest, never a Connector bearer secret.
        let source=$crate::ConnectorSource { session_id:&session_id,control_id:&expected.component.control_id,
            connection_id:&expected.component.connection_id,credential:&credential };
        let route=connector!($connection,$dialect,&source);
        if route.computer_id!=$computer { return Err(StoreError::NotFound); }
        $(if !route.matches_agent($agent,$computer) { return Err(StoreError::NotFound); })?
        (route,session_id)
    }};
}
pub(super) use dispatch_route;
impl DeliveryRow {
    fn delivery(&self) -> Result<ConversationInputDelivery, StoreError> {
        Ok(
            match (
                self.delivery_state.as_str(),
                self.native_message_id.as_ref(),
            ) {
                ("POSSIBLE", None) => ConversationInputDelivery::PossibleForwarding,
                ("INSERTED", Some(id)) if !id.is_empty() && id.len() <= 512 => {
                    ConversationInputDelivery::Known(ConversationInputOutcome::Inserted {
                        native_message_id: id.clone(),
                    })
                }
                ("STEERED", None) => {
                    ConversationInputDelivery::Known(ConversationInputOutcome::Steered)
                }
                ("FAILED", None) => {
                    ConversationInputDelivery::Known(ConversationInputOutcome::Failed)
                }
                _ => return Err(StoreError::Integrity),
            },
        )
    }
    fn matches(&self, execution: EntityId, target: &ConversationDeliveryTarget) -> bool {
        self.execution_id == execution
            && self.source_snapshot == target.snapshot.as_str()
            && self.native_session_id == target.native_session.as_str()
    }
}
macro_rules! input {
    ($connection:expr,$dialect:expr,$conversation:expr,$operation:expr) => {{
        diesel::sql_query(
            $dialect.query("SELECT id,conversation_id,request_id,target_snapshot,accepted_at FROM conversation_inputs WHERE id=? AND conversation_id=?"),
        )
        .bind::<IdentitySql, _>($operation)
        .bind::<IdentitySql, _>($conversation)
        .get_result::<super::inputs::InputReferenceRow>($connection)
        .await
        .optional()?
        .ok_or(StoreError::NotFound)?
    }};
}
macro_rules! delivery {
    ($connection:expr,$dialect:expr,$operation:expr) => {{
        diesel::sql_query(
            $dialect.query("SELECT * FROM conversation_input_delivery WHERE operation_id=?"),
        )
        .bind::<IdentitySql, _>($operation)
        .get_result::<DeliveryRow>($connection)
        .await
        .optional()?
    }};
}
pub(super) fn ids(
    draft: &ConversationOperationForwarding<'_>,
) -> Result<(EntityId, EntityId, EntityId), StoreError> {
    Ok((
        EntityId::from_dto(EntityKind::Agent, draft.agent_id)?,
        EntityId::from_dto(EntityKind::Conversation, draft.conversation_id)?,
        EntityId::from_dto(EntityKind::ConversationOperation, draft.operation_id)?,
    ))
}
pub(super) fn current(
    row: &ConversationRow,
    agent: EntityId,
    target: &ConversationDeliveryTarget,
) -> Result<(), StoreError> {
    if row.agent_id != agent {
        return Err(StoreError::NotFound);
    }
    if row.source_snapshot.as_deref() != Some(target.snapshot.as_str())
        || row.native_session_id.as_deref() != Some(target.native_session.as_str())
    {
        return Err(StoreError::Conflict);
    }
    Ok(())
}
#[derive(Clone, Copy)]
enum InputBodyGrant<'a> {
    LegacyText,
    IndependentText {
        publication_id: &'a str,
        expires_at: i64,
    },
    Staged {
        claim_id: &'a str,
        stage_call_id: &'a str,
    },
}

impl Store {
    /// The Connector checks this on its serial command loop. Once the call is
    /// checked it reaches enqueue or refusal before the loop reads its successor.
    pub async fn check_independent_input_handoff(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        publication: &str,
        call: &str,
    ) -> Result<(), StoreError> {
        if !valid_stage_call_id(call) {
            return Err(StoreError::InvalidInput);
        }
        let (agent, conversation, operation) = ids(draft)?;
        let grant = EntityId::from_dto(EntityKind::ConversationOperation, publication)?;
        let connection_id = EntityId::from_dto(EntityKind::Connection, source.connection_id)?;
        operation!(self, |connection, dialect| {
            let row =
                super::records::source_conversation!(connection, dialect, source, conversation);
            let route = connector!(connection, dialect, source);
            current(&row, agent, draft.target)?;
            if !route.independent_input {
                return Err(StoreError::InvalidTransition);
            }
            super::input_queue::require_consumer!(connection, dialect, operation, publication);
            let now = crate::directory::database_now!(connection, dialect);
            let matched = diesel::sql_query(dialect.query(
                "UPDATE chat_input_dispatch_handoffs SET checked_call_id=?
                 WHERE publication_id=? AND connection_id=? AND expires_at>?
                    AND (checked_call_id IS NULL OR checked_call_id=?)
                    AND EXISTS (
                        SELECT 1 FROM conversation_input_text_grants g
                        WHERE g.publication_id=chat_input_dispatch_handoffs.publication_id
                          AND g.operation_id=? AND g.conversation_id=? AND g.execution_id=?
                          AND g.source_snapshot=? AND g.native_session_id=?
                    )",
            ))
            .bind::<Text, _>(call)
            .bind::<IdentitySql, _>(grant)
            .bind::<IdentitySql, _>(connection_id)
            .bind::<BigInt, _>(now)
            .bind::<Text, _>(call)
            .bind::<IdentitySql, _>(operation)
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(route._execution_id)
            .bind::<Text, _>(draft.target.snapshot.as_str())
            .bind::<Text, _>(draft.target.native_session.as_str())
            .execute(connection)
            .await?;
            if matched != 1 {
                return Err(StoreError::InvalidTransition);
            }
            Ok(())
        })
    }

    /// Read only a sealed operation's exact input under current execution/source
    /// authority. A byte chunk may split a UTF-8 code point.
    pub async fn connector_input_chunk(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        offset: u32,
    ) -> Result<ConversationInputChunk, StoreError> {
        self.connector_input_body(source, draft, offset, InputBodyGrant::LegacyText)
            .await
    }
    pub async fn connector_independent_input_chunk(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        offset: u32,
        publication_id: &str,
        expires_at: i64,
    ) -> Result<ConversationInputChunk, StoreError> {
        self.connector_input_body(
            source,
            draft,
            offset,
            InputBodyGrant::IndependentText {
                publication_id,
                expires_at,
            },
        )
        .await
    }
    /// Read the unchanged body of a sealed attachment input. Unlike a text
    /// pull, a file input also requires the live claim.
    pub async fn connector_staged_input_chunk(
        &self,
        source: &crate::ConnectorSource<'_>,
        pickup: &super::AttachmentPickup<'_>,
        stage_call_id: &str,
        offset: u32,
    ) -> Result<ConversationInputChunk, StoreError> {
        self.connector_input_body(
            source,
            pickup.operation,
            offset,
            InputBodyGrant::Staged {
                claim_id: pickup.claim_id,
                stage_call_id,
            },
        )
        .await
    }
    async fn connector_input_body(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        offset: u32,
        body_grant: InputBodyGrant<'_>,
    ) -> Result<ConversationInputChunk, StoreError> {
        let (agent, id, operation) = ids(draft)?;
        operation!(self, |connection, dialect| {
            let (row, route) = if let InputBodyGrant::Staged { claim_id, .. } = body_grant {
                let expected_computer = super::attachment_pickup::observed_pickup_computer!(
                    connection, dialect, source, id, agent
                );
                let authority = ConversationInputAuthority {
                    agent_id: draft.agent_id.to_owned(),
                    conversation_id: draft.conversation_id.to_owned(),
                    input_id: draft.operation_id.to_owned(),
                    claim_id: claim_id.to_owned(),
                };
                let (owner, _) =
                    super::waiting::queued_owned_agent!(connection, dialect, &authority)
                        .ok_or(StoreError::InvalidTransition)?;
                if owner.computer_id != expected_computer {
                    return Err(StoreError::NotFound);
                }
                let route = connector!(connection, dialect, source);
                if !route.matches_agent(agent, owner.computer_id) {
                    return Err(StoreError::NotFound);
                }
                let row = conversation!(connection, dialect, id);
                if row.source_state != "READY"
                    || !super::authority::input_ready!(
                        connection,
                        dialect,
                        route.computer_id,
                        Some(agent)
                    )
                {
                    return Err(StoreError::InvalidTransition);
                }
                super::input_queue::require_consumer!(connection, dialect, operation, claim_id);
                (row, route)
            } else {
                let row = super::records::source_conversation!(connection, dialect, source, id);
                let route = connector!(connection, dialect, source);
                (row, route)
            };
            current(&row, agent, draft.target)?;
            if independent_text::publication_drained!(
                connection,
                dialect,
                id,
                route._execution_id,
                draft.target.snapshot.as_str(),
                draft.target.native_session.as_str()
            ) {
                return Err(StoreError::InvalidTransition);
            }
            let previous =
                delivery!(connection, dialect, operation).ok_or(StoreError::InvalidTransition)?;
            if let InputBodyGrant::Staged {
                claim_id,
                stage_call_id,
            } = body_grant
            {
                let key = pickup_key(
                    (source.session_id, source.control_id, source.connection_id),
                    draft,
                    route._execution_id,
                    claim_id,
                    stage_call_id,
                )?;
                if previous.attachment_pickup_key.as_deref() != Some(key.as_str()) {
                    return Err(StoreError::Conflict);
                }
            } else if previous.attachment_pickup_key.is_some()
                || !super::attachments::input_uploads!(connection, dialect, operation).is_empty()
            {
                return Err(StoreError::InvalidTransition);
            }
            if !previous.matches(route._execution_id, draft.target)
                || !matches!(
                    previous.delivery()?,
                    ConversationInputDelivery::PossibleForwarding
                )
            {
                return Err(StoreError::Conflict);
            }
            match body_grant {
                InputBodyGrant::LegacyText => {
                    if independent_text::has_grant!(connection, dialect, id, operation) {
                        return Err(StoreError::InvalidTransition);
                    }
                }
                InputBodyGrant::IndependentText {
                    publication_id,
                    expires_at,
                } => {
                    let grant_id =
                        EntityId::from_dto(EntityKind::ConversationOperation, publication_id)?;
                    let grant = independent_text::text_grant!(connection, dialect, id, operation)
                        .ok_or(StoreError::NotFound)?;
                    if grant.publication_id != grant_id
                        || grant.execution_id != route._execution_id
                        || grant.source_snapshot != draft.target.snapshot.as_str()
                        || grant.native_session_id != draft.target.native_session.as_str()
                        || grant
                            .accepted_at
                            .saturating_add(super::input_queue::INPUT_LIFETIME_MS)
                            != expires_at
                        || !grant.awaiting_first_result
                    {
                        return Err(StoreError::Conflict);
                    }
                    super::input_queue::require_consumer!(
                        connection,
                        dialect,
                        operation,
                        publication_id
                    );
                }
                InputBodyGrant::Staged { .. } => {}
            }
            let query = match dialect {
                Dialect::Postgres => {
                    "SELECT substring(convert_to(submitted_text,'UTF8') FROM CAST(? AS INTEGER) FOR 32768) AS bytes,CAST(octet_length(submitted_text) AS BIGINT) AS total_bytes FROM conversation_inputs WHERE conversation_id=? AND id=? AND queue_state='PENDING'"
                }
                Dialect::Sqlite => {
                    "SELECT substr(CAST(submitted_text AS BLOB),?,32768) AS bytes,CAST(length(CAST(submitted_text AS BLOB)) AS BIGINT) AS total_bytes FROM conversation_inputs WHERE conversation_id=? AND id=? AND queue_state='PENDING'"
                }
            };
            let chunk = diesel::sql_query(dialect.query(query))
                .bind::<BigInt, _>(i64::from(offset) + 1)
                .bind::<IdentitySql, _>(id)
                .bind::<IdentitySql, _>(operation)
                .get_result::<InputChunkRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let total = u32::try_from(chunk.total_bytes).map_err(|_| StoreError::Integrity)?;
            if total == 0 || total > 16 * 1024 * 1024 || offset > total {
                return Err(StoreError::InvalidInput);
            }
            let bytes = match chunk.bytes {
                Some(bytes) => bytes,
                None if offset == total => Vec::new(),
                None => return Err(StoreError::Integrity),
            };
            Ok(ConversationInputChunk {
                bytes,
                total_bytes: total,
                offset,
            })
        })
    }
    /// Commit possible-forwarding before native dispatch. Existing facts only recover.
    pub async fn begin_conversation_input_forwarding(
        &self,
        actor: &SecretDigest,
        expected: &crate::ResolvedRoute,
        draft: &ConversationOperationForwarding<'_>,
        now: i64,
        claim_id: &str,
    ) -> Result<ConversationForwardingAdmission, StoreError> {
        self.begin_conversation_input_forwarding_for(
            super::authority::OwnerAuthority::Product {
                actor: actor.into(),
                now,
            },
            expected,
            draft,
            claim_id,
            ForwardingKind::LegacyText,
        )
        .await
    }
    pub async fn queued_begin_conversation_input_forwarding(
        &self,
        authority: &ConversationInputAuthority,
        expected: &crate::ResolvedRoute,
        draft: &ConversationOperationForwarding<'_>,
    ) -> Result<ConversationForwardingAdmission, StoreError> {
        if authority.input_id != draft.operation_id {
            return Err(StoreError::InvalidInput);
        }
        self.begin_conversation_input_forwarding_for(
            super::authority::OwnerAuthority::Queued(authority),
            expected,
            draft,
            &authority.claim_id,
            ForwardingKind::LegacyText,
        )
        .await
    }
    /// The claim ID becomes the stable publication marker at this boundary.
    /// Callers must negotiate independent result support before selecting it.
    pub async fn queued_begin_independent_text_forwarding(
        &self,
        authority: &ConversationInputAuthority,
        expected: &crate::ResolvedRoute,
        draft: &ConversationOperationForwarding<'_>,
    ) -> Result<ConversationForwardingAdmission, StoreError> {
        if authority.input_id != draft.operation_id {
            return Err(StoreError::InvalidInput);
        }
        self.mark_independent_publication_ready(authority, expected, draft)
            .await?;
        self.begin_conversation_input_forwarding_for(
            super::authority::OwnerAuthority::Queued(authority),
            expected,
            draft,
            &authority.claim_id,
            ForwardingKind::IndependentText,
        )
        .await
    }
    /// Seal one possible native effect for the verified set. Only the
    /// attachment-specific Connector command may use this grant.
    pub async fn queued_begin_attachment_forwarding(
        &self,
        authority: &ConversationInputAuthority,
        expected: &crate::ResolvedRoute,
        draft: &ConversationOperationForwarding<'_>,
        stage: &AttachmentForwardingStage<'_>,
    ) -> Result<ConversationForwardingAdmission, StoreError> {
        if authority.input_id != draft.operation_id {
            return Err(StoreError::InvalidInput);
        }
        self.mark_independent_publication_ready(authority, expected, draft)
            .await?;
        self.begin_conversation_input_forwarding_for(
            super::authority::OwnerAuthority::Queued(authority),
            expected,
            draft,
            &authority.claim_id,
            ForwardingKind::Attachment(stage),
        )
        .await
    }
    async fn mark_independent_publication_ready(
        &self,
        authority: &ConversationInputAuthority,
        expected: &crate::ResolvedRoute,
        draft: &ConversationOperationForwarding<'_>,
    ) -> Result<(), StoreError> {
        let (agent, conversation, operation) = ids(draft)?;
        operation!(self, |connection, dialect| {
            if !super::input_admissions::is_independent_admission!(
                connection,
                dialect,
                conversation,
                operation
            ) {
                return Ok(());
            }
            let (owner, _) = super::waiting::queued_owned_agent!(connection, dialect, authority)
                .ok_or(StoreError::InvalidTransition)?;
            let (route, _) =
                dispatch_route!(connection, dialect, expected, owner.computer_id, agent);
            let row = conversation!(connection, dialect, conversation);
            current(&row, agent, draft.target)?;
            if !route.independent_input {
                return Err(StoreError::InvalidTransition);
            }
            let connection_id =
                EntityId::from_dto(EntityKind::Connection, &expected.component.connection_id)?;
            diesel::sql_query(dialect.query(
                "UPDATE conversation_inputs SET publication_ready_connection_id=?
                 WHERE id=? AND queue_state='PENDING' AND NOT EXISTS (
                    SELECT 1 FROM conversation_input_delivery WHERE operation_id=conversation_inputs.id
                 )",
            ))
            .bind::<IdentitySql, _>(connection_id)
            .bind::<IdentitySql, _>(operation)
            .execute(connection)
            .await?;
            Ok(())
        })
    }
    async fn begin_conversation_input_forwarding_for(
        &self,
        authority: super::authority::OwnerAuthority<'_>,
        expected: &crate::ResolvedRoute,
        draft: &ConversationOperationForwarding<'_>,
        claim_id: &str,
        kind: ForwardingKind<'_>,
    ) -> Result<ConversationForwardingAdmission, StoreError> {
        let (agent, id, operation_id) = ids(draft)?;
        operation!(self, notify Conversation(draft.conversation_id), |connection, dialect| {
            let Some((owner, _now)) = super::authority::owned_authority!(
                self,
                connection,
                dialect,
                &authority,
                agent,
                Some(id)
            ) else {
                return Err(StoreError::InvalidTransition);
            };
            let (route, session_id) =
                dispatch_route!(connection, dialect, expected, owner.computer_id, agent);
            let independent = super::input_admissions::is_independent_admission!(
                connection, dialect, id, operation_id
            );
            if independent && (!route.independent_input || matches!(kind, ForwardingKind::LegacyText)) {
                return Err(StoreError::InvalidTransition);
            }
            if independent {
                let now = crate::directory::database_now!(connection, dialect);
                let connection_id = EntityId::from_dto(EntityKind::Connection, &expected.component.connection_id)?;
                let earlier = diesel::sql_query(dialect.query(
                    "SELECT EXISTS (SELECT 1 FROM conversation_inputs prior
                       JOIN conversation_inputs current ON current.id=?
                         AND current.conversation_id=prior.conversation_id AND prior.input_order<current.input_order
                       WHERE prior.queue_state='PENDING' AND prior.readiness_waiting=FALSE
                         AND prior.consumer_expires_at>? AND prior.publication_ready_connection_id=?
                         AND (NOT EXISTS (
                           SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=prior.id
                         ) OR EXISTS (
                           SELECT 1 FROM conversation_input_text_grants g
                           JOIN chat_input_dispatch_handoffs h ON h.publication_id=g.publication_id
                           WHERE g.operation_id=prior.id AND h.checked_call_id IS NULL
                             AND h.connection_id=prior.publication_ready_connection_id AND h.expires_at>?
                         ))) AS ready",
                ))
                .bind::<IdentitySql, _>(operation_id)
                .bind::<BigInt, _>(now)
                .bind::<IdentitySql, _>(connection_id)
                .bind::<BigInt, _>(now)
                .get_result::<super::authority::InputReadiness>(connection)
                .await?
                .ready;
                if earlier {
                    return Ok(ConversationForwardingAdmission::EarlierReadyInput);
                }
            }
            let row = conversation!(connection, dialect, id);
            current(&row, agent, draft.target)?;
            let input = input!(connection, dialect, id, operation_id).reference()?;
            let execution = route._execution_id.to_dto(EntityKind::Execution);
            let stage_key = if let ForwardingKind::Attachment(stage) = kind {
                if !stage.verification.matches_stage(stage.call_id)
                    || !stage.verification.binds(
                        draft,
                        claim_id,
                        &execution,
                        &session_id,
                        &expected.component,
                    )
                {
                    return Err(StoreError::Conflict);
                }
                Some(pickup_key(
                    (
                        &session_id,
                        &expected.component.control_id,
                        &expected.component.connection_id,
                    ),
                    draft,
                    route._execution_id,
                    claim_id,
                    stage.call_id,
                )?)
            } else {
                // Ordinary text admission cannot inherit a file grant.
                if !super::attachments::input_uploads!(connection, dialect, operation_id).is_empty()
                {
                    return Err(StoreError::InvalidTransition);
                }
                None
            };
            if let Some(previous) = delivery!(connection, dialect, operation_id) {
                // A changed execution is not permission to retry an old operation.
                if !previous.matches(route._execution_id, draft.target)
                    || previous.attachment_pickup_key != stage_key
                {
                    return Err(StoreError::Conflict);
                }
                return Ok(ConversationForwardingAdmission::Existing(
                    previous.delivery()?,
                ));
            }
            if row.source_state != "READY"
                || !super::authority::input_ready!(
                    connection,
                    dialect,
                    owner.computer_id,
                    Some(agent)
                )
            {
                return Err(StoreError::InvalidTransition);
            }
            super::continuation::require_continuation_order!(
                connection,
                dialect,
                id,
                route._execution_id,
                draft.target.snapshot.as_str(),
                draft.target.native_session.as_str()
            );
            super::input_queue::require_consumer!(connection, dialect, operation_id, claim_id);
            #[derive(diesel::QueryableByName)]
            struct AppliedProject {
                #[diesel(sql_type=Text)]
                owner_content: String,
                #[diesel(sql_type=Text)]
                sources_json: String,
                #[diesel(sql_type=Text)]
                rendered_document: String,
                #[diesel(sql_type=Nullable<Text>)]
                applied_snapshot: Option<String>,
                #[diesel(sql_type=Nullable<Text>)]
                applied_native_session: Option<String>,
                #[diesel(sql_type=Nullable<BigInt>)]
                applied_at: Option<i64>,
            }
            let current = system_prompts::selected_preparation!(connection, dialect, id)
                .ok_or(StoreError::InvalidTransition)?;
            if current.execution_id != Some(route._execution_id)
                || current.preparation_state != "READY"
            {
                return Err(StoreError::InvalidTransition);
            }
            let connection_id =
                EntityId::from_dto(EntityKind::Connection, &expected.component.connection_id)?;
            if super::project_refresh::external_input!(
                connection,
                dialect,
                agent,
                id,
                route._execution_id,
                draft.target.snapshot.as_str(),
                draft.target.native_session.as_str()
            )
            .is_some_and(|expected| {
                current.external_input_id != Some(expected)
                    || operation_id != expected
                    || current.ready_connection_id != Some(connection_id)
            }) {
                return Err(StoreError::InvalidTransition);
            }
            let selected_operation = current.operation_id;
            let selected = diesel::sql_query(dialect.query("SELECT owner_content,sources_json,rendered_document,applied_snapshot,applied_native_session,applied_at FROM project_instruction_evidence WHERE operation_id=? AND agent_id=? AND conversation_id=? AND execution_id=?"))
                .bind::<IdentitySql,_>(selected_operation).bind::<IdentitySql,_>(agent)
                .bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(route._execution_id)
                .get_result::<AppliedProject>(connection).await.optional()?.ok_or(StoreError::InvalidTransition)?;
            let originals: chapchoo_domain::ProjectInstructions =
                serde_json::from_str(&selected.sources_json).map_err(|_| StoreError::Integrity)?;
            originals.validate().map_err(|_| StoreError::Integrity)?;
            if originals.document() != selected.rendered_document
                || system_prompts::owner_content(&originals) != selected.owner_content
            {
                return Err(StoreError::Integrity);
            }
            if selected.applied_at.is_none()
                || selected.applied_snapshot.as_deref() != Some(draft.target.snapshot.as_str())
                || selected.applied_native_session.as_deref()
                    != Some(draft.target.native_session.as_str())
            {
                return Err(StoreError::InvalidTransition);
            }
            // NotStarted input survived only the first binding; replacement deletes it.
            if input
                .target
                .snapshot()
                .is_some_and(|snapshot| snapshot != &draft.target.snapshot)
            {
                return Err(StoreError::Conflict);
            }
            super::input_queue::require_consumer!(connection, dialect, operation_id, claim_id);
            let mount_identity = if let ForwardingKind::Attachment(stage) = kind {
                let mount = if stage.require_live_hosted_mount {
                    crate::kubernetes_mounts::require_live_hosted_mount!(
                        connection,
                        dialect,
                        route.computer_id,
                        expected.component.connection_id.as_str()
                    )
                } else {
                    None
                };
                let manifest = super::attachment_pickup::pending_manifest!(
                    connection,
                    dialect,
                    id,
                    operation_id
                );
                if !super::attachment_pickup::matches_manifest(&manifest, stage.measured) {
                    return Err(StoreError::Conflict);
                }
                mount.map(|proof| proof.ext4_root)
            } else {
                None
            };
            super::input_queue::require_consumer!(connection,dialect,operation_id,claim_id);
            if independent || matches!(kind, ForwardingKind::IndependentText) {
                if independent_text::publication_drained!(
                    connection,dialect,id,route._execution_id,draft.target.snapshot.as_str(),draft.target.native_session.as_str()
                ) {
                    return Err(StoreError::InvalidTransition);
                }
                let publication_id = EntityId::from_dto(EntityKind::ConversationOperation, claim_id)?;
                let inserted = diesel::sql_query(dialect.query(
                    "INSERT INTO conversation_input_text_grants(
                        conversation_id,operation_id,publication_id,execution_id,source_snapshot,
                        native_session_id,request_id,accepted_at,reply_work_key,submitted_text
                     )
                     SELECT conversation_id,id,?,?,?,?,request_id,accepted_at,reply_work_key,submitted_text
                     FROM conversation_inputs WHERE conversation_id=? AND id=?",
                ))
                .bind::<IdentitySql,_>(publication_id)
                .bind::<IdentitySql,_>(route._execution_id)
                .bind::<Text,_>(draft.target.snapshot.as_str())
                .bind::<Text,_>(draft.target.native_session.as_str())
                .bind::<IdentitySql,_>(id)
                .bind::<IdentitySql,_>(operation_id)
                .execute(connection)
                .await?;
                if inserted != 1 {
                    return Err(StoreError::Integrity);
                }
                if independent {
                    let now = crate::directory::database_now!(connection, dialect);
                    diesel::sql_query(dialect.query(
                        "INSERT INTO chat_input_dispatch_handoffs(publication_id,connection_id,expires_at)
                         VALUES(?,?,?)",
                    ))
                    .bind::<IdentitySql, _>(publication_id)
                    .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Connection, &expected.component.connection_id)?)
                    .bind::<BigInt, _>(now.saturating_add(2_000))
                    .execute(connection)
                    .await?;
                }
            }
            if independent && let ForwardingKind::Attachment(stage) = kind {
                diesel::sql_query(dialect.query(
                    "INSERT INTO chat_publication_file_sets(conversation_id,operation_id,stage_call_id,mount_identity)
                     VALUES(?,?,?,?)",
                ))
                .bind::<IdentitySql, _>(id)
                .bind::<IdentitySql, _>(operation_id)
                .bind::<Text, _>(stage.call_id)
                .bind::<Nullable<Binary>, _>(mount_identity.as_deref())
                .execute(connection)
                .await?;
                let copied = diesel::sql_query(dialect.query(
                    "INSERT INTO chat_publication_files(
                        conversation_id,operation_id,attachment_id,owner_user_id,ordinal,pending_object_id,size_bytes,sha256
                     )
                     SELECT r.conversation_id,r.operation_id,r.attachment_id,r.owner_user_id,r.ordinal,
                            p.object_id,p.size_bytes,p.sha256
                     FROM chat_request_files r JOIN chat_attachment_objects p
                       ON p.attachment_id=r.attachment_id AND p.namespace='PENDING' AND p.completed_at IS NOT NULL
                     WHERE r.conversation_id=? AND r.operation_id=?",
                ))
                .bind::<IdentitySql, _>(id)
                .bind::<IdentitySql, _>(operation_id)
                .execute(connection)
                .await?;
                if copied == 0 || copied != stage.measured.len() {
                    return Err(StoreError::Integrity);
                }
            }
            diesel::sql_query(dialect.query("INSERT INTO conversation_input_delivery(operation_id,execution_id,source_snapshot,native_session_id,delivery_state,attachment_pickup_key) VALUES(?,?,?,?,'POSSIBLE',?)"))
                .bind::<IdentitySql,_>(operation_id).bind::<IdentitySql,_>(route._execution_id)
                .bind::<Text,_>(draft.target.snapshot.as_str()).bind::<Text,_>(draft.target.native_session.as_str())
                .bind::<Nullable<Text>,_>(stage_key.as_deref())
                .execute(connection).await?;
            Ok(ConversationForwardingAdmission::Granted(
                ConversationForwardingGrant {
                    execution_id: execution,
                    connector_session_id: session_id,
                },
            ))
        })
    }
    /// Settle only from the dispatcher which positively observed that its
    /// one-effect grant never reached the Connector's native admission.
    /// The exact claim can outlive withdrawal solely as correlation evidence.
    /// Terminal queue state and removal of the unspent grant commit together.
    pub async fn reject_unforwarded_mac_input(
        &self,
        authority: &super::waiting::ConversationInputAuthority,
        execution: &str,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, &authority.agent_id)?;
        let conversation =
            EntityId::from_dto(EntityKind::Conversation, &authority.conversation_id)?;
        let operation = EntityId::from_dto(EntityKind::ConversationOperation, &authority.input_id)?;
        let claim = EntityId::from_dto(EntityKind::ConversationOperation, &authority.claim_id)?;
        let execution = EntityId::from_dto(EntityKind::Execution, execution)?;
        operation!(self, |connection, dialect| {
            let query = "SELECT i.id FROM conversation_inputs i
                JOIN conversations c ON c.id=i.conversation_id
                WHERE i.id=? AND i.conversation_id=? AND c.agent_id=?
                  AND i.consumer_claim_id=? AND i.mac_execution_id=?";
            let query = match dialect {
                Dialect::Postgres => format!("{query} FOR NO KEY UPDATE OF i"),
                Dialect::Sqlite => query.to_owned(),
            };
            let retained = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(operation)
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(claim)
                .bind::<IdentitySql, _>(execution)
                .get_result::<super::authority::LockedTeam>(connection)
                .await
                .optional()?;
            if retained.is_none() {
                return Ok(());
            }
            let changed = diesel::sql_query(dialect.query(
                "DELETE FROM conversation_input_delivery
                 WHERE operation_id=? AND execution_id=? AND delivery_state='POSSIBLE'",
            ))
            .bind::<IdentitySql, _>(operation)
            .bind::<IdentitySql, _>(execution)
            .execute(connection)
            .await?;
            if changed == 1 {
                let now = crate::directory::database_now!(connection, dialect);
                diesel::sql_query(dialect.query(
                    "UPDATE conversation_inputs SET queue_state='ERROR',readiness_waiting=FALSE,
                        consumer_claim_id=NULL,consumer_expires_at=0,
                        attachment_non_delivery_at=CASE WHEN EXISTS (
                            SELECT 1 FROM chat_attachments a WHERE a.input_id=conversation_inputs.id
                        ) THEN COALESCE(attachment_non_delivery_at,?) ELSE attachment_non_delivery_at END
                     WHERE id=?",
                ))
                    .bind::<BigInt,_>(now)
                    .bind::<IdentitySql,_>(operation)
                    .execute(connection).await?;
            }
            Ok(())
        })
    }

    /// Transport supplied a definite non-admission for this single sealed
    /// invocation. Revoke its retained payload, keeping the spent owner key.
    pub async fn reject_unforwarded_independent_input(
        &self,
        authority: &ConversationInputAuthority,
        execution: &str,
    ) -> Result<(), StoreError> {
        let (conversation, operation, claim, execution, agent) = (
            EntityId::from_dto(EntityKind::Conversation, &authority.conversation_id)?,
            EntityId::from_dto(EntityKind::ConversationOperation, &authority.input_id)?,
            EntityId::from_dto(EntityKind::ConversationOperation, &authority.claim_id)?,
            EntityId::from_dto(EntityKind::Execution, execution)?,
            EntityId::from_dto(EntityKind::Agent, &authority.agent_id)?,
        );
        operation!(self, notify_after events, |connection, dialect| {
            if super::waiting::queued_owned_agent!(connection, dialect, authority).is_none() {
                return Ok(());
            }
            let changed = diesel::sql_query(dialect.query(
                "UPDATE conversation_inputs SET queue_state='ERROR',readiness_waiting=FALSE,wake_predecessor=NULL,
                    consumer_claim_id=NULL,consumer_expires_at=0,failure_cause='TRANSPORT_UNAVAILABLE'
                 WHERE id=? AND conversation_id=? AND queue_state='PENDING' AND consumer_claim_id=?
                  AND EXISTS (SELECT 1 FROM chat_input_admissions a
                      WHERE a.id=conversation_inputs.id AND a.conversation_id=conversation_inputs.conversation_id
                        AND a.agent_id=? AND a.accepted_at IS NOT NULL)
                  AND EXISTS (SELECT 1 FROM conversation_input_text_grants g
                      WHERE g.conversation_id=conversation_inputs.conversation_id AND g.operation_id=conversation_inputs.id
                        AND g.publication_id=conversation_inputs.consumer_claim_id
                        AND g.execution_id=? AND g.first_message_id IS NULL)",
            ))
            .bind::<IdentitySql, _>(operation)
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(claim)
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(execution)
            .execute(connection)
            .await?;
            if changed == 1 {
                diesel::sql_query(dialect.query(
                    "DELETE FROM conversation_input_delivery WHERE operation_id=? AND execution_id=? AND delivery_state='POSSIBLE'",
                ))
                .bind::<IdentitySql, _>(operation)
                .bind::<IdentitySql, _>(execution)
                .execute(connection)
                .await?;
                diesel::sql_query(dialect.query(
                    "DELETE FROM conversation_input_text_grants
                     WHERE conversation_id=? AND operation_id=? AND publication_id=? AND first_message_id IS NULL",
                ))
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>(operation)
                .bind::<IdentitySql, _>(claim)
                .execute(connection)
                .await?;
                events.push(chapchoo_changes::Change::Conversation(authority.conversation_id.clone()));
            }
            Ok(())
        })
    }
    /// Successful native pickup ends pending-input ownership. The report ACK
    /// closes the operation; it is not a permanent delivery receipt.
    pub async fn complete_conversation_input_forwarding(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        outcome: &ConversationInputOutcome,
    ) -> Result<ConversationInputReportAcknowledgement, StoreError> {
        let (agent, id, operation_id) = ids(draft)?;
        let (state, message) = match outcome {
            ConversationInputOutcome::Inserted { native_message_id } => {
                if native_message_id.is_empty() || native_message_id.len() > 512 {
                    return Err(StoreError::InvalidInput);
                }
                ("INSERTED", Some(native_message_id.as_str()))
            }
            ConversationInputOutcome::Steered => ("STEERED", None),
            ConversationInputOutcome::Failed => ("FAILED", None),
        };
        operation!(self, notify Conversation(draft.conversation_id), |connection, dialect| {
            let row = super::records::source_conversation!(connection, dialect, source, id);
            let route = connector!(connection, dialect, source);
            current(&row, agent, draft.target)?;
            if independent_text::has_grant!(connection, dialect, id, operation_id) {
                return Err(StoreError::InvalidTransition);
            }
            let pending = diesel::sql_query(dialect.query(
                "SELECT id,conversation_id,request_id,target_snapshot,accepted_at FROM conversation_inputs WHERE id=? AND conversation_id=?",
            ))
            .bind::<IdentitySql, _>(operation_id)
            .bind::<IdentitySql, _>(id)
            .get_result::<super::inputs::InputReferenceRow>(connection)
            .await
            .optional()?;
            let consumed = !matches!(outcome, ConversationInputOutcome::Failed);
            if pending.is_none() {
                // A lost ACK may repeat a successful report after removal.
                // No pending operation remains to deliver, recover or replay.
                return if consumed {
                    #[derive(diesel::QueryableByName)]
                    struct ReceiptCount {
                        #[diesel(sql_type=BigInt)]
                        n: i64,
                        #[diesel(sql_type=BigInt)]
                        attachment_n: i64,
                    }
                    let receipts = diesel::sql_query(dialect.query(
                        "SELECT CAST(count(*) AS BIGINT) AS n, CAST(count(a.message_id) AS BIGINT) AS attachment_n
                         FROM conversation_messages m LEFT JOIN chat_attachment_input_receipts a ON a.message_id=m.id
                         WHERE m.conversation_id=? AND m.source_input_id=?",
                    ))
                    .bind::<IdentitySql, _>(id)
                    .bind::<IdentitySql, _>(operation_id)
                    .get_result::<ReceiptCount>(connection).await?;
                    if receipts.attachment_n != 0 {
                        // Only the exact attachment report can acknowledge this receipt.
                        return Err(StoreError::InvalidTransition);
                    }
                    Ok(if receipts.n > 0 {
                        ConversationInputReportAcknowledgement::Recorded
                    } else {
                        ConversationInputReportAcknowledgement::Closed
                    })
                } else {
                    Err(StoreError::NotFound)
                };
            }
            let previous = delivery!(connection, dialect, operation_id)
                .ok_or(StoreError::InvalidTransition)?;
            if !previous.matches(route._execution_id, draft.target) {
                return Err(StoreError::Conflict);
            }
            // A text result carries no Computer originals or staged ownership
            // evidence. Do not let it close or retire any part of a file input.
            if !super::attachments::input_uploads!(connection, dialect, operation_id).is_empty() {
                return Err(StoreError::InvalidTransition);
            }
            match previous.delivery()? {
                ConversationInputDelivery::Known(previous) if &previous == outcome => {
                    if !consumed {
                        return Ok(ConversationInputReportAcknowledgement::Closed);
                    }
                }
                ConversationInputDelivery::Known(_) => return Err(StoreError::Conflict),
                ConversationInputDelivery::PossibleForwarding => {}
            }
            if consumed {
                let receipt =
                    diesel::sql_query(dialect.query(
                        "SELECT * FROM conversation_inputs WHERE id=? AND conversation_id=?",
                    ))
                    .bind::<IdentitySql, _>(operation_id)
                    .bind::<IdentitySql, _>(id)
                    .get_result::<super::inputs::InputRow>(connection)
                    .await?
                    .receipt()?;
                #[derive(diesel::QueryableByName)]
                struct ExistingMessage {
                    #[diesel(sql_type=BigInt)]
                    n: i64,
                }
                let existing = diesel::sql_query(dialect.query(
                    "SELECT CAST(count(*) AS BIGINT) AS n FROM conversation_messages WHERE conversation_id=? AND source_input_id=?",
                ))
                .bind::<IdentitySql, _>(id)
                .bind::<IdentitySql, _>(operation_id)
                .get_result::<ExistingMessage>(connection)
                .await?;
                // Pre-queue installations already committed their accepted
                // receipts. Preserve those immutable identities and ordering.
                if existing.n == 0 {
                    let receipt_now = crate::directory::database_now!(connection, dialect);
                    super::messages::append_message!(
                        connection,
                        dialect,
                        id,
                        super::messages::MessageOrigin::User {
                            input: operation_id,
                            request_id: &receipt.request_id,
                            accepted_at: receipt.accepted_at
                        },
                        receipt.text,
                        receipt_now
                    );
                }
                diesel::sql_query(dialect.query(
                    "UPDATE conversation_work_items SET reply_ready=TRUE WHERE conversation_id=? AND reply_ready=FALSE
                     AND EXISTS (SELECT 1 FROM conversation_goals g WHERE g.conversation_id=conversation_work_items.conversation_id
                     AND g.goal_key=conversation_work_items.goal_key AND g.disposition IN ('active','waiting_for_input'))",
                ))
                .bind::<IdentitySql, _>(id)
                .execute(connection)
                .await?;
                diesel::sql_query(
                    dialect
                        .query("DELETE FROM conversation_inputs WHERE id=? AND conversation_id=?"),
                )
                .bind::<IdentitySql, _>(operation_id)
                .bind::<IdentitySql, _>(id)
                .execute(connection)
                .await?;
                return Ok(ConversationInputReportAcknowledgement::Recorded);
            }
            diesel::sql_query(dialect.query("UPDATE conversation_input_delivery SET delivery_state=?,native_message_id=? WHERE operation_id=?"))
                .bind::<Text,_>(state).bind::<Nullable<Text>,_>(message).bind::<IdentitySql,_>(operation_id)
                .execute(connection).await?;
            diesel::sql_query(
                dialect.query("UPDATE conversation_inputs SET queue_state='ERROR' WHERE id=?"),
            )
            .bind::<IdentitySql, _>(operation_id)
            .execute(connection)
            .await?;
            Ok(ConversationInputReportAcknowledgement::Closed)
        })
    }
    /// Receives only positive native pickup. This API cannot create a grant or
    /// authorize retry; the matched attachment grant must already exist.
    pub async fn complete_attachment_pickup(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        report: &AttachmentPickupCompletion<'_>,
    ) -> Result<ConversationInputReportAcknowledgement, StoreError> {
        let (agent, conversation, operation_id) = ids(draft)?;
        let native_id = report.inserted_native_message_id;
        if report.originals.is_empty()
            || native_id.is_empty()
            || native_id.len() > 512
            || native_id.contains('\0')
        {
            return Err(StoreError::InvalidInput);
        }
        let reported = report
            .originals
            .iter()
            .map(|original| {
                if (!original.path.is_empty()
                    && (!original.path.starts_with('/')
                        || !(2..=4096).contains(&original.path.len())))
                    || original.path.contains('\0')
                    || !(1..=64).contains(&original.identity_kind.len())
                    || original.identity_kind.contains('\0')
                    || !(1..=1024).contains(&original.volume_identity.len())
                    || !(1..=1024).contains(&original.file_identity.len())
                {
                    return Err(StoreError::InvalidInput);
                }
                EntityId::from_dto(EntityKind::ChatAttachment, original.attachment_id)
            })
            .collect::<Result<Vec<_>, _>>()?;
        operation!(self, notify Conversation(draft.conversation_id), |connection, dialect| {
            let row =
                super::records::source_conversation!(connection, dialect, source, conversation);
            let route = connector!(connection, dialect, source);
            current(&row, agent, draft.target)?;
            if independent_text::has_grant!(connection, dialect, conversation, operation_id) {
                return Err(StoreError::InvalidTransition);
            }
            let mac=diesel::sql_query(dialect.query("SELECT (kind='LOCAL') AS paused FROM computers WHERE id=?"))
                .bind::<IdentitySql,_>(route.computer_id).get_result::<crate::computers::Gate>(connection).await?.paused;
            if !report.originals.iter().all(|f| super::valid_original(mac,f.identity_kind,f.path,f.volume_identity,f.file_identity)) {
                return Err(StoreError::InvalidInput);
            }
            let key = pickup_key(
                (source.session_id, source.control_id, source.connection_id),
                draft,
                route._execution_id,
                report.claim_id,
                report.stage_call_id,
            )?;
            let retained = diesel::sql_query(dialect.query(
                "SELECT r.message_id,r.pickup_key,r.native_message_id FROM chat_attachment_input_receipts r JOIN conversation_messages m ON m.id=r.message_id WHERE m.conversation_id=? AND m.source_input_id=?",
            ))
            .bind::<IdentitySql,_>(conversation)
            .bind::<IdentitySql,_>(operation_id)
            .get_result::<RetainedPickup>(connection).await.optional()?;
            if let Some(receipt) = retained {
                if receipt.pickup_key.as_deref() != Some(key.as_str())
                    || receipt.native_message_id.as_deref() != Some(native_id)
                {
                    return Err(StoreError::Conflict);
                }
                let originals = diesel::sql_query(dialect.query(
                    "SELECT o.attachment_id,o.computer_id,o.original_path,o.identity_kind,o.volume_identity,o.file_identity
                     FROM chat_attachments a JOIN chat_attachment_originals o ON o.attachment_id=a.id
                     WHERE a.message_id=? ORDER BY a.ordinal",
                ))
                .bind::<IdentitySql,_>(receipt.message_id)
                .load::<RetainedOriginal>(connection).await?;
                if originals.len() != reported.len()
                    || !originals
                        .iter()
                        .zip(reported.iter().zip(report.originals))
                        .all(|(saved, (id, observed))| {
                            saved.attachment_id == *id
                                && saved.computer_id == route.computer_id
                                && saved.original_path == observed.path
                                && saved.identity_kind == observed.identity_kind
                                && saved.volume_identity == observed.volume_identity
                                && saved.file_identity == observed.file_identity
                        })
                {
                    return Err(StoreError::Conflict);
                }
                return Ok(ConversationInputReportAcknowledgement::Recorded);
            }
            let forwarding = delivery!(connection, dialect, operation_id)
                .ok_or(StoreError::InvalidTransition)?;
            if forwarding.attachment_pickup_key.as_deref() != Some(key.as_str())
                || !forwarding.matches(route._execution_id, draft.target)
                || forwarding.delivery()? != ConversationInputDelivery::PossibleForwarding
            {
                return Err(StoreError::Conflict);
            }
            // Do not require a still-live claim lease after the possible effect:
            // lost reachability after dispatch cannot roll the native turn back.
            let upload_ids = super::attachments::input_uploads!(connection, dialect, operation_id);
            if upload_ids != reported {
                return Err(StoreError::Conflict);
            }
            let receipt = diesel::sql_query(
                dialect.query("SELECT * FROM conversation_inputs WHERE id=? AND conversation_id=?"),
            )
            .bind::<IdentitySql, _>(operation_id)
            .bind::<IdentitySql, _>(conversation)
            .get_result::<super::inputs::InputRow>(connection)
            .await?
            .receipt()?;
            let receipt_now = crate::directory::database_now!(connection, dialect);
            let message = super::messages::append_message!(
                connection,
                dialect,
                conversation,
                super::messages::MessageOrigin::User {
                    input: operation_id,
                    request_id: &receipt.request_id,
                    accepted_at: receipt.accepted_at
                },
                receipt.text,
                receipt_now
            );
            let message = EntityId::from_dto(EntityKind::ConversationMessage, &message.id)?;
            diesel::sql_query(dialect.query(
                "INSERT INTO chat_attachment_input_receipts(message_id,target_snapshot,pickup_key,native_message_id,retry_of_input,retry_of_request)
                 SELECT ?,?,?,?,CASE WHEN attachment_retry_of_request IS NOT NULL THEN replaces_input_id END,
                     attachment_retry_of_request FROM conversation_inputs WHERE id=? AND conversation_id=?",
            )).bind::<IdentitySql,_>(message).bind::<Nullable<Text>,_>(receipt.target.snapshot().map(SnapshotId::as_str))
                .bind::<Text,_>(&key).bind::<Nullable<Text>,_>(Some(native_id))
                .bind::<IdentitySql,_>(operation_id).bind::<IdentitySql,_>(conversation)
                .execute(connection).await?;
            let moved = diesel::sql_query(dialect.query(
                "UPDATE chat_attachments SET input_id=NULL,message_id=? WHERE conversation_id=? AND input_id=?",
            )).bind::<IdentitySql,_>(message).bind::<IdentitySql,_>(conversation).bind::<IdentitySql,_>(operation_id)
                .execute(connection).await?;
            if moved != reported.len() {
                return Err(StoreError::Integrity);
            }
            for (id, original) in reported.iter().zip(report.originals) {
                diesel::sql_query(dialect.query(
                    "INSERT INTO chat_attachment_originals(attachment_id,message_id,computer_id,original_path,identity_kind,volume_identity,file_identity) VALUES(?,?,?,?,?,?,?)",
                )).bind::<IdentitySql,_>(*id).bind::<IdentitySql,_>(message).bind::<IdentitySql,_>(route.computer_id)
                    .bind::<Text,_>(original.path).bind::<Text,_>(original.identity_kind)
                    .bind::<Binary,_>(original.volume_identity).bind::<Binary,_>(original.file_identity)
                    .execute(connection).await?;
            }
            let retired = diesel::sql_query(dialect.query(
                "DELETE FROM chat_attachment_objects WHERE namespace='PENDING' AND completed_at IS NOT NULL
                 AND attachment_id IN (SELECT id FROM chat_attachments WHERE conversation_id=? AND message_id=?)",
            )).bind::<IdentitySql,_>(conversation).bind::<IdentitySql,_>(message).execute(connection).await?;
            if retired != reported.len() {
                return Err(StoreError::Integrity);
            }
            diesel::sql_query(dialect.query(
                "UPDATE conversation_work_items SET reply_ready=TRUE WHERE conversation_id=? AND reply_ready=FALSE
                 AND EXISTS (SELECT 1 FROM conversation_goals g WHERE g.conversation_id=conversation_work_items.conversation_id
                 AND g.goal_key=conversation_work_items.goal_key AND g.disposition IN ('active','waiting_for_input'))",
            )).bind::<IdentitySql,_>(conversation).execute(connection).await?;
            if diesel::sql_query(
                dialect.query("DELETE FROM conversation_inputs WHERE id=? AND conversation_id=?"),
            )
            .bind::<IdentitySql, _>(operation_id)
            .bind::<IdentitySql, _>(conversation)
            .execute(connection)
            .await?
                != 1
            {
                return Err(StoreError::Integrity);
            }
            Ok(ConversationInputReportAcknowledgement::Recorded)
        })
    }

    /// Queue-attempt failure is separate from native outcome evidence.
    pub async fn fail_conversation_input_attempt(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
    ) -> Result<(), StoreError> {
        self.fail_input_attempt(source, draft, None).await
    }
    pub async fn fail_independent_input_attempt(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        publication_id: &str,
    ) -> Result<(), StoreError> {
        let publication_id = EntityId::from_dto(EntityKind::ConversationOperation, publication_id)?;
        self.fail_input_attempt(source, draft, Some(publication_id))
            .await
    }
    async fn fail_input_attempt(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        publication_id: Option<EntityId>,
    ) -> Result<(), StoreError> {
        let (agent, id, operation) = ids(draft)?;
        operation!(self, notify Conversation(draft.conversation_id), |connection, dialect| {
            let row = super::records::source_conversation!(connection, dialect, source, id);
            let route = connector!(connection, dialect, source);
            current(&row, agent, draft.target)?;
            let grant = independent_text::text_grant!(connection, dialect, id, operation);
            match (grant, publication_id) {
                (Some(grant), Some(marker))
                    if grant.publication_id == marker
                        && grant.execution_id == route._execution_id
                        && grant.source_snapshot == draft.target.snapshot.as_str()
                        && grant.native_session_id == draft.target.native_session.as_str() => {}
                (None, None) => {}
                _ => return Err(StoreError::Conflict),
            }
            let previous = delivery!(connection, dialect, operation);
            let Some(previous) = previous else {
                return if diesel::sql_query(dialect.query(
                    "SELECT id,conversation_id,request_id,target_snapshot,accepted_at FROM conversation_inputs WHERE id=? AND conversation_id=?",
                ))
                .bind::<IdentitySql, _>(operation).bind::<IdentitySql, _>(id)
                .get_result::<super::inputs::InputReferenceRow>(connection).await.optional()?.is_none() {
                    Ok(())
                } else { Err(StoreError::InvalidTransition) };
            };
            if !previous.matches(route._execution_id, draft.target) {
                return Err(StoreError::Conflict);
            }
            if previous.attachment_pickup_key.is_some() && publication_id.is_none() {
                // Neither a generic attempt error nor its transport is proof of
                // non-delivery; leave possible attachment forwarding untouched.
                return Err(StoreError::InvalidTransition);
            }
            let failure = if publication_id.is_some() {
                "UPDATE conversation_inputs SET queue_state='ERROR',readiness_waiting=FALSE,wake_predecessor=NULL,
                   failure_cause=COALESCE(failure_cause,'MISSING_DELIVERY_EVIDENCE'),consumer_claim_id=NULL,consumer_expires_at=0
                 WHERE id=? AND conversation_id=? AND queue_state='PENDING'"
            } else {
                "UPDATE conversation_inputs SET queue_state='ERROR' WHERE id=? AND conversation_id=?"
            };
            diesel::sql_query(dialect.query(failure))
                .bind::<IdentitySql, _>(operation).bind::<IdentitySql, _>(id).execute(connection).await?;
            Ok(())
        })
    }
    /// None is missing evidence, never proof of non-delivery or authority to resend.
    pub async fn conversation_input_delivery<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        agent_id: &str,
        conversation_id: &str,
        operation_id: &str,
        now: i64,
    ) -> Result<Option<ConversationInputDelivery>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let id = EntityId::from_dto(EntityKind::Conversation, conversation_id)?;
        let operation_id = EntityId::from_dto(EntityKind::ConversationOperation, operation_id)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let _ = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            let row = conversation!(connection, dialect, id);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let pending: Result<_, StoreError> =
                async { Ok(input!(connection, dialect, id, operation_id)) }.await;
            match pending {
                Ok(_) => {
                    return delivery!(connection, dialect, operation_id)
                        .map(|row| row.delivery())
                        .transpose();
                }
                Err(StoreError::NotFound) => {}
                Err(error) => return Err(error),
            }
            let retained = diesel::sql_query(dialect.query(
                "SELECT r.message_id,r.pickup_key,r.native_message_id
                 FROM chat_attachment_input_receipts r JOIN conversation_messages m ON m.id=r.message_id
                 WHERE m.conversation_id=? AND m.source_input_id=? AND m.role='USER'",
            ))
            .bind::<IdentitySql, _>(id)
            .bind::<IdentitySql, _>(operation_id)
            .get_result::<RetainedPickup>(connection)
            .await
            .optional()?;
            if let Some(retained) = retained {
                return match retained.native_message_id {
                    Some(native_message_id)
                        if !native_message_id.is_empty() && native_message_id.len() <= 512 =>
                    {
                        Ok(Some(ConversationInputDelivery::Known(
                            ConversationInputOutcome::Inserted { native_message_id },
                        )))
                    }
                    Some(_) => Err(StoreError::Integrity),
                    None => Ok(None),
                };
            }
            Err(StoreError::NotFound)
        })
    }
}
