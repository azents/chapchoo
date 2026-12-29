//! Installation-owned push delivery policy. Publisher identity is deployment-owned.
use crate::{Store, StoreError, models::authenticate, store::operation};
use chapchoo_crypto::SecretDigest;
use chapchoo_domain::{EffectiveSetting, SettingSource};
use diesel::{
    OptionalExtension,
    sql_types::{BigInt, Bool, Integer, Text},
};
use diesel_async::RunQueryDsl as _;
use serde::{Deserialize, Serialize};

pub const PUSH_ENABLED_ENV: &str = "CHAPCHOO_PUSH_ENABLED";

const SELECT: &str = "SELECT schema_version,revision,public_payload,field_metadata,
    (ciphertext IS NOT NULL OR nonce IS NOT NULL) AS has_secret
    FROM installation_settings WHERE section='PUSH_DELIVERY'";

#[derive(Debug)]
pub struct PushPolicy {
    pub revision: i64,
    pub enabled: bool,
    pub source: SettingSource,
    pub writable: bool,
    pub saved_at: Option<i64>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    enabled: Option<bool>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    enabled_saved_at: Option<i64>,
}

#[derive(diesel::QueryableByName)]
struct Row {
    #[diesel(sql_type = Integer)]
    schema_version: i32,
    #[diesel(sql_type = BigInt)]
    revision: i64,
    #[diesel(sql_type = Text)]
    public_payload: String,
    #[diesel(sql_type = Text)]
    field_metadata: String,
    #[diesel(sql_type = Bool)]
    has_secret: bool,
}

fn effective(row: Option<Row>, environment: Option<bool>) -> Result<PushPolicy, StoreError> {
    let (revision, saved, saved_at) = if let Some(row) = row {
        if row.schema_version != 1 || row.revision <= 0 || row.has_secret {
            return Err(StoreError::Integrity);
        }
        let fields: Fields =
            serde_json::from_str(&row.public_payload).map_err(|_| StoreError::Integrity)?;
        let metadata: Metadata =
            serde_json::from_str(&row.field_metadata).map_err(|_| StoreError::Integrity)?;
        if fields.enabled.is_some() != metadata.enabled_saved_at.is_some() {
            return Err(StoreError::Integrity);
        }
        (row.revision, fields.enabled, metadata.enabled_saved_at)
    } else {
        (0, None, None)
    };
    let field = EffectiveSetting::resolve(PUSH_ENABLED_ENV, environment, saved.zip(saved_at));
    Ok(PushPolicy {
        revision,
        source: field.source(),
        writable: field.admin_writable(),
        saved_at: field.saved_at(),
        enabled: field.into_value().unwrap_or(true),
    })
}

impl Store {
    pub async fn push_enabled(&self, environment: Option<bool>) -> Result<bool, StoreError> {
        if let Some(enabled) = environment {
            return Ok(enabled);
        }
        operation!(self, |connection, _dialect| {
            let row = diesel::sql_query(SELECT)
                .get_result::<Row>(connection)
                .await
                .optional()?;
            Ok(effective(row, None)?.enabled)
        })
    }

    pub async fn admin_push_policy(
        &self,
        actor: &SecretDigest,
        environment: Option<bool>,
        now: i64,
    ) -> Result<PushPolicy, StoreError> {
        operation!(self, |connection, dialect| {
            if !authenticate!(connection, dialect, actor, now).is_admin {
                return Err(StoreError::Forbidden);
            }
            let row = diesel::sql_query(SELECT)
                .get_result::<Row>(connection)
                .await
                .optional()?;
            effective(row, environment)
        })
    }

    pub async fn patch_push_policy(
        &self,
        actor: &SecretDigest,
        environment: Option<bool>,
        revision: i64,
        enabled: Option<bool>,
        now: i64,
    ) -> Result<PushPolicy, StoreError> {
        operation!(self, notify Catalog, |connection, dialect| {
            if !authenticate!(connection, dialect, actor, now).is_admin {
                return Err(StoreError::Forbidden);
            }
            let row = diesel::sql_query(SELECT).get_result::<Row>(connection).await.optional()?;
            let current = effective(row, environment)?;
            if current.revision != revision { return Err(StoreError::Conflict) }
            if !current.writable { return Err(StoreError::InvalidTransition) }
            let next = revision.checked_add(1).ok_or(StoreError::Integrity)?;
            let payload = serde_json::to_string(&Fields { enabled }).map_err(|_| StoreError::Integrity)?;
            let metadata = serde_json::to_string(&Metadata {
                enabled_saved_at: enabled.map(|_| now),
            }).map_err(|_| StoreError::Integrity)?;
            let statement = if revision == 0 {
                "INSERT INTO installation_settings
                    (section,schema_version,public_payload,field_metadata,revision)
                 VALUES('PUSH_DELIVERY',1,?,?,?) ON CONFLICT(section) DO NOTHING"
            } else {
                "UPDATE installation_settings SET public_payload=?,field_metadata=?,revision=?
                 WHERE section='PUSH_DELIVERY' AND schema_version=1 AND revision=?"
            };
            let query = diesel::sql_query(dialect.query(statement))
                .bind::<Text,_>(&payload).bind::<Text,_>(&metadata).bind::<BigInt,_>(next);
            let changed = if revision == 0 {
                query.execute(connection).await?
            } else {
                query.bind::<BigInt,_>(revision).execute(connection).await?
            };
            if changed != 1 { return Err(StoreError::Conflict) }
            if current.enabled != enabled.unwrap_or(true) {
                diesel::sql_query(
                    "DELETE FROM notification_deliveries WHERE registration_id IN (
                        SELECT id FROM notification_registrations WHERE transport IN ('APNS','FORWARDER')
                    )",
                ).execute(connection).await?;
            }
            effective(Some(Row {
                schema_version: 1, revision: next, public_payload: payload,
                field_metadata: metadata, has_secret: false,
            }), None)
        })
    }
}
