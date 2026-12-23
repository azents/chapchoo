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

#[derive(Debug, Clone, Copy)]
pub enum GitHubGrantPrincipal<'a> {
    Owner(crate::OwnerAdmission<'a>),
    Execution(&'a RuntimeGitHubPrincipal),
}

impl<'a> From<&'a SecretDigest> for GitHubGrantPrincipal<'a> {
    fn from(actor: &'a SecretDigest) -> Self {
        Self::Owner(actor.into())
    }
}

impl<'a> From<crate::OwnerAdmission<'a>> for GitHubGrantPrincipal<'a> {
    fn from(actor: crate::OwnerAdmission<'a>) -> Self {
        Self::Owner(actor)
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeGitHubPrincipal {
    session_id: String,
    control_id: String,
    connection_id: String,
    credential: SecretDigest,
    agent_id: String,
    execution_id: String,
    integration_id: String,
    selection_revision: String,
}

impl RuntimeGitHubPrincipal {
    pub fn new(
        source: &crate::ConnectorSource<'_>,
        execution: &crate::McpExecutionScope<'_>,
        integration_id: &str,
        selection_revision: &str,
    ) -> Self {
        Self {
            session_id: source.session_id.to_owned(),
            control_id: source.control_id.to_owned(),
            connection_id: source.connection_id.to_owned(),
            credential: source.credential.clone(),
            agent_id: execution.agent_id.to_owned(),
            execution_id: execution.execution_id.to_owned(),
            integration_id: integration_id.to_owned(),
            selection_revision: selection_revision.to_owned(),
        }
    }

    fn source(&self) -> crate::ConnectorSource<'_> {
        crate::ConnectorSource {
            session_id: &self.session_id,
            control_id: &self.control_id,
            connection_id: &self.connection_id,
            credential: &self.credential,
        }
    }
}

#[derive(diesel::QueryableByName)]
struct GrantOwnerRow {
    #[diesel(sql_type=IdentitySql)]
    id: EntityId,
}

macro_rules! admit_git_hub_grant {
    ($store:expr,$connection:expr,$dialect:expr,$actor:expr,$target:expr,$reg:expr,$grant:expr,$now:expr) => {{
        let (caller,id,owner)=match $actor {
            GitHubGrantPrincipal::Owner(actor)=>{
                let user=crate::models::admit_owner!($store,$connection,$dialect,actor,$now);
                let owner=admit_scope!($connection,$dialect,$target.scope,&user,false);
                (EntityId::from_dto(EntityKind::User,&user)?,user,owner)
            }
            GitHubGrantPrincipal::Execution(runtime)=>{
                let owner_lock=match $dialect {
                    Dialect::Postgres=>"SELECT u.id FROM users u JOIN github_app_user_grants g ON g.user_id=u.id WHERE g.id=? FOR NO KEY UPDATE OF u",
                    Dialect::Sqlite=>"SELECT u.id FROM users u JOIN github_app_user_grants g ON g.user_id=u.id WHERE g.id=?",
                };
                let row=diesel::sql_query($dialect.query(owner_lock)).bind::<IdentitySql,_>($grant)
                    .get_result::<GrantOwnerRow>($connection).await.optional()?.ok_or(StoreError::NotFound)?;
                let user_id=row.id.to_dto(EntityKind::User);
                let owner=admit_scope!($connection,$dialect,$target.scope,&user_id,false);
                let source=runtime.source();
                let current=crate::conversations::authority::connector!($connection,$dialect,&source);
                let agent=EntityId::from_dto(EntityKind::Agent,&runtime.agent_id)?;
                let execution=EntityId::from_dto(EntityKind::Execution,&runtime.execution_id)?;
                let integration=EntityId::from_dto(EntityKind::AgentIntegration,&runtime.integration_id)?;
                if current._execution_id!=execution || current.local_agent_id.is_some_and(|local|local!=agent) {
                    return Err(StoreError::NotFound);
                }
                diesel::sql_query($dialect.query(
                    "SELECT a.id FROM agents a
                     JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
                     JOIN agent_github_app_bindings b ON b.agent_id=a.id
                     JOIN agent_github_revisions r ON r.agent_id=a.id
                     JOIN github_app_user_grants g ON g.id=b.user_grant_id
                     JOIN github_app_registrations app ON app.id=g.registration_id AND app.withdrawn_at IS NULL
                     WHERE a.id=? AND a.computer_id=? AND a.owner_user_id=? AND b.integration_id=?
                       AND b.user_grant_id=? AND g.registration_id=? AND COALESCE(r.credential_revision,r.revision)=?
                       AND (app.owner_user_id=a.owner_user_id OR app.owner_team_id=a.team_id)",
                )).bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(current.computer_id)
                    .bind::<IdentitySql,_>(row.id).bind::<IdentitySql,_>(integration)
                    .bind::<IdentitySql,_>($grant).bind::<IdentitySql,_>($reg)
                    .bind::<Text,_>(&runtime.selection_revision).get_result::<GrantOwnerRow>($connection)
                    .await.optional()?.ok_or(StoreError::NotFound)?;
                (row.id,user_id,owner)
            }
        };
        (caller,id,registration!($connection,$dialect,owner,$reg))
    }}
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
    user: EntityId,
    grant: EntityId,
    registration: EntityId,
    scope: AuthenticationScope,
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
        actor: GitHubGrantPrincipal<'_>,
        target: GitHubGrantTarget<'_>,
        now: i64,
        original_expiry: i64,
    ) -> Result<GitHubUserCredentialAdmission, StoreError> {
        let reg = EntityId::from_dto(EntityKind::GitHubApp, target.registration_id)?;
        let id = EntityId::from_dto(EntityKind::GitHubGrant, target.grant_id)?;
        operation!(self, |connection, dialect| {
            let (caller, user_id, registered) =
                admit_git_hub_grant!(self, connection, dialect, actor, target, reg, id, now);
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
                    &user_id,
                    target.grant_id,
                )?));
            }
            let until = now.saturating_add(REFRESH_BUDGET_MS).min(original_expiry);
            let step = GitHubRotation {
                claim: EntityId::generate(now)?.to_dto(EntityKind::GitHubGrant),
                user: caller,
                grant: id,
                registration: reg,
                scope: target.scope.clone(),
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
                grant: record.credential(self, &user_id, target.grant_id)?,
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
        actor: GitHubGrantPrincipal<'a>,
        target: GitHubGrantTarget<'a>,
        step: &'a GitHubRotation,
        now: i64,
    ) -> impl std::future::Future<Output = Result<bool, StoreError>> + Send + 'a {
        async move {
            let reg = EntityId::from_dto(EntityKind::GitHubApp, target.registration_id)?;
            let id = EntityId::from_dto(EntityKind::GitHubGrant, target.grant_id)?;
            operation!(self, |connection, dialect| {
                let (caller, _user_id, registered) =
                    admit_git_hub_grant!(self, connection, dialect, actor, target, reg, id, now);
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

    /// Settle the claimed shared authorization even when its requester disconnected.
    /// The next bearer admission independently checks the current requester.
    #[expect(
        clippy::manual_async_fn,
        reason = "State the Send contract for the detached service task"
    )]
    pub fn finish_github_user_rotation<'a>(
        &'a self,
        step: &'a GitHubRotation,
        update: GitHubRotationUpdate,
        now: i64,
    ) -> impl std::future::Future<Output = Result<bool, StoreError>> + Send + 'a {
        async move {
            let id = step.grant;
            let reg = step.registration;
            let user_id = step.user.to_dto(EntityKind::User);
            operation!(self, |connection, dialect| {
                let owner_lock = match dialect {
                    Dialect::Postgres => "SELECT id FROM users WHERE id=? FOR NO KEY UPDATE",
                    Dialect::Sqlite => "SELECT id FROM users WHERE id=?",
                };
                diesel::sql_query(dialect.query(owner_lock))
                    .bind::<IdentitySql, _>(step.user)
                    .get_result::<GrantOwnerRow>(connection)
                    .await
                    .optional()?
                    .ok_or(StoreError::NotFound)?;
                let owner = admit_scope!(connection, dialect, &step.scope, &user_id, false);
                let registered = registration!(connection, dialect, owner, reg);
                let record = grant!(connection, dialect, step.user, reg, id);
                if registered.revision != step.registration_revision
                    || record.revision != step.grant_revision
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
                            &OwnerContext::User(user_id),
                            &id.to_dto(EntityKind::GitHubGrant),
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
