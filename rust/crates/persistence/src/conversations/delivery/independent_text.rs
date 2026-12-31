//! Records verified native insertions independently of the outgoing queue.

use super::*;

macro_rules! has_grant {
    ($connection:expr, $dialect:expr, $conversation:expr, $operation:expr) => {{
        #[derive(diesel::QueryableByName)]
        struct ExistingGrant {
            #[diesel(sql_type = diesel::sql_types::Bool)]
            present: bool,
        }
        diesel::sql_query($dialect.query(
            "SELECT EXISTS (SELECT 1 FROM conversation_input_text_grants
             WHERE conversation_id=? AND operation_id=?) AS present",
        ))
        .bind::<IdentitySql, _>($conversation)
        .bind::<IdentitySql, _>($operation)
        .get_result::<ExistingGrant>($connection)
        .await?
        .present
    }};
}
pub(super) use has_grant;

macro_rules! text_grant {
    ($connection:expr, $dialect:expr, $conversation:expr, $operation:expr) => {{
        diesel::sql_query($dialect.query(
            "SELECT g.publication_id,g.execution_id,g.source_snapshot,g.native_session_id,
                    g.request_id,g.accepted_at,(g.first_message_id IS NULL) AS awaiting_first_result,
                    g.first_message_id
             FROM conversation_input_text_grants g
             WHERE g.conversation_id=? AND g.operation_id=?",
        ))
        .bind::<IdentitySql, _>($conversation)
        .bind::<IdentitySql, _>($operation)
        .get_result::<TextGrant>($connection)
        .await
        .optional()?
    }};
}
pub(super) use text_grant;

macro_rules! publication_drained {
    ($connection:expr, $dialect:expr, $conversation:expr, $execution:expr, $snapshot:expr, $native:expr) => {{
        diesel::sql_query($dialect.query(
            "SELECT EXISTS(SELECT 1 FROM chat_input_publication_drains
               WHERE conversation_id=? AND execution_id=? AND source_snapshot=? AND native_session_id=?) AS ready",
        ))
        .bind::<IdentitySql, _>($conversation)
        .bind::<IdentitySql, _>($execution)
        .bind::<Text, _>($snapshot)
        .bind::<Text, _>($native)
        .get_result::<$crate::conversations::authority::InputReadiness>($connection)
        .await?
        .ready
    }};
}
pub(super) use publication_drained;

impl Store {
    /// Retain a quiescent producer's completed journal inventory while its
    /// original execution still owns authentication.
    pub async fn seal_input_publication_drain(
        &self,
        source: &crate::ConnectorSource<'_>,
        scope: &super::super::ConversationMessageScope<'_>,
        execution: &str,
        target: &ConversationDeliveryTarget,
        settled_count: i64,
    ) -> Result<(), StoreError> {
        if settled_count < 0 {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, scope.agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, scope.conversation_id)?;
        let execution = EntityId::from_dto(EntityKind::Execution, execution)?;
        operation!(self, |connection, dialect| {
            let row = crate::conversations::records::source_conversation!(
                connection,
                dialect,
                source,
                conversation
            );
            let route = connector!(connection, dialect, source);
            current(&row, agent, target)?;
            if !route.independent_input || route._execution_id != execution {
                return Err(StoreError::InvalidTransition);
            }
            #[derive(diesel::QueryableByName)]
            struct Count {
                #[diesel(sql_type=BigInt)]
                settled_count: i64,
            }
            let snapshot = target.snapshot.as_str();
            let native = target.native_session.as_str();
            let durable = diesel::sql_query(dialect.query(
                "SELECT CAST(count(*) AS BIGINT) AS settled_count
                 FROM conversation_input_results r JOIN conversation_input_text_grants g
                   ON g.conversation_id=r.conversation_id AND g.operation_id=r.operation_id
                 WHERE g.conversation_id=? AND g.execution_id=? AND g.source_snapshot=? AND g.native_session_id=?",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(execution)
            .bind::<Text, _>(snapshot)
            .bind::<Text, _>(native)
            .get_result::<Count>(connection)
            .await?;
            if durable.settled_count != settled_count {
                return Err(StoreError::Conflict);
            }
            let stored = diesel::sql_query(dialect.query(
                "INSERT INTO chat_input_publication_drains(
                    conversation_id,execution_id,connection_id,source_snapshot,native_session_id,settled_count
                 ) VALUES(?,?,?,?,?,?) ON CONFLICT(conversation_id,execution_id,source_snapshot,native_session_id)
                 DO UPDATE SET settled_count=excluded.settled_count
                 WHERE chat_input_publication_drains.settled_count=excluded.settled_count
                   AND chat_input_publication_drains.connection_id=excluded.connection_id",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(execution)
            .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Connection, source.connection_id)?)
            .bind::<Text, _>(snapshot)
            .bind::<Text, _>(native)
            .bind::<BigInt, _>(settled_count)
            .execute(connection)
            .await?;
            if stored != 1 {
                return Err(StoreError::Conflict);
            }
            Ok(())
        })
    }

    pub async fn retire_drained_input_publications(&self) -> Result<usize, StoreError> {
        operation!(self, |connection, dialect| {
            Ok(diesel::sql_query(dialect.query(
                "DELETE FROM conversation_input_text_grants WHERE publication_id IN (
                    SELECT g.publication_id FROM conversation_input_text_grants g
                    JOIN chat_input_publication_drains d ON d.conversation_id=g.conversation_id
                      AND d.execution_id=g.execution_id AND d.source_snapshot=g.source_snapshot
                      AND d.native_session_id=g.native_session_id
                    JOIN computer_executions e ON e.id=d.execution_id AND e.retired_at IS NOT NULL
                    WHERE NOT EXISTS(SELECT 1 FROM conversation_inputs i WHERE i.id=g.operation_id AND i.queue_state='PENDING')
                    ORDER BY g.publication_id LIMIT 32
                 )",
            )).execute(connection).await?)
        })
    }
    /// Commit the exact producer event, its receipt and matching request closure
    /// together. The grant outlives the outgoing row and retains the original
    /// payload until its first verified receipt.
    pub async fn record_independent_text_insertion(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        insertion: IndependentTextInsertion<'_>,
    ) -> Result<String, StoreError> {
        self.record_independent_insertion(source, draft, insertion, None)
            .await
    }

    pub async fn record_independent_attachment_insertion(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        report: IndependentAttachmentInsertion<'_>,
    ) -> Result<String, StoreError> {
        self.record_independent_insertion(
            source,
            draft,
            report.insertion,
            Some((report.stage_call_id, report.originals)),
        )
        .await
    }

    async fn record_independent_insertion(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        insertion: IndependentTextInsertion<'_>,
        attachment: Option<(&str, &[PickedUpOriginal<'_>])>,
    ) -> Result<String, StoreError> {
        let (agent, conversation, operation_id) = ids(draft)?;
        let publication_id =
            EntityId::from_dto(EntityKind::ConversationOperation, insertion.publication_id)?;
        let (kind, event_id) = match insertion.event {
            NativeInputEvent::Item(item) => ("ITEM", item),
            NativeInputEvent::JournalEntry(entry) => ("JOURNAL", entry),
        };
        if event_id.is_empty() || event_id.len() > 512 || event_id.contains('\0') {
            return Err(StoreError::InvalidInput);
        }
        let snapshot = draft.target.snapshot.as_str();
        let session = draft.target.native_session.as_str();
        operation!(self, notify_after events, |connection, dialect| {
            let row = crate::conversations::records::source_conversation!(
                connection, dialect, source, conversation
            );
            let route = connector!(connection, dialect, source);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let grant = text_grant!(connection, dialect, conversation, operation_id)
                .ok_or(StoreError::NotFound)?;
            if grant.publication_id != publication_id
                || grant.execution_id != route._execution_id
                || grant.source_snapshot != snapshot
                || grant.native_session_id != session
            {
                return Err(StoreError::Conflict);
            }
            #[derive(diesel::QueryableByName)]
            struct Stage {
                #[diesel(sql_type = Text)]
                stage_call_id: String,
                #[diesel(sql_type = Nullable<Binary>)]
                mount_identity: Option<Vec<u8>>,
            }
            #[derive(diesel::QueryableByName)]
            struct File {
                #[diesel(sql_type = IdentitySql)]
                attachment_id: EntityId,
                #[diesel(sql_type = IdentitySql)]
                owner_user_id: EntityId,
                #[diesel(sql_type = BigInt)]
                ordinal: i64,
            }
            let stage = diesel::sql_query(dialect.query(
                "SELECT stage_call_id,mount_identity FROM chat_publication_file_sets WHERE conversation_id=? AND operation_id=?",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(operation_id)
            .get_result::<Stage>(connection)
            .await
            .optional()?;
            let file_result = match (stage, attachment) {
                (None, None) => None,
                (Some(stage), Some((call, originals))) if stage.stage_call_id == call => {
                    let files = diesel::sql_query(dialect.query(
                        "SELECT attachment_id,owner_user_id,ordinal FROM chat_publication_files
                         WHERE conversation_id=? AND operation_id=? ORDER BY ordinal",
                    ))
                    .bind::<IdentitySql, _>(conversation)
                    .bind::<IdentitySql, _>(operation_id)
                    .load::<File>(connection)
                    .await?;
                    if files.is_empty() || files.len() != originals.len() {
                        return Err(StoreError::Conflict);
                    }
                    let mac = diesel::sql_query(dialect.query(
                        "SELECT (kind='LOCAL') AS paused FROM computers WHERE id=?",
                    ))
                    .bind::<IdentitySql, _>(route.computer_id)
                    .get_result::<crate::computers::Gate>(connection)
                    .await?
                    .paused;
                    for (file, original) in files.iter().zip(originals) {
                        if EntityId::from_dto(EntityKind::ChatAttachment, original.attachment_id)? != file.attachment_id
                            || original.path.len() > 4096 || original.path.contains('\0')
                            || original.identity_kind.is_empty() || original.identity_kind.len() > 64
                            || original.identity_kind.contains('\0')
                            || !(1..=1024).contains(&original.volume_identity.len())
                            || !(1..=1024).contains(&original.file_identity.len())
                            || stage.mount_identity.as_deref().is_some_and(|mount|
                                original.identity_kind != crate::kubernetes_mounts::KUBERNETES_ORIGINAL
                                    || original.volume_identity != mount)
                            || !super::super::valid_original(
                                mac, original.identity_kind, original.path,
                                original.volume_identity, original.file_identity,
                            )
                        {
                            return Err(StoreError::Conflict);
                        }
                    }
                    if let Some(first) = grant.first_message_id {
                        let retained = diesel::sql_query(dialect.query(
                            "SELECT attachment_id,computer_id,original_path,identity_kind,volume_identity,file_identity
                             FROM chat_result_files WHERE conversation_id=? AND message_id=? ORDER BY ordinal",
                        ))
                        .bind::<IdentitySql, _>(conversation)
                        .bind::<IdentitySql, _>(first)
                        .load::<RetainedOriginal>(connection)
                        .await?;
                        if retained.len() != files.len()
                            || !retained.iter().zip(files.iter().zip(originals)).all(|(saved, (file, actual))|
                                saved.attachment_id == file.attachment_id
                                && saved.computer_id == route.computer_id
                                && saved.original_path == actual.path
                                && saved.identity_kind == actual.identity_kind
                                && saved.volume_identity == actual.volume_identity
                                && saved.file_identity == actual.file_identity)
                        {
                            return Err(StoreError::Conflict);
                        }
                    }
                    Some((files, originals))
                }
                _ => return Err(StoreError::Conflict),
            };
            let previous = diesel::sql_query(dialect.query(
                "SELECT operation_id,message_id FROM conversation_input_results
                 WHERE conversation_id=? AND source_snapshot=? AND native_session_id=?
                   AND event_kind=? AND event_id=?",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<Text, _>(snapshot)
            .bind::<Text, _>(session)
            .bind::<Text, _>(kind)
            .bind::<Text, _>(event_id)
            .get_result::<InputResultRow>(connection)
            .await
            .optional()?;
            if let Some(previous) = previous {
                if previous.operation_id != operation_id {
                    return Err(StoreError::Conflict);
                }
                return Ok(previous.message_id.to_dto(EntityKind::ConversationMessage));
            }
            if publication_drained!(connection, dialect, conversation, route._execution_id, snapshot, session) {
                return Err(StoreError::InvalidTransition);
            }
            #[derive(diesel::QueryableByName)]
            struct TextBody {
                #[diesel(sql_type = Text)]
                body: String,
            }
            let payload = diesel::sql_query(dialect.query(
                "SELECT COALESCE(g.submitted_text,m.body) AS body
                 FROM conversation_input_text_grants g
                 LEFT JOIN conversation_messages m
                   ON m.id=g.first_message_id AND m.conversation_id=g.conversation_id
                 WHERE g.conversation_id=? AND g.operation_id=?",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(operation_id)
            .get_result::<TextBody>(connection)
            .await?;
            let now = crate::directory::database_now!(connection, dialect);
            let body = ConversationText::parse(payload.body).map_err(|_| StoreError::Integrity)?;
            let receipt = crate::conversations::messages::append_message!(
                connection,
                dialect,
                conversation,
                crate::conversations::messages::MessageOrigin::User {
                    input: operation_id,
                    request_id: &grant.request_id,
                    accepted_at: grant.accepted_at
                },
                body,
                now
            );
            let message = EntityId::from_dto(EntityKind::ConversationMessage, &receipt.id)?;
            diesel::sql_query(dialect.query(
                "INSERT INTO conversation_input_results(
                    conversation_id,source_snapshot,native_session_id,event_kind,event_id,operation_id,message_id
                 ) VALUES(?,?,?,?,?,?,?)",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<Text, _>(snapshot)
            .bind::<Text, _>(session)
            .bind::<Text, _>(kind)
            .bind::<Text, _>(event_id)
            .bind::<IdentitySql, _>(operation_id)
            .bind::<IdentitySql, _>(message)
            .execute(connection)
            .await?;
            if let Some((files, originals)) = file_result {
                for (file, original) in files.iter().zip(originals) {
                    diesel::sql_query(dialect.query(
                        "INSERT INTO chat_result_files(
                            conversation_id,message_id,attachment_id,owner_user_id,ordinal,computer_id,
                            original_path,identity_kind,volume_identity,file_identity
                         ) VALUES(?,?,?,?,?,?,?,?,?,?)",
                    ))
                    .bind::<IdentitySql, _>(conversation)
                    .bind::<IdentitySql, _>(message)
                    .bind::<IdentitySql, _>(file.attachment_id)
                    .bind::<IdentitySql, _>(file.owner_user_id)
                    .bind::<BigInt, _>(file.ordinal)
                    .bind::<IdentitySql, _>(route.computer_id)
                    .bind::<Text, _>(original.path)
                    .bind::<Text, _>(original.identity_kind)
                    .bind::<Binary, _>(original.volume_identity)
                    .bind::<Binary, _>(original.file_identity)
                    .execute(connection)
                    .await?;
                }
            }
            let consumed = diesel::sql_query(dialect.query(
                "DELETE FROM conversation_inputs WHERE conversation_id=? AND id=?",
            ))
            .bind::<IdentitySql, _>(conversation)
            .bind::<IdentitySql, _>(operation_id)
            .execute(connection)
            .await?;
            if grant.awaiting_first_result {
                diesel::sql_query(dialect.query(
                    "UPDATE conversation_input_text_grants SET submitted_text=NULL,first_message_id=?
                     WHERE conversation_id=? AND operation_id=?",
                ))
                .bind::<IdentitySql, _>(message)
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>(operation_id)
                .execute(connection)
                .await?;
                diesel::sql_query(dialect.query(
                    "UPDATE conversation_model_starts SET settlement='INSERTED',native_message_id=?
                     WHERE conversation_id=? AND operation_id=? AND execution_id=?
                       AND source_snapshot=? AND native_session_id=? AND settlement IS NULL",
                ))
                .bind::<Text, _>(event_id)
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>(operation_id)
                .bind::<IdentitySql, _>(route._execution_id)
                .bind::<Text, _>(snapshot)
                .bind::<Text, _>(session)
                .execute(connection)
                .await?;
            }
            if consumed == 1 {
                diesel::sql_query(dialect.query(
                    "UPDATE conversation_work_items SET reply_ready=TRUE
                     WHERE conversation_id=? AND reply_ready=FALSE AND goal_key=(
                         SELECT reply_work_key FROM conversation_input_text_grants
                         WHERE conversation_id=? AND operation_id=?
                     )
                     AND EXISTS (SELECT 1 FROM conversation_goals g WHERE g.conversation_id=conversation_work_items.conversation_id
                     AND g.goal_key=conversation_work_items.goal_key AND g.disposition='active')",
                ))
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>(conversation)
                .bind::<IdentitySql, _>(operation_id)
                .execute(connection)
                .await?;
            }
            events.push(chapchoo_changes::Change::Conversation(receipt.conversation_id));
            Ok(receipt.id)
        })
    }
}
