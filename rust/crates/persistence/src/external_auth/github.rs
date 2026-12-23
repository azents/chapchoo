//! Private and Team GitHub app registrations and user-owned authorization.

use crate::{Store, store::operation};
use chapchoo_crypto::{ExternalSecret, ExternalSecretEnvelope};

use super::*;

mod device;
mod refresh;
pub use refresh::{
    GitHubAppUserCredential, GitHubGrantPrincipal, GitHubGrantTarget, GitHubRotation,
    GitHubRotationUpdate, GitHubUserCredentialAdmission, RuntimeGitHubPrincipal,
};
#[cfg(test)]
pub(crate) mod tests;
pub use device::{
    GitHubDeviceAdmission, GitHubDeviceFailure, GitHubDeviceSession, GitHubDeviceStartAdmission,
    GitHubDeviceState, GitHubDeviceTarget, GitHubDeviceUpdate, GitHubIssuedDevice,
    NewGitHubDeviceSession, VerifiedGitHubUser,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubAppRegistration {
    pub id: String,
    pub scope: AuthenticationScope,
    pub name: String,
    pub client_id: String,
    pub revision: String,
}

#[derive(Debug)]
pub struct GitHubAppCredential {
    pub registration: GitHubAppRegistration,
    pub client_secret: ExternalSecret,
}

#[derive(Debug)]
pub struct GitHubAppChange<'a> {
    pub scope: &'a AuthenticationScope,
    pub request_id: &'a str,
    pub replace: Option<GitHubAppReplacement<'a>>,
    pub name: &'a str,
    pub client_id: &'a str,
    pub client_secret: &'a ExternalSecret,
}

#[derive(Debug, Clone, Copy)]
pub struct GitHubAppReplacement<'a> {
    pub id: &'a str,
    pub revision: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubAppPage {
    pub items: Vec<GitHubAppRegistration>,
    pub next_after: Option<String>,
}

#[derive(diesel::QueryableByName)]
struct RegistrationRow {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = Text)]
    name: String,
    #[diesel(sql_type = Text)]
    client_id: String,
    #[diesel(sql_type = Text)]
    revision: String,
    #[diesel(sql_type = Binary)]
    client_secret_nonce: Vec<u8>,
    #[diesel(sql_type = Binary)]
    client_secret_ciphertext: Vec<u8>,
}

impl RegistrationRow {
    fn view(&self, scope: AuthenticationScope) -> GitHubAppRegistration {
        GitHubAppRegistration {
            id: self.id.to_dto(EntityKind::GitHubApp),
            scope,
            name: self.name.clone(),
            client_id: self.client_id.clone(),
            revision: self.revision.clone(),
        }
    }
}

#[derive(diesel::QueryableByName)]
struct RegistrationReceipt {
    #[diesel(sql_type = IdentitySql)]
    registration_id: EntityId,
    #[diesel(sql_type = Binary)]
    fingerprint: Vec<u8>,
    #[diesel(sql_type = Text)]
    revision: String,
}

const REGISTRATION_COLUMNS: &str = "SELECT id,name,client_id,revision,client_secret_nonce,client_secret_ciphertext FROM github_app_registrations";
const OWNER_WHERE: &str = "((owner_user_id IS NOT NULL AND owner_user_id=?) OR (owner_team_id IS NOT NULL AND owner_team_id=?))";

macro_rules! registration {
    ($connection:expr,$dialect:expr,$owner:expr,$id:expr) => {{
        let sql =
            format!("{REGISTRATION_COLUMNS} WHERE id=? AND withdrawn_at IS NULL AND {OWNER_WHERE}");
        diesel::sql_query($dialect.query(&sql))
            .bind::<IdentitySql, _>($id)
            .bind::<Nullable<IdentitySql>, _>($owner.user)
            .bind::<Nullable<IdentitySql>, _>($owner.team)
            .get_result::<RegistrationRow>($connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?
    }};
}
use registration;

impl Store {
    pub async fn save_github_app<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        change: GitHubAppChange<'_>,
        now: i64,
    ) -> Result<GitHubAppRegistration, StoreError> {
        let actor = actor.into();
        request_id(change.request_id)?;
        if change.name.trim().is_empty()
            || change.name.len() > 128
            || change.name.chars().any(char::is_control)
            || !chapchoo_domain::is_github_app_client_id(change.client_id)
            || change.client_secret.expose().len() > 8192
            || !change
                .client_secret
                .expose()
                .iter()
                .all(u8::is_ascii_graphic)
        {
            return Err(StoreError::InvalidInput);
        }
        let expected = change
            .replace
            .map(|replace| {
                request_id(replace.revision)?;
                EntityId::from_dto(EntityKind::GitHubApp, replace.id)
            })
            .transpose()?;
        operation!(self, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let caller = EntityId::from_dto(EntityKind::User, &user)?;
            let owner = admit_scope!(connection, dialect, change.scope, &user, true);
            let owner_key = owner.key()?;
            let fingerprint = self.cipher.external_request_fingerprint(
                &context(&owner_key, &user, ExternalSecretKind::GitHubAppRegistration)?,
                "SAVE_GITHUB_APP",
                &[
                    change.request_id.as_bytes(),
                    change.replace.map_or(b"".as_slice(), |v| v.id.as_bytes()),
                    change
                        .replace
                        .map_or(b"".as_slice(), |v| v.revision.as_bytes()),
                    change.name.as_bytes(),
                    change.client_id.as_bytes(),
                    change.client_secret.expose(),
                ],
            )?;
            if let Some(known) = diesel::sql_query(dialect.query(
                "SELECT registration_id,fingerprint,revision FROM github_app_registration_requests WHERE actor_user_id=? AND request_id=?"
            )).bind::<IdentitySql, _>(caller).bind::<Text, _>(change.request_id)
                .get_result::<RegistrationReceipt>(connection).await.optional()?
            {
                let known_fingerprint = SecretDigest::from_bytes(known.fingerprint.as_slice().try_into().map_err(|_| StoreError::Integrity)?);
                if !fingerprint.matches_digest(&known_fingerprint) {
                    return Err(StoreError::Conflict);
                }
                return Ok(GitHubAppRegistration {
                    id: known.registration_id.to_dto(EntityKind::GitHubApp),
                    scope: change.scope.clone(),
                    name: change.name.to_owned(),
                    client_id: change.client_id.to_owned(),
                    revision: known.revision,
                });
            }
            let id = if let Some(id) = expected {
                let previous = registration!(connection, dialect, owner, id);
                if change
                    .replace
                    .is_none_or(|value| value.revision != previous.revision)
                    || previous.client_id != change.client_id
                {
                    return Err(StoreError::Conflict);
                }
                id
            } else {
                EntityId::generate(now)?
            };
            let key = id.to_dto(EntityKind::GitHubApp);
            let revision = EntityId::generate(now)?.to_dto(EntityKind::GitHubApp);
            let encrypted = self.cipher.protect_external(
                &context(&owner_key, &key, ExternalSecretKind::GitHubAppRegistration)?,
                change.client_secret,
            )?;
            diesel::sql_query(dialect.query(
                "INSERT INTO github_app_registrations (id,owner_user_id,owner_team_id,name,client_id,revision,client_secret_nonce,client_secret_ciphertext)
                 VALUES (?,?,?,?,?,?,?,?) ON CONFLICT (id) DO UPDATE SET name=excluded.name,revision=excluded.revision,
                    client_secret_nonce=excluded.client_secret_nonce,client_secret_ciphertext=excluded.client_secret_ciphertext"
            )).bind::<IdentitySql, _>(id)
                .bind::<Nullable<IdentitySql>, _>(owner.user)
                .bind::<Nullable<IdentitySql>, _>(owner.team)
                .bind::<Text, _>(change.name).bind::<Text, _>(change.client_id)
                .bind::<Text, _>(&revision)
                .bind::<Binary, _>(encrypted.nonce().as_slice())
                .bind::<Binary, _>(encrypted.ciphertext()).execute(connection).await?;
            diesel::sql_query(dialect.query(
                "INSERT INTO github_app_registration_requests (actor_user_id,request_id,registration_id,fingerprint,revision) VALUES (?,?,?,?,?)"
            )).bind::<IdentitySql, _>(caller).bind::<Text, _>(change.request_id)
                .bind::<IdentitySql, _>(id).bind::<Binary, _>(fingerprint.as_bytes().as_slice())
                .bind::<Text, _>(&revision)
                .execute(connection).await?;
            Ok(GitHubAppRegistration {
                id: key,
                scope: change.scope.clone(),
                name: change.name.to_owned(),
                client_id: change.client_id.to_owned(),
                revision,
            })
        })
    }

    pub async fn github_apps<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        scope: &AuthenticationScope,
        after: Option<&str>,
        now: i64,
    ) -> Result<GitHubAppPage, StoreError> {
        let actor = actor.into();
        let cursor = after
            .map(|id| EntityId::from_dto(EntityKind::GitHubApp, id))
            .transpose()?;
        operation!(self, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let owner = admit_scope!(connection, dialect, scope, &user, false);
            let cast = match dialect {
                Dialect::Postgres => "UUID",
                Dialect::Sqlite => "BLOB",
            };
            let sql = format!(
                "{REGISTRATION_COLUMNS} WHERE withdrawn_at IS NULL AND {OWNER_WHERE} AND (CAST(? AS {cast}) IS NULL OR id>?) ORDER BY id LIMIT 11"
            );
            let mut rows = diesel::sql_query(dialect.query(&sql))
                .bind::<Nullable<IdentitySql>, _>(owner.user)
                .bind::<Nullable<IdentitySql>, _>(owner.team)
                .bind::<Nullable<IdentitySql>, _>(cursor)
                .bind::<Nullable<IdentitySql>, _>(cursor)
                .load::<RegistrationRow>(connection)
                .await?;
            let more = rows.len() > 10;
            rows.truncate(10);
            let items = rows
                .iter()
                .map(|row| row.view(scope.clone()))
                .collect::<Vec<_>>();
            let next_after = if more {
                items.last().map(|row| row.id.clone())
            } else {
                None
            };
            Ok(GitHubAppPage { items, next_after })
        })
    }

    pub fn github_app_credential<'a>(
        &'a self,
        actor: impl Into<crate::OwnerAdmission<'a>> + Send,
        scope: &'a AuthenticationScope,
        registration_id: &'a str,
        now: i64,
    ) -> impl std::future::Future<Output = Result<GitHubAppCredential, StoreError>> + Send + 'a
    {
        let actor = actor.into();
        async move {
            let id = EntityId::from_dto(EntityKind::GitHubApp, registration_id)?;
            operation!(self, |connection, dialect| {
                let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
                let owner = admit_scope!(connection, dialect, scope, &user, false);
                let row = registration!(connection, dialect, owner, id);
                let registration = row.view(scope.clone());
                let envelope = ExternalSecretEnvelope::from_parts(
                    row.client_secret_nonce
                        .as_slice()
                        .try_into()
                        .map_err(|_| StoreError::Integrity)?,
                    row.client_secret_ciphertext,
                )?;
                let client_secret = self.cipher.recover_external(
                    &context(
                        &owner.key()?,
                        registration_id,
                        ExternalSecretKind::GitHubAppRegistration,
                    )?,
                    &envelope,
                )?;
                Ok(GitHubAppCredential {
                    registration,
                    client_secret,
                })
            })
        }
    }
}

#[derive(Debug)]
pub struct GitHubAppGrant {
    pub id: String,
    pub actor_id: std::num::NonZeroU64,
    pub login: String,
    pub sign_in_required: bool,
}

#[derive(Debug)]
pub struct GitHubAppGrantPage {
    pub items: Vec<GitHubAppGrant>,
    pub next_after: Option<String>,
}

#[derive(diesel::QueryableByName)]
struct AppGrantMetadata {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = Text)]
    github_actor_id: String,
    #[diesel(sql_type = Text)]
    login: String,
    #[diesel(sql_type = diesel::sql_types::Bool)]
    refresh_failed: bool,
    #[diesel(sql_type = Nullable<BigInt>)]
    refresh_until: Option<i64>,
    #[diesel(sql_type=diesel::sql_types::Bool)]
    refresh_dispatched: bool,
}

impl Store {
    pub async fn github_app_grants<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        scope: &AuthenticationScope,
        registration_id: &str,
        after: Option<&str>,
        now: i64,
    ) -> Result<GitHubAppGrantPage, StoreError> {
        let actor = actor.into();
        let registration_id = EntityId::from_dto(EntityKind::GitHubApp, registration_id)?;
        let after = after
            .map(|id| EntityId::from_dto(EntityKind::GitHubGrant, id))
            .transpose()?;
        operation!(self, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let owner = admit_scope!(connection, dialect, scope, &user, false);
            registration!(connection, dialect, owner, registration_id);
            let identity = EntityId::from_dto(EntityKind::User, &user)?;
            let key_type = match dialect {
                Dialect::Postgres => "UUID",
                Dialect::Sqlite => "BLOB",
            };
            let query = format!(
                "SELECT id,github_actor_id,login,refresh_failed,refresh_until,refresh_dispatched FROM github_app_user_grants
                 WHERE user_id=? AND registration_id=? AND (CAST(? AS {key_type}) IS NULL OR id>?)
                 ORDER BY id LIMIT 11",
            );
            let mut rows = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(identity)
                .bind::<IdentitySql, _>(registration_id)
                .bind::<Nullable<IdentitySql>, _>(after)
                .bind::<Nullable<IdentitySql>, _>(after)
                .load::<AppGrantMetadata>(connection)
                .await?;
            let more = rows.len() > 10;
            rows.truncate(10);
            let items = rows
                .into_iter()
                .map(|row| {
                    Ok::<_, StoreError>(GitHubAppGrant {
                        id: row.id.to_dto(EntityKind::GitHubGrant),
                        actor_id: row
                            .github_actor_id
                            .parse()
                            .map_err(|_| StoreError::Integrity)?,
                        login: row.login,
                        sign_in_required: row.refresh_failed
                            || (row.refresh_dispatched
                                && row.refresh_until.is_some_and(|until| until <= now)),
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let next_after = if more {
                items.last().map(|item| item.id.clone())
            } else {
                None
            };
            Ok(GitHubAppGrantPage { items, next_after })
        })
    }
}

#[derive(Debug)]
pub struct GitHubAppWithdrawal<'a> {
    pub scope: &'a AuthenticationScope,
    pub registration_id: &'a str,
    pub request_id: &'a str,
    pub prior_revision: &'a str,
}

#[derive(diesel::QueryableByName)]
struct WithdrawalRow {
    #[diesel(sql_type=Text)]
    revision: String,
    #[diesel(sql_type=Nullable<Text>)]
    withdrawal_request_id: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    withdrawal_prior_revision: Option<String>,
}

#[derive(diesel::QueryableByName)]
struct WithdrawnAgent {
    #[diesel(sql_type=IdentitySql)]
    agent_id: EntityId,
}

impl Store {
    pub async fn withdraw_github_app<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        draft: GitHubAppWithdrawal<'_>,
        now: i64,
    ) -> Result<(), StoreError> {
        let actor = actor.into();
        request_id(draft.request_id)?;
        request_id(draft.prior_revision)?;
        let id = EntityId::from_dto(EntityKind::GitHubApp, draft.registration_id)?;
        operation!(self, notify_after changes, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let owner = admit_scope!(connection, dialect, draft.scope, &user, true);
            let query = format!(
                "SELECT revision,withdrawal_request_id,withdrawal_prior_revision
                 FROM github_app_registrations WHERE id=? AND {OWNER_WHERE}",
            );
            let current = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(id)
                .bind::<Nullable<IdentitySql>, _>(owner.user)
                .bind::<Nullable<IdentitySql>, _>(owner.team)
                .get_result::<WithdrawalRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            if let Some(accepted) = current.withdrawal_request_id {
                if accepted == draft.request_id
                    && current.withdrawal_prior_revision.as_deref() == Some(draft.prior_revision)
                {
                    return Ok(());
                }
                return Err(StoreError::Conflict);
            }
            if current.revision != draft.prior_revision {
                return Err(StoreError::Conflict);
            }
            let removed=diesel::sql_query(dialect.query(
                "DELETE FROM agent_integrations WHERE kind='GITHUB' AND id IN (
                    SELECT b.integration_id FROM agent_github_app_bindings b JOIN github_app_user_grants g ON g.id=b.user_grant_id
                    WHERE g.registration_id=?
                ) RETURNING agent_id",
            )).bind::<IdentitySql,_>(id).load::<WithdrawnAgent>(connection).await?;
            for agent in removed {
                let revision=EntityId::generate(now)?.to_dto(EntityKind::AgentIntegration);
                diesel::sql_query(dialect.query(
                    "INSERT INTO agent_github_revisions (agent_id,revision) VALUES (?,?)
                     ON CONFLICT (agent_id) DO UPDATE SET revision=excluded.revision,credential_revision=NULL",
                )).bind::<IdentitySql,_>(agent.agent_id).bind::<Text,_>(revision).execute(connection).await?;
                changes.push(chapchoo_changes::Change::Agent(agent.agent_id.to_dto(EntityKind::Agent)));
            }
            diesel::sql_query(dialect.query(
                "UPDATE github_device_sessions SET phase='FAILED',failure='SUPERSEDED',device_nonce=NULL,
                 device_ciphertext=NULL,poll_id=NULL,poll_until=NULL,original_grant_id=NULL,original_grant_revision=NULL
                 WHERE registration_id=? AND phase IN ('ISSUING','PENDING','POLLING')",
            )).bind::<IdentitySql,_>(id).execute(connection).await?;
            diesel::sql_query(
                dialect.query("DELETE FROM github_app_user_grants WHERE registration_id=?"),
            )
            .bind::<IdentitySql, _>(id)
            .execute(connection)
            .await?;
            diesel::sql_query(dialect.query(
                "UPDATE github_app_registrations SET withdrawn_at=?,withdrawal_request_id=?,withdrawal_prior_revision=?,
                 client_secret_nonce=NULL,client_secret_ciphertext=NULL WHERE id=?",
            )).bind::<BigInt,_>(now).bind::<Text,_>(draft.request_id).bind::<Text,_>(draft.prior_revision)
                .bind::<IdentitySql,_>(id).execute(connection).await?;
            Ok(())
        })
    }
}

// The Team transaction owns membership and the dependent credential retirement.
macro_rules! retire_member_github_authority {
    ($connection:expr,$dialect:expr,$team:expr,$user:expr) => {{
        for query in [
            "DELETE FROM agent_integrations WHERE kind='GITHUB' AND id IN (
                SELECT b.integration_id FROM agent_github_app_bindings b
                JOIN github_app_user_grants g ON g.id=b.user_grant_id
                JOIN github_app_registrations r ON r.id=g.registration_id
                WHERE r.owner_team_id=? AND g.user_id=?
            )",
            "DELETE FROM github_device_sessions WHERE registration_id IN (
                SELECT id FROM github_app_registrations WHERE owner_team_id=?
            ) AND user_id=?",
            "DELETE FROM github_app_user_grants WHERE registration_id IN (
                SELECT id FROM github_app_registrations WHERE owner_team_id=?
            ) AND user_id=?",
        ] {
            diesel::sql_query($dialect.query(query))
                .bind::<IdentitySql, _>($team)
                .bind::<IdentitySql, _>($user)
                .execute($connection)
                .await?;
        }
    }};
}

pub(crate) use retire_member_github_authority;
