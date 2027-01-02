//! Short-lived delivery references enrolled with the original publication.
use super::authority::LockedTeam;
use super::*;
use crate::{LocalOwner, OwnerAdmission};
use chapchoo_crypto::{
    ExternalSecret, ExternalSecretContext, ExternalSecretEnvelope, ExternalSecretKind,
    ExternalSecretOwner,
};

pub(super) const MESSAGE_DELAY_MS: i64 = 5_000;
pub(super) const MESSAGE_LIFETIME_MS: i64 = 60_000;

const ENROLL: &str = "INSERT INTO notification_deliveries(
    registration_id,generation,conversation_id,message_id,request_occurrence_id,work_request_id,due_at,expires_at
)
SELECT r.id,r.generation,c.id,?,?,?,?,?
FROM conversations c
JOIN agents a ON a.id=c.agent_id
JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
JOIN teams t ON t.id=a.team_id AND t.deletion_requested_at IS NULL
JOIN notification_registrations r ON r.owner_user_id=a.owner_user_id AND r.expires_at>?
LEFT JOIN auth_sessions s ON s.id=r.session_id
WHERE c.id=? AND (r.session_id IS NULL OR (s.revoked_at IS NULL AND s.expires_at>?))
  AND NOT EXISTS (
    SELECT 1 FROM agent_notification_mutes muted
    WHERE muted.agent_id=a.id AND muted.owner_user_id=r.owner_user_id
  )";

pub(super) fn enrollment_query(dialect: Dialect) -> String {
    // Lock the generation before entering the delivery table. A concurrent
    // renewal must either remove this delivery or precede its enrollment.
    let lock = match dialect {
        Dialect::Postgres => " ORDER BY r.id FOR KEY SHARE OF r",
        Dialect::Sqlite => "",
    };
    dialect.query(&format!("{ENROLL}{lock} ON CONFLICT DO NOTHING"))
}

fn registration_for_update(dialect: Dialect, query: &str) -> String {
    match dialect {
        Dialect::Postgres => format!("{} FOR UPDATE", dialect.query(query)),
        Dialect::Sqlite => dialect.query(query),
    }
}

macro_rules! enroll {
    ($connection:expr, $dialect:expr, $conversation:expr, $message:expr, $request:expr, $work:expr,
     $due:expr, $expires:expr, $now:expr) => {{
        diesel::sql_query($crate::conversations::notification_delivery::enrollment_query($dialect))
            .bind::<Nullable<IdentitySql>, _>($message)
            .bind::<Nullable<Text>, _>($request)
            .bind::<Nullable<Text>, _>($work)
            .bind::<BigInt, _>($due)
            .bind::<BigInt, _>($expires)
            .bind::<BigInt, _>($now)
            .bind::<IdentitySql, _>($conversation)
            .bind::<BigInt, _>($now)
            .execute($connection)
            .await?
    }};
}
pub(super) use enroll;

macro_rules! enroll_message {
    ($connection:expr, $dialect:expr, $conversation:expr, $message:expr, $now:expr) => {{
        use $crate::conversations::notification_delivery::{
            MESSAGE_DELAY_MS, MESSAGE_LIFETIME_MS, enroll,
        };
        let now = $now;
        enroll!(
            $connection,
            $dialect,
            $conversation,
            Some($message),
            None::<&str>,
            None::<&str>,
            now.saturating_add(MESSAGE_DELAY_MS),
            now.saturating_add(MESSAGE_LIFETIME_MS),
            now
        )
    }};
}
pub(super) use enroll_message;

/// The paired endpoint supplies the persisted pairing identity after authentication.
/// Local presentation uses a host-issued foreground session identifier.
pub enum NotificationConnection<'a> {
    Hosted(&'a SecretDigest),
    PairedMac {
        owner: &'a LocalOwner,
        pairing: &'a str,
    },
    Standalone {
        owner: &'a LocalOwner,
        presentation: &'a str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationTransport {
    Local,
    Apns,
    Forwarder,
}

impl NotificationTransport {
    fn database(self) -> &'static str {
        match self {
            Self::Local => "LOCAL",
            Self::Apns => "APNS",
            Self::Forwarder => "FORWARDER",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationRegistration {
    pub id: String,
    pub generation: i64,
}

pub struct BindNotificationRegistration<'a> {
    pub installation_id: &'a str,
    pub previous: Option<&'a NotificationRegistration>,
    pub transport: NotificationTransport,
    pub choice_id: &'a str,
    pub envelope_key: Option<&'a [u8]>,
    pub provider_registration: Option<&'a ExternalSecret>,
    pub expires_at: i64,
}

#[derive(diesel::QueryableByName)]
struct RetiredRegistration {
    #[diesel(sql_type=Text)]
    choice_id: String,
    #[diesel(sql_type=Nullable<Binary>)]
    provider_registration: Option<Vec<u8>>,
}

#[derive(diesel::QueryableByName)]
struct RegistrationRow {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
    #[diesel(sql_type=BigInt)]
    generation: i64,
    #[diesel(sql_type=BigInt)]
    expires_at: i64,
}

#[derive(diesel::QueryableByName)]
struct HandoffAuthority {
    #[diesel(sql_type=IdentitySql)]
    owner_user_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    team_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    computer_id: EntityId,
}

macro_rules! scoped_owner {
    ($store:expr, $connection:expr, $dialect:expr, $caller:expr, $now:expr) => {{
        let caller = $caller;
        let now = $now;
        let admission = match caller {
            NotificationConnection::Hosted(digest) => OwnerAdmission::Session(digest),
            NotificationConnection::PairedMac { owner, .. }
            | NotificationConnection::Standalone { owner, .. } => OwnerAdmission::Local(owner),
        };
        let user = crate::models::admit_owner!($store, $connection, $dialect, admission, now);
        let user = EntityId::from_dto(EntityKind::User, &user)?;
        let (session, route) = match caller {
            NotificationConnection::Hosted(digest) => {
                let id = diesel::sql_query($dialect.query(
                    "SELECT id FROM auth_sessions WHERE user_id=? AND revoked_at IS NULL
                     AND expires_at>? AND (current_hash=? OR (previous_hash=? AND previous_valid_until>?))",
                ))
                .bind::<IdentitySql,_>(user).bind::<BigInt,_>(now)
                .bind::<Binary,_>(digest.as_bytes().as_slice())
                .bind::<Binary,_>(digest.as_bytes().as_slice()).bind::<BigInt,_>(now)
                .get_result::<LockedTeam>($connection).await.optional()?
                .ok_or(StoreError::Unauthenticated)?._id;
                (Some(id), id.to_dto(EntityKind::AuthSession))
            }
            NotificationConnection::PairedMac { pairing, .. } => (None, format!("pairing/{pairing}")),
            NotificationConnection::Standalone { presentation, .. } => {
                (None, format!("presentation/{presentation}"))
            }
        };
        (user, session, route)
    }};
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationClaim {
    job: i64,
    claim_id: EntityId,
    registration_id: EntityId,
    generation: i64,
}

#[derive(diesel::QueryableByName)]
struct JobRow {
    #[diesel(sql_type=BigInt)]
    id: i64,
    #[diesel(sql_type=IdentitySql)]
    registration_id: EntityId,
    #[diesel(sql_type=BigInt)]
    generation: i64,
}

#[derive(diesel::QueryableByName)]
struct HandoffRow {
    #[diesel(sql_type=IdentitySql)]
    owner_user_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    conversation_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    agent_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    team_id: EntityId,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    message_id: Option<EntityId>,
    #[diesel(sql_type=Nullable<Text>)]
    request_occurrence_id: Option<String>,
    #[diesel(sql_type=BigInt)]
    expires_at: i64,
    #[diesel(sql_type=Text)]
    connection_id: String,
    #[diesel(sql_type=Text)]
    choice_id: String,
    #[diesel(sql_type=Nullable<Binary>)]
    envelope_key: Option<Vec<u8>>,
    #[diesel(sql_type=Nullable<Binary>)]
    provider_registration: Option<Vec<u8>>,
    #[diesel(sql_type=Text)]
    agent_name: String,
    #[diesel(sql_type=Nullable<Text>)]
    preview: Option<String>,
    #[diesel(sql_type=Nullable<BigInt>)]
    receipt_order: Option<i64>,
}

pub struct NotificationDestination {
    pub registration: NotificationRegistration,
    pub connection_id: String,
    pub choice_id: String,
    pub envelope_key: Option<Vec<u8>>,
    pub provider_registration: Option<ExternalSecret>,
}

pub enum NotificationEvent {
    Message { receipt_id: String },
    Permission { occurrence_id: String },
}

pub struct NotificationHandoff {
    pub target: NotificationDestination,
    pub agent_id: String,
    pub team_id: String,
    pub conversation_id: String,
    pub event: NotificationEvent,
    pub agent_name: String,
    pub preview: Option<String>,
    pub receipt_order: Option<i64>,
    pub expires_at: i64,
}

#[derive(Debug)]
pub enum NotificationResult {
    Retire,
    RetryAfter(i64),
    InvalidRegistration,
}

macro_rules! redact {
    ($($kind:ty),+ $(,)?) => {
        $(impl fmt::Debug for $kind {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.debug_struct(stringify!($kind)).finish_non_exhaustive()
            }
        })+
    };
}
redact!(
    NotificationConnection<'_>,
    BindNotificationRegistration<'_>,
    NotificationDestination,
    NotificationEvent,
    NotificationHandoff,
);

const LEASE_MS: i64 = 10_000;
const RETIRE_BATCH: i64 = 128;

const CLAIM: &str = "UPDATE notification_deliveries
SET claim_id=?,lease_until=CASE WHEN expires_at<? THEN expires_at ELSE ? END
WHERE id=(
    SELECT d.id FROM notification_deliveries d
    JOIN notification_registrations r ON r.id=d.registration_id AND r.generation=d.generation
    WHERE d.due_at<=? AND d.expires_at>? AND NOT d.handing_off
      AND (d.claim_id IS NULL OR d.lease_until<=?)
      AND r.transport=? AND r.expires_at>?
      AND (NOT ? OR (r.id=? AND r.generation=? AND r.owner_user_id=? AND r.connection_id=?))
    ORDER BY d.due_at,d.id LIMIT 1
)
AND NOT handing_off AND (claim_id IS NULL OR lease_until<=?)
RETURNING id,registration_id,generation";

const HANDOFF: &str = "SELECT d.conversation_id,d.message_id,COALESCE(d.request_occurrence_id,d.work_request_id) AS request_occurrence_id,d.expires_at,r.owner_user_id,
      a.id AS agent_id,a.team_id,a.name AS agent_name,substr(b.body,1,320) AS preview,b.receipt_order,
      r.connection_id,r.choice_id,r.envelope_key,r.provider_registration
FROM notification_deliveries d
JOIN notification_registrations r ON r.id=d.registration_id AND r.generation=d.generation
JOIN conversations c ON c.id=d.conversation_id
JOIN agents a ON a.id=c.agent_id AND a.owner_user_id=r.owner_user_id
JOIN agent_conversations active ON active.agent_id=a.id AND active.conversation_id=c.id
JOIN computers co ON co.id=a.computer_id AND co.desired_state<>'DELETING'
JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
JOIN teams t ON t.id=a.team_id AND t.deletion_requested_at IS NULL
LEFT JOIN auth_sessions s ON s.id=r.session_id
LEFT JOIN conversation_messages b ON b.id=d.message_id AND b.conversation_id=c.id
LEFT JOIN conversation_read_positions p ON p.conversation_id=c.id AND p.owner_user_id=r.owner_user_id
LEFT JOIN conversation_requests live
  ON live.conversation_id=c.id AND live.occurrence_id=d.request_occurrence_id
LEFT JOIN work_session_requests work ON work.notification_id=d.work_request_id
LEFT JOIN work_session_executions worker ON worker.id=work.generation_id
LEFT JOIN work_sessions ws ON ws.id=worker.session_id
LEFT JOIN work_session_assignments wa ON wa.id=ws.assignment_id
WHERE d.id=? AND d.claim_id=? AND d.registration_id=? AND d.generation=?
  AND NOT d.handing_off AND d.lease_until>? AND d.expires_at>? AND r.expires_at>?
  AND (r.session_id IS NULL OR (s.revoked_at IS NULL AND s.expires_at>?))
  AND NOT EXISTS (
     SELECT 1 FROM agent_notification_mutes muted
     WHERE muted.agent_id=a.id AND muted.owner_user_id=r.owner_user_id
  )
  AND (
    (b.role='AGENT' AND b.receipt_order>COALESCE(p.receipt_order,0))
    OR (
      live.is_open AND live.request_kind='PERMISSION' AND live.approval_deadline_at>?
      AND live.approval_expired_at IS NULL
      AND EXISTS (
        SELECT 1 FROM current_connector_executions ce
        WHERE ce.computer_id=co.id AND ce.execution_id=live.execution_id
          AND (ce.local_agent_id IS NULL OR ce.local_agent_id=a.id)
      )
      AND EXISTS (
        SELECT 1 FROM conversation_native_state ns WHERE ns.conversation_id=c.id
          AND ns.execution_id=live.execution_id AND ns.source_snapshot=live.source_snapshot
          AND ns.native_session_id=live.native_session_id
      )
      AND NOT EXISTS (
        SELECT 1 FROM conversation_answers ans
        WHERE ans.conversation_id=c.id AND ans.responder_token=live.responder_token
      )
    )
    OR (
      wa.agent_id=a.id AND NOT work.closed AND work.answer IS NULL
      AND work.request_kind='PERMISSION' AND work.deadline_at>?
      AND worker.state='RUNNING' AND worker.stop_requested_at IS NULL AND worker.lease_until>?
      AND EXISTS (
        SELECT 1 FROM current_connector_executions ce
        WHERE ce.computer_id=co.id AND ce.execution_id=worker.execution_id
          AND (ce.local_agent_id IS NULL OR ce.local_agent_id=a.id)
      )
    )
  )";

macro_rules! claim_job {
    ($connection:expr, $dialect:expr, $now:expr, $transport:expr, $target:expr) => {{
        let now = $now;
        let claim_id = EntityId::generate(now)?;
        let (id, generation, owner, route) = match $target {
            Some((id, generation, owner, route)) => {
                (Some(id), Some(generation), Some(owner), Some(route))
            }
            None => (None, None, None, None),
        };
        let row = diesel::sql_query($dialect.query(CLAIM))
            .bind::<IdentitySql, _>(claim_id)
            .bind::<BigInt, _>(now.saturating_add(LEASE_MS))
            .bind::<BigInt, _>(now.saturating_add(LEASE_MS))
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(now)
            .bind::<Text, _>($transport.database())
            .bind::<BigInt, _>(now)
            .bind::<diesel::sql_types::Bool, _>(id.is_some())
            .bind::<Nullable<IdentitySql>, _>(id)
            .bind::<Nullable<BigInt>, _>(generation)
            .bind::<Nullable<IdentitySql>, _>(owner)
            .bind::<Nullable<Text>, _>(route)
            .bind::<BigInt, _>(now)
            .get_result::<JobRow>($connection)
            .await
            .optional()?;
        Ok(row.map(|row| NotificationClaim {
            job: row.id,
            claim_id,
            registration_id: row.registration_id,
            generation: row.generation,
        }))
    }};
}

impl Store {
    pub async fn bind_notification_registration(
        &self,
        caller: NotificationConnection<'_>,
        draft: &BindNotificationRegistration<'_>,
    ) -> Result<NotificationRegistration, StoreError> {
        if !valid_identifier(draft.installation_id) || !valid_identifier(draft.choice_id) {
            return Err(StoreError::InvalidInput);
        }
        let local = draft.transport == NotificationTransport::Local;
        if (local && (draft.envelope_key.is_some() || draft.provider_registration.is_some()))
            || (!local
                && (draft
                    .envelope_key
                    .is_none_or(|key| !(1..=512).contains(&key.len()))
                    || draft
                        .provider_registration
                        .is_none_or(|data| data.expose().len() > 4096)))
            || matches!(caller, NotificationConnection::PairedMac { .. }) && local
            || matches!(caller, NotificationConnection::Standalone { .. }) && !local
        {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            if draft.expires_at <= now {
                return Err(StoreError::InvalidInput);
            }
            let (user, session, route) = scoped_owner!(self, connection, dialect, &caller, now);
            let current = diesel::sql_query(registration_for_update(
                dialect,
                "SELECT id,generation,expires_at FROM notification_registrations
                 WHERE owner_user_id=? AND connection_id=? AND installation_id=?",
            ))
            .bind::<IdentitySql, _>(user)
            .bind::<Text, _>(&route)
            .bind::<Text, _>(draft.installation_id)
            .get_result::<RegistrationRow>(connection)
            .await
            .optional()?;
            let (id, generation) = match (current, draft.previous) {
                (None, None) => (EntityId::generate(now)?, 1),
                (None, Some(_)) => return Err(StoreError::NotFound),
                (Some(row), Some(previous))
                    if row.id.to_dto(EntityKind::NotificationRegistration) == previous.id
                        && row.generation > previous.generation
                        && row.expires_at == 0 =>
                {
                    return Err(StoreError::NotFound);
                }
                (Some(row), Some(previous))
                    if row.id.to_dto(EntityKind::NotificationRegistration) == previous.id
                        && row.generation == previous.generation =>
                {
                    diesel::sql_query(dialect.query(
                        "DELETE FROM notification_deliveries WHERE registration_id=? AND generation=?",
                    ))
                    .bind::<IdentitySql,_>(row.id).bind::<BigInt,_>(row.generation)
                    .execute(connection).await?;
                    (
                        row.id,
                        row.generation
                            .checked_add(1)
                            .ok_or(StoreError::InvalidTransition)?,
                    )
                }
                _ => return Err(StoreError::Conflict),
            };
            let owner_id = user.to_dto(EntityKind::User);
            let version = version_id(id, generation);
            let protected = draft
                .provider_registration
                .map(|secret| {
                    let context = registration_context(&owner_id, &version)?;
                    let envelope = self.cipher.protect_external(&context, secret)?;
                    Ok::<_, StoreError>(
                        [envelope.nonce().as_slice(), envelope.ciphertext()].concat(),
                    )
                })
                .transpose()?;
            let updated = diesel::sql_query(dialect.query(
                "INSERT INTO notification_registrations(
                    id,owner_user_id,session_id,connection_id,installation_id,
                    generation,transport,choice_id,envelope_key,provider_registration,expires_at
                 ) VALUES(?,?,?,?,?,?,?,?,?,?,?)
                 ON CONFLICT(id) DO UPDATE SET generation=excluded.generation,
                      transport=excluded.transport,choice_id=excluded.choice_id,expires_at=excluded.expires_at,
                      envelope_key=excluded.envelope_key,provider_registration=excluded.provider_registration
                 WHERE notification_registrations.generation=excluded.generation-1",
            ))
            .bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(user).bind::<Nullable<IdentitySql>,_>(session)
            .bind::<Text,_>(&route).bind::<Text,_>(draft.installation_id)
            .bind::<BigInt,_>(generation).bind::<Text,_>(draft.transport.database())
            .bind::<Text,_>(draft.choice_id).bind::<Nullable<Binary>,_>(draft.envelope_key)
            .bind::<Nullable<Binary>,_>(protected).bind::<BigInt,_>(draft.expires_at)
            .execute(connection).await?;
            if updated == 0 {
                return Err(StoreError::Conflict);
            }
            Ok(NotificationRegistration {
                id: id.to_dto(EntityKind::NotificationRegistration),
                generation,
            })
        })
    }

    pub async fn remove_notification_registration(
        &self,
        caller: NotificationConnection<'_>,
        registered: &NotificationRegistration,
    ) -> Result<Option<(String, ExternalSecret)>, StoreError> {
        let id = EntityId::from_dto(EntityKind::NotificationRegistration, &registered.id)?;
        if registered.generation <= 0 {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let (user, _, route) = scoped_owner!(self, connection, dialect, &caller, now);
            let retired = diesel::sql_query(registration_for_update(
                dialect,
                "SELECT choice_id,provider_registration FROM notification_registrations
                 WHERE id=? AND owner_user_id=? AND connection_id=? AND generation=?",
            ))
            .bind::<IdentitySql, _>(id)
            .bind::<IdentitySql, _>(user)
            .bind::<Text, _>(&route)
            .bind::<BigInt, _>(registered.generation)
            .get_result::<RetiredRegistration>(connection)
            .await
            .optional()?;
            let Some(retired) = retired else {
                return Ok(None);
            };
            retire!(connection, dialect, id, registered.generation);
            let Some(protected) = retired.provider_registration else {
                return Ok(None);
            };
            let proof =
                self.open_notification_registration(user, id, registered.generation, &protected)?;
            Ok(Some((retired.choice_id, proof)))
        })
    }

    pub async fn claim_remote_notification(
        &self,
        transport: NotificationTransport,
    ) -> Result<Option<NotificationClaim>, StoreError> {
        if transport == NotificationTransport::Local {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            claim_job!(
                connection,
                dialect,
                now,
                transport,
                None::<(EntityId, i64, EntityId, &str)>
            )
        })
    }

    pub async fn claim_local_notification(
        &self,
        caller: NotificationConnection<'_>,
        registered: &NotificationRegistration,
    ) -> Result<Option<NotificationClaim>, StoreError> {
        let id = EntityId::from_dto(EntityKind::NotificationRegistration, &registered.id)?;
        if registered.generation <= 0 || matches!(caller, NotificationConnection::PairedMac { .. })
        {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let (user, _, route) = scoped_owner!(self, connection, dialect, &caller, now);
            claim_job!(
                connection,
                dialect,
                now,
                NotificationTransport::Local,
                Some((id, registered.generation, user, route.as_str()))
            )
        })
    }

    pub async fn keep_local_notification_registration(
        &self,
        caller: NotificationConnection<'_>,
        registered: &NotificationRegistration,
    ) -> Result<(), StoreError> {
        let id = EntityId::from_dto(EntityKind::NotificationRegistration, &registered.id)?;
        if registered.generation <= 0 || matches!(caller, NotificationConnection::PairedMac { .. })
        {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let (user, _, route) = scoped_owner!(self, connection, dialect, &caller, now);
            let renewed = diesel::sql_query(dialect.query(
                "UPDATE notification_registrations SET expires_at=?
                 WHERE id=? AND generation=? AND owner_user_id=? AND connection_id=?
                   AND transport='LOCAL' AND expires_at>?",
            ))
            .bind::<BigInt, _>(now.saturating_add(45_000))
            .bind::<IdentitySql, _>(id)
            .bind::<BigInt, _>(registered.generation)
            .bind::<IdentitySql, _>(user)
            .bind::<Text, _>(&route)
            .bind::<BigInt, _>(now)
            .execute(connection)
            .await?;
            if renewed == 0 {
                return Err(StoreError::NotFound);
            }
            Ok(())
        })
    }

    pub async fn begin_notification_handoff(
        &self,
        claim: &NotificationClaim,
    ) -> Result<Option<NotificationHandoff>, StoreError> {
        operation!(self, |connection, dialect| {
            if matches!(dialect, Dialect::Postgres) {
                let authority = diesel::sql_query(dialect.query(
                    "SELECT r.owner_user_id,a.team_id,a.computer_id
                     FROM notification_deliveries d
                     JOIN notification_registrations r ON r.id=d.registration_id AND r.generation=d.generation
                     JOIN conversations c ON c.id=d.conversation_id
                     JOIN agents a ON a.id=c.agent_id AND a.owner_user_id=r.owner_user_id
                     WHERE d.id=? AND d.claim_id=? AND d.registration_id=? AND d.generation=?",
                ))
                .bind::<BigInt, _>(claim.job)
                .bind::<IdentitySql, _>(claim.claim_id)
                .bind::<IdentitySql, _>(claim.registration_id)
                .bind::<BigInt, _>(claim.generation)
                .get_result::<HandoffAuthority>(connection).await.optional()?;
                let Some(authority) = authority else {
                    return Ok(None);
                };

                // Match the lock order for owner reads, mute, logout and Computer changes.
                // Recheck eligibility in a fresh statement after acquiring these locks.
                for (query, id) in [
                    (
                        "SELECT id FROM users WHERE id=? FOR NO KEY UPDATE",
                        authority.owner_user_id,
                    ),
                    (
                        "SELECT id FROM teams WHERE id=? FOR NO KEY UPDATE",
                        authority.team_id,
                    ),
                    (
                        "SELECT id FROM computers WHERE id=? FOR NO KEY UPDATE",
                        authority.computer_id,
                    ),
                ] {
                    let locked = diesel::sql_query(dialect.query(query))
                        .bind::<IdentitySql, _>(id)
                        .get_result::<LockedTeam>(connection)
                        .await
                        .optional()?;
                    if locked.is_none() {
                        return Ok(None);
                    }
                }
            }
            let now = crate::directory::database_now!(connection, dialect);
            let row = diesel::sql_query(dialect.query(HANDOFF))
                .bind::<BigInt, _>(claim.job)
                .bind::<IdentitySql, _>(claim.claim_id)
                .bind::<IdentitySql, _>(claim.registration_id)
                .bind::<BigInt, _>(claim.generation)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .bind::<BigInt, _>(now)
                .get_result::<HandoffRow>(connection)
                .await
                .optional()?;
            let Some(row) = row else { return Ok(None) };
            let accepted = diesel::sql_query(dialect.query(
                "UPDATE notification_deliveries SET handing_off=TRUE
                 WHERE id=? AND registration_id=? AND generation=? AND claim_id=? AND NOT handing_off",
            ))
            .bind::<BigInt,_>(claim.job).bind::<IdentitySql,_>(claim.registration_id)
            .bind::<BigInt,_>(claim.generation).bind::<IdentitySql,_>(claim.claim_id)
            .execute(connection).await?;
            if accepted == 0 {
                return Ok(None);
            }
            let event = match (row.message_id, row.request_occurrence_id) {
                (Some(id), None) => NotificationEvent::Message {
                    receipt_id: id.to_dto(EntityKind::ConversationMessage),
                },
                (None, Some(occurrence_id)) => NotificationEvent::Permission { occurrence_id },
                _ => return Err(StoreError::Integrity),
            };
            let registration = row
                .provider_registration
                .map(|protected| {
                    self.open_notification_registration(
                        row.owner_user_id,
                        claim.registration_id,
                        claim.generation,
                        &protected,
                    )
                })
                .transpose()?;
            Ok(Some(NotificationHandoff {
                target: NotificationDestination {
                    registration: NotificationRegistration {
                        id: claim
                            .registration_id
                            .to_dto(EntityKind::NotificationRegistration),
                        generation: claim.generation,
                    },
                    connection_id: row.connection_id,
                    choice_id: row.choice_id,
                    envelope_key: row.envelope_key,
                    provider_registration: registration,
                },
                agent_id: row.agent_id.to_dto(EntityKind::Agent),
                team_id: row.team_id.to_dto(EntityKind::Team),
                conversation_id: row.conversation_id.to_dto(EntityKind::Conversation),
                event,
                agent_name: row.agent_name,
                preview: row.preview,
                receipt_order: row.receipt_order,
                expires_at: row.expires_at,
            }))
        })
    }

    pub async fn finish_notification(
        &self,
        claim: &NotificationClaim,
        result: NotificationResult,
    ) -> Result<(), StoreError> {
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            if let NotificationResult::RetryAfter(delay) = result {
                let due = now.saturating_add(delay.max(250));
                let released = diesel::sql_query(dialect.query(
                    "UPDATE notification_deliveries SET handing_off=FALSE,claim_id=NULL,lease_until=NULL,due_at=?
                     WHERE id=? AND registration_id=? AND generation=? AND claim_id=? AND handing_off
                       AND expires_at>?",
                ))
                .bind::<BigInt,_>(due)
                .bind::<BigInt,_>(claim.job).bind::<IdentitySql,_>(claim.registration_id)
                .bind::<BigInt,_>(claim.generation).bind::<IdentitySql,_>(claim.claim_id)
                .bind::<BigInt,_>(due).execute(connection).await?;
                if released != 0 {
                    return Ok(());
                }
            }
            if matches!(result, NotificationResult::InvalidRegistration)
                && matches!(dialect, Dialect::Postgres)
            {
                let current = diesel::sql_query(registration_for_update(
                    dialect,
                    "SELECT id FROM notification_registrations WHERE id=? AND generation=?",
                ))
                .bind::<IdentitySql, _>(claim.registration_id)
                .bind::<BigInt, _>(claim.generation)
                .get_result::<LockedTeam>(connection)
                .await
                .optional()?;
                if current.is_none() {
                    return Ok(());
                }
            }
            let deleted = diesel::sql_query(dialect.query(
                "DELETE FROM notification_deliveries
                 WHERE id=? AND registration_id=? AND generation=? AND claim_id=?",
            ))
            .bind::<BigInt, _>(claim.job)
            .bind::<IdentitySql, _>(claim.registration_id)
            .bind::<BigInt, _>(claim.generation)
            .bind::<IdentitySql, _>(claim.claim_id)
            .execute(connection)
            .await?;
            if deleted != 0 && matches!(result, NotificationResult::InvalidRegistration) {
                retire!(connection, dialect, claim.registration_id, claim.generation);
            }
            Ok(())
        })
    }

    fn open_notification_registration(
        &self,
        owner: EntityId,
        registration: EntityId,
        generation: i64,
        protected: &[u8],
    ) -> Result<ExternalSecret, StoreError> {
        let (nonce, body) = protected
            .split_at_checked(24)
            .ok_or(StoreError::Integrity)?;
        let envelope = ExternalSecretEnvelope::from_parts(
            nonce.try_into().map_err(|_| StoreError::Integrity)?,
            body.to_vec(),
        )?;
        let owner_id = owner.to_dto(EntityKind::User);
        let version = version_id(registration, generation);
        let context = registration_context(&owner_id, &version)?;
        Ok(self.cipher.recover_external(&context, &envelope)?)
    }

    pub async fn prune_notification_deliveries(&self) -> Result<(), StoreError> {
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            diesel::sql_query(dialect.query(
                "DELETE FROM notification_deliveries WHERE id IN (
                    SELECT id FROM notification_deliveries WHERE expires_at<=? ORDER BY expires_at,id LIMIT ?
                 )",
            ))
            .bind::<BigInt,_>(now).bind::<BigInt,_>(RETIRE_BATCH).execute(connection).await?;
            Ok(())
        })?;
        operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let cutoff = now.saturating_sub(300_000);
            let lock = match dialect {
                Dialect::Postgres => " FOR UPDATE SKIP LOCKED",
                Dialect::Sqlite => "",
            };
            diesel::sql_query(dialect.query(&format!(
                "DELETE FROM notification_registrations WHERE expires_at<? AND id IN (
                    SELECT id FROM notification_registrations WHERE expires_at<?
                    ORDER BY expires_at,id LIMIT ?{lock}
                 )",
            )))
            .bind::<BigInt, _>(cutoff)
            .bind::<BigInt, _>(cutoff)
            .bind::<BigInt, _>(RETIRE_BATCH)
            .execute(connection)
            .await?;
            Ok(())
        })
    }
}

macro_rules! retire {
    ($connection:expr, $dialect:expr, $id:expr, $generation:expr) => {{
        let id = $id;
        let generation = $generation;
        diesel::sql_query($dialect.query(
            "DELETE FROM notification_deliveries WHERE registration_id=? AND generation=?",
        ))
        .bind::<IdentitySql,_>(id).bind::<BigInt,_>(generation)
        .execute($connection).await?;
        diesel::sql_query($dialect.query(
            "UPDATE notification_registrations
             SET generation=generation+1,expires_at=0,transport='LOCAL',envelope_key=NULL,provider_registration=NULL
             WHERE id=? AND generation=? AND generation<9223372036854775807",
        ))
        .bind::<IdentitySql,_>(id).bind::<BigInt,_>(generation)
        .execute($connection).await?;
    }};
}
use retire;

fn valid_identifier(value: &str) -> bool {
    (1..=96).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn version_id(registration: EntityId, generation: i64) -> String {
    format!(
        "{}-{generation}",
        registration.to_dto(EntityKind::NotificationRegistration)
    )
}

fn registration_context<'a>(
    owner: &'a str,
    version: &'a str,
) -> Result<ExternalSecretContext<'a>, StoreError> {
    Ok(ExternalSecretContext::new(
        ExternalSecretOwner::User(owner),
        version,
        ExternalSecretKind::NotificationRegistration,
    )?)
}
