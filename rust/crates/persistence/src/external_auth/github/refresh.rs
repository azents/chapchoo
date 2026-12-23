//! Own one on-demand rotation per GitHub user grant revision.
use super::*;
use std::num::NonZeroU64;

const REFRESH_BUDGET_MS: i64 = 15_000;

#[derive(Debug, Clone, Copy)]
pub struct GitHubGrantTarget<'a> {
    pub scope: &'a AuthenticationScope,
    pub registration_id: &'a str,
    pub grant_id: &'a str,
}

#[derive(Debug)]
pub struct GitHubAppUserCredential {
    pub id: String,
    pub revision: String,
    pub actor_id: NonZeroU64,
    pub login: String,
    pub bundle: ExternalSecret,
}

#[derive(Debug)]
pub struct GitHubRotation {
    claim: String,
    grant_revision: String,
    pub registration_revision: String,
    pub until: i64,
}

#[derive(Debug)]
pub enum GitHubUserCredentialAdmission {
    Current(GitHubAppUserCredential),
    AwaitRotation {
        until: i64,
    },
    Rotate {
        grant: GitHubAppUserCredential,
        step: GitHubRotation,
    },
    SignInRequired,
}

#[derive(Debug)]
pub enum GitHubRotationUpdate {
    Authorized(VerifiedGitHubUser),
    NotDispatched,
    Failed,
}

#[derive(diesel::QueryableByName)]
struct UserGrantRow {
    #[diesel(sql_type = Text)]
    github_actor_id: String,
    #[diesel(sql_type = Text)]
    login: String,
    #[diesel(sql_type = Text)]
    revision: String,
    #[diesel(sql_type = Binary)]
    token_nonce: Vec<u8>,
    #[diesel(sql_type = Binary)]
    token_ciphertext: Vec<u8>,
    #[diesel(sql_type = Nullable<BigInt>)]
    expires_at: Option<i64>,
    #[diesel(sql_type = Nullable<BigInt>)]
    refresh_until: Option<i64>,
    #[diesel(sql_type=Nullable<Text>)]
    refresh_claim: Option<String>,
    #[diesel(sql_type = diesel::sql_types::Bool)]
    refresh_dispatched: bool,
    #[diesel(sql_type = diesel::sql_types::Bool)]
    refresh_failed: bool,
}

macro_rules! grant {
    ($connection:expr,$dialect:expr,$owner:expr,$registration:expr,$id:expr) => {{
        diesel::sql_query($dialect.query(
            "SELECT github_actor_id,login,revision,token_nonce,token_ciphertext,expires_at,refresh_until,refresh_claim,refresh_dispatched,refresh_failed
             FROM github_app_user_grants WHERE id=? AND user_id=? AND registration_id=?",
        )).bind::<IdentitySql, _>($id)
            .bind::<IdentitySql, _>($owner)
            .bind::<IdentitySql, _>($registration)
            .get_result::<UserGrantRow>($connection)
            .await.optional()?.ok_or(StoreError::NotFound)?
    }}
}

impl UserGrantRow {
    fn credential(
        self,
        store: &Store,
        owner: &str,
        id: &str,
    ) -> Result<GitHubAppUserCredential, StoreError> {
        let envelope = ExternalSecretEnvelope::from_parts(
            self.token_nonce
                .try_into()
                .map_err(|_| StoreError::Integrity)?,
            self.token_ciphertext,
        )?;
        Ok(GitHubAppUserCredential {
            id: id.to_owned(),
            revision: self.revision,
            actor_id: self
                .github_actor_id
                .parse()
                .map_err(|_| StoreError::Integrity)?,
            login: self.login,
            bundle: store.cipher.recover_external(
                &context(
                    &OwnerContext::User(owner.to_owned()),
                    id,
                    ExternalSecretKind::GitHubAppUserGrant,
                )?,
                &envelope,
            )?,
        })
    }
}

impl Store {
    pub async fn admit_github_user_credential(
        &self,
        actor: &SecretDigest,
        target: GitHubGrantTarget<'_>,
        now: i64,
        original_expiry: i64,
    ) -> Result<GitHubUserCredentialAdmission, StoreError> {
        let reg = EntityId::from_dto(EntityKind::GitHubApp, target.registration_id)?;
        let id = EntityId::from_dto(EntityKind::GitHubGrant, target.grant_id)?;
        operation!(self, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let caller = EntityId::from_dto(EntityKind::User, &user.id)?;
            let owner = admit_scope!(connection, dialect, target.scope, &user.id, false);
            let registered = registration!(connection, dialect, owner, reg);
            let record = grant!(connection, dialect, caller, reg, id);
            let now = now.max(crate::directory::database_now!(connection, dialect));
            if now >= original_expiry {
                return Err(StoreError::InvalidTransition);
            }
            if record.refresh_failed {
                return Ok(GitHubUserCredentialAdmission::SignInRequired);
            }
            if let Some(until) = record.refresh_until {
                if now < until {
                    return Ok(GitHubUserCredentialAdmission::AwaitRotation { until });
                }
                if record.refresh_dispatched {
                    diesel::sql_query(dialect.query(
                        "UPDATE github_app_user_grants SET refresh_until=NULL,refresh_claim=NULL,
                         refresh_dispatched=FALSE,refresh_failed=TRUE WHERE id=?",
                    ))
                    .bind::<IdentitySql, _>(id)
                    .execute(connection)
                    .await?;
                    return Ok(GitHubUserCredentialAdmission::SignInRequired);
                }
            }
            if record
                .expires_at
                .is_none_or(|until| now.saturating_add(8_000) < until)
            {
                return Ok(GitHubUserCredentialAdmission::Current(record.credential(
                    self,
                    &user.id,
                    target.grant_id,
                )?));
            }
            let until = now.saturating_add(REFRESH_BUDGET_MS).min(original_expiry);
            let step = GitHubRotation {
                claim: EntityId::generate(now)?.to_dto(EntityKind::GitHubGrant),
                grant_revision: record.revision.clone(),
                registration_revision: registered.revision,
                until,
            };
            diesel::sql_query(
                dialect.query("UPDATE github_app_user_grants SET refresh_until=?,refresh_claim=?,refresh_dispatched=FALSE WHERE id=?"),
            )
            .bind::<BigInt, _>(until)
            .bind::<Text,_>(&step.claim)
            .bind::<IdentitySql, _>(id)
            .execute(connection)
            .await?;
            Ok(GitHubUserCredentialAdmission::Rotate {
                grant: record.credential(self, &user.id, target.grant_id)?,
                step,
            })
        })
    }

    #[expect(
        clippy::manual_async_fn,
        reason = "State the Send contract for the detached service task"
    )]
    pub fn start_github_user_rotation<'a>(
        &'a self,
        actor: &'a SecretDigest,
        target: GitHubGrantTarget<'a>,
        step: &'a GitHubRotation,
        now: i64,
    ) -> impl std::future::Future<Output = Result<bool, StoreError>> + Send + 'a {
        async move {
            let reg = EntityId::from_dto(EntityKind::GitHubApp, target.registration_id)?;
            let id = EntityId::from_dto(EntityKind::GitHubGrant, target.grant_id)?;
            operation!(self, |connection, dialect| {
                let user = authenticate!(connection, dialect, actor, now);
                let owner = admit_scope!(connection, dialect, target.scope, &user.id, false);
                let registered = registration!(connection, dialect, owner, reg);
                let caller = EntityId::from_dto(EntityKind::User, &user.id)?;
                let record = grant!(connection, dialect, caller, reg, id);
                let now = now.max(crate::directory::database_now!(connection, dialect));
                if now >= step.until
                    || registered.revision != step.registration_revision
                    || record.revision != step.grant_revision
                    || record.refresh_claim.as_deref() != Some(&step.claim)
                    || record.refresh_dispatched
                    || record.refresh_failed
                {
                    return Ok(false);
                }
                diesel::sql_query(
                    dialect.query(
                        "UPDATE github_app_user_grants SET refresh_dispatched=TRUE WHERE id=?",
                    ),
                )
                .bind::<IdentitySql, _>(id)
                .execute(connection)
                .await?;
                Ok(true)
            })
        }
    }

    #[expect(
        clippy::manual_async_fn,
        reason = "State the Send contract for the detached service task"
    )]
    pub fn finish_github_user_rotation<'a>(
        &'a self,
        actor: &'a SecretDigest,
        target: GitHubGrantTarget<'a>,
        step: &'a GitHubRotation,
        update: GitHubRotationUpdate,
        now: i64,
    ) -> impl std::future::Future<Output = Result<bool, StoreError>> + Send + 'a {
        async move {
            let reg = EntityId::from_dto(EntityKind::GitHubApp, target.registration_id)?;
            let id = EntityId::from_dto(EntityKind::GitHubGrant, target.grant_id)?;
            operation!(self, |connection, dialect| {
                let user = authenticate!(connection, dialect, actor, now);
                let caller = EntityId::from_dto(EntityKind::User, &user.id)?;
                let owner = admit_scope!(connection, dialect, target.scope, &user.id, false);
                let registered = registration!(connection, dialect, owner, reg);
                let record = grant!(connection, dialect, caller, reg, id);
                if record.revision != step.grant_revision
                    || record.refresh_claim.as_deref() != Some(&step.claim)
                {
                    return Ok(false);
                }
                let now = now.max(crate::directory::database_now!(connection, dialect));
                if !record.refresh_dispatched
                    || matches!(update, GitHubRotationUpdate::NotDispatched)
                {
                    diesel::sql_query(
                        dialect.query(
                            "UPDATE github_app_user_grants SET refresh_until=NULL,refresh_claim=NULL,refresh_dispatched=FALSE WHERE id=?",
                        ),
                    )
                    .bind::<IdentitySql, _>(id)
                    .execute(connection)
                    .await?;
                    return Ok(false);
                }
                let selected = match &update {
                    GitHubRotationUpdate::Authorized(verified)
                        if now < step.until
                            && registered.revision == step.registration_revision
                            && verified.actor_id.to_string() == record.github_actor_id
                            && verified.expires_at.is_none_or(|expiry| now < expiry) =>
                    {
                        Some(verified)
                    }
                    _ => None,
                };
                if let Some(verified) = selected {
                    let secret = self.cipher.protect_external(
                        &context(
                            &OwnerContext::User(user.id.clone()),
                            target.grant_id,
                            ExternalSecretKind::GitHubAppUserGrant,
                        )?,
                        &verified.token_bundle,
                    )?;
                    let revision = EntityId::generate(now)?.to_dto(EntityKind::GitHubGrant);
                    diesel::sql_query(dialect.query(
                    "UPDATE github_app_user_grants SET revision=?,login=?,token_nonce=?,token_ciphertext=?,expires_at=?,
                        refresh_until=NULL,refresh_claim=NULL,refresh_dispatched=FALSE,refresh_failed=FALSE WHERE id=?",
                )).bind::<Text, _>(&revision).bind::<Text, _>(&verified.login)
                    .bind::<Binary, _>(secret.nonce().as_slice()).bind::<Binary, _>(secret.ciphertext())
                    .bind::<Nullable<BigInt>, _>(verified.expires_at).bind::<IdentitySql, _>(id)
                    .execute(connection).await?;
                    Ok(true)
                } else {
                    diesel::sql_query(dialect.query(
                    "UPDATE github_app_user_grants SET refresh_until=NULL,refresh_claim=NULL,refresh_dispatched=FALSE,refresh_failed=TRUE WHERE id=?",
                )).bind::<IdentitySql, _>(id).execute(connection).await?;
                    Ok(false)
                }
            })
        }
    }
}
