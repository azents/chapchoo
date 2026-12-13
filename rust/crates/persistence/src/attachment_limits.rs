use crate::{Store, StoreError, models::authenticate, store::operation};
use chapchoo_crypto::SecretDigest;
use chapchoo_domain::AttachmentLimits;
use diesel::sql_types::BigInt;
use diesel_async::RunQueryDsl;
use std::num::NonZeroU64;

#[derive(diesel::QueryableByName)]
pub(crate) struct AttachmentLimitsRow {
    #[diesel(sql_type = BigInt)]
    file_bytes: i64,
    #[diesel(sql_type = BigInt)]
    message_bytes: i64,
    #[diesel(sql_type = BigInt)]
    attachment_count: i64,
}

impl AttachmentLimitsRow {
    pub(crate) fn value(self) -> Result<AttachmentLimits, StoreError> {
        fn positive(value: i64) -> Result<NonZeroU64, StoreError> {
            u64::try_from(value)
                .ok()
                .and_then(NonZeroU64::new)
                .ok_or(StoreError::Integrity)
        }
        Ok(AttachmentLimits {
            file_bytes: positive(self.file_bytes)?,
            message_bytes: positive(self.message_bytes)?,
            count: positive(self.attachment_count)?,
        })
    }
}

macro_rules! lock_attachment_limits {
    ($connection:expr, $dialect:expr) => {{
        let sql = match $dialect {
            crate::store::Dialect::Postgres => {
                "SELECT file_bytes,message_bytes,attachment_count FROM chat_attachment_limits WHERE singleton=1 FOR SHARE"
            }
            crate::store::Dialect::Sqlite => {
                "SELECT file_bytes,message_bytes,attachment_count FROM chat_attachment_limits WHERE singleton=1"
            }
        };
        diesel::sql_query(sql)
            .get_result::<crate::attachment_limits::AttachmentLimitsRow>($connection)
            .await?
            .value()?
    }};
}
pub(crate) use lock_attachment_limits;

impl Store {
    pub async fn admin_attachment_limits(
        &self,
        actor: &SecretDigest,
        now: i64,
    ) -> Result<AttachmentLimits, StoreError> {
        operation!(self, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            if !user.is_admin {
                return Err(StoreError::Forbidden);
            }
            diesel::sql_query(
                "SELECT file_bytes,message_bytes,attachment_count FROM chat_attachment_limits WHERE singleton=1",
            )
            .get_result::<AttachmentLimitsRow>(connection)
            .await?
            .value()
        })
    }

    /// Replace the three values as one installation policy.
    pub async fn update_attachment_limits(
        &self,
        actor: &SecretDigest,
        limits: AttachmentLimits,
        now: i64,
    ) -> Result<AttachmentLimits, StoreError> {
        operation!(self, notify Catalog, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            if !user.is_admin {
                return Err(StoreError::Forbidden);
            }
            fn database_value(value: NonZeroU64) -> Result<i64, StoreError> {
                i64::try_from(value.get()).map_err(|_| StoreError::InvalidInput)
            }
            diesel::sql_query(dialect.query(
                "UPDATE chat_attachment_limits SET file_bytes=?,message_bytes=?,attachment_count=? WHERE singleton=1 RETURNING file_bytes,message_bytes,attachment_count",
            ))
            .bind::<BigInt, _>(database_value(limits.file_bytes)?)
            .bind::<BigInt, _>(database_value(limits.message_bytes)?)
            .bind::<BigInt, _>(database_value(limits.count)?)
            .get_result::<AttachmentLimitsRow>(connection)
            .await?
            .value()
        })
    }
}
