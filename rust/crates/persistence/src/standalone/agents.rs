use chapchoo_crypto::payload_fingerprint;
use chapchoo_domain::{AgentPalette, Handle};
use diesel::{
    OptionalExtension,
    sql_types::{BigInt, Binary, Nullable, Text},
};
use diesel_async::{AsyncConnection, RunQueryDsl};
use std::fmt;

use super::{InstallationRow, LocalOwner, installation};
use crate::{
    AgentSummary, CreateAgentProfile, Store, StoreError, UpdateAgentProfile,
    computers::{
        AgentComputerRow, CreationReceiptRow, HandleExists, agent_query, valid_id, valid_name,
    },
    entity_id::{EntityId, EntityKind, IdentitySql},
    external_auth::AuthenticationLock,
    profile_catalogue::CatalogueRow,
    store::Sqlite,
};

pub struct CreateLocalAgent {
    pub request_id: String,
    pub name: String,
    pub profile: CreateAgentProfile,
    pub authentication_id: String,
}

impl fmt::Debug for CreateLocalAgent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CreateLocalAgent([REDACTED])")
    }
}

#[derive(Debug)]
pub enum LocalAgentSave {
    Prepare(LocalWorkspaceIntent),
    Ready(Box<AgentSummary>),
    Removed,
}

#[derive(Debug)]
pub struct LocalWorkspaceIntent {
    pub name: String,
    pub handle: String,
    agent: EntityId,
}

impl LocalWorkspaceIntent {
    pub fn agent_id(&self) -> String {
        self.agent.to_dto(EntityKind::Agent)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum WorkspacePreparation {
    Ready,
    Failed,
}

#[derive(diesel::QueryableByName)]
struct WorkspaceRow {
    #[diesel(sql_type=Text)]
    name: String,
    #[diesel(sql_type=Text)]
    handle: String,
    #[diesel(sql_type = IdentitySql)]
    agent_id: EntityId,
    #[diesel(sql_type = Text)]
    state: String,
}

async fn owner_installation(
    connection: &mut Sqlite,
    owner: &LocalOwner,
) -> Result<InstallationRow, StoreError> {
    installation(connection)
        .await?
        .filter(|row| row.user_id == owner.user_id)
        .ok_or(StoreError::Unauthenticated)
}

async fn local_agent_summary(
    connection: &mut Sqlite,
    install: &InstallationRow,
    agent: EntityId,
    now: i64,
) -> Result<AgentSummary, StoreError> {
    let sql = format!(
        "{} JOIN standalone_agent_workspaces w ON w.agent_id=a.id AND w.state='READY'
         WHERE a.owner_user_id=? AND a.computer_id=? AND a.id=?",
        agent_query(),
    );
    diesel::sql_query(sql)
        .bind::<IdentitySql, _>(install.user_id)
        .bind::<IdentitySql, _>(install.computer_id)
        .bind::<IdentitySql, _>(agent)
        .get_result::<AgentComputerRow>(connection)
        .await
        .optional()?
        .ok_or(StoreError::NotFound)?
        .summary(now)
}

async fn install_workspace_intent(
    connection: &mut Sqlite,
    install: &InstallationRow,
    draft: &CreateLocalAgent,
    fingerprint: &[u8; 32],
    now: i64,
) -> Result<EntityId, StoreError> {
    let authentication = EntityId::from_dto(EntityKind::Authentication, &draft.authentication_id)?;
    diesel::sql_query("SELECT id FROM external_authentications WHERE id=? AND owner_user_id=?")
        .bind::<IdentitySql, _>(authentication)
        .bind::<IdentitySql, _>(install.user_id)
        .get_result::<AuthenticationLock>(connection)
        .await
        .optional()?
        .ok_or(StoreError::NotFound)?;
    let image = EntityId::from_dto(EntityKind::ProfileImage, &draft.profile.image_id)?;
    diesel::sql_query("SELECT * FROM profile_images WHERE id=? AND item_type='AGENT'")
        .bind::<IdentitySql, _>(image)
        .get_result::<CatalogueRow>(connection)
        .await
        .optional()?
        .ok_or(StoreError::InvalidInput)?
        .validate()?;
    let agent = EntityId::generate(now)?;
    diesel::sql_query(
        "INSERT INTO agents(id,owner_user_id,team_id,name,computer_id,computer_kind,created_at,
          handle,profile_image_id,palette_key) VALUES(?,?,?,?,?,'LOCAL',?,?,?,?)",
    )
    .bind::<IdentitySql, _>(agent)
    .bind::<IdentitySql, _>(install.user_id)
    .bind::<IdentitySql, _>(install.personal_space_id)
    .bind::<Text, _>(&draft.name)
    .bind::<IdentitySql, _>(install.computer_id)
    .bind::<BigInt, _>(now)
    .bind::<Text, _>(&draft.profile.handle)
    .bind::<IdentitySql, _>(image)
    .bind::<Text, _>(&draft.profile.palette_key)
    .execute(connection)
    .await
    .map_err(|error| {
        StoreError::unique_field(
            error,
            "agents_handle_key",
            "agents.handle",
            StoreError::HandleConflict,
        )
    })?;
    diesel::sql_query(
        "INSERT INTO agent_creation_receipts(owner_user_id,team_id,request_id,payload_hash,
          assigned_agent_id) VALUES(?,?,?,?,?)",
    )
    .bind::<IdentitySql, _>(install.user_id)
    .bind::<IdentitySql, _>(install.personal_space_id)
    .bind::<Text, _>(&draft.request_id)
    .bind::<Binary, _>(fingerprint.as_slice())
    .bind::<IdentitySql, _>(agent)
    .execute(connection)
    .await?;
    diesel::sql_query(
        "INSERT INTO agent_authentication_selections(agent_id,authentication_id,current_request_id,
          selected_at) VALUES(?,?,?,?)",
    )
    .bind::<IdentitySql, _>(agent)
    .bind::<IdentitySql, _>(authentication)
    .bind::<Text, _>(&draft.request_id)
    .bind::<BigInt, _>(now)
    .execute(connection)
    .await?;
    diesel::sql_query(
        "INSERT INTO standalone_agent_workspaces(agent_id,state) VALUES(?,'PENDING')",
    )
    .bind::<IdentitySql, _>(agent)
    .execute(connection)
    .await?;
    Ok(agent)
}

impl Store {
    pub async fn local_agent_handle_available(
        &self,
        owner: &LocalOwner,
        candidate: &str,
    ) -> Result<bool, StoreError> {
        Handle::parse(candidate).map_err(|_| StoreError::InvalidInput)?;
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        lease
            .transaction::<_, StoreError, _>(async |connection| {
                owner_installation(connection, owner).await?;
                let found = diesel::sql_query(
                    "SELECT EXISTS(SELECT 1 FROM agents WHERE handle=?) AS found",
                )
                .bind::<Text, _>(candidate)
                .get_result::<HandleExists>(connection)
                .await?;
                Ok(!found.found)
            })
            .await
    }
    /// Resolve an uncertain creation without reserving a new workspace.
    pub async fn local_creation_receipt(
        &self,
        owner: &LocalOwner,
        request: &str,
    ) -> Result<Option<crate::AgentCreationResult>, StoreError> {
        use crate::AgentCreationResult;
        #[derive(diesel::QueryableByName)]
        struct Receipt {
            #[diesel(sql_type = IdentitySql)]
            assigned_agent_id: EntityId,
            #[diesel(sql_type = Nullable<IdentitySql>)]
            current_team_id: Option<EntityId>,
            #[diesel(sql_type = Nullable<Text>)]
            state: Option<String>,
        }
        if !valid_id(request) {
            return Err(StoreError::InvalidInput);
        }
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        let install = owner_installation(&mut lease, owner).await?;
        let receipt = diesel::sql_query(
            "SELECT r.assigned_agent_id,a.team_id AS current_team_id,w.state
             FROM agent_creation_receipts r
             LEFT JOIN agents a ON a.id=r.assigned_agent_id AND a.owner_user_id=r.owner_user_id
             LEFT JOIN standalone_agent_workspaces w ON w.agent_id=a.id
             WHERE r.owner_user_id=? AND r.team_id=? AND r.request_id=?",
        )
        .bind::<IdentitySql, _>(install.user_id)
        .bind::<IdentitySql, _>(install.personal_space_id)
        .bind::<Text, _>(request)
        .get_result::<Receipt>(&mut *lease)
        .await
        .optional()?;
        let Some(row) = receipt else { return Ok(None) };
        let assigned_agent_id = row.assigned_agent_id.to_dto(EntityKind::Agent);
        match (row.current_team_id, row.state.as_deref()) {
            (None, None) => Ok(Some(AgentCreationResult::Removed { assigned_agent_id })),
            (Some(team), Some("READY")) if team == install.personal_space_id => {
                Ok(Some(AgentCreationResult::Present {
                    assigned_agent_id,
                    team_id: team.to_dto(EntityKind::Team),
                }))
            }
            (Some(_), Some("PENDING" | "FAILED")) => Ok(None),
            _ => Err(StoreError::Integrity),
        }
    }

    pub async fn reserve_local_agent(
        &self,
        owner: &LocalOwner,
        draft: &CreateLocalAgent,
        now: i64,
    ) -> Result<LocalAgentSave, StoreError> {
        if !valid_id(&draft.request_id) || !valid_name(&draft.name) {
            return Err(StoreError::InvalidInput);
        }
        Handle::parse(&draft.profile.handle).map_err(|_| StoreError::InvalidInput)?;
        AgentPalette::parse(&draft.profile.palette_key).map_err(|_| StoreError::InvalidInput)?;
        let fingerprint = payload_fingerprint(
            "create-local-agent",
            &[
                draft.name.as_bytes(),
                draft.profile.handle.as_bytes(),
                draft.profile.image_id.as_bytes(),
                draft.profile.palette_key.as_bytes(),
                draft.authentication_id.as_bytes(),
            ],
        );
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        lease
            .immediate_transaction::<_, StoreError, _>(async |connection| {
                let install = owner_installation(connection, owner).await?;
                let receipt = diesel::sql_query(
                    "SELECT team_id,payload_hash,assigned_agent_id FROM agent_creation_receipts
                 WHERE owner_user_id=? AND request_id=?",
                )
                .bind::<IdentitySql, _>(install.user_id)
                .bind::<Text, _>(&draft.request_id)
                .get_result::<CreationReceiptRow>(connection)
                .await
                .optional()?;
                let agent = if let Some(receipt) = receipt {
                    if receipt.team_id != install.personal_space_id
                        || receipt.payload_hash != fingerprint
                    {
                        return Err(StoreError::Conflict);
                    }
                    receipt.assigned_agent_id
                } else {
                    crate::computers::require_available!(connection,crate::store::Dialect::Sqlite,install.computer_id);install_workspace_intent(connection, &install, draft, &fingerprint, now).await?
                };
                let workspace = diesel::sql_query(
                    "SELECT w.agent_id,w.state,a.name,a.handle FROM standalone_agent_workspaces w JOIN agents a ON a.id=w.agent_id WHERE w.agent_id=?",
                )
                .bind::<IdentitySql, _>(agent)
                .get_result::<WorkspaceRow>(connection)
                .await
                .optional()?;
                match workspace {
                    Some(row) if matches!(row.state.as_str(), "PENDING" | "FAILED") => {
                        Ok(LocalAgentSave::Prepare(LocalWorkspaceIntent { agent, name: row.name, handle: row.handle }))
                    }
                    Some(row) if row.state == "READY" => {
                        let sql = format!("{} WHERE a.id=? AND a.owner_user_id=?", agent_query());
                        let agent = diesel::sql_query(sql)
                            .bind::<IdentitySql, _>(agent)
                            .bind::<IdentitySql, _>(install.user_id)
                            .get_result::<AgentComputerRow>(connection)
                            .await?
                            .summary(now)?;
                        Ok(LocalAgentSave::Ready(Box::new(agent)))
                    }
                    None => {
                        let remaining =
                            diesel::sql_query("SELECT count(*) AS n FROM agents WHERE id=?")
                                .bind::<IdentitySql, _>(agent)
                                .get_result::<crate::preparation::Count>(connection)
                                .await?;
                        if remaining.n == 0 {
                            Ok(LocalAgentSave::Removed)
                        } else {
                            Err(StoreError::Integrity)
                        }
                    }
                    Some(_) => Err(StoreError::Integrity),
                }
            })
            .await
    }

    pub async fn local_agents(
        &self,
        owner: &LocalOwner,
        after: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<Vec<AgentSummary>, StoreError> {
        if !(1..=100).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        let after = after
            .map(|id| EntityId::from_dto(EntityKind::Agent, id))
            .transpose()?;
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        lease
            .transaction::<_, StoreError, _>(async |connection| {
                let install = owner_installation(connection, owner).await?;
                let sql = format!(
                    "{} JOIN standalone_agent_workspaces w ON w.agent_id=a.id AND w.state='READY'
                 WHERE a.owner_user_id=? AND a.computer_id=? AND (? IS NULL OR a.id>?)
                 ORDER BY a.id LIMIT ?",
                    agent_query()
                );
                diesel::sql_query(sql)
                    .bind::<IdentitySql, _>(install.user_id)
                    .bind::<IdentitySql, _>(install.computer_id)
                    .bind::<Nullable<IdentitySql>, _>(after)
                    .bind::<Nullable<IdentitySql>, _>(after)
                    .bind::<BigInt, _>(limit)
                    .load::<AgentComputerRow>(connection)
                    .await?
                    .into_iter()
                    .map(|row| row.summary(now))
                    .collect()
            })
            .await
    }

    pub async fn local_agent(
        &self,
        owner: &LocalOwner,
        agent_id: &str,
        now: i64,
    ) -> Result<AgentSummary, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        lease
            .transaction::<_, StoreError, _>(async |connection| {
                let install = owner_installation(connection, owner).await?;
                local_agent_summary(connection, &install, agent, now).await
            })
            .await
    }

    pub async fn update_local_agent_profile(
        &self,
        owner: &LocalOwner,
        agent_id: &str,
        profile: &UpdateAgentProfile,
        expected: &UpdateAgentProfile,
        now: i64,
    ) -> Result<AgentSummary, StoreError> {
        if !valid_name(&profile.name) || AgentPalette::parse(&profile.palette_key).is_err() {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let image = EntityId::from_dto(EntityKind::ProfileImage, &profile.image_id)?;
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        let result=lease.immediate_transaction::<_, StoreError, _>(async |connection| {
            let install = owner_installation(connection, owner).await?;
            local_agent_summary(connection, &install, agent, now).await?.require_profile(expected)?;
            diesel::sql_query("SELECT * FROM profile_images WHERE id=? AND item_type='AGENT'")
                .bind::<IdentitySql, _>(image)
                .get_result::<CatalogueRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::InvalidInput)?
                .validate()?;
            let changed = diesel::sql_query(
                "UPDATE agents SET name=?,profile_image_id=?,palette_key=?
                 WHERE id=? AND owner_user_id=? AND computer_id=? AND EXISTS (
                   SELECT 1 FROM standalone_agent_workspaces w WHERE w.agent_id=agents.id AND w.state='READY'
                 )",
            )
            .bind::<Text, _>(&profile.name)
            .bind::<IdentitySql, _>(image)
            .bind::<Text, _>(&profile.palette_key)
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(install.user_id)
            .bind::<IdentitySql, _>(install.computer_id)
            .execute(connection).await?;
            if changed != 1 {
                return Err(StoreError::NotFound);
            }
            local_agent_summary(connection, &install, agent, now).await
        }).await?;
        self.changes().publish(chapchoo_changes::Change::Reconcile);
        Ok(result)
    }

    pub async fn pending_local_workspaces(
        &self,
        owner: &LocalOwner,
        after: Option<&str>,
        limit: i64,
    ) -> Result<Vec<LocalWorkspaceIntent>, StoreError> {
        if !(1..=100).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        let after = after
            .map(|id| EntityId::from_dto(EntityKind::Agent, id))
            .transpose()?;
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        lease
            .transaction::<_, StoreError, _>(async |connection| {
                let install = owner_installation(connection, owner).await?;
                Ok(diesel::sql_query(
                    "SELECT w.agent_id,w.state,a.name,a.handle FROM standalone_agent_workspaces w
                 JOIN agents a ON a.id=w.agent_id AND a.owner_user_id=? AND a.computer_id=?
                 WHERE w.state<>'READY' AND (? IS NULL OR a.id>?) ORDER BY a.id LIMIT ?",
                )
                .bind::<IdentitySql, _>(install.user_id)
                .bind::<IdentitySql, _>(install.computer_id)
                .bind::<Nullable<IdentitySql>, _>(after)
                .bind::<Nullable<IdentitySql>, _>(after)
                .bind::<BigInt, _>(limit)
                .load::<WorkspaceRow>(connection)
                .await?
                .into_iter()
                .map(|row| LocalWorkspaceIntent {
                    agent: row.agent_id,
                    name: row.name,
                    handle: row.handle,
                })
                .collect())
            })
            .await
    }

    pub async fn finish_local_workspace(
        &self,
        owner: &LocalOwner,
        intent: &LocalWorkspaceIntent,
        preparation: WorkspacePreparation,
    ) -> Result<(), StoreError> {
        let state = match preparation {
            WorkspacePreparation::Ready => "READY",
            WorkspacePreparation::Failed => "FAILED",
        };
        let mut lease = self
            .local_pool(owner)?
            .get()
            .await
            .map_err(StoreError::pool)?;
        lease.immediate_transaction::<_, StoreError, _>(async |connection| {
            let install = owner_installation(connection, owner).await?;
            let changed = diesel::sql_query(
                "UPDATE standalone_agent_workspaces SET state=CASE WHEN state='READY' THEN state ELSE ? END
                 WHERE agent_id=? AND EXISTS (
                   SELECT 1 FROM agents a WHERE a.id=agent_id AND a.owner_user_id=? AND a.computer_id=?
                 )",
            )
            .bind::<Text, _>(state)
            .bind::<IdentitySql, _>(intent.agent)
            .bind::<IdentitySql, _>(install.user_id)
            .bind::<IdentitySql, _>(install.computer_id)
            .execute(connection)
            .await?;
            if changed != 1 {
                return Err(StoreError::NotFound);
            }
            Ok(())
        }).await?;
        self.changes().publish(chapchoo_changes::Change::Reconcile);
        Ok(())
    }
}
