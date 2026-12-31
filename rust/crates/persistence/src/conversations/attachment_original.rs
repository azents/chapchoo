//! Exact message-owned original references. The selected Connector must still open and verify the file.
use super::messages::ConversationMessageScope;
use super::*;

macro_rules! hosted_target {
    ($connection:expr,$dialect:expr,$computer:expr,$agent:expr) => {{
        #[derive(diesel::QueryableByName)]
        struct Eligible {
            #[diesel(sql_type = diesel::sql_types::Bool)]
            allowed: bool,
        }
        let computer = $computer;
        let retained = diesel::sql_query($dialect.query(
            "SELECT EXISTS(
                SELECT 1 FROM computers c JOIN computer_providers p ON p.id=c.provider_id
                JOIN computer_resources v ON v.computer_id=c.id
                WHERE c.id=? AND c.kind='CLOUD' AND c.desired_state<>'DELETING'
                AND v.absence_confirmed_at IS NULL
                AND (
                    (p.provider_kind='DOCKER' AND p.docker_daemon_id IS NOT NULL
                        AND v.resource_kind='DOCKER_VOLUME' AND v.docker_volume_metadata IS NOT NULL)
                    OR (p.provider_kind='KUBERNETES'
                        AND c.cleanup_completed_at IS NULL AND c.saved_environment='VERIFIED'
                        AND v.resource_kind='PVC' AND v.execution_id IS NULL
                        AND v.presence='PRESENT' AND v.provider_id=p.id
                        AND EXISTS (
                            SELECT 1 FROM chat_kubernetes_pinned_mounts mount
                            WHERE mount.computer_id=c.id AND mount.provider_id=p.id
                            AND mount.pvc_uid=v.resource_uid AND mount.quarantined=FALSE
                        )
                    )
                )
            ) OR EXISTS (
                SELECT 1 FROM mac_agent_workspaces w JOIN computers c ON c.id=w.computer_id
                WHERE w.computer_id=? AND w.agent_id=? AND w.state='READY'
                    AND c.desired_state<>'DELETING'
            ) AS allowed",
        ))
        .bind::<IdentitySql, _>(computer)
        .bind::<IdentitySql, _>(computer)
        .bind::<IdentitySql, _>($agent)
        .get_result::<Eligible>($connection)
        .await?
        .allowed;
        // This predicate authorizes queue admission, not file transfer.
        // Pickup independently requires a fresh pair on the exact route.
        retained
            || crate::kubernetes_mounts::live_kubernetes_mount!($connection, $dialect, computer)
                .is_some()
    }};
}
pub(super) use hosted_target;

#[derive(Debug)]
pub struct ChatOriginalScope<'a> {
    pub conversation: ConversationMessageScope<'a>,
    pub message_id: &'a str,
    pub attachment_id: &'a str,
}

#[derive(PartialEq, Eq)]
pub struct OwnedChatOriginal {
    pub computer_id: String,
    pub request_id: String,
    pub execution_id: Option<String>,
    pub local_agent_id: Option<String>,
    pub display_name: String,
    pub original_path: String,
    pub identity_kind: String,
    pub volume_identity: Vec<u8>,
    pub file_identity: Vec<u8>,
}
impl std::fmt::Debug for OwnedChatOriginal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OwnedChatOriginal")
            .finish_non_exhaustive()
    }
}

#[derive(diesel::QueryableByName)]
struct OriginalRow {
    #[diesel(sql_type = Text)]
    current_request_id: String,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    running_execution: Option<EntityId>,
    #[diesel(sql_type = diesel::sql_types::Bool)]
    mac_hosted: bool,
    #[diesel(sql_type = Text)]
    display_name: String,
    #[diesel(sql_type = Text)]
    original_path: String,
    #[diesel(sql_type = Text)]
    identity_kind: String,
    #[diesel(sql_type = Binary)]
    volume_identity: Vec<u8>,
    #[diesel(sql_type = Binary)]
    file_identity: Vec<u8>,
}

impl Store {
    /// Establish only the private conversation that owns an upload. The
    /// Agent lifecycle lock serializes this with ordinary first Send.
    pub async fn ensure_chat_upload_conversation<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        agent_id: &str,
    ) -> Result<String, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let owner = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            if owner.desired_state == "DELETING" {
                return Err(StoreError::InvalidTransition);
            }
            #[derive(diesel::QueryableByName)]
            struct Current {
                #[diesel(sql_type = IdentitySql)]
                conversation_id: EntityId,
            }
            let current = diesel::sql_query(
                dialect.query("SELECT conversation_id FROM agent_conversations WHERE agent_id=?"),
            )
            .bind::<IdentitySql, _>(agent)
            .get_result::<Current>(connection)
            .await
            .optional()?;
            if let Some(current) = current {
                return Ok(current.conversation_id.to_dto(EntityKind::Conversation));
            }
            let id = EntityId::generate(now)?;
            diesel::sql_query(dialect.query(
                "INSERT INTO conversations(id,agent_id,source_state,created_at) VALUES(?,?,'NOT_STARTED',?)",
            )).bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(agent).bind::<BigInt,_>(now)
            .execute(connection).await?;
            diesel::sql_query(
                dialect
                    .query("INSERT INTO agent_conversations(agent_id,conversation_id) VALUES(?,?)"),
            )
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(id)
            .execute(connection)
            .await?;
            Ok(id.to_dto(EntityKind::Conversation))
        })
    }

    /// Private pending bytes are scoped to the owner, not to a live execution.
    pub async fn chat_upload_owner_available(
        &self,
        actor: &SecretDigest,
        agent_id: &str,
    ) -> Result<bool, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let owner = owned_agent!(connection, dialect, actor, agent, now);
            Ok(owner.desired_state != "DELETING")
        })
    }

    pub async fn hosted_chat_attachment_target(
        &self,
        actor: &SecretDigest,
        agent_id: &str,
    ) -> Result<bool, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let owner = owned_agent!(connection, dialect, actor, agent, now);
            Ok(hosted_target!(
                connection,
                dialect,
                owner.computer_id,
                agent
            ))
        })
    }

    pub async fn chat_original<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        scope: &ChatOriginalScope<'_>,
    ) -> Result<OwnedChatOriginal, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, scope.conversation.agent_id)?;
        let conversation =
            EntityId::from_dto(EntityKind::Conversation, scope.conversation.conversation_id)?;
        let message = EntityId::from_dto(EntityKind::ConversationMessage, scope.message_id)?;
        let attachment = EntityId::from_dto(EntityKind::ChatAttachment, scope.attachment_id)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let owner = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            if conversation!(connection, dialect, conversation).agent_id != agent
                || owner.desired_state == "DELETING"
            {
                return Err(StoreError::NotFound);
            }
            let original = diesel::sql_query(dialect.query(
                "SELECT a.display_name,o.original_path,o.identity_kind,o.volume_identity,o.file_identity,
                        c.current_request_id,CASE WHEN c.desired_state='RUNNING' AND e.retired_at IS NULL
                             THEN e.id ELSE NULL END AS running_execution,
                        EXISTS (SELECT 1 FROM mac_computer_bindings m WHERE m.computer_id=c.id) AS mac_hosted
                 FROM chat_message_original_links o
                 JOIN chat_attachments a ON a.id=o.attachment_id AND a.conversation_id=o.conversation_id
                 JOIN computers c ON c.id=o.computer_id
                 LEFT JOIN computer_executions e ON e.id=c.current_execution_id AND e.computer_id=c.id
                 WHERE o.conversation_id=? AND o.message_id=? AND a.id=? AND o.computer_id=?"
            ))
            .bind::<IdentitySql,_>(conversation)
            .bind::<IdentitySql,_>(message)
            .bind::<IdentitySql,_>(attachment)
            .bind::<IdentitySql,_>(owner.computer_id)
            .get_result::<OriginalRow>(connection).await.optional()?.ok_or(StoreError::NotFound)?;
            if original.running_execution.is_some()
                && original.identity_kind == crate::kubernetes_mounts::KUBERNETES_ORIGINAL
                && !crate::kubernetes_mounts::live_kubernetes_mount!(
                    connection,
                    dialect,
                    owner.computer_id
                )
                .is_some_and(|witness| witness.ext4_root == original.volume_identity)
            {
                return Err(StoreError::InvalidTransition);
            }
            let execution = if original.mac_hosted {
                super::authority::online_mac_execution!(
                    connection,
                    dialect,
                    owner.computer_id,
                    agent,
                    now
                )
            } else {
                original.running_execution
            };
            Ok(OwnedChatOriginal {
                computer_id: owner.computer_id.to_dto(EntityKind::Computer),
                request_id: original.current_request_id,
                execution_id: execution.map(|id| id.to_dto(EntityKind::Execution)),
                local_agent_id: original.mac_hosted.then(|| agent.to_dto(EntityKind::Agent)),
                display_name: original.display_name,
                original_path: original.original_path,
                identity_kind: original.identity_kind,
                volume_identity: original.volume_identity,
                file_identity: original.file_identity,
            })
        })
    }
}
