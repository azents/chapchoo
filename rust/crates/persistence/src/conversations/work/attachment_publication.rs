//! Ownership and atomic commit for an explicit Agent send with files.
use super::*;
use diesel::sql_types::Bool;

/// Metadata observed by the authorized preparation owner from an open file.
/// Neither the path nor the identity values constitute authority by themselves.
pub struct AgentAttachmentFile {
    pub display_name: String,
    pub original_path: String,
    pub size_bytes: u64,
    pub identity_kind: String,
    pub volume_identity: Vec<u8>,
    pub file_identity: Vec<u8>,
    pub needs_preview: bool,
}

impl fmt::Debug for AgentAttachmentFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AgentAttachmentFile([REDACTED])")
    }
}

/// The logical invocation owner, never constructed from a remote identifier.
pub struct PreparedAgentAttachmentSend {
    ids: PublicationIds,
    target: ConversationDeliveryTarget,
    route: [String; 3],
    require_live_mount: bool,
    batch: EntityId,
    action: SendAction,
    tasks: Option<String>,
    files: Vec<(EntityId, AgentAttachmentFile)>,
}

impl fmt::Debug for PreparedAgentAttachmentSend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PreparedAgentAttachmentSend([REDACTED])")
    }
}

#[derive(PartialEq, Eq)]
struct PublicationIds {
    agent: EntityId,
    conversation: EntityId,
    execution: EntityId,
    launch: EntityId,
}

impl PublicationIds {
    fn parse(scope: &AttachmentPublicationScope<'_>) -> Result<Self, StoreError> {
        Ok(Self {
            agent: EntityId::from_dto(EntityKind::Agent, scope.recipient.agent_id)?,
            conversation: EntityId::from_dto(
                EntityKind::Conversation,
                scope.recipient.conversation_id,
            )?,
            execution: EntityId::from_dto(EntityKind::Execution, scope.execution_id)?,
            launch: EntityId::from_dto(
                EntityKind::ConversationOperation,
                scope.launch_operation_id,
            )?,
        })
    }
}

macro_rules! publication_owner {
    ($connection:ident, $dialect:ident, $source:ident, $target:expr, $ids:ident) => {{
        let conversation = $ids.conversation;
        let row = source_conversation!($connection, $dialect, $source, conversation);
        crate::conversations::delivery::current(&row, $ids.agent, $target)?;
        if !matches!(row.source()?, ConversationSource::Ready { .. }) {
            return Err(StoreError::InvalidTransition);
        }
        let route = connector!($connection, $dialect, $source);
        if route._execution_id != $ids.execution {
            return Err(StoreError::Conflict);
        }
        crate::conversations::continuation::require_current_launch!(
            $connection,
            $dialect,
            conversation,
            $ids.execution,
            $ids.launch
        );
        route.computer_id
    }};
}

macro_rules! check_publication_mount {
    ($connection:expr, $dialect:expr, $computer:expr, $source:expr, $files:expr) => {{
        if let Some(proof) = crate::kubernetes_mounts::require_live_hosted_mount!(
            $connection,
            $dialect,
            $computer,
            $source.connection_id
        ) {
            if $files.any(|file: &AgentAttachmentFile| {
                file.identity_kind != crate::kubernetes_mounts::KUBERNETES_ORIGINAL
                    || file.volume_identity != proof.ext4_root
                    || file.file_identity.len() != 12
            }) {
                return Err(StoreError::InvalidTransition);
            }
        }
    }};
}

mod filesystem_preview;
pub use filesystem_preview::ReservedAgentFilesystemPreview;
mod s3_preview;
pub use s3_preview::{IssuedAgentS3Preview, ReservedAgentS3Preview, SettledAgentS3Preview};

#[derive(diesel::QueryableByName)]
struct Stage {
    #[diesel(sql_type=IdentitySql)]
    attachment_id: EntityId,
    #[diesel(sql_type=BigInt)]
    ordinal: i64,
    #[diesel(sql_type=Bool)]
    needs_preview: bool,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    preview_id: Option<EntityId>,
    #[diesel(sql_type=Nullable<BigInt>)]
    preview_completed_at: Option<i64>,
    #[diesel(sql_type=Nullable<Text>)]
    preview_write_context: Option<String>,
}

fn valid_file(file: &AgentAttachmentFile) -> bool {
    !file.display_name.trim().is_empty()
        && file.display_name.len() <= 1024
        && !file.display_name.chars().any(char::is_control)
        && (file.original_path.is_empty()
            || (file.original_path.starts_with('/')
                && (2..=4096).contains(&file.original_path.len())))
        && !file.original_path.contains('\0')
        && (1..=64).contains(&file.identity_kind.len())
        && !file.identity_kind.contains('\0')
        && (1..=1024).contains(&file.volume_identity.len())
        && (1..=1024).contains(&file.file_identity.len())
}

impl Store {
    /// Read-only preflight. The caller must still own the active local launch.
    pub async fn check_attachment_publication_scope(
        &self,
        source: &ConnectorSource<'_>,
        scope: &AttachmentPublicationScope<'_>,
    ) -> Result<(), StoreError> {
        self.check_attachment_publication_scope_for_storage(source, scope, false)
            .await
    }

    pub async fn check_attachment_publication_scope_for_storage(
        &self,
        source: &ConnectorSource<'_>,
        scope: &AttachmentPublicationScope<'_>,
        hosted: bool,
    ) -> Result<(), StoreError> {
        let ids = PublicationIds::parse(scope)?;
        operation!(self, |connection, dialect| {
            let computer = publication_owner!(connection, dialect, source, scope.target, ids);
            if hosted {
                crate::kubernetes_mounts::require_live_hosted_mount!(
                    connection,
                    dialect,
                    computer,
                    source.connection_id
                );
            }
            Ok(())
        })
    }

    /// Revalidate a request's claimed scope against the exact owned batch,
    /// then validate the current backend route and launch.
    pub async fn check_agent_attachment_preparation(
        &self,
        source: &ConnectorSource<'_>,
        scope: &AttachmentPublicationScope<'_>,
        send: &PreparedAgentAttachmentSend,
    ) -> Result<(), StoreError> {
        let ids = PublicationIds::parse(scope)?;
        if ids != send.ids
            || *scope.target != send.target
            || send.route != [source.session_id, source.control_id, source.connection_id]
        {
            return Err(StoreError::Conflict);
        }
        operation!(self, |connection, dialect| {
            let computer = publication_owner!(connection, dialect, source, scope.target, ids);
            if send.require_live_mount {
                check_publication_mount!(
                    connection,
                    dialect,
                    computer,
                    source,
                    send.files.iter().map(|(_, file)| file)
                );
            }
            let members = diesel::sql_query(dialect.query(
                "SELECT a.id FROM chat_agent_attachment_stages s JOIN chat_attachments a ON a.id=s.attachment_id
                 WHERE s.batch_id=? AND a.conversation_id=? AND a.input_id IS NULL AND a.message_id IS NULL
                 AND a.uploader_user_id IS NULL ORDER BY s.ordinal",
            ))
            .bind::<IdentitySql,_>(send.batch).bind::<IdentitySql,_>(ids.conversation)
            .load::<crate::conversations::attachments::BoundUpload>(connection).await?;
            if !members
                .into_iter()
                .map(|member| member.id)
                .eq(send.files.iter().map(|(id, _)| *id))
            {
                return Err(StoreError::InvalidTransition);
            }
            Ok(())
        })
    }

    /// Reserve the full ordered metadata set; this publishes no message or Work.
    /// This boundary does not open files or verify physical launch liveness.
    pub async fn reserve_agent_attachment_send(
        &self,
        source: &ConnectorSource<'_>,
        scope: AttachmentPublicationScope<'_>,
        action: SendAction,
        files: Vec<AgentAttachmentFile>,
    ) -> Result<PreparedAgentAttachmentSend, StoreError> {
        self.reserve_configured_agent_attachment_send(source, scope, action, files, None, false)
            .await
    }

    /// Reserve the complete invocation against the selected live Blob settings.
    /// The exact preparation owns settlement even if admission later closes.
    pub async fn reserve_checked_agent_attachment_send(
        &self,
        source: &ConnectorSource<'_>,
        scope: AttachmentPublicationScope<'_>,
        action: SendAction,
        files: Vec<AgentAttachmentFile>,
        admission: &crate::BlobAdmission<'_>,
        require_live_mount: bool,
    ) -> Result<PreparedAgentAttachmentSend, StoreError> {
        self.reserve_configured_agent_attachment_send(
            source,
            scope,
            action,
            files,
            Some(admission),
            require_live_mount,
        )
        .await
    }

    async fn reserve_configured_agent_attachment_send(
        &self,
        source: &ConnectorSource<'_>,
        scope: AttachmentPublicationScope<'_>,
        action: SendAction,
        files: Vec<AgentAttachmentFile>,
        admission: Option<&crate::BlobAdmission<'_>>,
        require_live_mount: bool,
    ) -> Result<PreparedAgentAttachmentSend, StoreError> {
        if action.message().is_none() || files.is_empty() || !files.iter().all(valid_file) {
            return Err(StoreError::InvalidInput);
        }
        let sizes = files.iter().map(|file| file.size_bytes).collect::<Vec<_>>();
        let tasks = prepare_send_work(&action)?;
        let ids = PublicationIds::parse(&scope)?;
        let control = EntityId::from_dto(EntityKind::ControlInstance, source.control_id)?;
        let (batch, members) = operation!(self, |connection, dialect| {
            let computer = publication_owner!(connection, dialect, source, scope.target, ids);
            let mac = diesel::sql_query(
                dialect.query("SELECT (kind='LOCAL') AS paused FROM computers WHERE id=?"),
            )
            .bind::<IdentitySql, _>(computer)
            .get_result::<crate::computers::Gate>(connection)
            .await?
            .paused;
            if !files.iter().all(|f| {
                crate::conversations::valid_original(
                    mac,
                    &f.identity_kind,
                    &f.original_path,
                    &f.volume_identity,
                    &f.file_identity,
                )
            }) {
                return Err(StoreError::InvalidInput);
            }
            if require_live_mount {
                check_publication_mount!(connection, dialect, computer, source, files.iter());
            }
            let limits = crate::attachment_limits::lock_attachment_limits!(connection, dialect);
            limits.check_new_message(&sizes)?;
            if let Some(admission) = admission {
                crate::blob_settings::require_blob_admission!(
                    connection,
                    dialect,
                    &self.cipher,
                    admission.overrides,
                    Some(admission.selection)
                );
            }
            let now = crate::directory::database_now!(connection, dialect);
            let batch = EntityId::generate(now)?;
            let mut members = Vec::with_capacity(files.len());
            for (ordinal, file) in files.iter().enumerate() {
                let attachment = EntityId::generate(now)?;
                let ordinal = i64::try_from(ordinal).map_err(|_| StoreError::InvalidInput)?;
                diesel::sql_query(dialect.query(
                    "INSERT INTO chat_attachments(id,conversation_id,display_name) VALUES(?,?,?)",
                ))
                .bind::<IdentitySql, _>(attachment)
                .bind::<IdentitySql, _>(ids.conversation)
                .bind::<Text, _>(&file.display_name)
                .execute(connection)
                .await?;
                diesel::sql_query(dialect.query(
                    "INSERT INTO chat_agent_attachment_stages(attachment_id,batch_id,ordinal,needs_preview,owner_control_id) VALUES(?,?,?,?,?)",
                ))
                .bind::<IdentitySql,_>(attachment).bind::<IdentitySql,_>(batch)
                .bind::<BigInt,_>(ordinal).bind::<Bool,_>(file.needs_preview)
                .bind::<IdentitySql,_>(control)
                .execute(connection).await?;
                members.push(attachment);
            }
            Ok((batch, members))
        })?;
        Ok(PreparedAgentAttachmentSend {
            ids,
            target: scope.target.clone(),
            route: [
                source.session_id.into(),
                source.control_id.into(),
                source.connection_id.into(),
            ],
            require_live_mount,
            batch,
            action,
            tasks,
            files: members.into_iter().zip(files).collect(),
        })
    }

    /// End the exact unpublished owner after cancellation or loss of the
    /// launch. The opaque preparation grants cleanup of its staging only,
    /// not access to originals or deletion of a committed receipt.
    pub async fn abandon_agent_attachment_send(
        &self,
        send: &PreparedAgentAttachmentSend,
    ) -> Result<usize, StoreError> {
        let id = send.ids.conversation;
        operation!(self, |connection, dialect| {
            let mut removed = 0;
            for (attachment, _) in &send.files {
                // Acquire member rows in the same order as commit. The
                // ownership predicate is rechecked after a concurrent commit
                // releases its lock, so a published member cannot be removed.
                removed += diesel::sql_query(dialect.query(
                    "DELETE FROM chat_attachments
                     WHERE id=? AND conversation_id=? AND uploader_user_id IS NULL
                     AND input_id IS NULL AND message_id IS NULL
                     AND EXISTS(SELECT 1 FROM chat_agent_attachment_stages
                         WHERE batch_id=? AND attachment_id=chat_attachments.id)",
                ))
                .bind::<IdentitySql, _>(*attachment)
                .bind::<IdentitySql, _>(id)
                .bind::<IdentitySql, _>(send.batch)
                .execute(connection)
                .await?;
            }
            if removed != 0 && removed != send.files.len() {
                return Err(StoreError::Conflict);
            }
            Ok(removed)
        })
    }

    /// A restarted Control cannot resume an invocation owned by the old
    /// registration. Its irreversible withdrawal also fences publication.
    /// Retire the exact unpublished set; remote write evidence is unchanged.
    pub async fn retire_withdrawn_agent_attachment_sends(
        &self,
        limit: i64,
    ) -> Result<usize, StoreError> {
        if !(1..=1000).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        #[derive(diesel::QueryableByName)]
        struct Batch {
            #[diesel(sql_type = IdentitySql)]
            batch_id: EntityId,
            #[diesel(sql_type = IdentitySql)]
            owner_control_id: EntityId,
        }
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let lock = match dialect {
                Dialect::Postgres => " FOR UPDATE OF c SKIP LOCKED",
                Dialect::Sqlite => "",
            };
            let batches = diesel::sql_query(dialect.query(&format!(
                "SELECT s.batch_id,s.owner_control_id FROM chat_agent_attachment_stages s
                 JOIN control_instances c ON c.id=s.owner_control_id
                 WHERE s.ordinal=0 AND (c.draining=TRUE OR c.expires_at<=?)
                 ORDER BY s.owner_control_id,s.batch_id LIMIT ?{lock}"
            )))
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(limit)
            .load::<Batch>(connection)
            .await?;
            let mut retired = 0;
            for batch in batches {
                let removed = diesel::sql_query(dialect.query(
                    "DELETE FROM chat_attachments WHERE uploader_user_id IS NULL
                     AND input_id IS NULL AND message_id IS NULL
                     AND id IN (
                         SELECT s.attachment_id FROM chat_agent_attachment_stages s
                         JOIN control_instances c ON c.id=s.owner_control_id
                         WHERE s.batch_id=? AND c.id=? AND (c.draining=TRUE OR c.expires_at<=?)
                     )",
                ))
                .bind::<IdentitySql, _>(batch.batch_id)
                .bind::<IdentitySql, _>(batch.owner_control_id)
                .bind::<BigInt, _>(now)
                .execute(connection)
                .await?;
                retired += usize::from(removed != 0);
            }
            Ok(retired)
        })
    }

    /// Commit once with the exact same route and launch; no replay on lost ACK.
    pub async fn commit_agent_attachment_send(
        &self,
        source: &ConnectorSource<'_>,
        send: &PreparedAgentAttachmentSend,
    ) -> Result<ConversationMessageReceipt, StoreError> {
        if send.route != [source.session_id, source.control_id, source.connection_id] {
            return Err(StoreError::Conflict);
        }
        let ids = &send.ids;
        let id = ids.conversation;
        let action = &send.action;
        let tasks = &send.tasks;
        let text = action.message().ok_or(StoreError::Integrity)?;
        let sizes = send
            .files
            .iter()
            .map(|(_, file)| file.size_bytes)
            .collect::<Vec<_>>();
        operation!(self, notify Conversation(ids.conversation.to_dto(EntityKind::Conversation)), |connection, dialect| {
            let computer = publication_owner!(connection, dialect, source, &send.target, ids);
            if send.require_live_mount {
                check_publication_mount!(
                    connection,
                    dialect,
                    computer,
                    source,
                    send.files.iter().map(|(_, file)| file)
                );
            }
            let limits = crate::attachment_limits::lock_attachment_limits!(connection, dialect);
            limits.check_new_message(&sizes)?;
            let rows = diesel::sql_query(dialect.query(
                "SELECT s.attachment_id,s.ordinal,s.needs_preview,p.object_id AS preview_id,
                    p.completed_at AS preview_completed_at,p.write_context AS preview_write_context
                 FROM chat_agent_attachment_stages s JOIN chat_attachments a ON a.id=s.attachment_id
                 LEFT JOIN chat_attachment_objects p ON p.attachment_id=a.id AND p.namespace='PREVIEW'
                 WHERE s.batch_id=? AND a.conversation_id=? AND a.input_id IS NULL AND a.message_id IS NULL
                    AND a.uploader_user_id IS NULL
                 ORDER BY s.ordinal",
            )).bind::<IdentitySql,_>(send.batch).bind::<IdentitySql,_>(id)
                .load::<Stage>(connection).await?;
            if rows.len() != send.files.len() {
                return Err(StoreError::InvalidTransition);
            }
            for (ordinal, (row, (attachment, file))) in rows.iter().zip(&send.files).enumerate() {
                let preview_ready = match row.preview_write_context.as_deref() {
                    None => row.preview_completed_at.is_some(),
                    Some(context) => {
                        row.preview_completed_at.is_some()
                            && matches!(
                                serde_json::from_str(context),
                                Ok(super::super::PendingS3Write::Published { .. })
                            )
                    }
                };
                if row.attachment_id != *attachment
                    || usize::try_from(row.ordinal).ok() != Some(ordinal)
                    || row.needs_preview != file.needs_preview
                    || if file.needs_preview {
                        !preview_ready
                    } else {
                        row.preview_id.is_some()
                    }
                {
                    return Err(StoreError::InvalidTransition);
                }
            }
            let now = crate::directory::database_now!(connection, dialect);
            apply_send_work!(connection, dialect, id, now, action, tasks);
            let receipt = append_message!(connection, dialect, id, MessageOrigin::Agent, text, now);
            let message = EntityId::from_dto(EntityKind::ConversationMessage, &receipt.id)?;
            for (row, (_, file)) in rows.iter().zip(&send.files) {
                let changed = diesel::sql_query(dialect.query(
                    "UPDATE chat_attachments SET message_id=?,ordinal=?
                     WHERE id=? AND conversation_id=? AND input_id IS NULL AND message_id IS NULL",
                ))
                .bind::<IdentitySql, _>(message)
                .bind::<BigInt, _>(row.ordinal)
                .bind::<IdentitySql, _>(row.attachment_id)
                .bind::<IdentitySql, _>(id)
                .execute(connection)
                .await?;
                if changed != 1 {
                    return Err(StoreError::Conflict);
                }
                diesel::sql_query(dialect.query(
                    "INSERT INTO chat_attachment_originals(attachment_id,message_id,computer_id,original_path,identity_kind,volume_identity,file_identity)
                     VALUES(?,?,?,?,?,?,?)",
                ))
                .bind::<IdentitySql,_>(row.attachment_id).bind::<IdentitySql,_>(message)
                .bind::<IdentitySql,_>(computer).bind::<Text,_>(&file.original_path)
                .bind::<Text,_>(&file.identity_kind).bind::<Binary,_>(&file.volume_identity)
                .bind::<Binary,_>(&file.file_identity).execute(connection).await?;
            }
            let removed = diesel::sql_query(
                dialect.query("DELETE FROM chat_agent_attachment_stages WHERE batch_id=?"),
            )
            .bind::<IdentitySql, _>(send.batch)
            .execute(connection)
            .await?;
            if removed != rows.len() {
                return Err(StoreError::Conflict);
            }
            Ok(receipt)
        })
    }
}
