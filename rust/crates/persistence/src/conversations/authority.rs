//! Admission is revalidated inside the same completed operation as conversation changes.

use super::*;

#[derive(diesel::QueryableByName)]
pub(crate) struct InputReadiness {
    #[diesel(sql_type=diesel::sql_types::Bool)]
    pub(crate) ready: bool,
}
/// Called with the Computer lock already owned. A Running target during Stop
/// belongs to its successor, never the still-routable retiring execution.
macro_rules! input_ready {
    ($connection:expr,$dialect:expr,$computer:expr) => {{
        diesel::sql_query($dialect.query("SELECT desired_state='RUNNING' AND (kind<>'CLOUD' OR current_action<>'STOP' OR current_execution_id IS NULL OR expected_old_execution_id IS NULL OR current_execution_id<>expected_old_execution_id) AS ready FROM computers WHERE id=?"))
            .bind::<IdentitySql,_>($computer)
            .get_result::<$crate::conversations::authority::InputReadiness>($connection)
            .await?.ready
    }};
}
pub(super) use input_ready;

#[derive(diesel::QueryableByName)]
pub(crate) struct AgentContext {
    #[diesel(sql_type=IdentitySql)]
    pub(crate) team_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    pub(crate) computer_id: EntityId,
    #[diesel(sql_type=Text)]
    pub(crate) desired_state: String,
}
#[derive(diesel::QueryableByName)]
pub(crate) struct LockedTeam {
    #[diesel(sql_type=IdentitySql,column_name=id)]
    pub(crate) _id: EntityId,
}
pub(crate) const AGENT_QUERY: &str = "SELECT a.team_id,a.computer_id,c.desired_state FROM agents a JOIN computers c ON c.id=a.computer_id JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id WHERE a.id=? AND a.owner_user_id=?";
macro_rules! owned_agent {
    ($connection:expr,$dialect:expr,$actor:expr,$agent:expr,$now:expr) => {{
        use $crate::conversations::authority::{AgentContext,LockedTeam,AGENT_QUERY};
        let user = $crate::models::authenticate!($connection, $dialect, $actor, $now);
        let user_id = EntityId::from_dto(EntityKind::User, &user.id)?;
        let initial = diesel::sql_query($dialect.query(AGENT_QUERY))
            .bind::<IdentitySql,_>($agent).bind::<IdentitySql,_>(user_id)
            .get_result::<AgentContext>($connection).await.optional()?.ok_or(StoreError::NotFound)?;
        let team_sql = match $dialect {
            Dialect::Postgres => "SELECT t.id FROM teams t WHERE t.id=? AND EXISTS (SELECT 1 FROM memberships m WHERE m.team_id=t.id AND m.user_id=?) FOR NO KEY UPDATE OF t",
            Dialect::Sqlite => "SELECT t.id FROM teams t WHERE t.id=? AND EXISTS (SELECT 1 FROM memberships m WHERE m.team_id=t.id AND m.user_id=?)",
        };
        diesel::sql_query($dialect.query(team_sql)).bind::<IdentitySql,_>(initial.team_id)
            .bind::<IdentitySql,_>(user_id).get_result::<LockedTeam>($connection)
            .await.optional()?.ok_or(StoreError::NotFound)?;
        let sql = match $dialect {
            Dialect::Postgres => format!("{AGENT_QUERY} FOR NO KEY UPDATE OF c"),
            Dialect::Sqlite => AGENT_QUERY.to_owned(),
        };
        let current = diesel::sql_query($dialect.query(&sql))
            .bind::<IdentitySql,_>($agent).bind::<IdentitySql,_>(user_id)
            .get_result::<AgentContext>($connection).await.optional()?.ok_or(StoreError::NotFound)?;
        if current.team_id != initial.team_id || current.computer_id != initial.computer_id {
            return Err(StoreError::Conflict);
        }
        current
    }};
}
pub(super) use owned_agent;

/// Only private shared Store implementations accept this sum type. Public owner
/// entrypoints keep credential admission; queued entrypoints use an issued claim.
pub(super) enum OwnerAuthority<'a> {
    Credential { actor: &'a SecretDigest, now: i64 },
    Queued(&'a ConversationInputAuthority),
}
macro_rules! owned_authority {
    ($connection:expr,$dialect:expr,$authority:expr,$agent:expr,$conversation:expr) => {{
        match $authority {
            $crate::conversations::authority::OwnerAuthority::Credential { actor, now } => Some((
                $crate::conversations::authority::owned_agent!(
                    $connection,
                    $dialect,
                    actor,
                    $agent,
                    *now
                ),
                *now,
            )),
            $crate::conversations::authority::OwnerAuthority::Queued(authority) => {
                let expected: Option<EntityId> = $conversation;
                let bound =
                    EntityId::from_dto(EntityKind::Conversation, &authority.conversation_id)?;
                if EntityId::from_dto(EntityKind::Agent, &authority.agent_id)? != $agent
                    || expected.is_some_and(|id| id != bound)
                {
                    return Err(StoreError::NotFound);
                }
                $crate::conversations::waiting::queued_owned_agent!(
                    $connection,
                    $dialect,
                    authority
                )
            }
        }
    }};
}
pub(super) use owned_authority;

/// The single locked query binds current key, session, route, execution and Computer.
#[derive(diesel::QueryableByName)]
pub(crate) struct ConnectorContext {
    #[diesel(sql_type=IdentitySql)]
    pub(crate) computer_id: EntityId,
    #[diesel(sql_type=IdentitySql,column_name=execution_id)]
    pub(crate) _execution_id: EntityId,
    #[diesel(sql_type=Nullable<Binary>)]
    pub(crate) current_hash: Option<Vec<u8>>,
    #[diesel(sql_type=Nullable<Binary>)]
    pub(crate) previous_hash: Option<Vec<u8>>,
    #[diesel(sql_type=Nullable<BigInt>)]
    pub(crate) previous_valid_until: Option<i64>,
    #[diesel(sql_type=Binary)]
    pub(crate) route_hash: Vec<u8>,
    #[diesel(sql_type=Nullable<BigInt>)]
    pub(crate) issued_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    pub(crate) expires_at: Option<i64>,
    #[diesel(sql_type=BigInt)]
    pub(crate) route_expires_at: i64,
    #[diesel(sql_type=BigInt)]
    pub(crate) control_expires_at: i64,
}
pub(crate) const CONNECTOR_QUERY: &str = "SELECT c.id AS computer_id,e.id AS execution_id,s.current_hash,s.previous_hash,s.previous_valid_until,r.credential_hash AS route_hash,s.issued_at,s.expires_at,r.expires_at AS route_expires_at,ct.expires_at AS control_expires_at FROM connector_sessions s JOIN computer_executions e ON e.id=s.execution_id JOIN computers c ON c.id=e.computer_id AND c.current_execution_id=e.id JOIN connector_connections r ON r.computer_id=c.id AND r.session_id=s.id JOIN control_instances ct ON ct.id=r.control_id WHERE s.id=? AND r.control_id=? AND r.connection_id=? AND s.revoked_at IS NULL AND e.retired_at IS NULL AND c.desired_state<>'DELETING' AND ct.draining=FALSE";
/// Reject a non-current source before acquiring owner locks. This read does
/// not order a completed operation against withdrawal; use `connector!` for that.
macro_rules! observed_connector {
    ($connection:expr,$dialect:expr,$source:expr) => {{
        use $crate::conversations::authority::{CONNECTOR_QUERY, ConnectorContext};
        let source = $source;
        let row = diesel::sql_query($dialect.query(CONNECTOR_QUERY))
            .bind::<IdentitySql, _>(EntityId::from_dto(
                EntityKind::ConnectorSession,
                source.session_id,
            )?)
            .bind::<IdentitySql, _>(EntityId::from_dto(
                EntityKind::ControlInstance,
                source.control_id,
            )?)
            .bind::<IdentitySql, _>(EntityId::from_dto(
                EntityKind::Connection,
                source.connection_id,
            )?)
            .get_result::<ConnectorContext>($connection)
            .await
            .optional()?
            .ok_or(StoreError::Unauthenticated)?;
        let now = $crate::directory::database_now!($connection, $dialect);
        row.authenticate(source.credential, now)?;
        row
    }};
}
pub(crate) use observed_connector;

impl ConnectorContext {
    pub(crate) fn authenticate(
        &self,
        credential: &SecretDigest,
        now: i64,
    ) -> Result<(), StoreError> {
        let matches = |hash: Option<&[u8]>| crate::component_keys::key_matches(hash, credential);
        let valid_key = matches(self.current_hash.as_deref())?
            || (self.previous_valid_until.is_some_and(|expiry| expiry > now)
                && matches(self.previous_hash.as_deref())?);
        if !valid_key
            || !matches(Some(&self.route_hash))?
            || !self.issued_at.is_some_and(|issued| issued <= now)
            || !self.expires_at.is_some_and(|expiry| expiry > now)
            || self.route_expires_at <= now
            || self.control_expires_at <= now
        {
            return Err(StoreError::Unauthenticated);
        }
        Ok(())
    }
}
macro_rules! connector {
    ($connection:expr,$dialect:expr,$source:expr) => {{
        use $crate::conversations::authority::{CONNECTOR_QUERY, ConnectorContext};
        let source = $source;
        let sql = match $dialect {
            Dialect::Postgres => format!("{CONNECTOR_QUERY} FOR NO KEY UPDATE OF c"),
            Dialect::Sqlite => CONNECTOR_QUERY.to_owned(),
        };
        let _locked = diesel::sql_query($dialect.query(&sql))
            .bind::<IdentitySql, _>(EntityId::from_dto(
                EntityKind::ConnectorSession,
                source.session_id,
            )?)
            .bind::<IdentitySql, _>(EntityId::from_dto(
                EntityKind::ControlInstance,
                source.control_id,
            )?)
            .bind::<IdentitySql, _>(EntityId::from_dto(
                EntityKind::Connection,
                source.connection_id,
            )?)
            .get_result::<ConnectorContext>($connection)
            .await
            .optional()?
            .ok_or(StoreError::Unauthenticated)?;
        // A lock wait can outlive a session/route mutation under READ COMMITTED.
        let route_sql = match $dialect {
            Dialect::Postgres => format!("{CONNECTOR_QUERY} FOR NO KEY UPDATE OF r"),
            Dialect::Sqlite => CONNECTOR_QUERY.to_owned(),
        };
        let _route = diesel::sql_query($dialect.query(&route_sql))
            .bind::<IdentitySql, _>(EntityId::from_dto(
                EntityKind::ConnectorSession,
                source.session_id,
            )?)
            .bind::<IdentitySql, _>(EntityId::from_dto(
                EntityKind::ControlInstance,
                source.control_id,
            )?)
            .bind::<IdentitySql, _>(EntityId::from_dto(
                EntityKind::Connection,
                source.connection_id,
            )?)
            .get_result::<ConnectorContext>($connection)
            .await
            .optional()?
            .ok_or(StoreError::Unauthenticated)?;
        // Keep Control withdrawal ordered after this completed source operation,
        // rather than merely observing its draining flag before the final write.
        let _ = $crate::directory::live_control!($connection, $dialect, source.control_id);
        $crate::conversations::authority::observed_connector!($connection, $dialect, source)
    }};
}
pub(crate) use connector;

/// New Hosted attachment admissions need positive receiver compatibility
/// from the authenticated current execution, under the existing route locks.
/// This never grants startup to an unqualified stopped Computer.
macro_rules! require_attachment_receiver {
    ($connection:expr,$dialect:expr,$computer:expr) => {{
        #[derive(diesel::QueryableByName)]
        struct Candidate {
            #[diesel(sql_type = IdentitySql)]
            session_id: EntityId,
            #[diesel(sql_type = IdentitySql)]
            control_id: EntityId,
            #[diesel(sql_type = IdentitySql)]
            connection_id: EntityId,
            #[diesel(sql_type = Binary)]
            credential_hash: Vec<u8>,
        }
        let qualified = diesel::sql_query($dialect.query(
            "SELECT r.session_id,r.control_id,r.connection_id,r.credential_hash
             FROM connector_connections r JOIN computers c ON c.id=r.computer_id
             WHERE c.id=? AND c.desired_state='RUNNING' AND c.kind='CLOUD' AND r.attachment_receiver=TRUE",
        ))
        .bind::<IdentitySql,_>($computer)
        .get_result::<Candidate>($connection).await.optional()?
        .ok_or(StoreError::InvalidTransition)?;
        let hash = chapchoo_crypto::SecretDigest::from_bytes(
            qualified.credential_hash.as_slice().try_into().map_err(|_| StoreError::Integrity)?
        );
        let source = $crate::ConnectorSource {
            session_id: &qualified.session_id.to_dto(EntityKind::ConnectorSession),
            control_id: &qualified.control_id.to_dto(EntityKind::ControlInstance),
            connection_id: &qualified.connection_id.to_dto(EntityKind::Connection),
            credential: &hash,
        };
        let exact = $crate::conversations::authority::connector!($connection,$dialect,&source);
        if exact.computer_id != $computer {
            return Err(StoreError::InvalidTransition);
        }
    }};
}
pub(super) use require_attachment_receiver;
