//! Installation-owned settings for Computer display, independent of lifecycle policy.

use crate::{Store, StoreError, models::authenticate, store::operation};
use chapchoo_crypto::SecretDigest;
use chapchoo_domain::{EffectiveSetting, SettingSource};
use diesel::{
    OptionalExtension,
    sql_types::{BigInt, Bool, Integer, Text},
};
use diesel_async::RunQueryDsl;
use serde::{Deserialize, Serialize};

pub const START_DELAY_ENV: &str = "CHAPCHOO_START_DELAYED_MS";
pub const DEFAULT_START_DELAY_MS: i64 = 300_000;

const SELECT: &str = "SELECT schema_version,revision,public_payload,field_metadata,
    (ciphertext IS NOT NULL OR nonce IS NOT NULL) AS has_secret
    FROM installation_settings WHERE section='COMPUTER_DISPLAY'";

#[derive(Debug, Clone, Copy, Default)]
pub struct ComputerDisplayOverrides {
    start_delay_ms: Option<i64>,
}

impl ComputerDisplayOverrides {
    pub fn from_milliseconds(start_delay_ms: Option<i64>) -> Result<Self, StoreError> {
        if start_delay_ms.is_some_and(|value| value <= 0) {
            return Err(StoreError::InvalidInput);
        }
        Ok(Self { start_delay_ms })
    }
}

#[derive(Debug, Clone, Copy)]
pub enum StartDelayEdit {
    Set(i64),
    Clear,
}

#[derive(Debug)]
pub struct ComputerDisplaySettingsView {
    pub revision: i64,
    pub start_delay_ms: i64,
    pub source: SettingSource,
    pub writable: bool,
    pub saved_at: Option<i64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    start_delay_ms: Option<i64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    start_delay_saved_at: Option<i64>,
}

#[derive(Default)]
struct Base {
    revision: i64,
    saved: Option<(i64, i64)>,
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
        let Fields { start_delay_ms } =
            serde_json::from_str(&row.public_payload).map_err(|_| StoreError::Integrity)?;
        let Metadata {
            start_delay_saved_at,
        } = serde_json::from_str(&row.field_metadata).map_err(|_| StoreError::Integrity)?;
        if start_delay_ms.is_some() != start_delay_saved_at.is_some()
            || start_delay_ms.is_some_and(|value| value <= 0)
            || start_delay_saved_at.is_some_and(|at| at < 0)
        {
            return Err(StoreError::Integrity);
        }
        Ok(Self {
            revision: row.revision,
            saved: start_delay_ms.zip(start_delay_saved_at),
        })
    }

    fn field(&self, env: ComputerDisplayOverrides) -> EffectiveSetting<i64> {
        EffectiveSetting::resolve(START_DELAY_ENV, env.start_delay_ms, self.saved)
    }

    fn view(&self, env: ComputerDisplayOverrides) -> ComputerDisplaySettingsView {
        let delay = self.field(env);
        ComputerDisplaySettingsView {
            revision: self.revision,
            source: delay.source(),
            writable: delay.admin_writable(),
            saved_at: delay.saved_at(),
            start_delay_ms: delay.into_value().unwrap_or(DEFAULT_START_DELAY_MS),
        }
    }
}

impl Store {
    /// Read the display threshold once for the owning product projection.
    pub async fn effective_start_delay_ms(
        &self,
        env: ComputerDisplayOverrides,
    ) -> Result<i64, StoreError> {
        let row = match &self.pools {
            crate::store::Pools::Postgres(pool) => {
                let mut connection = pool.get().await.map_err(StoreError::pool)?;
                diesel::sql_query(SELECT)
                    .get_result::<Row>(&mut *connection)
                    .await
                    .optional()?
            }
            crate::store::Pools::Sqlite(pool) => {
                let mut connection = pool.get().await.map_err(StoreError::pool)?;
                diesel::sql_query(SELECT)
                    .get_result::<Row>(&mut *connection)
                    .await
                    .optional()?
            }
        };
        Ok(Base::decode(row)?.view(env).start_delay_ms)
    }

    pub async fn admin_computer_display_settings(
        &self,
        actor: &SecretDigest,
        env: ComputerDisplayOverrides,
        now: i64,
    ) -> Result<ComputerDisplaySettingsView, StoreError> {
        operation!(self, |connection, dialect| {
            if !authenticate!(connection, dialect, actor, now).is_admin {
                return Err(StoreError::Forbidden);
            }
            let row = diesel::sql_query(SELECT)
                .get_result::<Row>(connection)
                .await
                .optional()?;
            Ok(Base::decode(row)?.view(env))
        })
    }

    pub async fn patch_computer_display_settings(
        &self,
        actor: &SecretDigest,
        env: ComputerDisplayOverrides,
        expected_revision: i64,
        edit: StartDelayEdit,
        now: i64,
    ) -> Result<ComputerDisplaySettingsView, StoreError> {
        operation!(self, notify Catalog, |connection, dialect| {
            if !authenticate!(connection, dialect, actor, now).is_admin {
                return Err(StoreError::Forbidden);
            }
            let row = diesel::sql_query(SELECT)
                .get_result::<Row>(connection)
                .await
                .optional()?;
            let mut base = Base::decode(row)?;
            if base.revision != expected_revision {
                return Err(StoreError::Conflict);
            }
            if !base.field(env).admin_writable() {
                return Err(StoreError::InvalidTransition);
            }
            base.saved = match edit {
                StartDelayEdit::Set(value) if value > 0 => Some((value, now)),
                StartDelayEdit::Set(_) => return Err(StoreError::InvalidInput),
                StartDelayEdit::Clear => None,
            };
            let payload = serde_json::to_string(&Fields {
                start_delay_ms: base.saved.map(|(delay, _)| delay),
            })
            .map_err(|_| StoreError::Integrity)?;
            let metadata = serde_json::to_string(&Metadata {
                start_delay_saved_at: base.saved.map(|(_, at)| at),
            })
            .map_err(|_| StoreError::Integrity)?;
            base.revision = base.revision.checked_add(1).ok_or(StoreError::Integrity)?;
            let sql = if expected_revision == 0 {
                "INSERT INTO installation_settings
                    (section,schema_version,public_payload,field_metadata,revision)
                 VALUES('COMPUTER_DISPLAY',1,?,?,?) ON CONFLICT(section) DO NOTHING"
            } else {
                "UPDATE installation_settings SET public_payload=?,field_metadata=?,revision=?
                 WHERE section='COMPUTER_DISPLAY' AND schema_version=1 AND revision=?"
            };
            let query = diesel::sql_query(dialect.query(sql))
                .bind::<Text, _>(payload)
                .bind::<Text, _>(metadata)
                .bind::<BigInt, _>(base.revision);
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
            Ok(base.view(env))
        })
    }
}
