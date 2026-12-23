//! Transfer one device poll under a fixed deadline and the original registration.

use std::num::NonZeroU64;

use super::*;

const POLL_BUDGET_MS: i64 = 15_000;
const MAX_DEVICE_LIFETIME_MS: i64 = 1_800_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitHubDeviceFailure {
    Expired,
    Access,
    Provider,
    Superseded,
    MissingResult,
    Configuration,
}

impl GitHubDeviceFailure {
    fn name(self) -> &'static str {
        match self {
            Self::Expired => "EXPIRED",
            Self::Access => "ACCESS",
            Self::Provider => "PROVIDER",
            Self::Superseded => "SUPERSEDED",
            Self::MissingResult => "MISSING_RESULT",
            Self::Configuration => "CONFIGURATION",
        }
    }

    fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "EXPIRED" => Ok(Self::Expired),
            "ACCESS" => Ok(Self::Access),
            "PROVIDER" => Ok(Self::Provider),
            "SUPERSEDED" => Ok(Self::Superseded),
            "MISSING_RESULT" => Ok(Self::MissingResult),
            "CONFIGURATION" => Ok(Self::Configuration),
            _ => Err(StoreError::Integrity),
        }
    }
}

#[derive(Debug)]
pub enum GitHubDeviceState {
    Starting,
    Pending {
        challenge: ExternalSecret,
        next_poll_at: i64,
    },
    Polling,
    Succeeded {
        grant_id: String,
    },
    Failed(GitHubDeviceFailure),
    Cancelled,
}

#[derive(Debug)]
pub struct GitHubDeviceSession {
    pub id: String,
    pub expires_at: i64,
    pub state: GitHubDeviceState,
}

#[derive(Debug)]
pub struct NewGitHubDeviceSession<'a> {
    pub scope: &'a AuthenticationScope,
    pub registration_id: &'a str,
    pub request_id: &'a str,
    pub reauthorize_grant_id: Option<&'a str>,
}

#[derive(Debug)]
pub enum GitHubDeviceStartAdmission {
    Observe(GitHubDeviceSession),
    Issue {
        session_id: String,
        client_id: String,
        until: i64,
    },
}

#[derive(Debug)]
pub struct GitHubIssuedDevice {
    pub challenge: ExternalSecret,
    pub expires_at: i64,
    pub interval_ms: i64,
}

#[derive(Debug)]
pub struct VerifiedGitHubUser {
    pub actor_id: NonZeroU64,
    pub login: String,
    pub token_bundle: ExternalSecret,
    pub expires_at: Option<i64>,
}

#[derive(Debug)]
pub enum GitHubDeviceUpdate {
    Pending,
    SlowDown,
    Authorized(VerifiedGitHubUser),
    Failed(GitHubDeviceFailure),
    Cancel,
}

#[derive(Debug)]
pub enum GitHubDeviceAdmission {
    Observe(GitHubDeviceSession),
    Poll {
        session_id: String,
        poll_id: String,
        until: i64,
        client_id: String,
        registration_revision: String,
        challenge: ExternalSecret,
    },
}

#[derive(diesel::QueryableByName)]
struct DeviceRow {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = Text)]
    revision: String,
    #[diesel(sql_type = IdentitySql)]
    registration_id: EntityId,
    #[diesel(sql_type = Text)]
    phase: String,
    #[diesel(sql_type = BigInt)]
    expires_at: i64,
    #[diesel(sql_type = BigInt)]
    next_poll_at: i64,
    #[diesel(sql_type = BigInt)]
    interval_ms: i64,
    #[diesel(sql_type = Nullable<Binary>)]
    device_nonce: Option<Vec<u8>>,
    #[diesel(sql_type = Nullable<Binary>)]
    device_ciphertext: Option<Vec<u8>>,
    #[diesel(sql_type = Nullable<Text>)]
    poll_id: Option<String>,
    #[diesel(sql_type = Nullable<BigInt>)]
    poll_until: Option<i64>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    original_grant_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<Text>)]
    original_grant_revision: Option<String>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    grant_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<Text>)]
    failure: Option<String>,
}

#[derive(diesel::QueryableByName)]
struct GrantVersion {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = Text)]
    revision: String,
    #[diesel(sql_type = Text)]
    github_actor_id: String,
}

const DEVICE_COLUMNS: &str = "SELECT id,registration_id,registration_revision AS revision,phase,expires_at,next_poll_at,interval_ms,device_nonce,device_ciphertext,poll_id,poll_until,original_grant_id,original_grant_revision,grant_id,failure FROM github_device_sessions";

impl DeviceRow {
    fn challenge(&self, store: &Store, owner: &str) -> Result<ExternalSecret, StoreError> {
        let envelope = ExternalSecretEnvelope::from_parts(
            self.device_nonce
                .as_ref()
                .ok_or(StoreError::Integrity)?
                .as_slice()
                .try_into()
                .map_err(|_| StoreError::Integrity)?,
            self.device_ciphertext
                .clone()
                .ok_or(StoreError::Integrity)?,
        )?;
        let id = self.id.to_dto(EntityKind::GitHubDevice);
        Ok(store.cipher.recover_external(
            &context(
                &OwnerContext::User(owner.to_owned()),
                &id,
                ExternalSecretKind::GitHubDevice,
            )?,
            &envelope,
        )?)
    }

    fn view(&self, store: &Store, owner: &str) -> Result<GitHubDeviceSession, StoreError> {
        let state = match self.phase.as_str() {
            "ISSUING" => GitHubDeviceState::Starting,
            "PENDING" => GitHubDeviceState::Pending {
                challenge: self.challenge(store, owner)?,
                next_poll_at: self.next_poll_at,
            },
            "POLLING" => GitHubDeviceState::Polling,
            "SUCCEEDED" => GitHubDeviceState::Succeeded {
                grant_id: self
                    .grant_id
                    .ok_or(StoreError::Integrity)?
                    .to_dto(EntityKind::GitHubGrant),
            },
            "FAILED" => GitHubDeviceState::Failed(GitHubDeviceFailure::parse(
                self.failure.as_deref().ok_or(StoreError::Integrity)?,
            )?),
            "CANCELLED" => GitHubDeviceState::Cancelled,
            _ => return Err(StoreError::Integrity),
        };
        Ok(GitHubDeviceSession {
            id: self.id.to_dto(EntityKind::GitHubDevice),
            expires_at: self.expires_at,
            state,
        })
    }

    fn active_failure(&self, registration_revision: &str, now: i64) -> Option<GitHubDeviceFailure> {
        if !matches!(self.phase.as_str(), "ISSUING" | "PENDING" | "POLLING") {
            None
        } else if self.revision != registration_revision {
            Some(GitHubDeviceFailure::Superseded)
        } else if now >= self.expires_at {
            Some(if self.phase == "ISSUING" {
                GitHubDeviceFailure::MissingResult
            } else {
                GitHubDeviceFailure::Expired
            })
        } else if self.poll_until.is_some_and(|until| now >= until) {
            Some(GitHubDeviceFailure::MissingResult)
        } else {
            None
        }
    }
}

macro_rules! device_by_id {
    ($connection:expr,$dialect:expr,$user:expr,$reg:expr,$id:expr) => {{
        let sql = format!("{DEVICE_COLUMNS} WHERE user_id=? AND registration_id=? AND id=?");
        diesel::sql_query($dialect.query(&sql))
            .bind::<IdentitySql, _>($user)
            .bind::<IdentitySql, _>($reg)
            .bind::<IdentitySql, _>($id)
            .get_result::<DeviceRow>($connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?
    }};
}

macro_rules! settle_device {
    ($connection:expr,$dialect:expr,$row:expr,$phase:expr,$failure:expr,$grant:expr) => {{
        diesel::sql_query($dialect.query(
            "UPDATE github_device_sessions SET phase=?,failure=?,grant_id=?,poll_id=NULL,poll_until=NULL,
             device_nonce=NULL,device_ciphertext=NULL WHERE id=? AND phase IN ('ISSUING','PENDING','POLLING')"
        )).bind::<Text, _>($phase)
            .bind::<Nullable<Text>, _>($failure)
            .bind::<Nullable<IdentitySql>, _>($grant)
            .bind::<IdentitySql, _>($row.id).execute($connection).await?;
    }};
}

impl Store {
    pub async fn admit_github_device_start<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        input: NewGitHubDeviceSession<'_>,
        now: i64,
    ) -> Result<GitHubDeviceStartAdmission, StoreError> {
        let actor = actor.into();
        request_id(input.request_id)?;
        let registration = EntityId::from_dto(EntityKind::GitHubApp, input.registration_id)?;
        let old = input
            .reauthorize_grant_id
            .map(|id| EntityId::from_dto(EntityKind::GitHubGrant, id))
            .transpose()?;
        operation!(self, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let owner = admit_scope!(connection, dialect, input.scope, &user, false);
            let caller = EntityId::from_dto(EntityKind::User, &user)?;
            let app = registration!(connection, dialect, owner, registration);
            let sql = format!("{DEVICE_COLUMNS} WHERE user_id=? AND request_id=?");
            if let Some(existing) = diesel::sql_query(dialect.query(&sql))
                .bind::<IdentitySql, _>(caller)
                .bind::<Text, _>(input.request_id)
                .get_result::<DeviceRow>(connection)
                .await
                .optional()?
            {
                if existing.registration_id != registration || existing.original_grant_id != old {
                    return Err(StoreError::Conflict);
                }
                if let Some(failure) = existing.active_failure(&app.revision, now) {
                    settle_device!(
                        connection,
                        dialect,
                        existing,
                        "FAILED",
                        Some(failure.name()),
                        None::<EntityId>
                    );
                    return Ok(GitHubDeviceStartAdmission::Observe(
                        device_by_id!(connection, dialect, caller, registration, existing.id)
                            .view(self, &user)?,
                    ));
                }
                return Ok(GitHubDeviceStartAdmission::Observe(
                    existing.view(self, &user)?,
                ));
            }
            let previous = if let Some(grant) = old {
                Some(diesel::sql_query(dialect.query(
                    "SELECT id,revision,github_actor_id FROM github_app_user_grants WHERE id=? AND user_id=? AND registration_id=?"
                )).bind::<IdentitySql,_>(grant).bind::<IdentitySql,_>(caller).bind::<IdentitySql,_>(registration)
                    .get_result::<GrantVersion>(connection).await.optional()?.ok_or(StoreError::NotFound)?)
            } else {
                None
            };
            let id = EntityId::generate(now)?;
            let until = now.saturating_add(POLL_BUDGET_MS);
            diesel::sql_query(dialect.query(
                "INSERT INTO github_device_sessions
                 (id,user_id,request_id,registration_id,registration_revision,original_grant_id,original_grant_revision,phase,expires_at,next_poll_at,interval_ms)
                 VALUES (?,?,?,?,?,?,?,'ISSUING',?,?,1000)",
            )).bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(caller)
                .bind::<Text,_>(input.request_id).bind::<IdentitySql,_>(registration).bind::<Text,_>(&app.revision)
                .bind::<Nullable<IdentitySql>,_>(previous.as_ref().map(|row|row.id))
                .bind::<Nullable<Text>,_>(previous.as_ref().map(|row|row.revision.as_str()))
                .bind::<BigInt,_>(until).bind::<BigInt,_>(until).execute(connection).await?;
            Ok(GitHubDeviceStartAdmission::Issue {
                session_id: id.to_dto(EntityKind::GitHubDevice),
                client_id: app.client_id,
                until,
            })
        })
    }

    pub fn finish_github_device_start<'a>(
        &'a self,
        actor: impl Into<crate::OwnerAdmission<'a>> + Send,
        target: GitHubDeviceTarget<'a>,
        result: Result<GitHubIssuedDevice, GitHubDeviceFailure>,
        now: i64,
    ) -> impl std::future::Future<Output = Result<GitHubDeviceSession, StoreError>> + Send + 'a
    {
        let actor = actor.into();
        async move {
            let registration = EntityId::from_dto(EntityKind::GitHubApp, target.registration_id)?;
            let id = EntityId::from_dto(EntityKind::GitHubDevice, target.session_id)?;
            operation!(self, |connection, dialect| {
                let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
                let owner = admit_scope!(connection, dialect, target.scope, &user, false);
                let caller = EntityId::from_dto(EntityKind::User, &user)?;
                let app = registration!(connection, dialect, owner, registration);
                let row = device_by_id!(connection, dialect, caller, registration, id);
                if row.phase != "ISSUING" {
                    return row.view(self, &user);
                }
                let now = now.max(crate::directory::database_now!(connection, dialect));
                let failure = row
                    .active_failure(&app.revision, now)
                    .or_else(|| match &result {
                        Err(cause) => Some(*cause),
                        Ok(challenge)
                            if !(1_000..MAX_DEVICE_LIFETIME_MS)
                                .contains(&challenge.interval_ms)
                                || challenge.expires_at <= now
                                || challenge.expires_at.saturating_sub(now)
                                    > MAX_DEVICE_LIFETIME_MS =>
                        {
                            Some(GitHubDeviceFailure::Provider)
                        }
                        Ok(_) => None,
                    });
                if let Some(cause) = failure {
                    settle_device!(
                        connection,
                        dialect,
                        row,
                        "FAILED",
                        Some(cause.name()),
                        None::<EntityId>
                    );
                } else if let Ok(challenge) = &result {
                    let envelope = self.cipher.protect_external(
                        &context(
                            &OwnerContext::User(user.clone()),
                            target.session_id,
                            ExternalSecretKind::GitHubDevice,
                        )?,
                        &challenge.challenge,
                    )?;
                    let next = now
                        .saturating_add(challenge.interval_ms)
                        .min(challenge.expires_at);
                    diesel::sql_query(dialect.query(
                        "UPDATE github_device_sessions SET phase='PENDING',expires_at=?,next_poll_at=?,interval_ms=?,
                           device_nonce=?,device_ciphertext=? WHERE id=? AND phase='ISSUING'",
                    )).bind::<BigInt,_>(challenge.expires_at).bind::<BigInt,_>(next).bind::<BigInt,_>(challenge.interval_ms)
                        .bind::<Binary,_>(envelope.nonce().as_slice()).bind::<Binary,_>(envelope.ciphertext())
                        .bind::<IdentitySql,_>(id).execute(connection).await?;
                }
                device_by_id!(connection, dialect, caller, registration, id).view(self, &user)
            })
        }
    }

    pub fn github_device_transport_current<'a>(
        &'a self,
        actor: impl Into<crate::OwnerAdmission<'a>> + Send,
        target: GitHubDeviceTarget<'a>,
        now: i64,
    ) -> impl std::future::Future<Output = Result<bool, StoreError>> + Send + 'a {
        let actor = actor.into();
        async move {
            let registration = EntityId::from_dto(EntityKind::GitHubApp, target.registration_id)?;
            let id = EntityId::from_dto(EntityKind::GitHubDevice, target.session_id)?;
            operation!(self, |connection, dialect| {
                let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
                let owner = admit_scope!(connection, dialect, target.scope, &user, false);
                let app = registration!(connection, dialect, owner, registration);
                let caller = EntityId::from_dto(EntityKind::User, &user)?;
                let row = device_by_id!(connection, dialect, caller, registration, id);
                let owns_step = match target.poll_id {
                    None => row.phase == "ISSUING",
                    Some(step) => row.phase == "POLLING" && row.poll_id.as_deref() == Some(step),
                };
                let now = now.max(crate::directory::database_now!(connection, dialect));
                Ok(owns_step && row.active_failure(&app.revision, now).is_none())
            })
        }
    }

    pub async fn github_device_status<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        scope: &AuthenticationScope,
        registration_id: &str,
        session_id: &str,
        now: i64,
    ) -> Result<GitHubDeviceSession, StoreError> {
        let actor = actor.into();
        let reg = EntityId::from_dto(EntityKind::GitHubApp, registration_id)?;
        let id = EntityId::from_dto(EntityKind::GitHubDevice, session_id)?;
        operation!(self, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let owner_id = EntityId::from_dto(EntityKind::User, &user)?;
            let owner = admit_scope!(connection, dialect, scope, &user, false);
            let query = format!(
                "SELECT revision,withdrawal_request_id,withdrawal_prior_revision FROM github_app_registrations WHERE id=? AND {OWNER_WHERE}"
            );
            let registered = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(reg)
                .bind::<Nullable<IdentitySql>, _>(owner.user)
                .bind::<Nullable<IdentitySql>, _>(owner.team)
                .get_result::<WithdrawalRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let row = device_by_id!(connection, dialect, owner_id, reg, id);
            if registered.withdrawal_request_id.is_some() {
                return row.view(self, &user);
            }
            let now = now.max(crate::directory::database_now!(connection, dialect));
            if let Some(failure) = row.active_failure(&registered.revision, now) {
                settle_device!(
                    connection,
                    dialect,
                    row,
                    "FAILED",
                    Some(failure.name()),
                    None::<EntityId>
                );
                return device_by_id!(connection, dialect, owner_id, reg, id).view(self, &user);
            }
            row.view(self, &user)
        })
    }

    pub async fn admit_github_device_poll<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        scope: &AuthenticationScope,
        registration_id: &str,
        session_id: &str,
        now: i64,
    ) -> Result<GitHubDeviceAdmission, StoreError> {
        let actor = actor.into();
        let reg = EntityId::from_dto(EntityKind::GitHubApp, registration_id)?;
        let id = EntityId::from_dto(EntityKind::GitHubDevice, session_id)?;
        operation!(self, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let owner_id = EntityId::from_dto(EntityKind::User, &user)?;
            let owner = admit_scope!(connection, dialect, scope, &user, false);
            let query = format!(
                "SELECT revision,withdrawal_request_id,withdrawal_prior_revision FROM github_app_registrations WHERE id=? AND {OWNER_WHERE}"
            );
            let registered = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(reg)
                .bind::<Nullable<IdentitySql>, _>(owner.user)
                .bind::<Nullable<IdentitySql>, _>(owner.team)
                .get_result::<WithdrawalRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let row = device_by_id!(connection, dialect, owner_id, reg, id);
            if registered.withdrawal_request_id.is_some() {
                return Ok(GitHubDeviceAdmission::Observe(row.view(self, &user)?));
            }
            let reg_row = registration!(connection, dialect, owner, reg);
            if let Some(failure) = row.active_failure(&reg_row.revision, now) {
                settle_device!(
                    connection,
                    dialect,
                    row,
                    "FAILED",
                    Some(failure.name()),
                    None::<EntityId>
                );
                return Ok(GitHubDeviceAdmission::Observe(
                    device_by_id!(connection, dialect, owner_id, reg, id).view(self, &user)?,
                ));
            }
            if row.phase != "PENDING" || now < row.next_poll_at {
                return Ok(GitHubDeviceAdmission::Observe(row.view(self, &user)?));
            }
            let challenge = row.challenge(self, &user)?;
            let poll_id = EntityId::generate(now)?.to_dto(EntityKind::GitHubDevice);
            let until = now.saturating_add(POLL_BUDGET_MS).min(row.expires_at);
            let affected = diesel::sql_query(dialect.query(
                "UPDATE github_device_sessions SET phase='POLLING',poll_id=?,poll_until=? WHERE id=? AND phase='PENDING'"
            )).bind::<Text,_>(&poll_id).bind::<BigInt,_>(until).bind::<IdentitySql,_>(id)
                .execute(connection).await?;
            if affected != 1 {
                return Err(StoreError::Conflict);
            }
            Ok(GitHubDeviceAdmission::Poll {
                session_id: session_id.to_owned(),
                poll_id,
                until,
                client_id: reg_row.client_id,
                registration_revision: reg_row.revision,
                challenge,
            })
        })
    }

    pub async fn finish_github_device<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        attempt: GitHubDeviceTarget<'_>,
        update: GitHubDeviceUpdate,
        now: i64,
    ) -> Result<GitHubDeviceSession, StoreError> {
        let actor = actor.into();
        let reg = EntityId::from_dto(EntityKind::GitHubApp, attempt.registration_id)?;
        let id = EntityId::from_dto(EntityKind::GitHubDevice, attempt.session_id)?;
        operation!(self, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let owner_id = EntityId::from_dto(EntityKind::User, &user)?;
            let owner = admit_scope!(connection, dialect, attempt.scope, &user, false);
            let app = registration!(connection, dialect, owner, reg);
            let row = device_by_id!(connection, dialect, owner_id, reg, id);
            let now = now.max(crate::directory::database_now!(connection, dialect));
            if let Some(failure) = row.active_failure(&app.revision, now) {
                settle_device!(
                    connection,
                    dialect,
                    row,
                    "FAILED",
                    Some(failure.name()),
                    None::<EntityId>
                );
            } else if !matches!(row.phase.as_str(), "ISSUING" | "PENDING" | "POLLING") {
                return row.view(self, &user);
            } else if matches!(update, GitHubDeviceUpdate::Cancel) {
                settle_device!(
                    connection,
                    dialect,
                    row,
                    "CANCELLED",
                    None::<&str>,
                    None::<EntityId>
                );
            } else {
                if row.phase != "POLLING"
                    || attempt.poll_id.is_none()
                    || row.poll_id.as_deref() != attempt.poll_id
                {
                    return Err(StoreError::Conflict);
                }
                match &update {
                    GitHubDeviceUpdate::Pending | GitHubDeviceUpdate::SlowDown => {
                        let pause = if matches!(update, GitHubDeviceUpdate::SlowDown) {
                            5_000
                        } else {
                            0
                        };
                        let interval = row
                            .interval_ms
                            .saturating_add(pause)
                            .min(MAX_DEVICE_LIFETIME_MS);
                        let next = now.saturating_add(interval).min(row.expires_at);
                        diesel::sql_query(dialect.query(
                            "UPDATE github_device_sessions SET phase='PENDING',poll_id=NULL,poll_until=NULL,interval_ms=?,next_poll_at=? WHERE id=?"
                        )).bind::<BigInt,_>(interval).bind::<BigInt,_>(next).bind::<IdentitySql,_>(id)
                            .execute(connection).await?;
                    }
                    GitHubDeviceUpdate::Failed(reason) => {
                        settle_device!(
                            connection,
                            dialect,
                            row,
                            "FAILED",
                            Some(reason.name()),
                            None::<EntityId>
                        );
                    }
                    GitHubDeviceUpdate::Authorized(verified) => {
                        let old = diesel::sql_query(dialect.query(
                            "SELECT id,revision,github_actor_id FROM github_app_user_grants WHERE user_id=? AND registration_id=? AND github_actor_id=?"
                        )).bind::<IdentitySql,_>(owner_id).bind::<IdentitySql,_>(reg).bind::<Text,_>(verified.actor_id.to_string())
                          .get_result::<GrantVersion>(connection).await.optional()?;
                        let valid = match (row.original_grant_id, old.as_ref()) {
                            (None, None) => true,
                            (Some(expected), Some(current)) => {
                                expected == current.id
                                    && row.original_grant_revision.as_deref()
                                        == Some(current.revision.as_str())
                                    && current.github_actor_id == verified.actor_id.to_string()
                            }
                            _ => false,
                        };
                        if !valid
                            || verified.login.trim().is_empty()
                            || verified.login.len() > 128
                            || verified.expires_at.is_some_and(|expiry| expiry <= now)
                        {
                            settle_device!(
                                connection,
                                dialect,
                                row,
                                "FAILED",
                                Some(GitHubDeviceFailure::Access.name()),
                                None::<EntityId>
                            );
                        } else {
                            let grant = match old {
                                Some(old) => old.id,
                                None => EntityId::generate(now)?,
                            };
                            let pub_id = grant.to_dto(EntityKind::GitHubGrant);
                            let revision = EntityId::generate(now)?.to_dto(EntityKind::GitHubGrant);
                            let encrypted = self.cipher.protect_external(
                                &context(
                                    &OwnerContext::User(user.clone()),
                                    &pub_id,
                                    ExternalSecretKind::GitHubAppUserGrant,
                                )?,
                                &verified.token_bundle,
                            )?;
                            diesel::sql_query(dialect.query(
                                "INSERT INTO github_app_user_grants (id,user_id,registration_id,github_actor_id,login,revision,token_nonce,token_ciphertext,expires_at)
                                 VALUES (?,?,?,?,?,?,?,?,?) ON CONFLICT (id) DO UPDATE SET login=excluded.login,revision=excluded.revision,
                                   token_nonce=excluded.token_nonce,token_ciphertext=excluded.token_ciphertext,expires_at=excluded.expires_at,
                                   refresh_until=NULL,refresh_claim=NULL,refresh_dispatched=FALSE,refresh_failed=FALSE"
                            )).bind::<IdentitySql,_>(grant).bind::<IdentitySql,_>(owner_id).bind::<IdentitySql,_>(reg)
                              .bind::<Text,_>(verified.actor_id.to_string()).bind::<Text,_>(&verified.login).bind::<Text,_>(revision)
                              .bind::<Binary,_>(encrypted.nonce().as_slice()).bind::<Binary,_>(encrypted.ciphertext())
                              .bind::<Nullable<BigInt>,_>(verified.expires_at).execute(connection).await?;
                            settle_device!(
                                connection,
                                dialect,
                                row,
                                "SUCCEEDED",
                                None::<&str>,
                                Some(grant)
                            );
                        }
                    }
                    GitHubDeviceUpdate::Cancel => return Err(StoreError::InvalidTransition),
                }
            }
            device_by_id!(connection, dialect, owner_id, reg, id).view(self, &user)
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GitHubDeviceTarget<'a> {
    pub scope: &'a AuthenticationScope,
    pub registration_id: &'a str,
    pub session_id: &'a str,
    pub poll_id: Option<&'a str>,
}
