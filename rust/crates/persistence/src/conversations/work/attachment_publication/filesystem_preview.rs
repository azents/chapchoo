//! Exact private derivative ownership before physical filesystem writes.
use super::*;

pub(super) struct PreviewMember {
    batch: EntityId,
    pub(super) ordinal: usize,
    pub(super) attachment: EntityId,
    pub(super) object: EntityId,
}

pub struct ReservedAgentFilesystemPreview(PreviewMember);

impl fmt::Debug for ReservedAgentFilesystemPreview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReservedAgentFilesystemPreview([REDACTED])")
    }
}

impl ReservedAgentFilesystemPreview {
    pub fn object_key(&self) -> String {
        self.0.object.to_dto(EntityKind::ChatAttachmentObject)
    }
}

impl PreviewMember {
    pub(super) fn check(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
    ) -> Result<(), StoreError> {
        let attachment = preview_attachment(source, send, self.ordinal)?;
        if self.batch != send.batch || attachment != self.attachment {
            return Err(StoreError::Conflict);
        }
        Ok(())
    }
}

fn preview_attachment(
    source: &ConnectorSource<'_>,
    send: &PreparedAgentAttachmentSend,
    ordinal: usize,
) -> Result<EntityId, StoreError> {
    if send.route != [source.session_id, source.control_id, source.connection_id] {
        return Err(StoreError::Conflict);
    }
    send.files
        .get(ordinal)
        .filter(|(_, file)| file.needs_preview)
        .map(|(attachment, _)| *attachment)
        .ok_or(StoreError::InvalidInput)
}

macro_rules! lock_member {
    ($connection:ident, $dialect:ident, $ids:ident, $send:ident, $attachment:expr, $ordinal:expr) => {{
        const MEMBER: &str = "SELECT a.id FROM chat_attachments a JOIN chat_agent_attachment_stages s ON s.attachment_id=a.id
            WHERE a.id=? AND a.conversation_id=? AND a.uploader_user_id IS NULL AND a.input_id IS NULL
            AND a.message_id IS NULL AND s.batch_id=? AND s.ordinal=? AND s.needs_preview=TRUE";
        let sql = match $dialect {
            Dialect::Postgres => format!("{MEMBER} FOR UPDATE OF a"),
            Dialect::Sqlite => MEMBER.to_owned(),
        };
        diesel::sql_query($dialect.query(&sql))
            .bind::<IdentitySql,_>($attachment)
            .bind::<IdentitySql,_>($ids.conversation)
            .bind::<IdentitySql,_>($send.batch)
            .bind::<BigInt,_>(i64::try_from($ordinal).map_err(|_| StoreError::InvalidInput)?)
            .get_result::<crate::conversations::attachments::BoundUpload>($connection)
            .await.optional()?.ok_or(StoreError::InvalidTransition)?;
    }};
}
pub(super) use lock_member;

impl Store {
    /// Reserve one derivative key, not permission to publish a Chat message.
    pub async fn reserve_agent_filesystem_preview(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
        ordinal: usize,
    ) -> Result<ReservedAgentFilesystemPreview, StoreError> {
        Ok(ReservedAgentFilesystemPreview(
            self.reserve_agent_preview_member(source, send, ordinal, None)
                .await?,
        ))
    }

    pub(super) async fn reserve_agent_preview_member(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
        ordinal: usize,
        issue_window_millis: Option<i64>,
    ) -> Result<PreviewMember, StoreError> {
        let attachment = preview_attachment(source, send, ordinal)?;
        let ids = &send.ids;
        operation!(self, |connection, dialect| {
            let _ = publication_owner!(connection, dialect, source, &send.target, ids);
            lock_member!(connection, dialect, ids, send, attachment, ordinal);
            let now = crate::directory::database_now!(connection, dialect);
            let object = EntityId::generate(now)?;
            let deadline = issue_window_millis
                .map(|millis| {
                    now.checked_add(millis)
                        .filter(|&end| end > now)
                        .ok_or(StoreError::InvalidInput)
                })
                .transpose()?;
            let context = deadline.map(|_| "\"Reserved\"");
            // Skip the insert entirely for a previously reserved member.
            // SQLite's immutable-slot trigger runs before conflict handling.
            let inserted = diesel::sql_query(dialect.query(
                "INSERT INTO chat_attachment_objects(object_id,attachment_id,namespace,write_started_at,write_context,s3_issue_before)
                 SELECT ?,?,'PREVIEW',?,?,? WHERE NOT EXISTS (
                     SELECT 1 FROM chat_attachment_objects WHERE attachment_id=? AND namespace='PREVIEW'
                 )",
            ))
            .bind::<IdentitySql,_>(object).bind::<IdentitySql,_>(attachment)
            .bind::<BigInt,_>(now).bind::<Nullable<Text>,_>(context).bind::<Nullable<BigInt>,_>(deadline)
            .bind::<IdentitySql,_>(attachment).execute(connection).await?;
            if inserted != 1 {
                return Err(StoreError::Conflict);
            }
            Ok(PreviewMember {
                batch: send.batch,
                ordinal,
                attachment,
                object,
            })
        })
    }

    /// Check ownership after the adapter takes its physical filesystem fence.
    pub async fn check_agent_filesystem_preview_write(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
        preview: &ReservedAgentFilesystemPreview,
    ) -> Result<(), StoreError> {
        self.agent_filesystem_preview(source, send, preview, None)
            .await
    }

    /// Record the adapter's verified derivative without changing Work or Chat.
    pub async fn finalize_agent_filesystem_preview(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
        preview: &ReservedAgentFilesystemPreview,
        verified: &VerifiedPendingBytes,
    ) -> Result<(), StoreError> {
        self.agent_filesystem_preview(source, send, preview, Some(verified))
            .await
    }

    async fn agent_filesystem_preview(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
        preview: &ReservedAgentFilesystemPreview,
        verified: Option<&VerifiedPendingBytes>,
    ) -> Result<(), StoreError> {
        let preview = &preview.0;
        preview.check(source, send)?;
        let attachment = preview.attachment;
        let ids = &send.ids;
        operation!(self, |connection, dialect| {
            let _ = publication_owner!(connection, dialect, source, &send.target, ids);
            lock_member!(connection, dialect, ids, send, attachment, preview.ordinal);
            const OBJECT: &str = "object_id=? AND attachment_id=? AND namespace='PREVIEW' AND completed_at IS NULL AND write_context IS NULL";
            if let Some(verified) = verified {
                let size =
                    i64::try_from(verified.size_bytes).map_err(|_| StoreError::InvalidInput)?;
                if size == 0 {
                    return Err(StoreError::InvalidInput);
                }
                let now = crate::directory::database_now!(connection, dialect);
                let changed = diesel::sql_query(dialect.query(&format!(
                    "UPDATE chat_attachment_objects SET completed_at=?,size_bytes=?,sha256=? WHERE {OBJECT}",
                )))
                .bind::<BigInt,_>(now).bind::<BigInt,_>(size)
                .bind::<Binary,_>(verified.sha256.as_slice())
                .bind::<IdentitySql,_>(preview.object).bind::<IdentitySql,_>(attachment)
                .execute(connection).await?;
                if changed != 1 {
                    return Err(StoreError::InvalidTransition);
                }
            } else {
                diesel::sql_query(dialect.query(&format!(
                    "SELECT object_id AS id FROM chat_attachment_objects WHERE {OBJECT}",
                )))
                .bind::<IdentitySql, _>(preview.object)
                .bind::<IdentitySql, _>(attachment)
                .get_result::<crate::conversations::attachments::BoundUpload>(connection)
                .await
                .optional()?
                .ok_or(StoreError::InvalidTransition)?;
            }
            Ok(())
        })
    }
}
