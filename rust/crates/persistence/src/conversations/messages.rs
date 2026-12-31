//! Conversation-owned chat is independent of native sources and delivery cleanup.
use super::records::source_conversation;
use super::*;
use crate::ConnectorSource;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationMessageRole {
    User,
    Agent,
}
#[derive(Clone, PartialEq, Eq)]
pub struct ConversationMessageReceipt {
    pub id: String,
    pub conversation_id: String,
    pub role: ConversationMessageRole,
    pub receipt_order: i64,
    pub received_at: i64,
    pub source_input_id: Option<String>,
    pub source_input_request_id: Option<String>,
    pub original_accepted_at: Option<i64>,
}
pub struct ConversationMessageMetadata {
    pub receipt: ConversationMessageReceipt,
    pub bytes: i64,
    pub attachments: Vec<ConversationMessageAttachment>,
    /// Snapshot of the bounded mutable speech text at metadata selection.
    pub caption_body: Option<String>,
}
#[derive(Debug)]
pub struct ConversationMessageAttachment {
    pub id: String,
    pub display_name: String,
    pub has_saved_preview: bool,
}
pub struct ConversationMessageScope<'a> {
    pub agent_id: &'a str,
    pub conversation_id: &'a str,
}
#[derive(Debug)]
pub struct ChatPreviewScope<'a> {
    pub conversation: ConversationMessageScope<'a>,
    pub attachment_id: &'a str,
    pub message_id: Option<&'a str>,
    pub input_id: Option<&'a str>,
}
#[derive(PartialEq, Eq)]
pub struct StoredChatPreview {
    pub object_key: String,
    pub size_bytes: u64,
    pub sha256: [u8; 32],
    pub version_id: Option<String>,
}
impl std::fmt::Debug for StoredChatPreview {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StoredChatPreview")
            .finish_non_exhaustive()
    }
}
#[derive(diesel::QueryableByName)]
struct PreviewRow {
    #[diesel(sql_type = IdentitySql)]
    object_id: EntityId,
    #[diesel(sql_type = BigInt)]
    size_bytes: i64,
    #[diesel(sql_type = Binary)]
    sha256: Vec<u8>,
    #[diesel(sql_type = Nullable<Text>)]
    write_context: Option<String>,
}
/// Newer pages remain inside the finite head observed by their first page.
#[derive(Debug, Clone, Copy)]
pub enum ConversationMessageWindow {
    Latest,
    Before(i64),
    After { order: i64, through: Option<i64> },
}
#[derive(Debug)]
pub struct CurrentMessagePageRequest<'a> {
    pub agent_id: &'a str,
    pub team_id: Option<&'a str>,
    pub expected_conversation_id: Option<&'a str>,
    pub exact_conversation_id: Option<&'a str>,
    pub cached_head: Option<(i64, &'a str)>,
    pub window: ConversationMessageWindow,
    pub limit: i64,
}
#[derive(Debug)]
pub struct CurrentMessagePage {
    pub conversation_id: Option<String>,
    pub region: ConversationMessageRegion,
    pub reset: bool,
    pub cache_verified: bool,
}

pub struct ConversationMessageRegion {
    pub messages: Vec<ConversationMessageMetadata>,
    pub through: i64,
}

const MESSAGE_PAGE_BODY_BYTES: i64 = 2 * 1024 * 1024;

#[derive(diesel::QueryableByName)]
struct MessageBodyRow {
    #[diesel(sql_type = Text)]
    body: String,
}
pub struct ConversationMessageRead<'a> {
    pub scope: ConversationMessageScope<'a>,
    pub message_id: &'a str,
    pub offset: u32,
    pub length: u32,
}
pub struct ConversationMessageChunk {
    pub bytes: Vec<u8>,
    pub offset: u32,
    pub total_bytes: i64,
}
/// Constructed by the component caller from its sealed native-owner binding.
/// Native readiness/IDs do not provide another authorization factor.
pub struct PublishConversationMessage<'a> {
    pub agent_id: &'a str,
    pub conversation_id: &'a str,
    pub text: &'a ConversationText,
}
macro_rules! safe_debug { ($($name:ty),+) => { $(impl fmt::Debug for $name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(concat!(stringify!($name), "([REDACTED])")) }
})+ }; }
safe_debug!(
    ConversationMessageReceipt,
    ConversationMessageMetadata,
    ConversationMessageScope<'_>,
    ConversationMessageRegion,
    ConversationMessageRead<'_>,
    ConversationMessageChunk,
    PublishConversationMessage<'_>
);

#[derive(Clone, Copy)]
pub(super) enum MessageOrigin<'a> {
    User {
        input: EntityId,
        request_id: &'a str,
        accepted_at: i64,
    },
    Agent,
}
#[derive(diesel::QueryableByName)]
pub(super) struct MessageOrder {
    #[diesel(sql_type=BigInt)]
    pub(super) last_order: i64,
}
macro_rules! allocate_message_order {
    ($connection:expr,$dialect:expr,$conversation:expr) => {{
        use $crate::conversations::messages::MessageOrder;
        let conversation = $conversation;
        diesel::sql_query($dialect.query("INSERT INTO conversation_message_heads(conversation_id,last_order) VALUES(?,0) ON CONFLICT(conversation_id) DO NOTHING"))
            .bind::<IdentitySql,_>(conversation).execute($connection).await?;
        // The UPDATE owns the allocation row until the whole operation commits.
        // Rollback restores both the allocation head and the immutable message.
        diesel::sql_query($dialect.query("UPDATE conversation_message_heads SET last_order=last_order+1 WHERE conversation_id=? AND last_order<9223372036854775807 RETURNING last_order"))
            .bind::<IdentitySql,_>(conversation).get_result::<MessageOrder>($connection).await.optional()?.ok_or(StoreError::InvalidTransition)?.last_order
    }};
}
pub(super) use allocate_message_order;
macro_rules! append_message {
    ($connection:expr,$dialect:expr,$conversation:expr,$origin:expr,$text:expr,$now:expr) => {{
        use $crate::conversations::messages::MessageOrigin;
        let conversation = $conversation;
        let now = $now;
        let message = EntityId::generate(now)?;
        let (role, stored_role, input, source_request, original_accepted_at) = match $origin {
            MessageOrigin::User { input, request_id, accepted_at } =>
                (ConversationMessageRole::User,"USER",Some(input),Some(request_id),Some(accepted_at)),
            MessageOrigin::Agent => (ConversationMessageRole::Agent,"AGENT",None,None,None),
        };
        let order = $crate::conversations::messages::allocate_message_order!($connection,$dialect,conversation);
        diesel::sql_query($dialect.query("INSERT INTO conversation_messages(id,conversation_id,role,body,receipt_order,received_at,source_input_id,source_input_request_id,original_accepted_at) VALUES(?,?,?,?,?,?,?,?,?)"))
            .bind::<IdentitySql,_>(message).bind::<IdentitySql,_>(conversation)
            .bind::<Text,_>(stored_role).bind::<Text,_>($text.as_str())
            .bind::<BigInt,_>(order).bind::<BigInt,_>(now)
            .bind::<Nullable<IdentitySql>,_>(input).bind::<Nullable<Text>,_>(source_request).bind::<Nullable<BigInt>,_>(original_accepted_at)
            .execute($connection).await?;
        if role == ConversationMessageRole::Agent {
            $crate::conversations::notification_delivery::enroll_message!($connection,$dialect,conversation,message,now);
        }
        ConversationMessageReceipt { id: message.to_dto(EntityKind::ConversationMessage),
            conversation_id: conversation.to_dto(EntityKind::Conversation), role,
            receipt_order: order, received_at: now,
            source_input_id: input.map(|id| id.to_dto(EntityKind::ConversationOperation)),
            source_input_request_id: source_request.map(str::to_owned), original_accepted_at }
    }};
}
pub(super) use append_message;

#[derive(diesel::QueryableByName)]
struct MetadataRow {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=Text)]
    role: String,
    #[diesel(sql_type=BigInt)]
    receipt_order: i64,
    #[diesel(sql_type=BigInt)]
    received_at: i64,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    source_input_id: Option<EntityId>,
    #[diesel(sql_type=Nullable<Text>)]
    source_input_request_id: Option<String>,
    #[diesel(sql_type=Nullable<BigInt>)]
    original_accepted_at: Option<i64>,
    #[diesel(sql_type=BigInt)]
    bytes: i64,
    #[diesel(sql_type=Nullable<Text>)]
    caption_body: Option<String>,
}
impl MetadataRow {
    fn metadata(self, conversation: EntityId) -> Result<ConversationMessageMetadata, StoreError> {
        let role = match self.role.as_str() {
            "USER" => ConversationMessageRole::User,
            "AGENT" => ConversationMessageRole::Agent,
            _ => return Err(StoreError::Integrity),
        };
        Ok(ConversationMessageMetadata {
            receipt: ConversationMessageReceipt {
                id: self.id.to_dto(EntityKind::ConversationMessage),
                conversation_id: conversation.to_dto(EntityKind::Conversation),
                role,
                receipt_order: self.receipt_order,
                received_at: self.received_at,
                source_input_id: self
                    .source_input_id
                    .map(|id| id.to_dto(EntityKind::ConversationOperation)),
                original_accepted_at: self.original_accepted_at,
                source_input_request_id: self.source_input_request_id,
            },
            bytes: self.bytes,
            attachments: Vec::new(),
            caption_body: self.caption_body,
        })
    }
}
#[derive(diesel::QueryableByName)]
struct AttachmentRow {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = BigInt)]
    receipt_order: i64,
    #[diesel(sql_type = Text)]
    display_name: String,
    #[diesel(sql_type = diesel::sql_types::Bool)]
    has_saved_preview: bool,
}
#[derive(diesel::QueryableByName)]
struct BodyChunk {
    #[diesel(sql_type=Binary)]
    bytes: Vec<u8>,
    #[diesel(sql_type=BigInt)]
    total_bytes: i64,
}
impl Store {
    /// Read the exact, already selected receipt range in one authorized database operation.
    pub async fn conversation_message_bodies<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        scope: &ConversationMessageScope<'_>,
        messages: &[ConversationMessageMetadata],
        now: i64,
    ) -> Result<Option<Vec<String>>, StoreError> {
        let (Some(first), Some(last)) = (messages.first(), messages.last()) else {
            return Ok(Some(Vec::new()));
        };
        let bytes = messages
            .iter()
            .try_fold(0_i64, |total, message| total.checked_add(message.bytes));
        if bytes.is_none_or(|bytes| bytes > MESSAGE_PAGE_BODY_BYTES) {
            return Ok(None);
        }
        let actor = actor.into();
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        operation!(self, |connection, dialect| {
            let _ = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            if conversation!(connection, dialect, conversation).agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let mut values = diesel::sql_query(dialect.query(
                "SELECT body FROM conversation_chat_history WHERE conversation_id=? AND receipt_order BETWEEN ? AND ? ORDER BY receipt_order LIMIT 26",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<BigInt, _>(first.receipt.receipt_order)
            .bind::<BigInt, _>(last.receipt.receipt_order)
            .load::<MessageBodyRow>(connection)
            .await?;
            if values.len() != messages.len() {
                return Err(StoreError::Integrity);
            }
            for (row, metadata) in values.iter_mut().zip(messages) {
                if let Some(text) = &metadata.caption_body {
                    row.body.clone_from(text);
                }
                if i64::try_from(row.body.len()) != Ok(metadata.bytes) {
                    return Err(StoreError::Integrity);
                }
            }
            Ok(Some(values.into_iter().map(|row| row.body).collect()))
        })
    }
    /// Resolve only an owned, settled preview. No Computer or path authority.
    pub async fn chat_preview(
        &self,
        actor: &SecretDigest,
        scope: &ChatPreviewScope<'_>,
    ) -> Result<StoredChatPreview, StoreError> {
        self.chat_preview_owned(actor.into(), scope).await
    }

    pub async fn local_chat_preview(
        &self,
        owner: &crate::LocalOwner,
        scope: &ChatPreviewScope<'_>,
    ) -> Result<StoredChatPreview, StoreError> {
        self.chat_preview_owned(owner.into(), scope).await
    }

    async fn chat_preview_owned(
        &self,
        actor: crate::OwnerAdmission<'_>,
        scope: &ChatPreviewScope<'_>,
    ) -> Result<StoredChatPreview, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.conversation.agent_id)?;
        let conversation =
            EntityId::from_dto(EntityKind::Conversation, scope.conversation.conversation_id)?;
        let attachment = EntityId::from_dto(EntityKind::ChatAttachment, scope.attachment_id)?;
        let message = scope
            .message_id
            .map(|id| EntityId::from_dto(EntityKind::ConversationMessage, id))
            .transpose()?;
        let input = scope
            .input_id
            .map(|id| EntityId::from_dto(EntityKind::ConversationOperation, id))
            .transpose()?;
        if message.is_some() && input.is_some() {
            return Err(StoreError::InvalidInput);
        }
        let filesystem = matches!(actor, crate::OwnerAdmission::Local(_));
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let _ = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            if conversation!(connection, dialect, conversation).agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let row = diesel::sql_query(dialect.query(
                "SELECT p.object_id,p.size_bytes,p.sha256,p.write_context
                 FROM chat_attachments a JOIN chat_attachment_objects p ON p.attachment_id=a.id
                 WHERE a.conversation_id=? AND a.id=? AND p.namespace='PREVIEW'
                 AND p.completed_at IS NOT NULL AND (p.write_context IS NULL)=?
                 AND (EXISTS (
                        SELECT 1 FROM chat_message_file_links l WHERE l.attachment_id=a.id AND l.message_id=?
                      ) OR EXISTS (
                        SELECT 1 FROM chat_input_file_links l WHERE l.attachment_id=a.id AND l.operation_id=?
                      )
                      OR (? IS NULL AND ? IS NULL AND a.message_id IS NULL AND a.input_id IS NULL
                      AND NOT EXISTS (SELECT 1 FROM chat_spent_uploads r WHERE r.attachment_id=a.id)
                      AND a.uploader_user_id=? AND EXISTS(
                          SELECT 1 FROM chat_attachment_objects o WHERE o.attachment_id=a.id
                          AND o.namespace='PENDING' AND o.completed_at>?
                      )))",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(attachment)
            .bind::<diesel::sql_types::Bool, _>(filesystem)
            .bind::<Nullable<IdentitySql>, _>(message)
            .bind::<Nullable<IdentitySql>, _>(input)
            .bind::<Nullable<IdentitySql>, _>(message)
            .bind::<Nullable<IdentitySql>, _>(input)
            .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user)?)
            .bind::<BigInt, _>(now.saturating_sub(super::attachments::UNBOUND_UPLOAD_LIFETIME_MS))
            .get_result::<PreviewRow>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            let version_id = match row.write_context.as_deref() {
                Some(context) => match serde_json::from_str(context) {
                    Ok(super::PendingS3Write::Published { version_id }) => version_id,
                    _ => return Err(StoreError::Integrity),
                },
                None => None,
            };
            Ok(StoredChatPreview {
                object_key: row.object_id.to_dto(EntityKind::ChatAttachmentObject),
                size_bytes: u64::try_from(row.size_bytes).map_err(|_| StoreError::Integrity)?,
                sha256: row.sha256.try_into().map_err(|_| StoreError::Integrity)?,
                version_id,
            })
        })
    }

    /// Current domain authority for discovery, dispatch and protected disclosure.
    /// Native restoration/capture IDs are deliberately outside this boundary.
    pub async fn check_conversation_tool_scope(
        &self,
        source: &ConnectorSource<'_>,
        scope: &ConversationMessageScope<'_>,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        operation!(self, |connection, dialect| {
            let row = source_conversation!(connection, dialect, source, conversation);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            Ok(())
        })
    }

    /// One immutable domain receipt; no publication retry/replay key is accepted.
    pub async fn publish_conversation_message(
        &self,
        source: &ConnectorSource<'_>,
        draft: &PublishConversationMessage<'_>,
    ) -> Result<ConversationMessageReceipt, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, draft.agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, draft.conversation_id)?;
        operation!(self, notify Conversation(draft.conversation_id), |connection, dialect| {
            let row = source_conversation!(connection, dialect, source, conversation);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let now = crate::directory::database_now!(connection, dialect);
            Ok(append_message!(
                connection,
                dialect,
                conversation,
                MessageOrigin::Agent,
                draft.text,
                now
            ))
        })
    }

    pub async fn conversation_messages<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        scope: &ConversationMessageScope<'_>,
        window: ConversationMessageWindow,
        limit: i64,
        now: i64,
    ) -> Result<ConversationMessageRegion, StoreError> {
        Ok(self
            .message_region(
                actor.into(),
                CurrentMessagePageRequest {
                    agent_id: scope.agent_id,
                    team_id: None,
                    expected_conversation_id: Some(scope.conversation_id),
                    exact_conversation_id: None,
                    cached_head: None,
                    window,
                    limit,
                },
                false,
                now,
            )
            .await?
            .region)
    }

    pub async fn current_message_page<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        request: CurrentMessagePageRequest<'_>,
        now: i64,
    ) -> Result<CurrentMessagePage, StoreError> {
        self.message_region(actor.into(), request, true, now).await
    }

    async fn message_region(
        &self,
        actor: crate::OwnerAdmission<'_>,
        request: CurrentMessagePageRequest<'_>,
        current: bool,
        now: i64,
    ) -> Result<CurrentMessagePage, StoreError> {
        if !(1..=25).contains(&request.limit) {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, request.agent_id)?;
        let expected = request
            .expected_conversation_id
            .map(|id| EntityId::from_dto(EntityKind::Conversation, id))
            .transpose()?;
        operation!(self, |connection, dialect| {
            let owner = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            if let Some(team) = request.team_id
                && owner.team_id != EntityId::from_dto(EntityKind::Team, team)?
            {
                return Err(StoreError::NotFound);
            }
            let conversation = if current {
                diesel::sql_query(dialect.query(
                    "SELECT a.conversation_id AS id FROM agent_conversations a
                     JOIN conversations c ON c.id=a.conversation_id AND c.agent_id=a.agent_id
                     WHERE a.agent_id=?",
                ))
                .bind::<IdentitySql, _>(agent)
                .get_result::<super::authority::LockedTeam>(connection)
                .await
                .optional()?
                .map(|row| row._id)
            } else {
                let conversation = expected.ok_or(StoreError::InvalidInput)?;
                let row = conversation!(connection, dialect, conversation);
                if row.agent_id != agent {
                    return Err(StoreError::NotFound);
                }
                Some(conversation)
            };
            if let Some(exact) = request.exact_conversation_id
                && Some(EntityId::from_dto(EntityKind::Conversation, exact)?) != conversation
            {
                return Err(StoreError::NotFound);
            }
            let Some(conversation) = conversation else {
                return Ok(CurrentMessagePage {
                    conversation_id: None,
                    region: ConversationMessageRegion {
                        messages: Vec::new(),
                        through: 0,
                    },
                    reset: expected.is_some(),
                    cache_verified: false,
                });
            };
            let head = diesel::sql_query(dialect.query(
                "SELECT last_order FROM conversation_message_heads WHERE conversation_id=?",
            ))
            .bind::<IdentitySql, _>(conversation)
            .get_result::<MessageOrder>(connection)
            .await
            .optional()?
            .map_or(0, |row| row.last_order);
            let recent_speech_at = match (request.cached_head, request.window) {
                (Some((order, _)), _) => Some(order),
                (
                    None,
                    ConversationMessageWindow::After {
                        order,
                        through: None,
                    },
                ) => Some(order),
                _ => None,
            };
            // A bounded cached tail can contain mutable caption text.
            let reread_speech = if let Some(order) = recent_speech_at
                && order > 0
                && order <= head
            {
                diesel::sql_query(dialect.query(
                    "SELECT id FROM conversation_voice_captions
                     WHERE conversation_id=? AND receipt_order BETWEEN ? AND ? LIMIT 1",
                ))
                .bind::<IdentitySql, _>(conversation)
                .bind::<BigInt, _>(order.saturating_sub(24))
                .bind::<BigInt, _>(order)
                .get_result::<super::authority::LockedTeam>(connection)
                .await
                .optional()?
                .is_some()
            } else {
                false
            };
            let cache_verified = if !reread_speech
                && let Some((order, receipt_id)) = request.cached_head
                && expected == Some(conversation)
                && order > 0
                && order <= head
            {
                let receipt = EntityId::from_dto(EntityKind::ConversationMessage, receipt_id)?;
                diesel::sql_query(dialect.query(
                    "SELECT id FROM conversation_chat_history
                     WHERE conversation_id=? AND receipt_order=? AND id=?",
                ))
                .bind::<IdentitySql, _>(conversation)
                .bind::<BigInt, _>(order)
                .bind::<IdentitySql, _>(receipt)
                .get_result::<super::authority::LockedTeam>(connection)
                .await
                .optional()?
                .is_some()
            } else {
                false
            };
            let head_retreated = match request.window {
                ConversationMessageWindow::After { order, through } => {
                    if order < 0 || through.is_some_and(|end| end < order) {
                        return Err(StoreError::InvalidInput);
                    }
                    order > head || through.is_some_and(|end| end > head)
                }
                _ => false,
            };
            let reset = current
                && (expected != Some(conversation)
                    || head_retreated
                    || reread_speech
                    || request.cached_head.is_some() && !cache_verified);
            let window = if reset {
                ConversationMessageWindow::Latest
            } else {
                request.window
            };
            let (after, before, through, newer) = match window {
                ConversationMessageWindow::Latest => (0, None, head, false),
                ConversationMessageWindow::Before(order) if order > 0 => {
                    (0, Some(order), head, false)
                }
                ConversationMessageWindow::After { order, through } if order >= 0 => {
                    let through = through.unwrap_or(head);
                    if through < order || through > head {
                        return Err(StoreError::InvalidInput);
                    }
                    (order, None, through, true)
                }
                _ => return Err(StoreError::InvalidInput),
            };
            let bytes = match dialect {
                Dialect::Postgres => "octet_length(body)",
                Dialect::Sqlite => "length(CAST(body AS BLOB))",
            };
            let direction = if newer { "ASC" } else { "DESC" };
            let sql = format!(
                "SELECT id,role,receipt_order,received_at,source_input_id,source_input_request_id,original_accepted_at,CAST({bytes} AS BIGINT) AS bytes,caption_body FROM conversation_chat_history WHERE conversation_id=? AND receipt_order>? AND receipt_order<=? AND (? IS NULL OR receipt_order<?) ORDER BY receipt_order {direction} LIMIT ?"
            );
            let rows = diesel::sql_query(dialect.query(&sql))
                .bind::<IdentitySql, _>(conversation)
                .bind::<BigInt, _>(after)
                .bind::<BigInt, _>(through)
                .bind::<Nullable<BigInt>, _>(before)
                .bind::<Nullable<BigInt>, _>(before)
                .bind::<BigInt, _>(request.limit)
                .load::<MetadataRow>(connection)
                .await?;
            let mut messages = rows
                .into_iter()
                .map(|row| row.metadata(conversation))
                .collect::<Result<Vec<_>, _>>()?;
            if let (Some(first), Some(last)) = (messages.as_slice().first(), messages.last()) {
                let low = first.receipt.receipt_order.min(last.receipt.receipt_order);
                let high = first.receipt.receipt_order.max(last.receipt.receipt_order);
                let rows = diesel::sql_query(dialect.query(
                    "SELECT a.id,m.receipt_order,a.display_name,EXISTS(
                        SELECT 1 FROM chat_attachment_objects p
                        WHERE p.attachment_id=a.id AND p.namespace='PREVIEW' AND p.completed_at IS NOT NULL
                    ) AS has_saved_preview
                    FROM conversation_messages m JOIN chat_message_file_links l
                      ON l.conversation_id=m.conversation_id AND l.message_id=m.id
                    JOIN chat_attachments a ON a.id=l.attachment_id AND a.conversation_id=l.conversation_id
                    WHERE m.conversation_id=? AND m.receipt_order BETWEEN ? AND ?
                    ORDER BY m.receipt_order,l.ordinal",
                ))
                .bind::<IdentitySql,_>(conversation)
                .bind::<BigInt,_>(low)
                .bind::<BigInt,_>(high)
                .load::<AttachmentRow>(connection)
                .await?;
                let mut by_order = std::collections::BTreeMap::<_, Vec<_>>::new();
                for row in rows {
                    by_order.entry(row.receipt_order).or_default().push(
                        ConversationMessageAttachment {
                            id: row.id.to_dto(EntityKind::ChatAttachment),
                            display_name: row.display_name,
                            has_saved_preview: row.has_saved_preview,
                        },
                    );
                }
                for message in &mut messages {
                    message.attachments = by_order
                        .remove(&message.receipt.receipt_order)
                        .unwrap_or_default();
                }
            }
            if !newer {
                messages.reverse();
            }
            Ok(CurrentMessagePage {
                conversation_id: Some(conversation.to_dto(EntityKind::Conversation)),
                region: ConversationMessageRegion { messages, through },
                reset,
                cache_verified,
            })
        })
    }

    pub async fn conversation_message_chunk<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        read: &ConversationMessageRead<'_>,
        now: i64,
    ) -> Result<ConversationMessageChunk, StoreError> {
        if read.length == 0
            || read.length > 32 * 1024
            || i64::from(read.offset) + 1 > i64::from(i32::MAX)
        {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, read.scope.agent_id)?;
        let conversation =
            EntityId::from_dto(EntityKind::Conversation, read.scope.conversation_id)?;
        let message = EntityId::from_dto(EntityKind::ConversationMessage, read.message_id)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let _ = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            let row = conversation!(connection, dialect, conversation);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let sql = match dialect {
                Dialect::Postgres => {
                    "SELECT substring(convert_to(body,'UTF8') FROM CAST(? AS INTEGER) FOR CAST(? AS INTEGER)) AS bytes,CAST(octet_length(body) AS BIGINT) AS total_bytes FROM conversation_messages WHERE conversation_id=? AND id=?"
                }
                Dialect::Sqlite => {
                    "SELECT substr(CAST(body AS BLOB),?,?) AS bytes,CAST(length(CAST(body AS BLOB)) AS BIGINT) AS total_bytes FROM conversation_messages WHERE conversation_id=? AND id=?"
                }
            };
            let chunk = diesel::sql_query(dialect.query(sql))
                .bind::<BigInt, _>(i64::from(read.offset) + 1)
                .bind::<BigInt, _>(i64::from(read.length))
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>(message)
                .get_result::<BodyChunk>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            if i64::from(read.offset) > chunk.total_bytes {
                return Err(StoreError::InvalidInput);
            }
            Ok(ConversationMessageChunk {
                bytes: chunk.bytes,
                offset: read.offset,
                total_bytes: chunk.total_bytes,
            })
        })
    }
}
