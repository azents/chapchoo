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
    ($connection:expr,$dialect:expr,$computer:expr,$agent:expr) => {{
        diesel::sql_query($dialect.query(
            "SELECT CASE WHEN c.kind='LOCAL' THEN EXISTS (
                SELECT 1 FROM local_agent_executions l JOIN computer_executions e ON e.id=l.execution_id
                WHERE l.agent_id=? AND l.computer_id=c.id AND e.retired_at IS NULL
             ) ELSE c.desired_state='RUNNING' AND (
                c.current_action<>'STOP' OR c.current_execution_id IS NULL
                OR c.expected_old_execution_id IS NULL OR c.current_execution_id<>c.expected_old_execution_id
             ) END AS ready FROM computers c WHERE c.id=?",
        ))
            .bind::<Nullable<IdentitySql>,_>($agent)
            .bind::<IdentitySql,_>($computer)
            .get_result::<$crate::conversations::authority::InputReadiness>($connection)
            .await?.ready
    }};
}
pub(super) use input_ready;

macro_rules! current_agent_execution {
    ($connection:expr,$dialect:expr,$computer:expr,$agent:expr) => {{
        diesel::sql_query($dialect.query(
            "SELECT b.execution_id AS id FROM current_connector_executions b
             JOIN computers c ON c.id=b.computer_id AND c.desired_state<>'DELETING'
             JOIN computer_executions e ON e.id=b.execution_id AND e.retired_at IS NULL
             WHERE b.computer_id=? AND (b.local_agent_id IS NULL OR b.local_agent_id=?)",
        ))
        .bind::<IdentitySql, _>($computer)
        .bind::<IdentitySql, _>($agent)
        .get_result::<$crate::conversations::authority::LockedTeam>($connection)
        .await
        .optional()?
        .map(|row| row._id)
    }};
}
pub(super) use current_agent_execution;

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
pub(crate) const AGENT_QUERY: &str = "SELECT a.team_id,a.computer_id,c.desired_state FROM agents a JOIN computers c ON c.id=a.computer_id JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id WHERE a.id=? AND a.owner_user_id=? AND NOT EXISTS (SELECT 1 FROM mac_agent_workspaces w WHERE w.agent_id=a.id AND w.state<>'READY')";
macro_rules! owned_agent {
    ($connection:expr,$dialect:expr,$actor:expr,$agent:expr,$now:expr) => {{
        let user = $crate::models::authenticate!($connection, $dialect, $actor, $now);
        let user_id = EntityId::from_dto(EntityKind::User, &user.id)?;
        $crate::conversations::authority::owned_agent_user!($connection, $dialect, user_id, $agent)
    }};
}
pub(super) use owned_agent;

macro_rules! lock_owned_agent {
    ($connection:expr,$dialect:expr,$user:expr,$agent:expr) => {{
        use $crate::conversations::authority::{AgentContext,LockedTeam,AGENT_QUERY};
        let user_id = $user;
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

crate::store::connection_query!(
    pub(crate) AgentLookup,
    lock_owned_agent(
        dialect: crate::store::Dialect,
        user: EntityId,
        agent: EntityId,
    ) -> AgentContext
);

macro_rules! owned_agent_user {
    ($connection:expr, $dialect:expr, $user:expr, $agent:expr) => {{
        $crate::conversations::authority::AgentLookup::lock_owned_agent(
            $connection,
            $dialect,
            $user,
            $agent,
        )
        .await?
    }};
}
pub(crate) use owned_agent_user;

macro_rules! product_owner_context {
    ($store:expr,$connection:expr,$dialect:expr,$actor:expr,$agent:expr,$now:expr) => {{
        let actor = $actor;
        let user = $crate::models::admit_owner!($store,$connection,$dialect,actor,$now);
        if matches!(actor, $crate::OwnerAdmission::Local(_)) {
            diesel::sql_query($dialect.query(
                "SELECT agent_id AS id FROM standalone_agent_workspaces WHERE agent_id=? AND state='READY'",
            ))
            .bind::<IdentitySql,_>($agent)
            .get_result::<$crate::conversations::authority::LockedTeam>($connection)
            .await.optional()?.ok_or(StoreError::NotFound)?;
        }
        let user_id = EntityId::from_dto(EntityKind::User, &user)?;
        let agent = $crate::conversations::authority::owned_agent_user!(
            $connection, $dialect, user_id, $agent
        );
        (user_id, agent)
    }};
}
pub(super) use product_owner_context;

macro_rules! product_owned_agent {
    ($($args:expr),+ $(,)?) => {{
        $crate::conversations::authority::product_owner_context!($($args),+).1
    }};
}
pub(super) use product_owned_agent;

/// Only private shared Store implementations accept this sum type. Public owner
/// entrypoints keep credential admission; queued entrypoints use an issued claim.
pub(super) enum OwnerAuthority<'a> {
    Product {
        actor: crate::OwnerAdmission<'a>,
        now: i64,
    },
    Queued(&'a ConversationInputAuthority),
}
macro_rules! owned_authority {
    ($store:expr,$connection:expr,$dialect:expr,$authority:expr,$agent:expr,$conversation:expr) => {{
        match $authority {
            $crate::conversations::authority::OwnerAuthority::Product { actor, now } => Some((
                $crate::conversations::authority::product_owned_agent!(
                    $store,
                    $connection,
                    $dialect,
                    *actor,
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
    #[diesel(sql_type=Nullable<IdentitySql>)]
    pub(crate) local_agent_id: Option<EntityId>,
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
    #[diesel(sql_type=diesel::sql_types::Bool)]
    pub(crate) mac_hosted: bool,
    #[diesel(sql_type=Nullable<BigInt>)]
    pub(crate) mac_account_expires_at: Option<i64>,
    #[diesel(sql_type=diesel::sql_types::Bool)]
    pub(crate) independent_input: bool,
    #[diesel(sql_type=diesel::sql_types::Bool)]
    pub(crate) work_sessions: bool,
}
const CONNECTOR_SELECT: &str = "SELECT c.id AS computer_id,e.id AS execution_id,b.local_agent_id,
    s.current_hash,s.previous_hash,s.previous_valid_until,r.credential_hash AS route_hash,
    s.issued_at,s.expires_at,r.expires_at AS route_expires_at,ct.expires_at AS control_expires_at,
    mc.computer_id IS NOT NULL AS mac_hosted, auth.expires_at AS mac_account_expires_at,
    r.independent_input,r.work_sessions
    FROM connector_sessions s JOIN computer_executions e ON e.id=s.execution_id AND e.computer_id=s.computer_id
    JOIN computers c ON c.id=e.computer_id
    JOIN current_connector_executions b ON b.execution_id=e.id AND b.computer_id=c.id
    JOIN connector_connections r ON r.computer_id=c.id AND r.session_id=s.id
      AND (r.local_agent_id=b.local_agent_id OR (r.local_agent_id IS NULL AND b.local_agent_id IS NULL))
    JOIN control_instances ct ON ct.id=r.control_id
    LEFT JOIN mac_computer_bindings mc ON mc.computer_id=c.id
    LEFT JOIN mac_execution_accounts ea ON ea.execution_id=e.id AND ea.agent_id=b.local_agent_id
    LEFT JOIN auth_sessions auth ON auth.id=ea.account_session_id
      AND auth.user_id=c.owner_user_id AND auth.revoked_at IS NULL
      AND EXISTS (
        SELECT 1 FROM agents a
        JOIN teams t ON t.id=a.team_id AND t.deletion_requested_at IS NULL
        JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
        WHERE a.id=b.local_agent_id AND a.owner_user_id=auth.user_id
      )
    WHERE s.revoked_at IS NULL
      AND e.retired_at IS NULL AND c.desired_state<>'DELETING' AND ct.draining=FALSE";
pub(crate) fn connector_query() -> String {
    format!("{CONNECTOR_SELECT} AND s.id=? AND r.control_id=? AND r.connection_id=?")
}

/// Requires the already-locked Computer and owner. Verify the stored route
/// with the same credential and expiry requirements as an admitted frame.
macro_rules! online_mac_execution {
    ($connection:expr,$dialect:expr,$computer:expr,$agent:expr,$now:expr) => {{
        use $crate::conversations::authority::{ConnectorContext, mac_connector_query};
        let now = $now;
        let observed = diesel::sql_query(mac_connector_query($dialect))
            .bind::<IdentitySql, _>($computer)
            .bind::<IdentitySql, _>($agent)
            .get_result::<ConnectorContext>($connection)
            .await
            .optional()?;
        match observed {
            Some(route) => {
                let digest = SecretDigest::from_bytes(
                    route
                        .route_hash
                        .as_slice()
                        .try_into()
                        .map_err(|_| StoreError::Integrity)?,
                );
                match route.authenticate(&digest, now) {
                    Ok(()) => Some(route._execution_id),
                    Err(StoreError::Unauthenticated) => None,
                    Err(error) => return Err(error),
                }
            }
            None => None,
        }
    }};
}
pub(super) use online_mac_execution;

pub(super) fn mac_connector_query(dialect: Dialect) -> String {
    dialect.query(&format!(
        "{CONNECTOR_SELECT}
          AND c.id=? AND b.local_agent_id=? AND mc.computer_id IS NOT NULL
          AND EXISTS (SELECT 1 FROM mac_agent_workspaces w
            WHERE w.agent_id=b.local_agent_id AND w.computer_id=c.id AND w.state='READY')"
    ))
}
/// Reject a non-current source before acquiring owner locks. This read does
/// not order a completed operation against withdrawal; use `connector!` for that.
macro_rules! observed_connector {
    ($connection:expr,$dialect:expr,$source:expr) => {{
        use $crate::conversations::authority::{ConnectorContext, connector_query};
        let source = $source;
        let row = diesel::sql_query($dialect.query(&connector_query()))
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
    pub(crate) fn matches_agent(&self, agent: EntityId, computer: EntityId) -> bool {
        self.computer_id == computer && self.local_agent_id.is_none_or(|local| local == agent)
    }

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
            || self.mac_hosted && !self.mac_account_expires_at.is_some_and(|end| end > now)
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
macro_rules! lock_connector {
    ($connection:expr,$dialect:expr,$source:expr) => {{
        use $crate::conversations::authority::{ConnectorContext, connector_query};
        let source = $source;
        let sql = match $dialect {
            Dialect::Postgres => format!("{} FOR NO KEY UPDATE OF c", connector_query()),
            Dialect::Sqlite => connector_query(),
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
            Dialect::Postgres => format!("{} FOR NO KEY UPDATE OF r", connector_query()),
            Dialect::Sqlite => connector_query(),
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

crate::store::connection_query!(
    pub(crate) ConnectorLookup,
    lock_connector(
        dialect: crate::store::Dialect,
        source: &crate::ConnectorSource<'_>,
    ) -> ConnectorContext
);

macro_rules! connector {
    ($connection:expr, $dialect:expr, $source:expr) => {{
        $crate::conversations::authority::ConnectorLookup::lock_connector(
            $connection,
            $dialect,
            $source,
        )
        .await?
    }};
}
pub(crate) use connector;
