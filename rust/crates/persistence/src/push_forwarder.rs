//! Persistence for publisher grants. Stores no conversation or event content.
use crate::{Store, StoreError};
use chapchoo_crypto::{
    BearerSecret, ExternalSecret, ExternalSecretContext, ExternalSecretEnvelope,
    ExternalSecretKind, ExternalSecretOwner,
};
use diesel::{
    OptionalExtension,
    sql_types::{BigInt, Binary, Text},
};
use diesel_async::RunQueryDsl as _;

const ENROLLMENT_LIFETIME: i64 = 600_000;
const REGISTRATION_LIFETIME: i64 = 7_776_000_000;
const DESTINATION_RATE_LIMIT: i64 = 30;

pub struct PushForwarderDestination<'a> {
    pub grant: &'a BearerSecret,
    pub sender: &'a str,
    pub installation: &'a str,
    pub recipient: &'a str,
}

#[derive(Debug)]
pub enum PushForwarderUse {
    Invalid,
    Throttled,
    Token(ExternalSecret),
}

#[derive(diesel::QueryableByName)]
struct Expiration {
    #[diesel(sql_type=BigInt)]
    expires_at: i64,
}

#[derive(diesel::QueryableByName)]
struct ProtectedToken {
    #[diesel(sql_type=Binary)]
    protected_token: Vec<u8>,
}

impl Store {
    pub async fn save_forwarder_grant(
        &self,
        destination: &PushForwarderDestination<'_>,
        token: &ExternalSecret,
    ) -> Result<(), StoreError> {
        let envelope = self
            .cipher
            .protect_external(&grant_context(destination.grant)?, token)?;
        let token = [envelope.nonce().as_slice(), envelope.ciphertext()].concat();
        crate::store::operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            diesel::sql_query(dialect.query(
                "INSERT INTO push_forwarder_destinations
                 (grant_hash,sender,installation,recipient,protected_token,expires_at)
                 VALUES (?,?,?,?,?,?)",
            ))
            .bind::<Binary, _>(destination.grant.digest().as_bytes().as_slice())
            .bind::<Text, _>(destination.sender)
            .bind::<Text, _>(destination.installation)
            .bind::<Text, _>(destination.recipient)
            .bind::<Binary, _>(token)
            .bind::<BigInt, _>(now.saturating_add(ENROLLMENT_LIFETIME))
            .execute(connection)
            .await?;
            Ok(())
        })
    }

    pub async fn bind_forwarder_grant(
        &self,
        destination: &PushForwarderDestination<'_>,
    ) -> Result<Option<i64>, StoreError> {
        crate::store::operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let bound = diesel::sql_query(dialect.query(
                "UPDATE push_forwarder_destinations
                 SET expires_at=CASE WHEN bound THEN expires_at ELSE ? END,bound=TRUE
                 WHERE grant_hash=? AND sender=? AND installation=? AND recipient=? AND expires_at>?
                 RETURNING expires_at",
            ))
            .bind::<BigInt, _>(now.saturating_add(REGISTRATION_LIFETIME))
            .bind::<Binary, _>(destination.grant.digest().as_bytes().as_slice())
            .bind::<Text, _>(destination.sender)
            .bind::<Text, _>(destination.installation)
            .bind::<Text, _>(destination.recipient)
            .bind::<BigInt, _>(now)
            .get_result::<Expiration>(connection)
            .await
            .optional()?;
            Ok(bound.map(|row| row.expires_at))
        })
    }

    pub async fn use_forwarder_grant(
        &self,
        sender: &str,
        grant: &BearerSecret,
        recipient: &str,
    ) -> Result<PushForwarderUse, StoreError> {
        crate::store::operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            let window = now / 60_000;
            let row = diesel::sql_query(dialect.query(
                "UPDATE push_forwarder_destinations
                 SET rate_count=CASE WHEN rate_window=? THEN rate_count+1 ELSE 1 END,rate_window=?
                 WHERE grant_hash=? AND sender=? AND recipient=? AND bound AND expires_at>?
                   AND (rate_window<>? OR rate_count<?)
                 RETURNING protected_token",
            ))
            .bind::<BigInt, _>(window)
            .bind::<BigInt, _>(window)
            .bind::<Binary, _>(grant.digest().as_bytes().as_slice())
            .bind::<Text, _>(sender)
            .bind::<Text, _>(recipient)
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(window)
            .bind::<BigInt, _>(DESTINATION_RATE_LIMIT)
            .get_result::<ProtectedToken>(connection)
            .await
            .optional()?;
            if let Some(row) = row {
                let (nonce, body) = row
                    .protected_token
                    .split_at_checked(24)
                    .ok_or(StoreError::Integrity)?;
                let envelope = ExternalSecretEnvelope::from_parts(
                    nonce.try_into().map_err(|_| StoreError::Integrity)?,
                    body.to_vec(),
                )?;
                return Ok(PushForwarderUse::Token(
                    self.cipher
                        .recover_external(&grant_context(grant)?, &envelope)?,
                ));
            }
            let live = diesel::sql_query(dialect.query(
                "SELECT expires_at FROM push_forwarder_destinations
                 WHERE grant_hash=? AND sender=? AND recipient=? AND bound AND expires_at>?",
            ))
            .bind::<Binary, _>(grant.digest().as_bytes().as_slice())
            .bind::<Text, _>(sender)
            .bind::<Text, _>(recipient)
            .bind::<BigInt, _>(now)
            .get_result::<Expiration>(connection)
            .await
            .optional()?;
            Ok(if live.is_some() {
                PushForwarderUse::Throttled
            } else {
                PushForwarderUse::Invalid
            })
        })
    }

    pub async fn revoke_forwarder_grant(
        &self,
        sender: &str,
        grant: &BearerSecret,
    ) -> Result<(), StoreError> {
        crate::store::operation!(self, |connection, dialect| {
            diesel::sql_query(
                dialect.query(
                    "DELETE FROM push_forwarder_destinations WHERE sender=? AND grant_hash=?",
                ),
            )
            .bind::<Text, _>(sender)
            .bind::<Binary, _>(grant.digest().as_bytes().as_slice())
            .execute(connection)
            .await?;
            Ok(())
        })
    }

    pub async fn prune_forwarder_grants(&self) -> Result<(), StoreError> {
        crate::store::operation!(self, |connection, dialect| {
            let now = crate::directory::database_now!(connection, dialect);
            diesel::sql_query(dialect.query(
                "DELETE FROM push_forwarder_destinations WHERE grant_hash IN (
                     SELECT grant_hash FROM push_forwarder_destinations WHERE expires_at<=?
                     ORDER BY expires_at LIMIT 128
                 )",
            ))
            .bind::<BigInt, _>(now)
            .execute(connection)
            .await?;
            Ok(())
        })
    }
}

fn grant_context(grant: &BearerSecret) -> Result<ExternalSecretContext<'_>, StoreError> {
    Ok(ExternalSecretContext::new(
        ExternalSecretOwner::Installation,
        grant.expose(),
        ExternalSecretKind::NotificationForwarder,
    )?)
}

impl std::fmt::Debug for PushForwarderDestination<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PushForwarderDestination")
            .finish_non_exhaustive()
    }
}
