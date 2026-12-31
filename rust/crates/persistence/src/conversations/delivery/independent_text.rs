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
                    g.request_id,g.accepted_at,(g.first_message_id IS NULL) AS awaiting_first_result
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

impl Store {
    /// Commit the exact producer event, its receipt and matching request closure
    /// together. The grant outlives the outgoing row and retains the original
    /// payload until its first verified receipt.
    pub async fn record_independent_text_insertion(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationOperationForwarding<'_>,
        insertion: IndependentTextInsertion<'_>,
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
