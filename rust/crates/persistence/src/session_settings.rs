//! Installation Admin defaults for the existing session lifetime policy.

use crate::{SessionPolicy, Store, StoreError, models::authenticate, store::operation};
use chapchoo_crypto::SecretDigest;
use chapchoo_domain::{EffectiveSetting, MAX_ACCOUNT_TIMESTAMP_MS, SettingSource};
use diesel::{
    OptionalExtension,
    sql_types::{BigInt, Bool, Integer, Text},
};
use diesel_async::RunQueryDsl;
use serde::{Deserialize, Serialize};

pub const SESSION_VALIDITY_ENV: &str = "CHAPCHOO_SESSION_VALIDITY_DAYS";
pub const SESSION_ABSOLUTE_ENV: &str = "CHAPCHOO_SESSION_ABSOLUTE_DAYS";

const DAY_MS: i64 = 86_400_000;
fn max_days(now: i64) -> i64 {
    MAX_ACCOUNT_TIMESTAMP_MS.saturating_sub(now).max(0) / DAY_MS
}
const SELECT: &str = "SELECT schema_version,revision,public_payload,field_metadata,
                      (ciphertext IS NOT NULL OR nonce IS NOT NULL) AS has_secret
                      FROM installation_settings WHERE section='SESSION_POLICY'";

#[derive(Debug, Clone, Copy, Default)]
pub struct SessionPolicyOverrides {
    validity: Option<i64>,
    absolute: Option<i64>,
}

impl SessionPolicyOverrides {
    /// The composition root reads process inputs by presence; supplied numeric
    /// values have already passed field-specific deployment validation.
    pub fn from_days(validity: Option<i64>, absolute: Option<i64>) -> Result<Self, StoreError> {
        validity.map(ms).transpose()?;
        absolute.map(ms).transpose()?;
        Ok(Self { validity, absolute })
    }
}

fn ms(days: i64) -> Result<i64, StoreError> {
    days.checked_mul(DAY_MS)
        .filter(|value| *value > 0)
        .ok_or(StoreError::InvalidInput)
}

#[derive(Debug, Clone, Copy, Default)]
pub enum SessionDaysEdit {
    #[default]
    Keep,
    Set(i64),
    Clear,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SessionPolicyEdits {
    pub validity: SessionDaysEdit,
    pub absolute: SessionDaysEdit,
}

#[derive(Debug)]
pub struct SessionDaysView {
    pub effective_days: Option<i64>,
    pub source: SettingSource,
    pub writable: bool,
    pub saved_at: Option<i64>,
}

#[derive(Debug)]
pub struct SessionPolicyView {
    pub revision: i64,
    pub max_days: i64,
    pub validity: SessionDaysView,
    pub absolute: SessionDaysView,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Fields {
    validity: Option<i64>,
    absolute: Option<i64>,
}

#[derive(Default)]
struct Base {
    version: i64,
    days: Fields,
    changed: Fields,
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

impl Base {
    fn decode(row: Option<Row>) -> Result<Self, StoreError> {
        let Some(row) = row else {
            return Ok(Self::default());
        };
        if row.schema_version != 1 || row.revision <= 0 || row.has_secret {
            return Err(StoreError::Integrity);
        }
        let days: Fields =
            serde_json::from_str(&row.public_payload).map_err(|_| StoreError::Integrity)?;
        let changed: Fields =
            serde_json::from_str(&row.field_metadata).map_err(|_| StoreError::Integrity)?;
        if days.validity.is_some() != changed.validity.is_some()
            || days.absolute.is_some() != changed.absolute.is_some()
            || [days.validity, days.absolute]
                .into_iter()
                .flatten()
                .any(|days| ms(days).is_err())
        {
            return Err(StoreError::Integrity);
        }
        Ok(Self {
            version: row.revision,
            days,
            changed,
        })
    }

    fn fields(
        &self,
        env: SessionPolicyOverrides,
    ) -> (EffectiveSetting<i64>, EffectiveSetting<i64>) {
        (
            EffectiveSetting::resolve(
                SESSION_VALIDITY_ENV,
                env.validity,
                self.days.validity.zip(self.changed.validity),
            ),
            EffectiveSetting::resolve(
                SESSION_ABSOLUTE_ENV,
                env.absolute,
                self.days.absolute.zip(self.changed.absolute),
            ),
        )
    }

    fn view(&self, env: SessionPolicyOverrides, now: i64) -> SessionPolicyView {
        let (validity, absolute) = self.fields(env);
        let view = |field: EffectiveSetting<i64>, default| SessionDaysView {
            source: field.source(),
            writable: field.admin_writable(),
            saved_at: field.saved_at(),
            effective_days: field.into_value().or(default),
        };
        SessionPolicyView {
            revision: self.version,
            max_days: max_days(now),
            validity: view(
                validity,
                Some(SessionPolicy::default().validity_ms / DAY_MS),
            ),
            absolute: view(absolute, None),
        }
    }

    fn apply(
        &mut self,
        env: SessionPolicyOverrides,
        edits: SessionPolicyEdits,
        now: i64,
    ) -> Result<(), StoreError> {
        let (validity, absolute) = self.fields(env);
        fn apply_field(
            field: EffectiveSetting<i64>,
            edit: SessionDaysEdit,
            value: &mut Option<i64>,
            changed: &mut Option<i64>,
            now: i64,
        ) -> Result<(), StoreError> {
            if matches!(edit, SessionDaysEdit::Keep) {
                return Ok(());
            }
            if !field.admin_writable() {
                return Err(StoreError::InvalidTransition);
            }
            match edit {
                SessionDaysEdit::Set(days) => {
                    ms(days)?;
                    if days > max_days(now) {
                        return Err(StoreError::InvalidInput);
                    }
                    *value = Some(days);
                    *changed = Some(now);
                }
                SessionDaysEdit::Clear => {
                    *value = None;
                    *changed = None;
                }
                SessionDaysEdit::Keep => {}
            }
            Ok(())
        }
        apply_field(
            validity,
            edits.validity,
            &mut self.days.validity,
            &mut self.changed.validity,
            now,
        )?;
        apply_field(
            absolute,
            edits.absolute,
            &mut self.days.absolute,
            &mut self.changed.absolute,
            now,
        )
    }
}

impl Store {
    /// The next login or renewal reads a fresh coherent pair. The existing
    /// session operation still owns issuance, expiry and token rotation.
    pub async fn effective_session_policy(
        &self,
        env: SessionPolicyOverrides,
    ) -> Result<SessionPolicy, StoreError> {
        operation!(self, |connection, dialect| {
            let _ = dialect;
            let row = diesel::sql_query(SELECT)
                .get_result::<Row>(connection)
                .await
                .optional()?;
            let (validity, absolute) = Base::decode(row)?.fields(env);
            Ok(SessionPolicy {
                validity_ms: validity
                    .into_value()
                    .map(ms)
                    .transpose()?
                    .unwrap_or_else(|| SessionPolicy::default().validity_ms),
                absolute_lifetime_ms: absolute.into_value().map(ms).transpose()?,
                ..SessionPolicy::default()
            })
        })
    }

    pub async fn admin_session_policy(
        &self,
        actor: &SecretDigest,
        env: SessionPolicyOverrides,
        now: i64,
    ) -> Result<SessionPolicyView, StoreError> {
        operation!(self, |connection, dialect| {
            if !authenticate!(connection, dialect, actor, now).is_admin {
                return Err(StoreError::Forbidden);
            }
            let row = diesel::sql_query(SELECT)
                .get_result::<Row>(connection)
                .await
                .optional()?;
            Ok(Base::decode(row)?.view(env, now))
        })
    }

    pub async fn patch_session_policy(
        &self,
        actor: &SecretDigest,
        env: SessionPolicyOverrides,
        expected_revision: i64,
        edits: SessionPolicyEdits,
        now: i64,
    ) -> Result<SessionPolicyView, StoreError> {
        operation!(self, notify Access, |connection, dialect| {
            if !authenticate!(connection, dialect, actor, now).is_admin {
                return Err(StoreError::Forbidden);
            }
            let row = diesel::sql_query(SELECT)
                .get_result::<Row>(connection)
                .await
                .optional()?;
            let mut base = Base::decode(row)?;
            if base.version != expected_revision {
                return Err(StoreError::Conflict);
            }
            if matches!(edits.validity, SessionDaysEdit::Keep)
                && matches!(edits.absolute, SessionDaysEdit::Keep)
            {
                return Ok(base.view(env, now));
            }
            base.apply(env, edits, now)?;
            let values = serde_json::to_string(&base.days).map_err(|_| StoreError::Integrity)?;
            let metadata =
                serde_json::to_string(&base.changed).map_err(|_| StoreError::Integrity)?;
            base.version = expected_revision
                .checked_add(1)
                .ok_or(StoreError::Integrity)?;
            let sql = if expected_revision == 0 {
                "INSERT INTO installation_settings(section,schema_version,public_payload,field_metadata,revision)
                 VALUES('SESSION_POLICY',1,?,?,?) ON CONFLICT(section) DO NOTHING"
            } else {
                "UPDATE installation_settings SET public_payload=?,field_metadata=?,revision=?
                 WHERE section='SESSION_POLICY' AND schema_version=1 AND revision=?"
            };
            let query = diesel::sql_query(dialect.query(sql))
                .bind::<Text, _>(values)
                .bind::<Text, _>(metadata)
                .bind::<BigInt, _>(base.version);
            let updated = if expected_revision == 0 {
                query.execute(connection).await?
            } else {
                query
                    .bind::<BigInt, _>(expected_revision)
                    .execute(connection)
                    .await?
            };
            if updated != 1 {
                return Err(StoreError::Conflict);
            }
            Ok(base.view(env, now))
        })
    }
}
