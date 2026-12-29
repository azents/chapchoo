use chapchoo_crypto::payload_fingerprint;
use diesel::{
    OptionalExtension,
    sql_types::{BigInt, Binary, Text},
};
use diesel_async::RunQueryDsl;
use std::{fmt, sync::Arc};

mod agents;
pub use agents::{CreateLocalAgent, LocalAgentSave, LocalWorkspaceIntent, WorkspacePreparation};

use crate::{
    Store, StoreError,
    accounts::insert_personal_context,
    entity_id::{EntityId, EntityKind, IdentitySql},
    preparation::Count,
    store::{Dialect, Pools, Sqlite},
};

/// Native admission to the local installation. Only a prepared SQLite store
/// can issue it. It has no wire representation and cannot authorize sign-in.
#[derive(Debug, Clone)]
pub struct LocalOwner {
    user_id: EntityId,
    admission: Arc<()>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandaloneCodexSource {
    Managed,
    Local,
}

impl StandaloneCodexSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::Managed => "MANAGED",
            Self::Local => "LOCAL",
        }
    }

    fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "MANAGED" => Ok(Self::Managed),
            "LOCAL" => Ok(Self::Local),
            _ => Err(StoreError::Integrity),
        }
    }
}

pub struct StandaloneInstallation {
    pub user_id: String,
    pub owner: LocalOwner,
    pub personal_space_id: String,
    pub computer_id: String,
    pub codex_source: StandaloneCodexSource,
}

impl fmt::Debug for StandaloneInstallation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StandaloneInstallation([REDACTED])")
    }
}

#[derive(diesel::QueryableByName)]
struct InstallationRow {
    #[diesel(sql_type = IdentitySql)]
    user_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    personal_space_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    computer_id: EntityId,
    #[diesel(sql_type = Text)]
    codex_source: String,
}

async fn installation(connection: &mut Sqlite) -> Result<Option<InstallationRow>, StoreError> {
    Ok(diesel::sql_query(
        "SELECT l.user_id,p.team_id AS personal_space_id,l.computer_id,l.codex_source
         FROM standalone_installations l
         JOIN users u ON u.id=l.user_id AND u.identity_kind='LOCAL'
         JOIN personal_contexts p ON p.user_id=l.user_id
         JOIN teams t ON t.id=p.team_id AND t.kind='PERSONAL' AND t.owner_user_id=l.user_id
         WHERE l.singleton=1",
    )
    .get_result(connection)
    .await
    .optional()?)
}

impl Store {
    pub(crate) fn local_owner_identity(&self, owner: &LocalOwner) -> Result<EntityId, StoreError> {
        self.local_pool(owner)?;
        Ok(owner.user_id)
    }

    pub(crate) fn local_pool(
        &self,
        owner: &LocalOwner,
    ) -> Result<&diesel_async::pooled_connection::bb8::Pool<Sqlite>, StoreError> {
        if let Pools::Sqlite(pool) = &self.pools
            && Arc::ptr_eq(&self.admission, &owner.admission)
        {
            return Ok(pool);
        }
        Err(StoreError::Unauthenticated)
    }

    /// Replace only this installation's expired in-memory Control. A drain
    /// request wins over expiry. No connections or credentials are transferred.
    pub async fn replace_expired_local_control(
        &self,
        owner: &LocalOwner,
        previous: &str,
        policy: crate::DirectoryPolicy,
    ) -> Result<crate::ControlRegistration, StoreError> {
        let previous = EntityId::from_dto(EntityKind::ControlInstance, previous)?;
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        lease.immediate_transaction::<_, StoreError, _>(async |connection| {
            let now = crate::directory::database_now!(connection, Dialect::Sqlite);
            let endpoint = "http://chapchoo.memory/";
            let changed = diesel::sql_query(
                "UPDATE control_instances SET draining=TRUE
                 WHERE id=? AND endpoint=? AND draining=FALSE AND expires_at<=?
                 AND NOT EXISTS (SELECT 1 FROM control_instances WHERE draining=FALSE AND expires_at>?)",
            )
            .bind::<IdentitySql, _>(previous)
            .bind::<Text, _>(endpoint)
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(now)
            .execute(connection).await?;
            if changed != 1 {
                return Err(StoreError::InvalidTransition);
            }
            let id = EntityId::generate(now)?;
            let expires_at = policy.expiry(now, false)?;
            diesel::sql_query(
                "INSERT INTO control_instances(id,endpoint,renewed_at,expires_at) VALUES(?,?,?,?)",
            )
            .bind::<IdentitySql, _>(id)
            .bind::<Text, _>(endpoint)
            .bind::<BigInt, _>(now)
            .bind::<BigInt, _>(expires_at)
            .execute(connection).await?;
            Ok(crate::ControlRegistration {
                id: id.to_dto(EntityKind::ControlInstance),
                endpoint: endpoint.into(),
                draining: false,
                expires_at,
            })
        }).await
    }

    pub async fn bootstrap_standalone(
        &self,
        now: i64,
    ) -> Result<StandaloneInstallation, StoreError> {
        let Pools::Sqlite(pool) = &self.pools else {
            return Err(StoreError::InvalidTransition);
        };
        let mut lease = pool.get().await.map_err(StoreError::pool)?;
        let row = lease
            .immediate_transaction::<_, StoreError, _>(async |connection| {
                if let Some(existing) = installation(connection).await? {
                    return Ok(existing);
                }
                if diesel::sql_query("SELECT count(*) AS n FROM users")
                    .get_result::<Count>(connection)
                    .await?
                    .n
                    != 0
                {
                    return Err(StoreError::InvalidTransition);
                }
                let user = EntityId::generate(now)?;
                let team = EntityId::generate(now)?;
                let computer = EntityId::generate(now)?;
                diesel::sql_query(
                    "INSERT INTO users(id,identity_kind,created_at,language,time_zone,region)
                     SELECT ?,'LOCAL',?,language,time_zone,region FROM display_defaults WHERE singleton=1",
                )
                .bind::<IdentitySql, _>(user)
                .bind::<BigInt, _>(now)
                .execute(connection)
                .await?;
                insert_personal_context!(connection, Dialect::Sqlite, user, team, now);
                let request_id = "standalone-installation";
                let fingerprint = payload_fingerprint(request_id, &[]);
                diesel::sql_query(
                    "INSERT INTO computers(id,owner_user_id,kind,desired_state,current_request_id,
                      current_payload_hash,current_action,current_phase,created_at)
                     VALUES(?,?,'LOCAL','STOPPED',?,?,'CREATE','COMPLETED',?)",
                )
                .bind::<IdentitySql, _>(computer)
                .bind::<IdentitySql, _>(user)
                .bind::<Text, _>(request_id)
                .bind::<Binary, _>(fingerprint.as_slice())
                .bind::<BigInt, _>(now)
                .execute(connection)
                .await?;
                diesel::sql_query(
                    "INSERT INTO standalone_installations(singleton,user_id,computer_id) VALUES(1,?,?)",
                )
                .bind::<IdentitySql, _>(user)
                .bind::<IdentitySql, _>(computer)
                .execute(connection)
                .await?;
                installation(connection).await?.ok_or(StoreError::Integrity)
            })
            .await?;
        Ok(StandaloneInstallation {
            user_id: row.user_id.to_dto(EntityKind::User),
            owner: LocalOwner {
                user_id: row.user_id,
                admission: Arc::clone(&self.admission),
            },
            personal_space_id: row.personal_space_id.to_dto(EntityKind::Team),
            computer_id: row.computer_id.to_dto(EntityKind::Computer),
            codex_source: StandaloneCodexSource::parse(&row.codex_source)?,
        })
    }

    pub async fn standalone_codex_source(
        &self,
        owner: &LocalOwner,
    ) -> Result<StandaloneCodexSource, StoreError> {
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        let row = installation(&mut lease)
            .await?
            .filter(|row| row.user_id == owner.user_id)
            .ok_or(StoreError::Unauthenticated)?;
        StandaloneCodexSource::parse(&row.codex_source)
    }

    pub async fn set_standalone_codex_source(
        &self,
        owner: &LocalOwner,
        source: StandaloneCodexSource,
    ) -> Result<(), StoreError> {
        let pool = self.local_pool(owner)?;
        let mut lease = pool.get().await.map_err(StoreError::pool)?;
        let changed = diesel::sql_query(
            "UPDATE standalone_installations SET codex_source=? WHERE singleton=1 AND user_id=?",
        )
        .bind::<Text, _>(source.as_str())
        .bind::<IdentitySql, _>(owner.user_id)
        .execute(&mut *lease)
        .await?;
        if changed != 1 {
            return Err(StoreError::Unauthenticated);
        }
        Ok(())
    }
}
