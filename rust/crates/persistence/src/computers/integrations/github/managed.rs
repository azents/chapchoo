//! Persist a verified GitHub App selection for the authenticated Agent.
use chapchoo_domain::GitHubScope;

use super::*;

#[derive(Debug, Clone, Copy)]
pub enum GitHubAppSource<'a> {
    User {
        grant_id: &'a str,
        registration_id: &'a str,
    },
    Bot {
        app_id: NonZeroU64,
        private_key: &'a ExternalSecret,
    },
}

#[derive(Debug)]
pub struct GitHubAppSelection<'a> {
    pub agent_id: &'a str,
    pub request_id: &'a str,
    pub prior_revision: Option<&'a str>,
    pub installation_id: NonZeroU64,
    pub scope: &'a GitHubScope,
    pub source: GitHubAppSource<'a>,
    pub computer_authentication: bool,
}

#[derive(Debug)]
pub struct VerifiedGitHubAppSelection<'a> {
    pub actor_id: NonZeroU64,
    pub login: &'a str,
    pub user_revisions: Option<GitHubAppUserRevisions<'a>>,
}

#[derive(Debug)]
pub struct GitHubAppUserRevisions<'a> {
    pub registration_revision: &'a str,
    pub grant_revision: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum GitHubAppSourceView {
    User {
        registration_id: String,
        grant_id: String,
    },
    Bot {
        app_id: NonZeroU64,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct AgentGitHubApp {
    pub id: String,
    pub installation_id: NonZeroU64,
    pub scope: GitHubScope,
    pub source: GitHubAppSourceView,
    pub actor_id: NonZeroU64,
    pub login: String,
    pub computer_authentication: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct AgentGitHubAppSelection {
    pub revision: Option<String>,
    pub binding: Option<AgentGitHubApp>,
}

#[derive(diesel::QueryableByName)]
struct ManagedBinding {
    #[diesel(sql_type = IdentitySql)]
    integration_id: EntityId,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    user_grant_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    registration_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<Text>)]
    app_id: Option<String>,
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
}

const READ_MANAGED_BINDING: &str =
    "SELECT b.integration_id,b.user_grant_id,g.registration_id,b.app_id,b.installation_id,b.scope,
       b.actor_id,b.login,b.computer_authentication
     FROM agent_github_app_bindings b JOIN agent_integrations i ON i.id=b.integration_id AND i.agent_id=b.agent_id
     LEFT JOIN github_app_user_grants g ON g.id=b.user_grant_id WHERE b.agent_id=? AND i.kind='GITHUB'";

pub(super) const CURRENT_INTEGRATION: &str =
    "SELECT id FROM agent_integrations WHERE agent_id=? AND kind='GITHUB'";

#[derive(diesel::QueryableByName)]
struct UserAuthority {
    #[diesel(sql_type = Text)]
    registration_revision: String,
    #[diesel(sql_type = Text)]
    grant_revision: String,
    #[diesel(sql_type = Text)]
    actor_id: String,
}

const READ_USER_AUTHORITY: &str =
    "SELECT r.revision AS registration_revision,g.revision AS grant_revision,g.github_actor_id AS actor_id
     FROM github_app_user_grants g
     JOIN github_app_registrations r ON r.id=g.registration_id
     JOIN agents a ON a.owner_user_id=g.user_id
     WHERE a.id=? AND g.id=? AND g.registration_id=? AND r.withdrawn_at IS NULL
       AND (r.owner_user_id=g.user_id OR r.owner_team_id=a.team_id)";

impl ManagedBinding {
    fn into_view(self) -> Result<AgentGitHubApp, StoreError> {
        let source = match (self.user_grant_id, self.registration_id, self.app_id) {
            (Some(grant), Some(reg), None) => GitHubAppSourceView::User {
                registration_id: reg.to_dto(EntityKind::GitHubApp),
                grant_id: grant.to_dto(EntityKind::GitHubGrant),
            },
            (None, None, Some(app)) => GitHubAppSourceView::Bot {
                app_id: app.parse().map_err(|_| StoreError::Integrity)?,
            },
            _ => return Err(StoreError::Integrity),
        };
        Ok(AgentGitHubApp {
            id: self.integration_id.to_dto(EntityKind::AgentIntegration),
            installation_id: self
                .installation_id
                .parse()
                .map_err(|_| StoreError::Integrity)?,
            scope: serde_json::from_str(&self.scope).map_err(|_| StoreError::Integrity)?,
            source,
            actor_id: self.actor_id.parse().map_err(|_| StoreError::Integrity)?,
            login: self.login,
            computer_authentication: self.computer_authentication,
        })
    }
}

impl Store {
    pub async fn agent_github_app<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        agent_id: &str,
        now: i64,
    ) -> Result<AgentGitHubAppSelection, StoreError> {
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
            let binding = diesel::sql_query(dialect.query(READ_MANAGED_BINDING))
                .bind::<IdentitySql, _>(agent)
                .get_result::<ManagedBinding>(connection)
                .await
                .optional()?
                .map(ManagedBinding::into_view)
                .transpose()?;
            Ok(AgentGitHubAppSelection { revision, binding })
        })
    }

    /// Fence catalogue discovery to the same Agent and authorization as save.
    pub async fn check_agent_github_user(
        &self,
        actor: crate::OwnerAdmission<'_>,
        agent_id: &str,
        target: crate::GitHubGrantTarget<'_>,
        verified: Option<(&GitHubAppUserRevisions<'_>, NonZeroU64)>,
        now: i64,
    ) -> Result<(), StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let grant = EntityId::from_dto(EntityKind::GitHubGrant, target.grant_id)?;
        let registration = EntityId::from_dto(EntityKind::GitHubApp, target.registration_id)?;
        operation!(self, |connection, dialect| {
            let agent =
                own_integration_agent!(self, connection, dialect, actor, agent, agent_id, now);
            let sql = if verified.is_some() {
                format!(
                    "{READ_USER_AUTHORITY} AND NOT g.refresh_failed AND g.refresh_until IS NULL"
                )
            } else {
                READ_USER_AUTHORITY.to_owned()
            };
            let authority = diesel::sql_query(dialect.query(&sql))
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(grant)
                .bind::<IdentitySql, _>(registration)
                .get_result::<UserAuthority>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            if verified.is_some_and(|(versions, actor)| {
                authority.registration_revision != versions.registration_revision
                    || authority.grant_revision != versions.grant_revision
                    || authority.actor_id != actor.to_string()
            }) {
                return Err(StoreError::Conflict);
            }
            Ok(())
        })
    }

    fn github_app_selection_fingerprint(
        &self,
        draft: &GitHubAppSelection<'_>,
    ) -> Result<SecretDigest, StoreError> {
        if !valid_id(draft.request_id)
            || draft
                .prior_revision
                .is_some_and(|revision| !valid_id(revision))
        {
            return Err(StoreError::InvalidInput);
        }
        let scope = serde_json::to_vec(draft.scope).map_err(|_| StoreError::InvalidInput)?;
        let (class, id, secret) = match draft.source {
            GitHubAppSource::User {
                grant_id,
                registration_id,
            } => ("USER", grant_id.to_owned(), registration_id.as_bytes()),
            GitHubAppSource::Bot {
                app_id,
                private_key,
            } => {
                if private_key.expose().len() > 8192 {
                    return Err(StoreError::InvalidInput);
                }
                ("BOT", app_id.to_string(), private_key.expose())
            }
        };
        Ok(self.cipher.external_request_fingerprint(
            &context(draft.agent_id, draft.agent_id)?,
            "GITHUB_APP_SELECTION",
            &[
                draft.request_id.as_bytes(),
                draft.prior_revision.unwrap_or_default().as_bytes(),
                class.as_bytes(),
                id.as_bytes(),
                secret,
                &draft.installation_id.get().to_be_bytes(),
                &scope,
                &[u8::from(draft.computer_authentication)],
            ],
        )?)
    }

    pub async fn prepare_agent_github_app_selection<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        draft: &GitHubAppSelection<'_>,
        now: i64,
    ) -> Result<Option<AgentIntegrationReceipt>, StoreError> {
        let actor = actor.into();
        let id = EntityId::from_dto(EntityKind::Agent, draft.agent_id)?;
        let digest = self.github_app_selection_fingerprint(draft)?;
        operation!(self, |connection, dialect| {
            let agent =
                own_integration_agent!(self, connection, dialect, actor, id, draft.agent_id, now);
            if let Some(row) = diesel::sql_query(dialect.query(RECEIPT_ROW))
                .bind::<IdentitySql, _>(agent)
                .bind::<Text, _>(draft.request_id)
                .get_result::<ReceiptRow>(connection)
                .await
                .optional()?
            {
                verify(&row.payload_fingerprint, &digest)?;
                return Ok(Some(row.receipt()?));
            }
            let revision = diesel::sql_query(dialect.query(READ_REVISION))
                .bind::<IdentitySql, _>(agent)
                .get_result::<SelectionRevision>(connection)
                .await
                .optional()?;
            if revision.as_ref().map(|row| row.revision.as_str()) != draft.prior_revision {
                return Err(StoreError::Conflict);
            }
            if let GitHubAppSource::User {
                grant_id,
                registration_id,
            } = draft.source
            {
                let grant = EntityId::from_dto(EntityKind::GitHubGrant, grant_id)?;
                let registration = EntityId::from_dto(EntityKind::GitHubApp, registration_id)?;
                diesel::sql_query(dialect.query(READ_USER_AUTHORITY))
                    .bind::<IdentitySql, _>(agent)
                    .bind::<IdentitySql, _>(grant)
                    .bind::<IdentitySql, _>(registration)
                    .get_result::<UserAuthority>(connection)
                    .await
                    .optional()?
                    .ok_or(StoreError::NotFound)?;
            }
            Ok(None)
        })
    }

    pub async fn save_agent_github_app_selection<'actor>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'actor>> + Send,
        draft: &GitHubAppSelection<'_>,
        verified: &VerifiedGitHubAppSelection<'_>,
        now: i64,
        expires_at: i64,
    ) -> Result<AgentIntegrationReceipt, StoreError> {
        let actor = actor.into();
        let id = EntityId::from_dto(EntityKind::Agent, draft.agent_id)?;
        let digest = self.github_app_selection_fingerprint(draft)?;
        let scope = serde_json::to_string(draft.scope).map_err(|_| StoreError::InvalidInput)?;
        if verified.login.is_empty()
            || verified.login.len() > 128
            || !verified
                .login
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_[]".contains(&byte))
        {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, notify Agent(draft.agent_id), |connection,dialect| {
            let agent = own_integration_agent!(self, connection,dialect,actor,id,draft.agent_id,now);
            if let Some(row) = diesel::sql_query(dialect.query(RECEIPT_ROW))
                .bind::<IdentitySql,_>(agent).bind::<Text,_>(draft.request_id)
                .get_result::<ReceiptRow>(connection).await.optional()?
            {
                verify(&row.payload_fingerprint,&digest)?;
                return row.receipt();
            }
            if crate::directory::database_now!(connection,dialect)>=expires_at {
                return Err(StoreError::InvalidTransition);
            }
            let revision = diesel::sql_query(dialect.query(READ_REVISION))
                .bind::<IdentitySql,_>(agent).get_result::<SelectionRevision>(connection).await.optional()?;
            if revision.as_ref().map(|row|row.revision.as_str()) != draft.prior_revision {
                return Err(StoreError::Conflict);
            }
            let (grant, bot) = match (draft.source, &verified.user_revisions) {
                (GitHubAppSource::User {grant_id, registration_id},Some(expected)) => {
                    let grant = EntityId::from_dto(EntityKind::GitHubGrant,grant_id)?;
                    let registration = EntityId::from_dto(EntityKind::GitHubApp, registration_id)?;
                    let sql = format!("{READ_USER_AUTHORITY} AND NOT g.refresh_failed AND g.refresh_until IS NULL");
                    let authority = diesel::sql_query(dialect.query(&sql))
                        .bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(grant)
                        .bind::<IdentitySql,_>(registration)
                        .get_result::<UserAuthority>(connection).await.optional()?.ok_or(StoreError::NotFound)?;
                    if authority.registration_revision != expected.registration_revision
                        || authority.grant_revision != expected.grant_revision
                        || authority.actor_id != verified.actor_id.to_string() {
                        return Err(StoreError::Conflict);
                    }
                    (Some(grant), None)
                }
                (GitHubAppSource::Bot {app_id,private_key},None) => (None, Some((app_id,private_key))),
                _ => return Err(StoreError::InvalidInput),
            };
            let current = diesel::sql_query(dialect.query(CURRENT_INTEGRATION))
                .bind::<IdentitySql,_>(agent).get_result::<AgentRow>(connection).await.optional()?;
            let (integration,action) = if let Some(current) = current {
                diesel::sql_query(dialect.query("DELETE FROM agent_github_bindings WHERE agent_id=?"))
                    .bind::<IdentitySql,_>(agent).execute(connection).await?;
                (current.id, AgentIntegrationAction::Update)
            } else {
                let integration = EntityId::generate(now)?;
                diesel::sql_query(dialect.query(
                    "INSERT INTO agent_integrations (id,agent_id,display_name,kind) VALUES (?,?,'GitHub','GITHUB')",
                )).bind::<IdentitySql,_>(integration).bind::<IdentitySql,_>(agent).execute(connection).await?;
                (integration,AgentIntegrationAction::Create)
            };
            let id = integration.to_dto(EntityKind::AgentIntegration);
            let encrypted = bot.map(|(_,key)| self.cipher.protect_external(
                &ExternalSecretContext::new(ExternalSecretOwner::Agent(draft.agent_id), &id, ExternalSecretKind::GitHubBotKey)?,
                key,
            )).transpose()?;
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_github_app_bindings (agent_id,integration_id,user_grant_id,app_id,private_key_nonce,private_key_ciphertext,
                 installation_id,scope,actor_id,login,computer_authentication) VALUES (?,?,?,?,?,?,?,?,?,?,?)
                 ON CONFLICT (agent_id) DO UPDATE SET user_grant_id=excluded.user_grant_id,app_id=excluded.app_id,
                 private_key_nonce=excluded.private_key_nonce,private_key_ciphertext=excluded.private_key_ciphertext,
                 installation_id=excluded.installation_id,scope=excluded.scope,actor_id=excluded.actor_id,login=excluded.login,
                 computer_authentication=excluded.computer_authentication",
            )).bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(integration)
                .bind::<Nullable<IdentitySql>,_>(grant).bind::<Nullable<Text>,_>(bot.map(|(app,_)|app.to_string()))
                .bind::<Nullable<Binary>,_>(encrypted.as_ref().map(|secret|secret.nonce().as_slice()))
                .bind::<Nullable<Binary>,_>(encrypted.as_ref().map(ExternalSecretEnvelope::ciphertext))
                .bind::<Text,_>(draft.installation_id.to_string()).bind::<Text,_>(&scope)
                .bind::<Text,_>(verified.actor_id.to_string()).bind::<Text,_>(verified.login)
                .bind::<Bool,_>(draft.computer_authentication).execute(connection).await?;
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_github_revisions (agent_id,revision) VALUES (?,?)
                 ON CONFLICT (agent_id) DO UPDATE SET revision=excluded.revision,credential_revision=NULL",
            )).bind::<IdentitySql,_>(agent).bind::<Text,_>(draft.request_id).execute(connection).await?;
            diesel::sql_query(dialect.query(
                "INSERT INTO agent_integration_receipts (agent_id,request_id,payload_fingerprint,integration_id,action,accepted_at)
                 VALUES (?,?,?,?,?,?)",
            )).bind::<IdentitySql,_>(agent).bind::<Text,_>(draft.request_id)
                .bind::<Binary,_>(digest.as_bytes().as_slice()).bind::<IdentitySql,_>(integration)
                .bind::<Text,_>(action.name()).bind::<BigInt,_>(now).execute(connection).await?;
            Ok(AgentIntegrationReceipt {id,action,accepted_at:now})
        })
    }
}
