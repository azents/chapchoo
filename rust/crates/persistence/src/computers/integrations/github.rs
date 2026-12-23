//! Owner-authorized GitHub PAT grants and Agent selections.

use std::num::NonZeroU64;

use chapchoo_crypto::ExternalSecret;
use diesel::sql_types::Bool;

use super::*;
mod managed;
pub use managed::{
    AgentGitHubApp, AgentGitHubAppSelection, GitHubAppSelection, GitHubAppSource,
    GitHubAppSourceView, GitHubAppUserRevisions, VerifiedGitHubAppSelection,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubPatGrant {
    pub id: String,
    pub actor_id: NonZeroU64,
    pub login: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubPatPage {
    pub items: Vec<GitHubPatGrant>,
    pub next_after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentGitHubPat {
    pub integration_id: String,
    pub grant: GitHubPatGrant,
    pub computer_authentication: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentGitHubPatSelection {
    pub revision: Option<String>,
    pub binding: Option<AgentGitHubPat>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitHubPatChange<'a> {
    Select {
        grant_id: &'a str,
        computer_authentication: bool,
    },
    Disconnect,
    SetComputerAuthentication(bool),
}

#[derive(Debug)]
pub enum GitHubPatRegistration {
    Saved(GitHubPatGrant),
    Verify { owner_id: String },
}

#[derive(Debug)]
pub enum GitHubPatSelectionPreparation {
    Accepted(AgentIntegrationReceipt),
    Verify {
        expected_actor: NonZeroU64,
        secret: ExternalSecret,
    },
}

#[derive(diesel::QueryableByName)]
struct GrantCredentialRow {
    #[diesel(sql_type = IdentitySql)]
    owner_id: EntityId,
    #[diesel(sql_type = Text)]
    actor_id: String,
    #[diesel(sql_type = Binary)]
    token_nonce: Vec<u8>,
    #[diesel(sql_type = Binary)]
    token_ciphertext: Vec<u8>,
}

#[derive(diesel::QueryableByName)]
struct GrantRow {
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = Text)]
    actor_id: String,
    #[diesel(sql_type = Text)]
    login: String,
    #[diesel(sql_type = Binary)]
    fingerprint: Vec<u8>,
}

impl GrantRow {
    fn view(self) -> Result<GitHubPatGrant, StoreError> {
        Ok(GitHubPatGrant {
            id: self.id.to_dto(EntityKind::GitHubGrant),
            actor_id: self.actor_id.parse().map_err(|_| StoreError::Integrity)?,
            login: self.login,
        })
    }

    fn verify(self, fingerprint: &SecretDigest) -> Result<GitHubPatGrant, StoreError> {
        verify(&self.fingerprint, fingerprint)?;
        self.view()
    }
}

#[derive(diesel::QueryableByName)]
struct BindingRow {
    #[diesel(sql_type = IdentitySql)]
    integration_id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    grant_id: EntityId,
    #[diesel(sql_type = Text)]
    actor_id: String,
    #[diesel(sql_type = Text)]
    login: String,
    #[diesel(sql_type = Bool)]
    computer_authentication: bool,
}

impl BindingRow {
    fn view(self) -> Result<AgentGitHubPat, StoreError> {
        Ok(AgentGitHubPat {
            integration_id: self.integration_id.to_dto(EntityKind::AgentIntegration),
            grant: GitHubPatGrant {
                id: self.grant_id.to_dto(EntityKind::GitHubGrant),
                actor_id: self.actor_id.parse().map_err(|_| StoreError::Integrity)?,
                login: self.login,
            },
            computer_authentication: self.computer_authentication,
        })
    }
}

const READ_BINDING: &str =
    "SELECT b.integration_id,b.grant_id,g.actor_id,g.login,b.computer_authentication
     FROM agent_github_bindings b JOIN github_user_grants g ON g.id=b.grant_id AND g.owner_id=b.owner_id
     JOIN agent_integrations i ON i.id=b.integration_id AND i.agent_id=b.agent_id AND i.kind='GITHUB'
     WHERE b.agent_id=?";
#[derive(diesel::QueryableByName)]
struct SelectionRevision {
    #[diesel(sql_type = Text)]
    revision: String,
}

const READ_REVISION: &str = "SELECT revision FROM agent_github_revisions WHERE agent_id=?";

const READ_GRANT: &str = "SELECT id,actor_id,login,fingerprint FROM github_user_grants WHERE owner_id=? AND request_id=?";

fn verify(bytes: &[u8], expected: &SecretDigest) -> Result<(), StoreError> {
    let actual = SecretDigest::from_bytes(bytes.try_into().map_err(|_| StoreError::Integrity)?);
    if expected.matches_digest(&actual) {
        Ok(())
    } else {
        Err(StoreError::Conflict)
    }
}

fn pat_context<'a>(
    owner: &'a str,
    object: &'a str,
) -> Result<ExternalSecretContext<'a>, StoreError> {
    Ok(ExternalSecretContext::new(
        ExternalSecretOwner::User(owner),
        object,
        ExternalSecretKind::GitHubPat,
    )?)
}

impl Store {
    /// Reuse the existing receipt before sending a credential to GitHub.
    pub async fn prepare_github_pat_registration<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        request_id: &str,
        secret: &ExternalSecret,
        now: i64,
    ) -> Result<GitHubPatRegistration, StoreError> {
        let actor = actor.into();
        if !valid_id(request_id) || secret.expose().len() > 8192 {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let fingerprint = self.cipher.external_request_fingerprint(
                &pat_context(&user, &user)?,
                "REGISTER_GITHUB_PAT",
                &[request_id.as_bytes(), secret.expose()],
            )?;
            let row = diesel::sql_query(dialect.query(READ_GRANT))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user)?)
                .bind::<Text, _>(request_id)
                .get_result::<GrantRow>(connection)
                .await
                .optional()?;
            if let Some(row) = row {
                Ok(GitHubPatRegistration::Saved(row.verify(&fingerprint)?))
            } else {
                Ok(GitHubPatRegistration::Verify { owner_id: user })
            }
        })
    }

    pub async fn save_verified_github_pat<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        registration: VerifiedGitHubPat<'_>,
        now: i64,
    ) -> Result<GitHubPatGrant, StoreError> {
        let actor = actor.into();
        let VerifiedGitHubPat {
            owner_id,
            request_id,
            secret,
            actor_id,
            login,
        } = registration;
        if !valid_id(request_id)
            || secret.expose().len() > 8192
            || login.is_empty()
            || login.len() > 128
            || !login
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return Err(StoreError::InvalidInput);
        }
        let owner = EntityId::from_dto(EntityKind::User, owner_id)?;
        let fingerprint = self.cipher.external_request_fingerprint(
            &pat_context(owner_id, owner_id)?,
            "REGISTER_GITHUB_PAT",
            &[request_id.as_bytes(), secret.expose()],
        )?;
        operation!(self, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            if user != owner_id {
                return Err(StoreError::Unauthenticated);
            }
            if let Some(row) = diesel::sql_query(dialect.query(READ_GRANT))
                .bind::<IdentitySql, _>(owner)
                .bind::<Text, _>(request_id)
                .get_result::<GrantRow>(connection)
                .await
                .optional()?
            {
                return row.verify(&fingerprint);
            }
            let id = EntityId::generate(now)?;
            let public_id = id.to_dto(EntityKind::GitHubGrant);
            let encrypted = self
                .cipher
                .protect_external(&pat_context(owner_id, &public_id)?, secret)?;
            diesel::sql_query(dialect.query(
                "INSERT INTO github_user_grants (id,owner_id,request_id,fingerprint,actor_id,login,token_nonce,token_ciphertext,created_at)
                 VALUES (?,?,?,?,?,?,?,?,?)"
            ))
                .bind::<IdentitySql, _>(id).bind::<IdentitySql, _>(owner)
                .bind::<Text, _>(request_id).bind::<Binary, _>(fingerprint.as_bytes().as_slice())
                .bind::<Text, _>(actor_id.to_string()).bind::<Text, _>(login)
                .bind::<Binary, _>(encrypted.nonce().as_slice()).bind::<Binary, _>(encrypted.ciphertext())
                .bind::<BigInt, _>(now).execute(connection).await?;
            Ok(GitHubPatGrant {
                id: public_id,
                actor_id,
                login: login.to_owned(),
            })
        })
    }

    pub async fn github_pat_grants<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        after: Option<&str>,
        now: i64,
    ) -> Result<GitHubPatPage, StoreError> {
        let actor = actor.into();
        let cursor = after
            .map(|id| EntityId::from_dto(EntityKind::GitHubGrant, id))
            .transpose()?;
        operation!(self, |connection, dialect| {
            let user = crate::models::admit_owner!(self, connection, dialect, actor, now);
            let key_type = match dialect {
                Dialect::Postgres => "UUID",
                Dialect::Sqlite => "BLOB",
            };
            let sql = format!(
                "SELECT id,actor_id,login,fingerprint FROM github_user_grants
                 WHERE owner_id=? AND (CAST(? AS {key_type}) IS NULL OR id>?) ORDER BY id LIMIT ?"
            );
            let mut rows = diesel::sql_query(dialect.query(&sql))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user)?)
                .bind::<Nullable<IdentitySql>, _>(cursor)
                .bind::<Nullable<IdentitySql>, _>(cursor)
                .bind::<BigInt, _>(i64::from(PAGE_SIZE) + 1)
                .load::<GrantRow>(connection)
                .await?;
            let more = rows.len() > usize::from(PAGE_SIZE);
            rows.truncate(usize::from(PAGE_SIZE));
            let items = rows
                .into_iter()
                .map(GrantRow::view)
                .collect::<Result<Vec<_>, _>>()?;
            let next_after = if more {
                items.last().map(|view| view.id.clone())
            } else {
                None
            };
            Ok(GitHubPatPage { items, next_after })
        })
    }

    pub async fn agent_github_pat<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        agent_id: &str,
        now: i64,
    ) -> Result<AgentGitHubPatSelection, StoreError> {
        let actor = actor.into();
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        operation!(self, |connection, dialect| {
            let agent =
                own_integration_agent!(self, connection, dialect, actor, agent, agent_id, now);
            let revision = diesel::sql_query(dialect.query(READ_REVISION))
                .bind::<IdentitySql, _>(agent)
                .get_result::<SelectionRevision>(connection)
                .await
                .optional()?
                .map(|row| row.revision);
            let binding = diesel::sql_query(dialect.query(READ_BINDING))
                .bind::<IdentitySql, _>(agent)
                .get_result::<BindingRow>(connection)
                .await
                .optional()?
                .map(BindingRow::view)
                .transpose()?;
            Ok(AgentGitHubPatSelection { revision, binding })
        })
    }

    /// Check ownership and an accepted replay before any GitHub lookup.
    pub async fn prepare_agent_github_pat_selection<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        agent_id: &str,
        request_id: &str,
        prior_revision: Option<&str>,
        selection: GitHubPatSelection<'_>,
        now: i64,
    ) -> Result<GitHubPatSelectionPreparation, StoreError> {
        let actor = actor.into();
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let grant = EntityId::from_dto(EntityKind::GitHubGrant, selection.grant_id)?;
        let fingerprint = self.github_selection_fingerprint(
            agent_id,
            request_id,
            prior_revision,
            Some(selection),
        )?;
        operation!(self, |connection, dialect| {
            let agent =
                own_integration_agent!(self, connection, dialect, actor, agent, agent_id, now);
            if let Some(row) = diesel::sql_query(dialect.query(RECEIPT_ROW))
                .bind::<IdentitySql, _>(agent)
                .bind::<Text, _>(request_id)
                .get_result::<ReceiptRow>(connection)
                .await
                .optional()?
            {
                verify(&row.payload_fingerprint, &fingerprint)?;
                return Ok(GitHubPatSelectionPreparation::Accepted(row.receipt()?));
            }
            let revision = diesel::sql_query(dialect.query(READ_REVISION))
                .bind::<IdentitySql, _>(agent)
                .get_result::<SelectionRevision>(connection)
                .await
                .optional()?;
            if revision.as_ref().map(|row| row.revision.as_str()) != prior_revision {
                return Err(StoreError::Conflict);
            }
            let row = diesel::sql_query(dialect.query(
                "SELECT g.owner_id,g.actor_id,g.token_nonce,g.token_ciphertext
                 FROM github_user_grants g JOIN agents a ON a.owner_user_id=g.owner_id
                 WHERE a.id=? AND g.id=?",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(grant)
            .get_result::<GrantCredentialRow>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            let owner = row.owner_id.to_dto(EntityKind::User);
            let envelope = ExternalSecretEnvelope::from_parts(
                row.token_nonce
                    .as_slice()
                    .try_into()
                    .map_err(|_| StoreError::Integrity)?,
                row.token_ciphertext,
            )?;
            Ok(GitHubPatSelectionPreparation::Verify {
                expected_actor: row.actor_id.parse().map_err(|_| StoreError::Integrity)?,
                secret: self
                    .cipher
                    .recover_external(&pat_context(&owner, selection.grant_id)?, &envelope)?,
            })
        })
    }

    fn github_selection_fingerprint(
        &self,
        agent_id: &str,
        request_id: &str,
        prior_revision: Option<&str>,
        selection: Option<GitHubPatSelection<'_>>,
    ) -> Result<SecretDigest, StoreError> {
        if !valid_id(request_id) || prior_revision.is_some_and(|value| !valid_id(value)) {
            return Err(StoreError::InvalidInput);
        }
        Ok(self.cipher.external_request_fingerprint(
            &context(agent_id, agent_id)?,
            "GITHUB_PAT_SELECTION",
            &[
                request_id.as_bytes(),
                prior_revision.unwrap_or_default().as_bytes(),
                selection.map_or(b"".as_slice(), |value| value.grant_id.as_bytes()),
                &[u8::from(
                    selection.is_some_and(|value| value.computer_authentication),
                )],
            ],
        )?)
    }

    pub async fn change_agent_github_pat<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        agent_id: &str,
        request_id: &str,
        prior_revision: Option<&str>,
        change: GitHubPatChange<'_>,
        now: i64,
    ) -> Result<AgentIntegrationReceipt, StoreError> {
        let actor = actor.into();
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let choice = match change {
            GitHubPatChange::Select {
                grant_id,
                computer_authentication,
            } => Some(GitHubPatSelection {
                grant_id,
                computer_authentication,
            }),
            GitHubPatChange::Disconnect | GitHubPatChange::SetComputerAuthentication(_) => None,
        };
        let fingerprint = match change {
            GitHubPatChange::SetComputerAuthentication(enabled) => {
                if !valid_id(request_id) || !prior_revision.is_some_and(valid_id) {
                    return Err(StoreError::InvalidInput);
                }
                self.cipher.external_request_fingerprint(
                    &context(agent_id, agent_id)?,
                    "GITHUB_COMPUTER_AUTHENTICATION",
                    &[
                        request_id.as_bytes(),
                        prior_revision.unwrap_or_default().as_bytes(),
                        &[u8::from(enabled)],
                    ],
                )?
            }
            _ => self.github_selection_fingerprint(agent_id, request_id, prior_revision, choice)?,
        };
        let selection = choice
            .map(|choice| {
                Ok::<_, StoreError>((
                    EntityId::from_dto(EntityKind::GitHubGrant, choice.grant_id)?,
                    choice.computer_authentication,
                ))
            })
            .transpose()?;
        operation!(self, notify Agent(agent_id), |connection, dialect| {
            let agent = own_integration_agent!(self, connection, dialect, actor, agent, agent_id, now);
            if let Some(row) = diesel::sql_query(dialect.query(RECEIPT_ROW))
                .bind::<IdentitySql, _>(agent).bind::<Text, _>(request_id)
                .get_result::<ReceiptRow>(connection).await.optional()?
            {
                verify(&row.payload_fingerprint, &fingerprint)?;
                return row.receipt();
            }
            let current = diesel::sql_query(dialect.query(managed::CURRENT_INTEGRATION))
                .bind::<IdentitySql, _>(agent).get_result::<AgentRow>(connection).await.optional()?;
            let revision = diesel::sql_query(dialect.query(READ_REVISION))
                .bind::<IdentitySql, _>(agent)
                .get_result::<SelectionRevision>(connection).await.optional()?;
            if revision.as_ref().map(|row| row.revision.as_str()) != prior_revision {
                return Err(StoreError::Conflict);
            }
            let (integration, action) = if let Some((grant, enabled)) = selection {
                // Join against the owner recorded on the authenticated Agent.
                // A foreign grant is absent even when the caller knows its ID.
                let owned = diesel::sql_query(dialect.query(
                    "SELECT g.id FROM github_user_grants g JOIN agents a ON a.owner_user_id=g.owner_id
                     WHERE a.id=? AND g.id=?"
                ))
                    .bind::<IdentitySql, _>(agent).bind::<IdentitySql, _>(grant)
                    .get_result::<AgentRow>(connection).await.optional()?.ok_or(StoreError::NotFound)?;
                let (integration, action) = if let Some(row) = current {
                    diesel::sql_query(dialect.query("DELETE FROM agent_github_app_bindings WHERE agent_id=?"))
                        .bind::<IdentitySql, _>(agent).execute(connection).await?;
                    (row.id, AgentIntegrationAction::Update)
                } else {
                    let integration = EntityId::generate(now)?;
                    diesel::sql_query(dialect.query(
                        "INSERT INTO agent_integrations (id,agent_id,display_name,kind) VALUES (?,?, 'GitHub','GITHUB')"
                    ))
                        .bind::<IdentitySql, _>(integration).bind::<IdentitySql, _>(agent)
                        .execute(connection).await?;
                    (integration, AgentIntegrationAction::Create)
                };
                let count = diesel::sql_query(dialect.query(
                    "INSERT INTO agent_github_bindings (agent_id,integration_id,owner_id,grant_id,computer_authentication)
                     SELECT id,?,owner_user_id,?,? FROM agents WHERE id=?
                     ON CONFLICT (agent_id) DO UPDATE SET grant_id=excluded.grant_id,
                         computer_authentication=excluded.computer_authentication"
                ))
                    .bind::<IdentitySql, _>(integration).bind::<IdentitySql, _>(owned.id)
                    .bind::<Bool, _>(enabled).bind::<IdentitySql, _>(agent)
                    .execute(connection).await?;
                if count != 1 {
                    return Err(StoreError::Conflict);
                }
                (integration, action)
            } else if let GitHubPatChange::SetComputerAuthentication(enabled) = change {
                let row = current.ok_or(StoreError::NotFound)?;
                let pat = diesel::sql_query(dialect.query(
                    "UPDATE agent_github_bindings SET computer_authentication=? WHERE agent_id=? AND integration_id=?",
                )).bind::<Bool,_>(enabled).bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(row.id)
                    .execute(connection).await?;
                let app = diesel::sql_query(dialect.query(
                    "UPDATE agent_github_app_bindings SET computer_authentication=? WHERE agent_id=? AND integration_id=?",
                )).bind::<Bool,_>(enabled).bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(row.id)
                    .execute(connection).await?;
                if pat + app != 1 {
                    return Err(StoreError::Integrity);
                }
                (row.id, AgentIntegrationAction::Update)
            } else {
                let row = current.ok_or(StoreError::NotFound)?;
                let count = diesel::sql_query(dialect.query(
                    "DELETE FROM agent_integrations WHERE id=? AND agent_id=? AND kind='GITHUB'"
                )).bind::<IdentitySql, _>(row.id).bind::<IdentitySql, _>(agent)
                    .execute(connection).await?;
                if count != 1 {
                    return Err(StoreError::Conflict);
                }
                (row.id, AgentIntegrationAction::Delete)
            };
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_github_revisions (agent_id,revision) VALUES (?,?)
                 ON CONFLICT (agent_id) DO UPDATE SET revision=excluded.revision,
                   credential_revision=CASE WHEN ? THEN COALESCE(agent_github_revisions.credential_revision,agent_github_revisions.revision) ELSE NULL END"
            )).bind::<IdentitySql, _>(agent).bind::<Text, _>(request_id)
                .bind::<Bool,_>(matches!(change, GitHubPatChange::SetComputerAuthentication(_)))
                .execute(connection).await?;
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_integration_receipts (agent_id,request_id,payload_fingerprint,integration_id,action,accepted_at)
                 VALUES (?,?,?,?,?,?)"
            )).bind::<IdentitySql, _>(agent).bind::<Text, _>(request_id)
                .bind::<Binary, _>(fingerprint.as_bytes().as_slice())
                .bind::<IdentitySql, _>(integration).bind::<Text, _>(action.name()).bind::<BigInt, _>(now)
                .execute(connection).await?;
            Ok(AgentIntegrationReceipt { id: integration.to_dto(EntityKind::AgentIntegration), action, accepted_at: now })
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GitHubPatSelection<'a> {
    pub grant_id: &'a str,
    pub computer_authentication: bool,
}

#[derive(Debug)]
pub struct VerifiedGitHubPat<'a> {
    pub owner_id: &'a str,
    pub request_id: &'a str,
    pub secret: &'a ExternalSecret,
    pub actor_id: NonZeroU64,
    pub login: &'a str,
}

#[cfg(test)]
pub(in crate::computers) mod tests;
