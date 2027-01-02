use crate::{
    LocalOwner, Store, StoreError,
    component_keys::{
        ComponentKeyDraft, ComponentKeyPolicy, ComponentKeyResult, KeyRequestRow,
        authenticate_provider, key_matches, recover_key,
    },
    computer_executions::{current_source, revoke_execution},
    computers::{MacComputerProof, valid_id},
    directory::{
        ComponentRoute, ConnectionOwner, ConnectionPreparation, ControlRegistration,
        DirectoryPolicy, ResolvedRoute, control_query, database_now, live_control, matches_owner,
        validate_owner,
    },
    entity_id::{EntityId, EntityKind, IdentitySql},
    models::authenticate,
    store::{Dialect, operation},
};
use chapchoo_crypto::{BearerSecret, SecretDigest, payload_fingerprint};
use diesel::{
    OptionalExtension,
    sql_types::{BigInt, Binary, Bool, Nullable, Text},
};
use diesel_async::RunQueryDsl;
use std::fmt;

#[derive(Debug, Clone, Copy)]
enum SessionAuthority<'a> {
    Key {
        provider: &'a str,
        key: &'a SecretDigest,
    },
    Connection(&'a crate::ProviderSource<'a>),
}
impl<'a> SessionAuthority<'a> {
    fn provider(self) -> &'a str {
        match self {
            Self::Key { provider, .. } => provider,
            Self::Connection(source) => source.provider_id,
        }
    }
    fn key(self) -> &'a SecretDigest {
        match self {
            Self::Key { key, .. } => key,
            Self::Connection(source) => source.credential,
        }
    }
}

/// Admission of a ready Agent on an authenticated, assigned Mac.
#[derive(Debug)]
pub struct MacExecutionRequest<'a> {
    pub mac: &'a MacComputerProof,
    pub agent_id: &'a str,
    pub expected_execution_id: Option<&'a str>,
    pub recovery_execution_id: Option<&'a str>,
    pub binding_secret: &'a [u8; 32],
}

pub struct ConnectorSessionDraft {
    pub request_id: String,
    pub initial_key: BearerSecret,
}
impl fmt::Debug for ConnectorSessionDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConnectorSessionDraft([REDACTED])")
    }
}
pub struct ConnectorSessionResult {
    pub id: String,
    pub execution_id: String,
    pub accepted_request_id: String,
    pub initial_key: BearerSecret,
}
impl fmt::Debug for ConnectorSessionResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConnectorSessionResult([REDACTED])")
    }
}
pub struct ConnectorIdentity {
    pub session_id: String,
    pub execution_id: String,
    pub computer_id: String,
    pub local_agent_id: Option<String>,
    pub expires_at: i64,
}
pub struct ConnectorSource<'a> {
    pub session_id: &'a str,
    pub control_id: &'a str,
    pub connection_id: &'a str,
    pub credential: &'a SecretDigest,
}

/// Capabilities negotiated for the current authenticated Connector connection.
#[derive(Debug, Clone, Copy)]
pub struct ConnectorCapabilities {
    pub input_epoch: crate::OwnerInputEpoch,
    pub work_sessions: bool,
}
impl fmt::Debug for ConnectorSource<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConnectorSource([REDACTED])")
    }
}
impl fmt::Debug for ConnectorIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConnectorIdentity([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
struct Locator {
    #[diesel(sql_type=IdentitySql)]
    computer_id: EntityId,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    provider_id: Option<EntityId>,
}
#[derive(diesel::QueryableByName)]
struct IdRow {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
}
#[derive(diesel::QueryableByName)]
struct ExecutionBinding {
    #[diesel(sql_type=IdentitySql)]
    computer_id: EntityId,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    current_execution_id: Option<EntityId>,
    #[diesel(sql_type=Text)]
    desired_state: String,
    #[diesel(sql_type=Nullable<BigInt>)]
    retired_at: Option<i64>,
}

#[derive(diesel::QueryableByName)]
struct LocalExecution {
    #[diesel(sql_type=IdentitySql)]
    computer_id: EntityId,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    execution_id: Option<EntityId>,
}

#[derive(diesel::QueryableByName)]
struct AcceptedMacExecution {
    #[diesel(sql_type=IdentitySql)]
    execution_id: EntityId,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    account_session_id: Option<EntityId>,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    expected_execution_id: Option<EntityId>,
}

fn connector_refresh_time(
    policy: ComponentKeyPolicy,
    issued_at: i64,
    expires_at: i64,
) -> Result<i64, StoreError> {
    let (_, proactive_after) = policy.times(issued_at)?;
    if proactive_after < expires_at {
        Ok(proactive_after)
    } else {
        Ok(issued_at.midpoint(expires_at))
    }
}

enum ConnectorCheck<'a> {
    Connection,
    Mount {
        pod_uid: &'a str,
        ext4_root: &'a [u8; 20],
    },
    LocalCommand {
        scope: crate::ComputerRequest<'a>,
        execution_id: &'a str,
        agent_id: &'a str,
    },
}
#[derive(diesel::QueryableByName)]
struct SessionRow {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    execution_id: EntityId,
    #[diesel(sql_type=Text)]
    initial_request_id: String,
    #[diesel(sql_type=Binary)]
    initial_payload_hash: Vec<u8>,
    #[diesel(sql_type=Binary)]
    initial_hash: Vec<u8>,
    #[diesel(sql_type=Nullable<Binary>)]
    initial_nonce: Option<Vec<u8>>,
    #[diesel(sql_type=Nullable<Binary>)]
    initial_ciphertext: Option<Vec<u8>>,
    #[diesel(sql_type=Nullable<Binary>)]
    current_hash: Option<Vec<u8>>,
    #[diesel(sql_type=Nullable<Binary>)]
    previous_hash: Option<Vec<u8>>,
    #[diesel(sql_type=Nullable<BigInt>)]
    previous_valid_until: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    issued_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    expires_at: Option<i64>,
    #[diesel(sql_type=Nullable<Text>)]
    current_request_id: Option<String>,
    #[diesel(sql_type=Nullable<Binary>)]
    recovery_nonce: Option<Vec<u8>>,
    #[diesel(sql_type=Nullable<Binary>)]
    recovery_ciphertext: Option<Vec<u8>>,
    #[diesel(sql_type=Nullable<BigInt>)]
    revoked_at: Option<i64>,
    #[diesel(sql_type=IdentitySql)]
    computer_id: EntityId,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    provider_id: Option<EntityId>,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    current_execution_id: Option<EntityId>,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    local_agent_id: Option<EntityId>,
    #[diesel(sql_type=Text)]
    desired_state: String,
    #[diesel(sql_type=Nullable<BigInt>)]
    retired_at: Option<i64>,
    #[diesel(sql_type=Bool)]
    mac_hosted: bool,
    #[diesel(sql_type=Nullable<BigInt>)]
    mac_account_expires_at: Option<i64>,
}
const SESSION_QUERY: &str = "SELECT s.*,c.provider_id,current.execution_id AS current_execution_id,current.local_agent_id,c.desired_state,e.retired_at,
    mc.computer_id IS NOT NULL AS mac_hosted,auth.expires_at AS mac_account_expires_at
    FROM connector_sessions s
    JOIN computer_executions e ON e.id=s.execution_id AND e.computer_id=s.computer_id
    JOIN computers c ON c.id=e.computer_id
    LEFT JOIN current_connector_executions current ON current.execution_id=e.id AND current.computer_id=c.id
    LEFT JOIN mac_computer_bindings mc ON mc.computer_id=c.id
    LEFT JOIN mac_execution_accounts ea ON ea.execution_id=e.id AND ea.agent_id=current.local_agent_id
    LEFT JOIN auth_sessions auth ON auth.id=ea.account_session_id
      AND auth.user_id=c.owner_user_id AND auth.revoked_at IS NULL
      AND EXISTS (
        SELECT 1 FROM agents a
        JOIN teams t ON t.id=a.team_id AND t.deletion_requested_at IS NULL
        JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
        WHERE a.id=current.local_agent_id AND a.owner_user_id=auth.user_id
      )";

impl SessionRow {
    fn route_scope(&self) -> ConnectorRouteScope {
        match self.local_agent_id {
            Some(agent) => ConnectorRouteScope::Local(agent),
            None => ConnectorRouteScope::Cloud(self.computer_id),
        }
    }

    fn active(&self, now: i64) -> bool {
        (!self.mac_hosted || self.mac_account_expires_at.is_some_and(|end| end > now))
            && self.revoked_at.is_none()
            && self.retired_at.is_none()
            && self.desired_state != "DELETING"
            && self.current_execution_id == Some(self.execution_id)
    }
    fn operational(&self, digest: &SecretDigest, now: i64) -> Result<bool, StoreError> {
        if !self.active(now)
            || !self.expires_at.is_some_and(|expiry| expiry > now)
            || !self.issued_at.is_some_and(|issued| issued <= now)
        {
            return Err(StoreError::Unauthenticated);
        }
        if key_matches(self.current_hash.as_deref(), digest)? {
            return Ok(true);
        }
        if key_matches(self.previous_hash.as_deref(), digest)?
            && self.previous_valid_until.is_some_and(|expiry| expiry > now)
        {
            return Ok(false);
        }
        Err(StoreError::Unauthenticated)
    }
}

macro_rules! lock_session {
    ($connection:expr,$dialect:expr,$session_id:expr,$expected_provider:expr)=>{{
        let session_id = EntityId::from_dto(EntityKind::ConnectorSession, $session_id)?;
        let locator=diesel::sql_query($dialect.query("SELECT c.id AS computer_id,c.provider_id FROM connector_sessions s JOIN computer_executions e ON e.id=s.execution_id JOIN computers c ON c.id=e.computer_id WHERE s.id=?"))
            .bind::<IdentitySql,_>(session_id).get_result::<Locator>($connection).await.optional()?.ok_or(StoreError::Unauthenticated)?;
        let expected:Option<&str>=$expected_provider;
        if let Some(expected) = expected
            && locator.provider_id != Some(EntityId::from_dto(EntityKind::Provider, expected)?) {
            return Err(StoreError::NotFound);
        }
        let q=match $dialect { Dialect::Postgres=>"SELECT id FROM computers WHERE id=? FOR NO KEY UPDATE",Dialect::Sqlite=>"SELECT id FROM computers WHERE id=?" };
        let current=diesel::sql_query($dialect.query(q)).bind::<IdentitySql,_>(locator.computer_id).get_result::<IdRow>($connection).await.optional()?.ok_or(StoreError::Unauthenticated)?;
        if current.id!=locator.computer_id { return Err(StoreError::Integrity); }
        let q=format!("{SESSION_QUERY} WHERE s.id=?");
        diesel::sql_query($dialect.query(&q)).bind::<IdentitySql,_>(session_id).get_result::<SessionRow>($connection).await.optional()?.ok_or(StoreError::Unauthenticated)?
    }};
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyMutation {
    Exchange,
    Refresh,
}
impl KeyMutation {
    fn label(self) -> &'static str {
        match self {
            Self::Exchange => "EXCHANGE",
            Self::Refresh => "REFRESH",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectorRouteScope {
    Cloud(EntityId),
    Local(EntityId),
}

impl ConnectorRouteScope {
    fn route_key(self) -> EntityId {
        match self {
            Self::Cloud(id) | Self::Local(id) => id,
        }
    }

    fn route_query(self, dialect: Dialect) -> String {
        let filter = match self {
            Self::Cloud(_) => "computer_id=? AND local_agent_id IS NULL",
            Self::Local(_) => "local_agent_id=?",
        };
        let lock = match dialect {
            Dialect::Postgres => " FOR NO KEY UPDATE",
            Dialect::Sqlite => "",
        };
        dialect.query(&format!(
            "SELECT * FROM connector_connections WHERE {filter}{lock}"
        ))
    }

    fn conflict_key(self) -> &'static str {
        match self {
            Self::Cloud(_) => "(computer_id) WHERE local_agent_id IS NULL",
            Self::Local(_) => "(local_agent_id)",
        }
    }
}
#[derive(diesel::QueryableByName)]
struct ConnectorRouteRow {
    #[diesel(sql_type=IdentitySql)]
    session_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    control_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    connection_id: EntityId,
    #[diesel(sql_type=Binary)]
    credential_hash: Vec<u8>,
    #[diesel(sql_type=BigInt)]
    expires_at: i64,
    #[diesel(sql_type = diesel::sql_types::Bool)]
    independent_input: bool,
    #[diesel(sql_type = diesel::sql_types::Bool)]
    work_sessions: bool,
}
impl ConnectorRouteRow {
    fn route(self) -> ComponentRoute {
        ComponentRoute {
            control_id: self.control_id.to_dto(EntityKind::ControlInstance),
            connection_id: self.connection_id.to_dto(EntityKind::Connection),
            credential_hash: self.credential_hash,
            expires_at: self.expires_at,
        }
    }
}

// A queued input with no dispatch is safe to resume on the original execution.
// An uncertain native effect must keep the workspace fenced. Never turn a
// missing receipt into permission to deliver again or allocate a successor.
macro_rules! require_reconciled_execution {
    ($connection:expr, $dialect:expr, $current:expr, $expected:expr) => {{
        let expected = EntityId::from_dto(EntityKind::Execution, $expected)?;
        if $current != Some(expected) {
            return Err(StoreError::Conflict);
        }
        #[derive(diesel::QueryableByName)]
        struct Receipts {
            #[diesel(sql_type = Bool)]
            uncertain: bool,
        }
        let receipts = diesel::sql_query($dialect.query(
            "SELECT (EXISTS(SELECT 1 FROM conversation_input_delivery WHERE execution_id=? AND delivery_state='POSSIBLE')
              OR EXISTS(SELECT 1 FROM conversation_continuation_inputs WHERE execution_id=? AND delivery_state='POSSIBLE')
              OR EXISTS(SELECT 1 FROM conversation_answers a JOIN conversation_requests r
                 ON r.conversation_id=a.conversation_id AND r.responder_token=a.responder_token
                 WHERE r.execution_id=? AND a.delivery_state='POSSIBLE')
              OR EXISTS(SELECT 1 FROM conversation_stops WHERE execution_id=? AND stop_state='POSSIBLE')) AS uncertain",
        ))
        .bind::<IdentitySql, _>(expected)
        .bind::<IdentitySql, _>(expected)
        .bind::<IdentitySql, _>(expected)
        .bind::<IdentitySql, _>(expected)
        .get_result::<Receipts>($connection)
        .await?;
        if receipts.uncertain {
            return Err(StoreError::InvalidTransition);
        }
    }};
}

macro_rules! issue_bound_session {
    ($store:expr,$connection:expr,$dialect:expr,$computer:expr,$execution:expr,$draft:expr,$now:expr) => {{
        let store = $store;
        let connection = $connection;
        let dialect = $dialect;
        let computer_id = $computer;
        let execution_identity = $execution;
        let execution_id = execution_identity.to_dto(EntityKind::Execution);
        let draft = $draft;
        let now = $now;
        let fingerprint = payload_fingerprint(
            "connector-session",
            &[
                computer_id.to_dto(EntityKind::Computer).as_bytes(),
                execution_id.as_bytes(),
            ],
        );
        let q = format!("{SESSION_QUERY} WHERE s.execution_id=?");
        if let Some(existing) = diesel::sql_query(dialect.query(&q))
            .bind::<IdentitySql, _>(execution_identity)
            .get_result::<SessionRow>(connection)
            .await
            .optional()?
        {
            if !existing.active(now) {
                return Err(StoreError::InvalidTransition);
            }
            if existing.initial_payload_hash != fingerprint {
                return Err(StoreError::Integrity);
            }
            let key = recover_key(
                &store.cipher,
                &format!(
                    "computer-connector-bootstrap:{}",
                    existing.id.to_dto(EntityKind::ConnectorSession)
                ),
                &existing.initial_hash,
                existing.initial_nonce.as_deref(),
                existing.initial_ciphertext.as_deref(),
            )?;
            return Ok(ConnectorSessionResult {
                id: existing.id.to_dto(EntityKind::ConnectorSession),
                execution_id: existing.execution_id.to_dto(EntityKind::Execution),
                accepted_request_id: existing.initial_request_id,
                initial_key: key,
            });
        }
        let assigned = EntityId::generate(now)?;
        let canonical = assigned.to_dto(EntityKind::ConnectorSession);
        let protected = store.cipher.protect_latest(
            &format!("computer-connector-bootstrap:{canonical}"),
            &draft.initial_key,
        )?;
        let digest = draft.initial_key.digest();
        diesel::sql_query(dialect.query("INSERT INTO connector_sessions(id,computer_id,execution_id,initial_request_id,initial_payload_hash,initial_hash,initial_nonce,initial_ciphertext,created_at) VALUES(?,?,?,?,?,?,?,?,?)"))
            .bind::<IdentitySql,_>(assigned).bind::<IdentitySql,_>(computer_id).bind::<IdentitySql,_>(execution_identity).bind::<Text,_>(&draft.request_id).bind::<Binary,_>(fingerprint.as_slice()).bind::<Binary,_>(digest.as_bytes().as_slice())
            .bind::<Binary,_>(protected.nonce().as_slice()).bind::<Binary,_>(protected.ciphertext()).bind::<BigInt,_>(now).execute(connection).await?;
        Ok(ConnectorSessionResult {
            id: canonical,
            execution_id,
            accepted_request_id: draft.request_id.clone(),
            initial_key: BearerSecret::parse(draft.initial_key.expose().to_owned())?,
        })
    }};
}

// The Computer lock serializes this withdrawal with input admission and
// dispatch grants. An existing grant retains its outcome and never becomes
// proof of non-delivery merely because a Connector has disappeared.
macro_rules! settle_withdrawn_mac_inputs {
    ($connection:expr,$dialect:expr,$execution:expr,$now:expr) => {{
        diesel::sql_query($dialect.query(
            "UPDATE conversation_inputs SET queue_state='ERROR',readiness_waiting=FALSE,
                consumer_expires_at=0,
                attachment_non_delivery_at=CASE WHEN attachment_non_delivery_at IS NULL
                    AND EXISTS (SELECT 1 FROM chat_attachments a WHERE a.input_id=conversation_inputs.id)
                    AND NOT EXISTS (SELECT 1 FROM conversation_input_delivery d WHERE d.operation_id=conversation_inputs.id)
                    THEN ? ELSE attachment_non_delivery_at END
             WHERE mac_execution_id=? AND queue_state IN ('PENDING','ERROR')",
        ))
        .bind::<BigInt,_>($now)
        .bind::<IdentitySql,_>($execution)
        .execute($connection).await?;
    }};
}

impl Store {
    /// Check an operational frame/dequeue without extending heartbeat expiry.
    pub async fn verify_connector_connection(
        &self,
        source: &ConnectorSource<'_>,
    ) -> Result<ConnectorIdentity, StoreError> {
        self.check_connector_connection(source, ConnectorCheck::Connection)
            .await
    }

    pub async fn verify_local_connector_command(
        &self,
        source: &ConnectorSource<'_>,
        scope: crate::ComputerRequest<'_>,
        execution_id: &str,
        agent_id: &str,
    ) -> Result<(), StoreError> {
        self.check_connector_connection(
            source,
            ConnectorCheck::LocalCommand {
                scope,
                execution_id,
                agent_id,
            },
        )
        .await?;
        Ok(())
    }

    /// Record only attachment evidence, not a lease renewal or file grant.
    pub async fn record_connector_mount_sample(
        &self,
        source: &ConnectorSource<'_>,
        pod_uid: &str,
        ext4_root: &[u8; 20],
    ) -> Result<(), StoreError> {
        if pod_uid.is_empty()
            || pod_uid.len() > 128
            || !pod_uid
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(StoreError::InvalidInput);
        }
        self.check_connector_connection(source, ConnectorCheck::Mount { pod_uid, ext4_root })
            .await?;
        Ok(())
    }

    async fn check_connector_connection(
        &self,
        source: &ConnectorSource<'_>,
        check: ConnectorCheck<'_>,
    ) -> Result<ConnectorIdentity, StoreError> {
        if ![source.session_id, source.control_id, source.connection_id]
            .into_iter()
            .all(valid_id)
        {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let session = lock_session!(connection, dialect, source.session_id, None);
            session.operational(source.credential, database_now!(connection, dialect))?;
            let row = diesel::sql_query(session.route_scope().route_query(dialect))
                .bind::<IdentitySql, _>(session.route_scope().route_key())
                .get_result::<ConnectorRouteRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::Conflict)?;
            if row.session_id
                != EntityId::from_dto(EntityKind::ConnectorSession, source.session_id)?
                || row.control_id
                    != EntityId::from_dto(EntityKind::ControlInstance, source.control_id)?
                || row.connection_id
                    != EntityId::from_dto(EntityKind::Connection, source.connection_id)?
                || !key_matches(Some(&row.credential_hash), source.credential)?
            {
                return Err(StoreError::Conflict);
            }
            let _ = live_control!(connection, dialect, source.control_id);
            let now = database_now!(connection, dialect);
            session.operational(source.credential, now)?;
            if row.expires_at <= now {
                return Err(StoreError::InvalidTransition);
            }
            if let ConnectorCheck::LocalCommand {
                scope,
                execution_id,
                agent_id,
            } = check
            {
                let computer = EntityId::from_dto(EntityKind::Computer, scope.computer_id)?;
                let execution = EntityId::from_dto(EntityKind::Execution, execution_id)?;
                let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
                if session.computer_id != computer
                    || session.execution_id != execution
                    || session.local_agent_id != Some(agent)
                {
                    return Err(StoreError::Forbidden);
                }
                diesel::sql_query(dialect.query(
                    "SELECT c.id FROM computers c WHERE c.id=? AND c.kind='LOCAL' AND c.current_request_id=? AND c.desired_state<>'DELETING'",
                ))
                .bind::<IdentitySql, _>(computer)
                .bind::<Text, _>(scope.request_id)
                .get_result::<IdRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::Conflict)?;
            }
            if let ConnectorCheck::Mount { pod_uid, ext4_root } = check {
                #[derive(diesel::QueryableByName)]
                struct CurrentPod {
                    #[diesel(sql_type = Bool)]
                    found: bool,
                }
                const CURRENT_POD: &str =
                    "SELECT EXISTS (SELECT 1 FROM computers c
                       JOIN computer_providers provider ON provider.id=c.provider_id
                       JOIN computer_resources pod ON pod.computer_id=c.id
                        AND pod.provider_id=c.provider_id AND pod.execution_id=c.current_execution_id
                     WHERE c.id=? AND c.kind='CLOUD' AND c.desired_state='RUNNING'
                       AND c.current_phase<>'RETIRING' AND c.cleanup_completed_at IS NULL
                       AND c.current_execution_id=? AND provider.provider_kind='KUBERNETES'
                       AND pod.resource_kind='POD' AND pod.presence='PRESENT'
                       AND pod.absence_confirmed_at IS NULL AND pod.resource_uid=?) AS found";
                let current = diesel::sql_query(dialect.query(CURRENT_POD))
                    .bind::<IdentitySql, _>(session.computer_id)
                    .bind::<IdentitySql, _>(session.execution_id)
                    .bind::<Text, _>(pod_uid)
                    .get_result::<CurrentPod>(connection)
                    .await?;
                if !current.found {
                    return Err(StoreError::InvalidTransition);
                }
                diesel::sql_query(dialect.query(
                    "INSERT INTO chat_kubernetes_connector_mount_samples
                        (computer_id, execution_id, session_id, connection_id, pod_uid, ext4_root)
                     VALUES (?,?,?,?,?,?)
                     ON CONFLICT (computer_id) DO UPDATE SET
                        execution_id=excluded.execution_id, session_id=excluded.session_id,
                        connection_id=excluded.connection_id, pod_uid=excluded.pod_uid,
                        ext4_root=excluded.ext4_root
                     WHERE chat_kubernetes_connector_mount_samples.connection_id<>excluded.connection_id",
                ))
                .bind::<IdentitySql,_>(session.computer_id)
                .bind::<IdentitySql,_>(session.execution_id)
                .bind::<IdentitySql,_>(session.id)
                .bind::<IdentitySql,_>(row.connection_id)
                .bind::<Text,_>(pod_uid)
                .bind::<Binary,_>(ext4_root.as_slice())
                .execute(connection).await?;
                crate::kubernetes_mounts::compare_kubernetes_mount!(
                    connection,
                    dialect,
                    session.computer_id
                );
            }
            Ok(ConnectorIdentity {
                session_id: session.id.to_dto(EntityKind::ConnectorSession),
                execution_id: session.execution_id.to_dto(EntityKind::Execution),
                computer_id: session.computer_id.to_dto(EntityKind::Computer),
                local_agent_id: session
                    .local_agent_id
                    .map(|id| id.to_dto(EntityKind::Agent)),
                expires_at: session.expires_at.ok_or(StoreError::Integrity)?,
            })
        })
    }
    /// Bootstrap keys cannot open operational streams. This snapshot is captured
    /// before local stream preparation and compared exactly during admission.
    pub async fn prepare_connector_connection(
        &self,
        session_id: &str,
        key: &SecretDigest,
        control_id: &str,
    ) -> Result<ConnectionPreparation, StoreError> {
        if !valid_id(session_id) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let session = lock_session!(connection, dialect, session_id, None);
            session.operational(key, database_now!(connection, dialect))?;
            let route = diesel::sql_query(session.route_scope().route_query(dialect))
                .bind::<IdentitySql, _>(session.route_scope().route_key())
                .get_result::<crate::directory::ComponentRouteRow>(connection)
                .await
                .map(ComponentRoute::from)
                .optional()?;
            session.operational(key, database_now!(connection, dialect))?;
            let _ = live_control!(connection, dialect, control_id);
            Ok(ConnectionPreparation {
                expected: route.map(|row| row.owner()),
                owner: ConnectionOwner {
                    control_id: control_id.into(),
                    connection_id: EntityId::generate(database_now!(connection, dialect))?
                        .to_dto(EntityKind::Connection),
                },
            })
        })
    }
    pub async fn admit_connector_connection(
        &self,
        session_id: &str,
        key: &SecretDigest,
        expected: Option<&ConnectionOwner>,
        owner: &ConnectionOwner,
        policy: DirectoryPolicy,
    ) -> Result<ComponentRoute, StoreError> {
        self.admit_connector_connection_with_epoch(
            session_id,
            key,
            expected,
            owner,
            policy,
            crate::OwnerInputEpoch::Legacy,
        )
        .await
    }
    pub async fn admit_connector_connection_with_epoch(
        &self,
        session_id: &str,
        key: &SecretDigest,
        expected: Option<&ConnectionOwner>,
        owner: &ConnectionOwner,
        policy: DirectoryPolicy,
        input_epoch: crate::OwnerInputEpoch,
    ) -> Result<ComponentRoute, StoreError> {
        self.admit_connector_connection_with_capabilities(
            session_id,
            key,
            expected,
            owner,
            policy,
            ConnectorCapabilities {
                input_epoch,
                work_sessions: false,
            },
        )
        .await
    }

    pub async fn admit_connector_connection_with_capabilities(
        &self,
        session_id: &str,
        key: &SecretDigest,
        expected: Option<&ConnectionOwner>,
        owner: &ConnectionOwner,
        policy: DirectoryPolicy,
        capabilities: ConnectorCapabilities,
    ) -> Result<ComponentRoute, StoreError> {
        if !valid_id(session_id) {
            return Err(StoreError::InvalidInput);
        }
        validate_owner(owner)?;
        if let Some(expected) = expected {
            validate_owner(expected)?;
            if expected == owner {
                return Err(StoreError::InvalidInput);
            }
        }
        operation!(self, notify Connector(session_id), |connection, dialect| {
            let session = lock_session!(connection, dialect, session_id, None);
            session.operational(key, database_now!(connection, dialect))?;
            let route = diesel::sql_query(session.route_scope().route_query(dialect))
                .bind::<IdentitySql, _>(session.route_scope().route_key())
                .get_result::<crate::directory::ComponentRouteRow>(connection)
                .await
                .map(ComponentRoute::from)
                .optional()?;
            if !matches_owner(route.as_ref(), expected) {
                return Err(StoreError::Conflict);
            }
            let _ = live_control!(connection, dialect, &owner.control_id);
            let now = database_now!(connection, dialect);
            session.operational(key, now)?;
            let expiry = policy.expiry(now, true)?;
            let conflict = session.route_scope().conflict_key();
            let upsert = format!(
                "INSERT INTO connector_connections(computer_id,session_id,control_id,connection_id,credential_hash,expires_at,local_agent_id,independent_input,work_sessions)
                 VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT {conflict} DO UPDATE SET
                    session_id=excluded.session_id,control_id=excluded.control_id,
                    connection_id=excluded.connection_id,credential_hash=excluded.credential_hash,
                    expires_at=excluded.expires_at,independent_input=excluded.independent_input,
                    work_sessions=excluded.work_sessions"
            );
            diesel::sql_query(dialect.query(&upsert))
                .bind::<IdentitySql, _>(session.computer_id)
                .bind::<IdentitySql, _>(session.id)
                .bind::<IdentitySql, _>(EntityId::from_dto(
                    EntityKind::ControlInstance,
                    &owner.control_id,
                )?)
                .bind::<IdentitySql, _>(EntityId::from_dto(
                    EntityKind::Connection,
                    &owner.connection_id,
                )?)
                .bind::<Binary, _>(key.as_bytes().as_slice())
                .bind::<BigInt, _>(expiry)
                .bind::<Nullable<IdentitySql>, _>(session.local_agent_id)
                .bind::<diesel::sql_types::Bool, _>(capabilities.input_epoch == crate::OwnerInputEpoch::Independent)
                .bind::<diesel::sql_types::Bool, _>(capabilities.work_sessions)
                .execute(connection)
                .await?;
            diesel::sql_query(dialect.query(
                "DELETE FROM chat_input_publication_drains WHERE execution_id=? AND connection_id<>?",
            ))
            .bind::<IdentitySql, _>(session.execution_id)
            .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Connection, &owner.connection_id)?)
            .execute(connection)
            .await?;
            Ok(ComponentRoute {
                control_id: owner.control_id.clone(),
                connection_id: owner.connection_id.clone(),
                credential_hash: key.as_bytes().to_vec(),
                expires_at: expiry,
            })
        })
    }
    pub async fn renew_connector_connection(
        &self,
        session_id: &str,
        key: &SecretDigest,
        owner: &ConnectionOwner,
        policy: DirectoryPolicy,
    ) -> Result<ComponentRoute, StoreError> {
        if !valid_id(session_id) {
            return Err(StoreError::InvalidInput);
        }
        validate_owner(owner)?;
        operation!(self, |connection, dialect| {
            let session = lock_session!(connection, dialect, session_id, None);
            session.operational(key, database_now!(connection, dialect))?;
            let row = diesel::sql_query(session.route_scope().route_query(dialect))
                .bind::<IdentitySql, _>(session.route_scope().route_key())
                .get_result::<ConnectorRouteRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::Conflict)?;
            if row.session_id != session.id {
                return Err(StoreError::Conflict);
            }
            let mut route = row.route();
            if !matches_owner(Some(&route), Some(owner))
                || !key_matches(Some(&route.credential_hash), key)?
            {
                return Err(StoreError::Conflict);
            }
            let _ = live_control!(connection, dialect, &owner.control_id);
            let now = database_now!(connection, dialect);
            session.operational(key, now)?;
            if route.expires_at <= now {
                return Err(StoreError::InvalidTransition);
            }
            route.expires_at = policy.expiry(now, true)?;
            diesel::sql_query(dialect.query("UPDATE connector_connections SET expires_at=? WHERE computer_id=? AND session_id=? AND control_id=? AND connection_id=?"))
                .bind::<BigInt,_>(route.expires_at).bind::<IdentitySql,_>(session.computer_id).bind::<IdentitySql,_>(session.id).bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::ControlInstance, &owner.control_id)?).bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::Connection, &owner.connection_id)?).execute(connection).await?;
            Ok(route)
        })
    }
    pub async fn close_connector_connection(
        &self,
        session_id: &str,
        key: &SecretDigest,
        owner: &ConnectionOwner,
    ) -> Result<bool, StoreError> {
        if !valid_id(session_id) {
            return Err(StoreError::InvalidInput);
        }
        validate_owner(owner)?;
        operation!(self, notify Connector(session_id), |connection, dialect| {
            let session = lock_session!(connection, dialect, session_id, None);
            session.operational(key, database_now!(connection, dialect))?;
            let row = diesel::sql_query(session.route_scope().route_query(dialect))
                .bind::<IdentitySql, _>(session.route_scope().route_key())
                .get_result::<ConnectorRouteRow>(connection)
                .await
                .optional()?;
            let Some(row) = row else {
                return Ok(false);
            };
            if row.session_id != session.id {
                return Ok(false);
            }
            let route = row.route();
            if !matches_owner(Some(&route), Some(owner))
                || !key_matches(Some(&route.credential_hash), key)?
            {
                return Ok(false);
            }
            Ok(diesel::sql_query(dialect.query("DELETE FROM connector_connections WHERE computer_id=? AND session_id=? AND control_id=? AND connection_id=?"))
                .bind::<IdentitySql,_>(session.computer_id).bind::<IdentitySql,_>(session.id).bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::ControlInstance, &owner.control_id)?).bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::Connection, &owner.connection_id)?).execute(connection).await?==1)
        })
    }
    pub async fn resolve_connector_route(
        &self,
        computer_id: &str,
    ) -> Result<Option<ResolvedRoute>, StoreError> {
        self.resolve_connector_scope(ConnectorRouteScope::Cloud(EntityId::from_dto(
            EntityKind::Computer,
            computer_id,
        )?))
        .await
    }

    pub async fn resolve_local_connector_route(
        &self,
        agent_id: &str,
    ) -> Result<Option<ResolvedRoute>, StoreError> {
        self.resolve_connector_scope(ConnectorRouteScope::Local(EntityId::from_dto(
            EntityKind::Agent,
            agent_id,
        )?))
        .await
    }

    async fn resolve_connector_scope(
        &self,
        scope: ConnectorRouteScope,
    ) -> Result<Option<ResolvedRoute>, StoreError> {
        operation!(self, |connection, dialect| {
            let computer_id = match scope {
                ConnectorRouteScope::Cloud(computer) => computer,
                ConnectorRouteScope::Local(agent) => {
                    let computer = diesel::sql_query(dialect.query(
                        "SELECT computer_id AS id FROM local_agent_executions WHERE agent_id=?",
                    ))
                    .bind::<IdentitySql, _>(agent)
                    .get_result::<IdRow>(connection)
                    .await
                    .optional()?;
                    let Some(computer) = computer else {
                        return Ok(None);
                    };
                    computer.id
                }
            };
            let lock = match dialect {
                Dialect::Postgres => "SELECT id FROM computers WHERE id=? FOR NO KEY UPDATE",
                Dialect::Sqlite => "SELECT id FROM computers WHERE id=?",
            };
            let computer = diesel::sql_query(dialect.query(lock))
                .bind::<IdentitySql, _>(computer_id)
                .get_result::<IdRow>(connection)
                .await
                .optional()?;
            if computer.is_none() {
                return Ok(None);
            }
            let route = diesel::sql_query(scope.route_query(dialect))
                .bind::<IdentitySql, _>(scope.route_key())
                .get_result::<ConnectorRouteRow>(connection)
                .await
                .optional()?;
            let Some(route) = route else {
                return Ok(None);
            };
            let session =
                diesel::sql_query(dialect.query(&format!("{SESSION_QUERY} WHERE s.id=?")))
                    .bind::<IdentitySql, _>(route.session_id)
                    .get_result::<SessionRow>(connection)
                    .await
                    .optional()?;
            let Some(session) = session else {
                return Ok(None);
            };
            if session.route_scope() != scope {
                return Ok(None);
            }
            let input_epoch = if route.independent_input {
                crate::OwnerInputEpoch::Independent
            } else {
                crate::OwnerInputEpoch::Legacy
            };
            let work_sessions = route.work_sessions;
            let route = route.route();
            let control = diesel::sql_query(dialect.query(control_query(dialect, false)))
                .bind::<IdentitySql, _>(EntityId::from_dto(
                    EntityKind::ControlInstance,
                    &route.control_id,
                )?)
                .get_result::<crate::directory::ControlRow>(connection)
                .await
                .map(ControlRegistration::from)
                .optional()?;
            let Some(control) = control else {
                return Ok(None);
            };
            let now = database_now!(connection, dialect);
            if control.draining || control.expires_at <= now || route.expires_at <= now {
                return Ok(None);
            }
            let key = SecretDigest::from_bytes(
                route
                    .credential_hash
                    .as_slice()
                    .try_into()
                    .map_err(|_| StoreError::Integrity)?,
            );
            match session.operational(&key, now) {
                Ok(_) => {}
                Err(StoreError::Unauthenticated) => return Ok(None),
                Err(error) => return Err(error),
            }
            Ok(Some(ResolvedRoute {
                component: route,
                control,
                input_epoch,
                work_sessions,
            }))
        })
    }
    pub async fn issue_connector_session(
        &self,
        provider_id: &str,
        provider_key: &SecretDigest,
        execution_id: &str,
        draft: &ConnectorSessionDraft,
        now: i64,
    ) -> Result<ConnectorSessionResult, StoreError> {
        self.issue_connector_session_authorized(
            SessionAuthority::Key {
                provider: provider_id,
                key: provider_key,
            },
            execution_id,
            draft,
            now,
        )
        .await
    }
    pub async fn issue_connector_session_from_source(
        &self,
        source: &crate::ProviderSource<'_>,
        execution_id: &str,
        draft: &ConnectorSessionDraft,
        now: i64,
    ) -> Result<ConnectorSessionResult, StoreError> {
        self.issue_connector_session_authorized(
            SessionAuthority::Connection(source),
            execution_id,
            draft,
            now,
        )
        .await
    }
    async fn issue_connector_session_authorized(
        &self,
        authority: SessionAuthority<'_>,
        execution_id: &str,
        draft: &ConnectorSessionDraft,
        now: i64,
    ) -> Result<ConnectorSessionResult, StoreError> {
        let provider_id = authority.provider();
        let provider_key = authority.key();
        if !valid_id(&draft.request_id) {
            return Err(StoreError::InvalidInput);
        }
        let execution_identity = EntityId::from_dto(EntityKind::Execution, execution_id)?;
        let provider_identity = EntityId::from_dto(EntityKind::Provider, provider_id)?;
        operation!(self, |connection, dialect| {
            let now = if let SessionAuthority::Connection(source) = authority {
                current_source!(connection, dialect, source).1
            } else {
                let _ = authenticate_provider!(connection, dialect, provider_id, provider_key, now);
                now
            };
            let q = "SELECT c.id AS computer_id,c.current_execution_id,c.desired_state,e.retired_at FROM computer_executions e JOIN computers c ON c.id=e.computer_id WHERE e.id=? AND c.provider_id=?";
            let q = match dialect {
                Dialect::Postgres => format!("{q} FOR NO KEY UPDATE OF c"),
                Dialect::Sqlite => q.into(),
            };
            let binding = diesel::sql_query(dialect.query(&q))
                .bind::<IdentitySql, _>(execution_identity)
                .bind::<IdentitySql, _>(provider_identity)
                .get_result::<ExecutionBinding>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            if binding.current_execution_id != Some(execution_identity)
                || binding.retired_at.is_some()
                || binding.desired_state == "DELETING"
            {
                return Err(StoreError::InvalidTransition);
            }
            if let SessionAuthority::Connection(source) = authority {
                let _ = current_source!(connection, dialect, source);
            }
            issue_bound_session!(
                self,
                connection,
                dialect,
                binding.computer_id,
                execution_identity,
                draft,
                now
            )
        })
    }

    pub async fn reserve_mac_execution(
        &self,
        actor: &SecretDigest,
        request: &MacExecutionRequest<'_>,
        draft: &ConnectorSessionDraft,
        now: i64,
    ) -> Result<ConnectorSessionResult, StoreError> {
        if !valid_id(&draft.request_id) {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, request.agent_id)?;
        let computer = EntityId::from_dto(
            EntityKind::Computer,
            request
                .mac
                .expected_computer_id
                .as_deref()
                .ok_or(StoreError::InvalidInput)?,
        )?;
        let expected = request
            .expected_execution_id
            .map(|id| EntityId::from_dto(EntityKind::Execution, id))
            .transpose()?;
        operation!(self, notify Agent(request.agent_id), |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let owner = EntityId::from_dto(EntityKind::User, &user.id)?;
            let scope = crate::conversations::authority::owned_agent_user!(
                connection, dialect, owner, agent
            );
            if scope.computer_id != computer || scope.desired_state == "DELETING" {
                return Err(StoreError::NotFound);
            }
            let time = database_now!(connection, dialect);
            let account = diesel::sql_query(dialect.query(
                "SELECT id FROM auth_sessions WHERE user_id=? AND revoked_at IS NULL AND expires_at>?
                 AND (current_hash=? OR (previous_hash=? AND previous_valid_until>?))",
            ))
            .bind::<IdentitySql,_>(owner)
            .bind::<BigInt,_>(time)
            .bind::<Binary,_>(actor.as_bytes().as_slice())
            .bind::<Binary,_>(actor.as_bytes().as_slice())
            .bind::<BigInt,_>(time)
            .get_result::<IdRow>(connection).await.optional()?.ok_or(StoreError::Unauthenticated)?.id;
            let installation = diesel::sql_query(crate::installation_identity::SELECT_FINGERPRINT).get_result::<crate::installation_identity::FingerprintRow>(connection).await?.value().map_err(|_|StoreError::Integrity)?;
            let digest=crate::computers::assignment_digest(&installation,&owner.to_dto(EntityKind::User),computer,&agent.to_dto(EntityKind::Agent),request.binding_secret);
            let current = diesel::sql_query(dialect.query(
                "SELECT w.computer_id,l.execution_id FROM mac_agent_workspaces w
                 JOIN mac_computer_bindings m ON m.computer_id=w.computer_id
                 LEFT JOIN local_agent_executions l ON l.agent_id=w.agent_id
                 WHERE w.agent_id=? AND w.computer_id=? AND w.state='READY' AND w.binding_digest=?
                 AND m.owner_user_id=? AND m.proof_digest=?",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(computer)
            .bind::<Binary, _>(digest.as_slice())
            .bind::<IdentitySql, _>(owner)
            .bind::<Binary, _>(request.mac.continuity.as_bytes().as_slice())
            .get_result::<LocalExecution>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            let accepted = diesel::sql_query(dialect.query(
                "SELECT execution_id,account_session_id,expected_execution_id
                 FROM mac_execution_accounts WHERE agent_id=? AND request_id=?",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<Text, _>(&draft.request_id)
            .get_result::<AcceptedMacExecution>(connection)
            .await
            .optional()?;
            if let Some(recovery) = request.recovery_execution_id {
                if accepted.is_none() {
                    return Err(StoreError::Conflict);
                }
                require_reconciled_execution!(connection, dialect, current.execution_id, recovery);
            }
            if let Some(accepted) = accepted {
                if current.execution_id != Some(accepted.execution_id)
                    || accepted.account_session_id != Some(account)
                    || accepted.expected_execution_id != expected
                {
                    return Err(StoreError::Conflict);
                }
                return issue_bound_session!(
                    self,
                    connection,
                    dialect,
                    computer,
                    accepted.execution_id,
                    draft,
                    time
                );
            }
            crate::computers::require_available!(connection,dialect,computer);
            if current.execution_id != expected {
                return Err(StoreError::Conflict);
            }
            if let Some(previous) = current.execution_id {
                settle_withdrawn_mac_inputs!(connection, dialect, previous, time);
                revoke_execution!(
                    connection,
                    dialect,
                    &previous.to_dto(EntityKind::Execution),
                    time
                );
                diesel::sql_query(dialect.query(
                    "DELETE FROM local_agent_executions WHERE agent_id=? AND execution_id=?",
                ))
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(previous)
                .execute(connection)
                .await?;
            }
            let execution = EntityId::generate(time)?;
            diesel::sql_query(dialect.query("INSERT INTO computer_executions(id,computer_id,initial_allocation,created_at) VALUES(?,?,FALSE,?)"))
                .bind::<IdentitySql,_>(execution).bind::<IdentitySql,_>(computer).bind::<BigInt,_>(time)
                .execute(connection).await?;
            diesel::sql_query(dialect.query("INSERT INTO local_agent_executions(agent_id,computer_id,execution_id) VALUES(?,?,?)"))
                .bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(computer).bind::<IdentitySql,_>(execution)
                .execute(connection).await?;
            diesel::sql_query(dialect.query(
                "INSERT INTO mac_execution_accounts(execution_id,agent_id,account_session_id,request_id,expected_execution_id) VALUES(?,?,?,?,?)",
            ))
            .bind::<IdentitySql, _>(execution)
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(account)
            .bind::<Text, _>(&draft.request_id)
            .bind::<Nullable<IdentitySql>, _>(expected)
            .execute(connection)
            .await?;
            issue_bound_session!(
                self,
                connection,
                dialect,
                current.computer_id,
                execution,
                draft,
                time
            )
        })
    }

    /// Release a single Agent's exact execution, optionally with confirmed App Server exit.
    pub async fn release_mac_execution(
        &self,
        actor: &SecretDigest,
        mac: &MacComputerProof,
        agent_id: &str,
        execution_id: &str,
        app_server_exited: bool,
        now: i64,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let execution = EntityId::from_dto(EntityKind::Execution, execution_id)?;
        let computer = EntityId::from_dto(
            EntityKind::Computer,
            mac.expected_computer_id
                .as_deref()
                .ok_or(StoreError::InvalidInput)?,
        )?;
        operation!(self, notify Agent(agent_id), |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let owner = EntityId::from_dto(EntityKind::User, &user.id)?;
            let scope = crate::conversations::authority::owned_agent_user!(
                connection, dialect, owner, agent
            );
            if scope.computer_id != computer {
                return Err(StoreError::NotFound);
            }
            diesel::sql_query(dialect.query(
                "SELECT computer_id AS id FROM mac_computer_bindings
                 WHERE computer_id=? AND owner_user_id=? AND proof_digest=?",
            ))
            .bind::<IdentitySql, _>(computer)
            .bind::<IdentitySql, _>(owner)
            .bind::<Binary, _>(mac.continuity.as_bytes().as_slice())
            .get_result::<IdRow>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            diesel::sql_query(dialect.query(
                "SELECT e.id FROM computer_executions e
                 JOIN mac_execution_accounts m ON m.execution_id=e.id
                 WHERE e.id=? AND e.computer_id=? AND m.agent_id=?",
            ))
            .bind::<IdentitySql, _>(execution)
            .bind::<IdentitySql, _>(computer)
            .bind::<IdentitySql, _>(agent)
            .get_result::<IdRow>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            let removed = diesel::sql_query(dialect.query(
                "DELETE FROM local_agent_executions WHERE agent_id=? AND computer_id=? AND execution_id=?",
            ))
            .bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(computer)
            .bind::<IdentitySql,_>(execution).execute(connection).await?;
            if removed != 0 || app_server_exited {
                let time = database_now!(connection, dialect);
                if removed != 0 {
                    settle_withdrawn_mac_inputs!(connection, dialect, execution, time);
                    revoke_execution!(connection, dialect, execution_id, time);
                }
                if app_server_exited {
                    diesel::sql_query(dialect.query(
                        "UPDATE computer_executions SET retired_at=? WHERE id=? AND retired_at IS NULL",
                    ))
                    .bind::<BigInt, _>(time)
                    .bind::<IdentitySql, _>(execution)
                    .execute(connection)
                    .await?;
                }
            }
            Ok(())
        })
    }

    /// Reserve the current execution and issue its initial session atomically.
    /// Standalone uses one durable Computer and a separate binding per Agent.
    pub async fn reserve_local_execution(
        &self,
        owner: &LocalOwner,
        agent_id: &str,
        draft: &ConnectorSessionDraft,
        now: i64,
    ) -> Result<ConnectorSessionResult, StoreError> {
        self.reserve_workspace_execution(owner, agent_id, draft, now, None)
            .await
    }

    /// Recovery requires an already current execution with settled dispatches.
    pub async fn reserve_workspace_execution(
        &self,
        owner: &LocalOwner,
        agent_id: &str,
        draft: &ConnectorSessionDraft,
        now: i64,
        recovery_execution_id: Option<&str>,
    ) -> Result<ConnectorSessionResult, StoreError> {
        if !valid_id(&draft.request_id) {
            return Err(StoreError::InvalidInput);
        }
        let owner_id = self.local_owner_identity(owner)?;
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        lease.immediate_transaction::<_, StoreError, _>(async |connection| {
            let target = diesel::sql_query(
                "SELECT a.computer_id,l.execution_id FROM agents a
                 JOIN standalone_installations installation
                   ON installation.user_id=a.owner_user_id AND installation.computer_id=a.computer_id
                 JOIN standalone_agent_workspaces w ON w.agent_id=a.id AND w.state='READY'
                 JOIN agent_authentication_selections selection ON selection.agent_id=a.id
                 JOIN external_authentications auth ON auth.id=selection.authentication_id AND auth.owner_user_id=a.owner_user_id
                 LEFT JOIN local_agent_executions l ON l.agent_id=a.id
                 WHERE a.id=? AND a.owner_user_id=? AND a.computer_kind='LOCAL' AND NOT EXISTS(SELECT 1 FROM mac_workspace_moves m WHERE m.computer_id=a.computer_id AND NOT m.ended)",
            )
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(owner_id)
            .get_result::<LocalExecution>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            if let Some(recovery) = recovery_execution_id {
                require_reconciled_execution!(connection, Dialect::Sqlite, target.execution_id, recovery);
            }
            let execution = if let Some(existing) = target.execution_id {
                existing
            } else {
                let execution = EntityId::generate(now)?;
                diesel::sql_query(
                    "INSERT INTO computer_executions(id,computer_id,initial_allocation,created_at)
                     VALUES(?,?,FALSE,?)",
                )
                .bind::<IdentitySql, _>(execution)
                .bind::<IdentitySql, _>(target.computer_id)
                .bind::<BigInt, _>(now)
                .execute(connection)
                .await?;
                diesel::sql_query(
                    "INSERT INTO local_agent_executions(agent_id,computer_id,execution_id) VALUES(?,?,?)",
                )
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(target.computer_id)
                .bind::<IdentitySql, _>(execution)
                .execute(connection)
                .await?;
                execution
            };
            issue_bound_session!(self, connection, Dialect::Sqlite, target.computer_id, execution, draft, now)
        }).await
    }

    /// Get the current Connector binding for the local Agent.
    pub async fn local_execution_id(
        &self,
        owner: &LocalOwner,
        agent_id: &str,
    ) -> Result<Option<String>, StoreError> {
        let owner_id = self.local_owner_identity(owner)?;
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        Ok(diesel::sql_query(
            "SELECT l.execution_id AS id FROM local_agent_executions l
             JOIN agents a ON a.id=l.agent_id AND a.computer_id=l.computer_id
             JOIN standalone_installations i ON i.user_id=a.owner_user_id AND i.computer_id=a.computer_id
             WHERE l.agent_id=? AND i.user_id=?",
        )
        .bind::<IdentitySql, _>(agent)
        .bind::<IdentitySql, _>(owner_id)
        .get_result::<IdRow>(&mut *lease)
        .await
        .optional()?
        .map(|row| row.id.to_dto(EntityKind::Execution)))
    }

    /// Release the exact binding and revoke its Connector authority.
    pub async fn release_local_execution(
        &self,
        owner: &LocalOwner,
        agent_id: &str,
        execution_id: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        let owner_id = self.local_owner_identity(owner)?;
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let execution = EntityId::from_dto(EntityKind::Execution, execution_id)?;
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        lease.immediate_transaction::<_, StoreError, _>(async |connection| {
            let removed = diesel::sql_query(
                "DELETE FROM local_agent_executions WHERE agent_id=? AND execution_id=? AND EXISTS (
                   SELECT 1 FROM agents a JOIN standalone_installations installation
                     ON installation.user_id=a.owner_user_id AND installation.computer_id=a.computer_id
                   WHERE a.id=local_agent_executions.agent_id AND a.owner_user_id=?
                 )",
            )
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(execution)
            .bind::<IdentitySql, _>(owner_id)
            .execute(connection)
            .await?;
            if removed == 0 { return Ok(false); }
            diesel::sql_query("UPDATE computer_executions SET retired_at=? WHERE id=?")
                .bind::<BigInt, _>(now)
                .bind::<IdentitySql, _>(execution)
                .execute(connection)
                .await?;
            revoke_execution!(connection, Dialect::Sqlite, execution_id, now);
            Ok(true)
        }).await
    }

    pub async fn exchange_connector_key(
        &self,
        session_id: &str,
        initial_key: &SecretDigest,
        draft: &ComponentKeyDraft,
        policy: ComponentKeyPolicy,
        now: i64,
    ) -> Result<ComponentKeyResult, StoreError> {
        self.mutate_connector_key(
            session_id,
            initial_key,
            draft,
            policy,
            now,
            KeyMutation::Exchange,
        )
        .await
    }
    pub async fn refresh_connector_key(
        &self,
        session_id: &str,
        current_key: &SecretDigest,
        draft: &ComponentKeyDraft,
        policy: ComponentKeyPolicy,
        now: i64,
    ) -> Result<ComponentKeyResult, StoreError> {
        self.mutate_connector_key(
            session_id,
            current_key,
            draft,
            policy,
            now,
            KeyMutation::Refresh,
        )
        .await
    }
    async fn mutate_connector_key(
        &self,
        session_id: &str,
        presented: &SecretDigest,
        draft: &ComponentKeyDraft,
        policy: ComponentKeyPolicy,
        now: i64,
        kind: KeyMutation,
    ) -> Result<ComponentKeyResult, StoreError> {
        if !valid_id(session_id) || !valid_id(&draft.request_id) {
            return Err(StoreError::InvalidInput);
        }
        let (key_expiry, _) = policy.times(now)?;
        let fingerprint = payload_fingerprint(
            "connector-key-mutation",
            &[session_id.as_bytes(), kind.label().as_bytes()],
        );
        let context = format!("computer-connector-operational:{session_id}");
        let envelope = self.cipher.protect_latest(&context, &draft.token)?;
        operation!(self, |connection, dialect| {
            let current = lock_session!(connection, dialect, session_id, None);
            if !current.active(now) {
                return Err(StoreError::Unauthenticated);
            }
            let expires_at = current
                .mac_account_expires_at
                .unwrap_or(key_expiry)
                .min(key_expiry);
            let proactive_after = connector_refresh_time(policy, now, expires_at)?;
            let may_rotate = match kind {
                KeyMutation::Exchange => {
                    if !key_matches(Some(current.initial_hash.as_slice()), presented)? {
                        return Err(StoreError::Unauthenticated);
                    }
                    true
                }
                KeyMutation::Refresh => current.operational(presented, now)?,
            };
            let receipt=diesel::sql_query(dialect.query("SELECT payload_hash,result_hash FROM connector_key_requests WHERE session_id=? AND request_id=?"))
                .bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::ConnectorSession, session_id)?).bind::<Text,_>(&draft.request_id).get_result::<KeyRequestRow>(connection).await.optional()?;
            if let Some(receipt) = receipt {
                if receipt.payload_hash != fingerprint {
                    return Err(StoreError::Conflict);
                }
                if current.current_request_id.as_deref() != Some(draft.request_id.as_str())
                    || current.current_hash.as_deref() != Some(receipt.result_hash.as_slice())
                    || !current.expires_at.is_some_and(|expiry| expiry > now)
                {
                    return Err(StoreError::InvalidTransition);
                }
                let token = recover_key(
                    &self.cipher,
                    &context,
                    &receipt.result_hash,
                    current.recovery_nonce.as_deref(),
                    current.recovery_ciphertext.as_deref(),
                )?;
                let issued = current.issued_at.ok_or(StoreError::Integrity)?;
                let expires = current.expires_at.ok_or(StoreError::Integrity)?;
                return Ok(ComponentKeyResult {
                    token,
                    issued_at: issued,
                    expires_at: expires,
                    proactive_after: connector_refresh_time(policy, issued, expires)?,
                });
            }
            if !may_rotate {
                return Err(StoreError::InvalidTransition);
            }
            let digest = draft.token.digest();
            if current.current_hash.as_deref() == Some(digest.as_bytes().as_slice())
                || current.previous_hash.as_deref() == Some(digest.as_bytes().as_slice())
                || current.initial_hash.as_slice() == digest.as_bytes().as_slice()
            {
                return Err(StoreError::InvalidInput);
            }
            let (previous, overlap) = if kind == KeyMutation::Refresh {
                let expiry = current.expires_at.ok_or(StoreError::Integrity)?;
                (
                    current.current_hash.as_deref(),
                    Some(
                        now.checked_add(policy.overlap_ms)
                            .ok_or(StoreError::InvalidInput)?
                            .min(expiry),
                    ),
                )
            } else {
                (None, None)
            };
            diesel::sql_query(dialect.query("UPDATE connector_sessions SET current_hash=?,previous_hash=?,previous_valid_until=?,issued_at=?,expires_at=?,current_request_id=?,recovery_nonce=?,recovery_ciphertext=? WHERE id=?"))
                .bind::<Binary,_>(digest.as_bytes().as_slice()).bind::<Nullable<Binary>,_>(previous).bind::<Nullable<BigInt>,_>(overlap).bind::<BigInt,_>(now).bind::<BigInt,_>(expires_at)
                .bind::<Text,_>(&draft.request_id).bind::<Binary,_>(envelope.nonce().as_slice()).bind::<Binary,_>(envelope.ciphertext()).bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::ConnectorSession, session_id)?).execute(connection).await?;
            diesel::sql_query(dialect.query("INSERT INTO connector_key_requests(session_id,request_id,purpose,payload_hash,result_hash) VALUES(?,?,?,?,?)"))
                .bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::ConnectorSession, session_id)?).bind::<Text,_>(&draft.request_id).bind::<Text,_>(kind.label()).bind::<Binary,_>(fingerprint.as_slice()).bind::<Binary,_>(digest.as_bytes().as_slice()).execute(connection).await?;
            if kind == KeyMutation::Exchange {
                diesel::sql_query(
                    dialect.query("DELETE FROM connector_connections WHERE session_id=?"),
                )
                .bind::<IdentitySql, _>(EntityId::from_dto(
                    EntityKind::ConnectorSession,
                    session_id,
                )?)
                .execute(connection)
                .await?;
            }
            Ok(ComponentKeyResult {
                token: BearerSecret::parse(draft.token.expose().to_owned())?,
                issued_at: now,
                expires_at,
                proactive_after,
            })
        })
    }

    pub async fn connector_key_identity(
        &self,
        session_id: &str,
        key: &SecretDigest,
        now: i64,
    ) -> Result<ConnectorIdentity, StoreError> {
        operation!(self, |connection, dialect| {
            let current = lock_session!(connection, dialect, session_id, None);
            current.operational(key, now)?;
            Ok(ConnectorIdentity {
                session_id: current.id.to_dto(EntityKind::ConnectorSession),
                execution_id: current.execution_id.to_dto(EntityKind::Execution),
                computer_id: current.computer_id.to_dto(EntityKind::Computer),
                local_agent_id: current
                    .local_agent_id
                    .map(|id| id.to_dto(EntityKind::Agent)),
                expires_at: current.expires_at.ok_or(StoreError::Integrity)?,
            })
        })
    }

    pub async fn revoke_connector_session(
        &self,
        provider_id: &str,
        provider_key: &SecretDigest,
        session_id: &str,
        request_id: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        self.revoke_connector_session_authorized(
            SessionAuthority::Key {
                provider: provider_id,
                key: provider_key,
            },
            session_id,
            request_id,
            now,
        )
        .await
    }
    pub async fn revoke_connector_session_from_source(
        &self,
        source: &crate::ProviderSource<'_>,
        session_id: &str,
        request_id: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        self.revoke_connector_session_authorized(
            SessionAuthority::Connection(source),
            session_id,
            request_id,
            now,
        )
        .await
    }
    async fn revoke_connector_session_authorized(
        &self,
        authority: SessionAuthority<'_>,
        session_id: &str,
        request_id: &str,
        now: i64,
    ) -> Result<(), StoreError> {
        let provider_id = authority.provider();
        let provider_key = authority.key();
        if !valid_id(request_id) {
            return Err(StoreError::InvalidInput);
        }
        let fingerprint =
            payload_fingerprint("connector-session-revocation", &[session_id.as_bytes()]);
        operation!(self, notify Connector(session_id), |connection, dialect| {
            let now = if let SessionAuthority::Connection(source) = authority {
                current_source!(connection, dialect, source).1
            } else {
                let _ = authenticate_provider!(connection, dialect, provider_id, provider_key, now);
                now
            };
            let current = lock_session!(connection, dialect, session_id, Some(provider_id));
            if current.provider_id != Some(EntityId::from_dto(EntityKind::Provider, provider_id)?) {
                return Err(StoreError::NotFound);
            }
            if let SessionAuthority::Connection(source) = authority {
                let _ = current_source!(connection, dialect, source);
            }
            if let Some(prior)=diesel::sql_query(dialect.query("SELECT payload_hash,result_hash FROM connector_key_requests WHERE session_id=? AND request_id=?"))
                .bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::ConnectorSession, session_id)?).bind::<Text,_>(request_id).get_result::<KeyRequestRow>(connection).await.optional()? {
                if prior.payload_hash!=fingerprint { return Err(StoreError::Conflict); }
                if current.revoked_at.is_none() || prior.result_hash!=current.initial_hash { return Err(StoreError::InvalidTransition); }
                return Ok(());
            }
            diesel::sql_query(dialect.query("UPDATE connector_sessions SET revoked_at=COALESCE(revoked_at,?),initial_nonce=NULL,initial_ciphertext=NULL,current_hash=NULL,previous_hash=NULL,previous_valid_until=NULL,issued_at=NULL,expires_at=NULL,current_request_id=NULL,recovery_nonce=NULL,recovery_ciphertext=NULL WHERE id=?"))
                .bind::<BigInt,_>(now).bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::ConnectorSession, session_id)?).execute(connection).await?;
            diesel::sql_query(dialect.query("INSERT INTO connector_key_requests(session_id,request_id,purpose,payload_hash,result_hash) VALUES(?,?,'REVOKE',?,?)"))
                .bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::ConnectorSession, session_id)?).bind::<Text,_>(request_id).bind::<Binary,_>(fingerprint.as_slice()).bind::<Binary,_>(&current.initial_hash).execute(connection).await?;
            diesel::sql_query(
                dialect.query("DELETE FROM connector_connections WHERE session_id=?"),
            )
            .bind::<IdentitySql, _>(EntityId::from_dto(
                EntityKind::ConnectorSession,
                session_id,
            )?)
            .execute(connection)
            .await?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ComponentKeyPolicy, StoreError, connector_refresh_time};

    #[test]
    fn shortened_connector_credential_refreshes_before_expiry() -> Result<(), StoreError> {
        let policy = ComponentKeyPolicy::default();
        let issued = 100_000;
        assert_eq!(
            connector_refresh_time(policy, issued, issued + policy.validity_ms)?,
            issued + policy.proactive_after_ms
        );
        assert_eq!(
            connector_refresh_time(policy, issued, issued + 2_000)?,
            issued + 1_000
        );
        assert_eq!(connector_refresh_time(policy, issued, issued + 1)?, issued);
        Ok(())
    }
}
