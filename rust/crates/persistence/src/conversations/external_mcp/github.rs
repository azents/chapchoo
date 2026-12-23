//! Read the credential class and current account authority after the Connector
//! or preparation caller has established its execution scope.
use std::num::NonZeroU64;

use chapchoo_crypto::{
    ExternalSecret, ExternalSecretContext, ExternalSecretEnvelope, ExternalSecretKind,
    ExternalSecretOwner,
};
use chapchoo_domain::GitHubScope;
use diesel::sql_types::Bool;

use super::*;

#[derive(Debug)]
pub struct SavedGitHubConnection {
    pub revision: String,
    pub credential_revision: String,
    pub computer_authentication: bool,
    pub identity: GitHubConnectionIdentity,
}

#[derive(Debug)]
pub enum GitHubConnectionIdentity {
    Pat {
        token: ExternalSecret,
        actor_id: NonZeroU64,
        login: String,
    },
    User {
        registration_id: String,
        registration_scope: crate::AuthenticationScope,
        registration_revision: String,
        client_id: String,
        client_secret: ExternalSecret,
        grant_id: String,
        grant_revision: String,
        bundle: ExternalSecret,
        expires_at: Option<i64>,
        actor_id: NonZeroU64,
        login: String,
        installation: NonZeroU64,
        scope: GitHubScope,
    },
    Bot {
        app_id: NonZeroU64,
        key: ExternalSecret,
        actor_id: NonZeroU64,
        login: String,
        installation: NonZeroU64,
        scope: GitHubScope,
    },
}

#[derive(QueryableByName)]
pub(in crate::conversations) struct PatBindingRow {
    #[diesel(sql_type = IdentitySql)]
    owner_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    grant_id: EntityId,
    #[diesel(sql_type = Text)]
    revision: String,
    #[diesel(sql_type = Text)]
    credential_revision: String,
    #[diesel(sql_type = Text)]
    actor_id: String,
    #[diesel(sql_type = Text)]
    login: String,
    #[diesel(sql_type = Bool)]
    computer_authentication: bool,
    #[diesel(sql_type = Binary)]
    token_nonce: Vec<u8>,
    #[diesel(sql_type = Binary)]
    token_ciphertext: Vec<u8>,
}

#[derive(QueryableByName)]
pub(in crate::conversations) struct BotBindingRow {
    #[diesel(sql_type = Text)]
    revision: String,
    #[diesel(sql_type = Text)]
    credential_revision: String,
    #[diesel(sql_type = Text)]
    app_id: String,
    #[diesel(sql_type = Text)]
    installation_id: String,
    #[diesel(sql_type = Text)]
    scope: String,
    #[diesel(sql_type = Text)]
    actor_id: String,
    #[diesel(sql_type = Text)]
    login: String,
    #[diesel(sql_type = Bool)]
    computer_authentication: bool,
    #[diesel(sql_type = Binary)]
    private_key_nonce: Vec<u8>,
    #[diesel(sql_type = Binary)]
    private_key_ciphertext: Vec<u8>,
}

#[derive(QueryableByName)]
pub(in crate::conversations) struct UserBindingRow {
    #[diesel(sql_type = Text)]
    revision: String,
    #[diesel(sql_type = Text)]
    credential_revision: String,
    #[diesel(sql_type = Bool)]
    computer_authentication: bool,
    #[diesel(sql_type = Text)]
    installation_id: String,
    #[diesel(sql_type = Text)]
    scope: String,
    #[diesel(sql_type = IdentitySql)]
    user_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    grant_id: EntityId,
    #[diesel(sql_type = Text)]
    grant_revision: String,
    #[diesel(sql_type = Text)]
    actor_id: String,
    #[diesel(sql_type = Text)]
    login: String,
    #[diesel(sql_type = Binary)]
    token_nonce: Vec<u8>,
    #[diesel(sql_type = Binary)]
    token_ciphertext: Vec<u8>,
    #[diesel(sql_type = Nullable<BigInt>)]
    expires_at: Option<i64>,
    #[diesel(sql_type = IdentitySql)]
    registration_id: EntityId,
    #[diesel(sql_type = Text)]
    registration_revision: String,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    owner_team_id: Option<EntityId>,
    #[diesel(sql_type = Text)]
    client_id: String,
    #[diesel(sql_type = Binary)]
    client_secret_nonce: Vec<u8>,
    #[diesel(sql_type = Binary)]
    client_secret_ciphertext: Vec<u8>,
}

pub(in crate::conversations) const PAT: &str =
    "SELECT b.owner_id,b.grant_id,r.revision,COALESCE(r.credential_revision,r.revision) AS credential_revision,g.actor_id,g.login,b.computer_authentication,g.token_nonce,g.token_ciphertext
     FROM agent_github_bindings b
     JOIN agents a ON a.id=b.agent_id AND a.owner_user_id=b.owner_id
     JOIN memberships m ON m.user_id=a.owner_user_id AND m.team_id=a.team_id
     JOIN github_user_grants g ON g.id=b.grant_id AND g.owner_id=b.owner_id
     JOIN agent_github_revisions r ON r.agent_id=b.agent_id
     WHERE b.agent_id=? AND b.integration_id=?";

pub(in crate::conversations) const BOT: &str =
    "SELECT r.revision,COALESCE(r.credential_revision,r.revision) AS credential_revision,b.app_id,b.installation_id,b.scope,b.actor_id,b.login,b.computer_authentication,b.private_key_nonce,b.private_key_ciphertext
     FROM agent_github_app_bindings b
     JOIN agents a ON a.id=b.agent_id
     JOIN memberships m ON m.user_id=a.owner_user_id AND m.team_id=a.team_id
     JOIN agent_github_revisions r ON r.agent_id=b.agent_id
     WHERE b.agent_id=? AND b.integration_id=? AND b.app_id IS NOT NULL";

pub(in crate::conversations) const USER: &str =
    "SELECT r.revision,COALESCE(r.credential_revision,r.revision) AS credential_revision,b.computer_authentication,b.installation_id,b.scope,g.user_id,g.id AS grant_id,
        g.revision AS grant_revision,g.github_actor_id AS actor_id,g.login,g.token_nonce,g.token_ciphertext,g.expires_at,
        app.id AS registration_id,app.revision AS registration_revision,app.owner_team_id,app.client_id,
        app.client_secret_nonce,app.client_secret_ciphertext
     FROM agent_github_app_bindings b
     JOIN agents a ON a.id=b.agent_id
     JOIN memberships m ON m.user_id=a.owner_user_id AND m.team_id=a.team_id
     JOIN agent_github_revisions r ON r.agent_id=b.agent_id
     JOIN github_app_user_grants g ON g.id=b.user_grant_id AND g.user_id=a.owner_user_id
     JOIN github_app_registrations app ON app.id=g.registration_id AND app.withdrawn_at IS NULL
     WHERE b.agent_id=? AND b.integration_id=? AND NOT g.refresh_failed
        AND (app.owner_user_id=g.user_id OR app.owner_team_id=a.team_id)";

pub(in crate::conversations) enum GitHubBindingRow {
    Pat(PatBindingRow),
    User(UserBindingRow),
    Bot(BotBindingRow),
}

macro_rules! github_binding {
    ($connection:expr,$dialect:expr,$agent:expr,$integration:expr) => {{
        $crate::conversations::external_mcp::github::github_binding!(
            $connection,
            $dialect,
            $agent,
            $integration,
            false
        )
    }};
    ($connection:expr,$dialect:expr,$agent:expr,$integration:expr,$lock_grant:expr) => {{
        if let Some(row) =
            diesel::sql_query($dialect.query($crate::conversations::external_mcp::github::PAT))
                .bind::<IdentitySql, _>($agent)
                .bind::<IdentitySql, _>($integration)
                .get_result::<$crate::conversations::external_mcp::github::PatBindingRow>(
                    $connection,
                )
                .await
                .optional()?
        {
            Some($crate::conversations::external_mcp::github::GitHubBindingRow::Pat(row))
        } else if let Some(row) =
            diesel::sql_query($dialect.query($crate::conversations::external_mcp::github::BOT))
                .bind::<IdentitySql, _>($agent)
                .bind::<IdentitySql, _>($integration)
                .get_result::<$crate::conversations::external_mcp::github::BotBindingRow>(
                    $connection,
                )
                .await
                .optional()?
        {
            Some($crate::conversations::external_mcp::github::GitHubBindingRow::Bot(row))
        } else {
            let user = $crate::conversations::external_mcp::github::USER;
            let sql = if $lock_grant && matches!($dialect, Dialect::Postgres) {
                $dialect.query(&format!("{user} FOR SHARE OF g, app"))
            } else {
                $dialect.query(user)
            };
            diesel::sql_query(sql)
                .bind::<IdentitySql, _>($agent)
                .bind::<IdentitySql, _>($integration)
                .get_result::<$crate::conversations::external_mcp::github::UserBindingRow>(
                    $connection,
                )
                .await
                .optional()?
                .map($crate::conversations::external_mcp::github::GitHubBindingRow::User)
        }
    }};
}
pub(in crate::conversations) use github_binding;

impl GitHubBindingRow {
    pub(super) fn revision(&self) -> &str {
        match self {
            Self::Pat(row) => &row.revision,
            Self::Bot(row) => &row.revision,
            Self::User(row) => &row.revision,
        }
    }

    pub(super) fn grant_revision(&self) -> Option<&str> {
        match self {
            Self::User(row) => Some(&row.grant_revision),
            Self::Pat(_) | Self::Bot(_) => None,
        }
    }

    pub(super) fn computer_authentication(&self) -> bool {
        match self {
            Self::User(row) => row.computer_authentication,
            Self::Pat(row) => row.computer_authentication,
            Self::Bot(row) => row.computer_authentication,
        }
    }

    pub(in crate::conversations) fn settings_key(
        &self,
        store: &Store,
        agent: &str,
        id: &str,
    ) -> Result<SecretDigest, StoreError> {
        let (kind, revision, app_revision) = match self {
            Self::Pat(row) => ("PAT", &row.credential_revision, ""),
            Self::Bot(row) => ("BOT", &row.credential_revision, ""),
            Self::User(row) => (
                "USER",
                &row.credential_revision,
                row.registration_revision.as_str(),
            ),
        };
        Ok(store.cipher.external_request_fingerprint(
            &ExternalSecretContext::new(
                ExternalSecretOwner::Agent(agent),
                id,
                ExternalSecretKind::McpBearer,
            )?,
            "GITHUB_RUNTIME_SETTINGS",
            &[
                kind.as_bytes(),
                revision.as_bytes(),
                app_revision.as_bytes(),
            ],
        )?)
    }

    pub(in crate::conversations) fn open(
        self,
        store: &Store,
        agent: &str,
        integration: &str,
    ) -> Result<SavedGitHubConnection, StoreError> {
        let recover = |owner, id, kind, nonce: Vec<u8>, ciphertext| {
            Ok::<_, StoreError>(store.cipher.recover_external(
                &ExternalSecretContext::new(owner, id, kind)?,
                &ExternalSecretEnvelope::from_parts(
                    nonce.try_into().map_err(|_| StoreError::Integrity)?,
                    ciphertext,
                )?,
            )?)
        };
        match self {
            Self::Pat(row) => {
                let owner = row.owner_id.to_dto(EntityKind::User);
                let grant = row.grant_id.to_dto(EntityKind::GitHubGrant);
                Ok(SavedGitHubConnection {
                    revision: row.revision,
                    credential_revision: row.credential_revision,
                    computer_authentication: row.computer_authentication,
                    identity: GitHubConnectionIdentity::Pat {
                        actor_id: row.actor_id.parse().map_err(|_| StoreError::Integrity)?,
                        login: row.login,
                        token: recover(
                            ExternalSecretOwner::User(&owner),
                            &grant,
                            ExternalSecretKind::GitHubPat,
                            row.token_nonce,
                            row.token_ciphertext,
                        )?,
                    },
                })
            }
            Self::Bot(row) => Ok(SavedGitHubConnection {
                revision: row.revision,
                credential_revision: row.credential_revision,
                computer_authentication: row.computer_authentication,
                identity: GitHubConnectionIdentity::Bot {
                    app_id: row.app_id.parse().map_err(|_| StoreError::Integrity)?,
                    key: recover(
                        ExternalSecretOwner::Agent(agent),
                        integration,
                        ExternalSecretKind::GitHubBotKey,
                        row.private_key_nonce,
                        row.private_key_ciphertext,
                    )?,
                    actor_id: row.actor_id.parse().map_err(|_| StoreError::Integrity)?,
                    login: row.login,
                    installation: row
                        .installation_id
                        .parse()
                        .map_err(|_| StoreError::Integrity)?,
                    scope: serde_json::from_str(&row.scope).map_err(|_| StoreError::Integrity)?,
                },
            }),
            Self::User(row) => {
                let owner = row.user_id.to_dto(EntityKind::User);
                let owner_team = row.owner_team_id.map(|id| id.to_dto(EntityKind::Team));
                let app_owner = owner_team
                    .as_deref()
                    .map_or(ExternalSecretOwner::User(&owner), ExternalSecretOwner::Team);
                let registration_id = row.registration_id.to_dto(EntityKind::GitHubApp);
                let grant_id = row.grant_id.to_dto(EntityKind::GitHubGrant);
                let client_secret = recover(
                    app_owner,
                    &registration_id,
                    ExternalSecretKind::GitHubAppRegistration,
                    row.client_secret_nonce,
                    row.client_secret_ciphertext,
                )?;
                let bundle = recover(
                    ExternalSecretOwner::User(&owner),
                    &grant_id,
                    ExternalSecretKind::GitHubAppUserGrant,
                    row.token_nonce,
                    row.token_ciphertext,
                )?;
                Ok(SavedGitHubConnection {
                    revision: row.revision,
                    credential_revision: row.credential_revision,
                    computer_authentication: row.computer_authentication,
                    identity: GitHubConnectionIdentity::User {
                        registration_id,
                        registration_scope: owner_team
                            .map_or(crate::AuthenticationScope::Personal, |team_id| {
                                crate::AuthenticationScope::Team { team_id }
                            }),
                        registration_revision: row.registration_revision,
                        client_id: row.client_id,
                        client_secret,
                        grant_id,
                        grant_revision: row.grant_revision,
                        bundle,
                        expires_at: row.expires_at,
                        actor_id: row.actor_id.parse().map_err(|_| StoreError::Integrity)?,
                        login: row.login,
                        installation: row
                            .installation_id
                            .parse()
                            .map_err(|_| StoreError::Integrity)?,
                        scope: serde_json::from_str(&row.scope)
                            .map_err(|_| StoreError::Integrity)?,
                    },
                })
            }
        }
    }
}
