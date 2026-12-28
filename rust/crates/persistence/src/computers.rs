use chapchoo_crypto::{SecretDigest, VerifiedSystemOwner, payload_fingerprint};
use chapchoo_domain::{
    ActionAvailability, AgentPalette, ComputerActionContext, ComputerKind, ConnectionStatus,
    DesiredState, DockerDaemonId, Handle, LifecycleAction, LifecyclePhase, LifecycleProgress,
    NativeReservation, ObservedPower, PowerCapabilities, ProviderKind, ProviderSubstrate,
    SavedEnvironment,
};
use diesel::{
    OptionalExtension,
    sql_types::{BigInt, Binary, Bool, Nullable, Text},
};
use diesel_async::RunQueryDsl;
use std::{fmt, str::FromStr};

use crate::{
    Store, StoreError,
    entity_id::{EntityId, EntityKind, IdentitySql},
    models::authenticate,
    store::{Dialect, operation},
};

#[cfg(test)]
#[path = "computers/profile_tests.rs"]
mod profile_tests;

#[derive(Clone, diesel::QueryableByName)]
pub(crate) struct ProviderRow {
    #[diesel(sql_type = IdentitySql)]
    pub id: EntityId,
    #[diesel(sql_type = Text)]
    pub owner_kind: String,
    #[diesel(sql_type = Nullable<Text>)]
    pub system_owner_id: Option<String>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    pub user_owner_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    pub owner_team_id: Option<EntityId>,
    #[diesel(sql_type = Text)]
    pub name: String,
    #[diesel(sql_type = Text)]
    pub provider_kind: String,
    #[diesel(sql_type = Nullable<Text>)]
    pub docker_daemon_id: Option<String>,
    #[diesel(sql_type = Bool)]
    pub can_create: bool,
    #[diesel(sql_type = Bool)]
    pub can_start: bool,
    #[diesel(sql_type = Bool)]
    pub can_stop: bool,
    #[diesel(sql_type = Bool)]
    pub can_restart: bool,
}
impl fmt::Debug for ProviderRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProviderRow([REDACTED])")
    }
}

impl ProviderRow {
    pub(crate) fn substrate(&self) -> Result<ProviderSubstrate, StoreError> {
        match (
            self.provider_kind.parse::<ProviderKind>(),
            &self.docker_daemon_id,
        ) {
            (Ok(ProviderKind::Kubernetes), None) => Ok(ProviderSubstrate::Kubernetes),
            (Ok(ProviderKind::Docker), Some(daemon)) if self.owner_kind == "SYSTEM" => {
                Ok(ProviderSubstrate::Docker(
                    DockerDaemonId::parse(daemon.clone()).map_err(|_| StoreError::Integrity)?,
                ))
            }
            _ => Err(StoreError::Integrity),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ProviderCapabilities {
    pub create: bool,
    pub start: bool,
    pub stop: bool,
    pub restart: bool,
}

#[derive(Clone)]
pub struct ProviderChoice {
    pub id: String,
    pub name: String,
    pub kind: chapchoo_domain::ProviderKind,
}
impl fmt::Debug for ProviderChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProviderChoice([REDACTED])")
    }
}

pub struct ProviderIdentity {
    pub id: String,
    pub name: String,
    pub substrate: ProviderSubstrate,
}
impl fmt::Debug for ProviderIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProviderIdentity([REDACTED])")
    }
}

pub struct CreateCloudAgent {
    pub team_id: String,
    pub request_id: String,
    pub provider_id: String,
    pub name: String,
    pub profile: CreateAgentProfile,
    pub authentication_id: String,
}
#[derive(Debug)]
pub enum AgentEnvironment<'a> {
    Provider(&'a str),
    Mac(&'a MacComputerProof),
}

#[derive(Debug)]
pub struct MacComputerProof {
    pub continuity: SecretDigest,
    pub expected_computer_id: Option<String>,
}

#[derive(Debug)]
pub struct CreateServerAgent<'a> {
    pub team_id: &'a str,
    pub request_id: &'a str,
    pub environment: AgentEnvironment<'a>,
    pub name: &'a str,
    pub profile: &'a CreateAgentProfile,
    pub authentication_id: &'a str,
}

#[derive(Debug)]
pub struct MacAssignment {
    pub name: String,
    pub handle: String,
    pub team_id: String,
    pub agent_id: String,
    pub computer_id: String,
    pub workspace_ready: bool,
    pub execution_id: Option<String>,
}

#[derive(Debug)]
pub struct ServerAgentCreation {
    pub outcome: CreationOutcome,
    pub workspace_pending: bool,
}

#[derive(Debug, Clone)]
pub struct CreateAgentProfile {
    pub handle: String,
    pub image_id: String,
    pub palette_key: String,
}
#[derive(Debug, Clone)]
pub struct UpdateAgentProfile {
    pub name: String,
    pub image_id: String,
    pub palette_key: String,
}
impl fmt::Debug for CreateCloudAgent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CreateCloudAgent([REDACTED])")
    }
}

#[derive(Clone)]
pub struct ComputerSummary {
    pub id: String,
    pub owner_user_id: String,
    pub kind: ComputerKind,
    pub provider_id: Option<String>,
    pub desired: DesiredState,
    pub current_request_id: String,
    pub progress: LifecycleProgress,
    pub power: ObservedPower,
    pub last_known_power: ObservedPower,
    pub management: ConnectionStatus,
    pub power_observed_at: Option<i64>,
    pub saved_environment: SavedEnvironment,
    pub capabilities: PowerCapabilities,
    pub saved_environment_current: bool,
    pub preparation_retry_available: bool,
}
impl fmt::Debug for ComputerSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ComputerSummary([REDACTED])")
    }
}

impl ComputerSummary {
    pub fn action_availability(&self, action: LifecycleAction) -> ActionAvailability {
        let context = ComputerActionContext {
            desired: self.desired,
            power: self.power,
            management: self.management,
            capabilities: self.capabilities,
            lifecycle: Some(self.progress),
        };
        let available = context.power_action(action);
        if available == ActionAvailability::Available
            && action == LifecycleAction::Start
            && (self.saved_environment != SavedEnvironment::Verified
                || !self.saved_environment_current)
        {
            ActionAvailability::Blocked(
                chapchoo_domain::ActionBlockReason::SavedEnvironmentUnverified,
            )
        } else {
            available
        }
    }
}

#[derive(Clone)]
pub struct AgentSummary {
    pub id: String,
    pub team_id: String,
    pub name: String,
    pub handle: String,
    pub image_id: String,
    pub image_asset_key: String,
    pub palette_key: String,
    pub computer: ComputerSummary,
    pub authentication: Option<crate::AgentAuthenticationSelection>,
}
impl AgentSummary {
    pub(crate) fn require_profile(&self, expected: &UpdateAgentProfile) -> Result<(), StoreError> {
        if self.name == expected.name
            && self.image_id == expected.image_id
            && self.palette_key == expected.palette_key
        {
            Ok(())
        } else {
            Err(StoreError::Conflict)
        }
    }
}

impl fmt::Debug for AgentSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AgentSummary([REDACTED])")
    }
}

#[derive(Debug)]
pub enum CreationOutcome {
    Present(Box<AgentSummary>),
    Removed { assigned_agent_id: String },
}

pub struct LifecycleRequest {
    pub request_id: String,
    pub expected_request_id: String,
    pub action: LifecycleAction,
}
pub(crate) enum LifecycleAuthority<'a> {
    Owner { actor: &'a SecretDigest, now: i64 },
    WaitingInput(&'a str),
}
impl fmt::Debug for LifecycleRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LifecycleRequest([REDACTED])")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentRemoval {
    Removed,
    AlreadyRemoved,
}

#[derive(Debug, Clone)]
pub struct ProviderInventorySummary {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub capabilities: ProviderCapabilities,
}
#[derive(Debug)]
pub struct ComputerInventorySummary {
    pub computer: ComputerSummary,
    pub residual: bool,
    pub cleanup_completed_at: Option<i64>,
}
pub type ResourceCursor = NativeReservation;
#[derive(diesel::QueryableByName)]
struct CleanupSummary {
    #[diesel(sql_type=Nullable<BigInt>)]
    agent_removed_at: Option<i64>,
    #[diesel(sql_type=Nullable<BigInt>)]
    cleanup_completed_at: Option<i64>,
}

#[derive(diesel::QueryableByName)]
struct AgentTeamRow {
    #[diesel(sql_type = IdentitySql)]
    team_id: EntityId,
}

// Team mutations acquire this same Team lock. Read membership only after the
// lock is held so removal cannot race a private Agent admission.
macro_rules! admit_agent_team {
    ($connection:expr, $dialect:expr, $team:expr, $owner:expr) => {{
        let sql = match $dialect {
            Dialect::Postgres => "SELECT id AS team_id FROM teams WHERE id=? AND deletion_requested_at IS NULL FOR UPDATE",
            Dialect::Sqlite => "SELECT id AS team_id FROM teams WHERE id=? AND deletion_requested_at IS NULL",
        };
        let team = diesel::sql_query($dialect.query(sql))
            .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Team, $team)?)
            .get_result::<AgentTeamRow>($connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
        diesel::sql_query($dialect.query(
            "SELECT team_id FROM memberships WHERE team_id=? AND user_id=?",
        ))
        .bind::<IdentitySql, _>(team.team_id)
        .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, $owner)?)
        .get_result::<AgentTeamRow>($connection)
        .await
        .optional()?
        .ok_or(StoreError::NotFound)?;
    }};
}

#[derive(diesel::QueryableByName)]
pub(crate) struct CreationReceiptRow {
    #[diesel(sql_type = IdentitySql)]
    pub(crate) team_id: EntityId,
    #[diesel(sql_type = Binary)]
    pub(crate) payload_hash: Vec<u8>,
    #[diesel(sql_type = IdentitySql)]
    pub(crate) assigned_agent_id: EntityId,
}

macro_rules! lock_owned_agent_team {
    ($connection:expr, $dialect:expr, $agent:expr, $owner:expr) => {{
        let context = diesel::sql_query(
            $dialect.query("SELECT team_id FROM agents WHERE id=? AND owner_user_id=?"),
        )
        .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, $agent)?)
        .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, $owner)?)
        .get_result::<AgentTeamRow>($connection)
        .await
        .optional()?;
        if let Some(context) = context {
            admit_agent_team!(
                $connection,
                $dialect,
                &context.team_id.to_dto(EntityKind::Team),
                $owner
            );
        }
    }};
}

#[derive(diesel::QueryableByName)]
struct MacComputerBinding {
    #[diesel(sql_type = IdentitySql)]
    computer_id: EntityId,
}

#[derive(diesel::QueryableByName)]
pub(crate) struct Gate {
    #[diesel(sql_type=Bool)]
    pub(crate) paused: bool,
}

macro_rules! require_available {
 ($connection:expr,$dialect:expr,$computer:expr)=>{{
 if matches!($dialect,crate::store::Dialect::Postgres){
 diesel::sql_query($dialect.query("SELECT TRUE AS paused FROM computers WHERE id=? FOR UPDATE")).bind::<crate::entity_id::IdentitySql,_>($computer).get_result::<crate::computers::Gate>($connection).await?;
 }
 if diesel::sql_query($dialect.query("SELECT EXISTS(SELECT 1 FROM mac_workspace_moves WHERE computer_id=? AND NOT ended) AS paused")).bind::<crate::entity_id::IdentitySql,_>($computer).get_result::<crate::computers::Gate>($connection).await?.paused{return Err(crate::StoreError::InvalidTransition)}
 }};
}
pub(crate) use require_available;

macro_rules! mac_computer {
    ($connection:expr, $dialect:expr, $owner:expr, $mac:expr) => {{
        let expected = $mac.expected_computer_id.as_deref()
            .map(|id| EntityId::from_dto(EntityKind::Computer, id))
            .transpose()?;
        let bound = diesel::sql_query($dialect.query(
            "SELECT computer_id FROM mac_computer_bindings WHERE owner_user_id=? AND proof_digest=?",
        ))
        .bind::<IdentitySql, _>($owner)
        .bind::<Binary, _>($mac.continuity.as_bytes().as_slice())
        .get_result::<MacComputerBinding>($connection)
        .await
        .optional()?;
        if let Some(expected) = expected
            && bound.as_ref().map(|binding| binding.computer_id) != Some(expected)
        {
            return Err(StoreError::NotFound);
        }
        bound
    }};
}

#[derive(diesel::QueryableByName)]
struct MacWorkspaceState {
    #[diesel(sql_type = Text)]
    state: String,
    #[diesel(sql_type = Nullable<Binary>)]
    binding_digest: Option<Vec<u8>>,
}

macro_rules! mac_workspace_state {
    ($connection:expr, $dialect:expr, $agent:expr) => {{
        diesel::sql_query(
            $dialect
                .query("SELECT state,binding_digest FROM mac_agent_workspaces WHERE agent_id=?"),
        )
        .bind::<IdentitySql, _>($agent)
        .get_result::<MacWorkspaceState>($connection)
        .await?
    }};
}

pub(crate) mod integrations;

#[derive(diesel::QueryableByName)]
struct RemovedAgentRow {
    #[diesel(sql_type=Text)]
    current_request_id: String,
}
#[derive(diesel::QueryableByName)]
pub(crate) struct HandleExists {
    #[diesel(sql_type=Bool)]
    pub(crate) found: bool,
}
macro_rules! removed_agent_retry {
    ($connection:expr,$dialect:expr,$owner:expr,$agent:expr,$request:expr) => {{
        let row=diesel::sql_query($dialect.query("SELECT current_request_id FROM computers WHERE owner_user_id=? AND removed_agent_id=? AND desired_state='DELETING' AND agent_removed_at IS NOT NULL"))
            .bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::User, $owner)?)
            .bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::Agent, $agent)?)
            .get_result::<RemovedAgentRow>($connection).await.optional()?.ok_or(StoreError::NotFound)?;
        if row.current_request_id!=$request { return Err(StoreError::Conflict); }
        Ok(AgentRemoval::AlreadyRemoved)
    }};
}

#[derive(diesel::QueryableByName)]
pub(crate) struct AgentComputerRow {
    #[diesel(sql_type = Nullable<IdentitySql>)]
    agent_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    team_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<Text>)]
    name: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    handle: Option<String>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    profile_image_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<Text>)]
    profile_asset_key: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    palette_key: Option<String>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    selected_authentication_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<Text>)]
    selected_authentication_name: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    selected_authentication_kind: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    selection_request_id: Option<String>,
    #[diesel(sql_type = Nullable<BigInt>)]
    selected_at: Option<i64>,
    #[diesel(sql_type = IdentitySql)]
    id: EntityId,
    #[diesel(sql_type = IdentitySql)]
    owner_user_id: EntityId,
    #[diesel(sql_type = Text)]
    kind: String,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    provider_id: Option<EntityId>,
    #[diesel(sql_type = Text)]
    desired_state: String,
    #[diesel(sql_type = Text)]
    current_request_id: String,
    #[diesel(sql_type = Binary)]
    current_payload_hash: Vec<u8>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    current_execution_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    expected_old_execution_id: Option<EntityId>,
    #[diesel(sql_type = Text)]
    current_action: String,
    #[diesel(sql_type = Text)]
    current_phase: String,
    #[diesel(sql_type = Nullable<BigInt>)]
    initial_start_dispatch_at: Option<i64>,
    #[diesel(sql_type = Nullable<BigInt>)]
    prepare_admitted_at: Option<i64>,
    #[diesel(sql_type = Nullable<Bool>)]
    current_initial_allocation: Option<bool>,
    #[diesel(sql_type = Nullable<Bool>)]
    can_create: Option<bool>,
    #[diesel(sql_type = Text)]
    observed_power: String,
    #[diesel(sql_type = Nullable<BigInt>)]
    power_observed_at: Option<i64>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    power_source_connection_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    power_source_execution_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    environment_source_connection_id: Option<EntityId>,
    #[diesel(sql_type = Text)]
    saved_environment: String,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    provider_connection_id: Option<EntityId>,
    #[diesel(sql_type = Nullable<BigInt>)]
    provider_connection_expires_at: Option<i64>,
    #[diesel(sql_type = Nullable<BigInt>)]
    control_expires_at: Option<i64>,
    #[diesel(sql_type = Nullable<Bool>)]
    control_draining: Option<bool>,
    #[diesel(sql_type = Nullable<BigInt>)]
    management_key_valid_until: Option<i64>,
    #[diesel(sql_type = Nullable<Bool>)]
    can_start: Option<bool>,
    #[diesel(sql_type = Nullable<Bool>)]
    can_stop: Option<bool>,
    #[diesel(sql_type = Nullable<Bool>)]
    can_restart: Option<bool>,
}

const COMPUTER_PROJECTION: &str = "c.id,c.owner_user_id,c.kind,c.provider_id,c.desired_state,c.current_request_id,c.current_payload_hash,c.current_execution_id,c.expected_old_execution_id,c.current_action,c.current_phase,c.initial_start_dispatch_at,c.prepare_admitted_at,ce.initial_allocation AS current_initial_allocation,p.can_create,c.observed_power,c.power_observed_at,c.power_source_connection_id,c.power_source_execution_id,c.environment_source_connection_id,c.saved_environment,pc.connection_id AS provider_connection_id,pc.expires_at AS provider_connection_expires_at,ci.expires_at AS control_expires_at,ci.draining AS control_draining,CASE WHEN pk.revoked_at IS NOT NULL THEN NULL WHEN pc.credential_hash=pk.current_hash THEN pk.expires_at WHEN pc.credential_hash=pk.previous_hash THEN CASE WHEN pk.expires_at<pk.previous_valid_until THEN pk.expires_at ELSE pk.previous_valid_until END ELSE NULL END AS management_key_valid_until,p.can_start,p.can_stop,p.can_restart FROM computers c LEFT JOIN computer_executions ce ON ce.id=c.current_execution_id LEFT JOIN computer_providers p ON p.id=c.provider_id LEFT JOIN provider_connections pc ON pc.provider_id=c.provider_id LEFT JOIN control_instances ci ON ci.id=pc.control_id LEFT JOIN provider_keys pk ON pk.provider_id=c.provider_id";

pub(crate) fn agent_query() -> String {
    format!(
        "SELECT a.id AS agent_id,a.team_id,a.name,a.handle,a.profile_image_id,pi.asset_key AS profile_asset_key,a.palette_key,aa.id AS selected_authentication_id,aa.name AS selected_authentication_name,aa.kind AS selected_authentication_kind,aas.current_request_id AS selection_request_id,aas.selected_at,{COMPUTER_PROJECTION} JOIN agents a ON a.computer_id=c.id JOIN profile_images pi ON pi.id=a.profile_image_id JOIN memberships am ON am.team_id=a.team_id AND am.user_id=a.owner_user_id LEFT JOIN agent_authentication_selections aas ON aas.agent_id=a.id LEFT JOIN external_authentications aa ON aa.id=aas.authentication_id AND (aa.owner_user_id=a.owner_user_id OR aa.owner_team_id=a.team_id)"
    )
}

impl AgentComputerRow {
    fn management_active(&self, now: i64) -> bool {
        self.provider_connection_id.is_some()
            && self
                .provider_connection_expires_at
                .is_some_and(|expiry| expiry > now)
            && self.control_expires_at.is_some_and(|expiry| expiry > now)
            && self.control_draining == Some(false)
            && self
                .management_key_valid_until
                .is_some_and(|expiry| expiry > now)
    }

    fn current_power(&self, now: i64) -> Result<ObservedPower, StoreError> {
        let raw =
            ObservedPower::from_str(&self.observed_power).map_err(|_| StoreError::Integrity)?;
        if !self.management_active(now)
            || self.power_observed_at.is_none()
            || self.power_source_connection_id != self.provider_connection_id
            || self.power_source_execution_id != self.current_execution_id
        {
            return Ok(ObservedPower::Unknown);
        }
        match (raw, self.current_execution_id.is_some()) {
            (ObservedPower::Running, false) => Ok(ObservedPower::Unknown),
            _ => Ok(raw),
        }
    }

    pub(crate) fn summary(self, now: i64) -> Result<AgentSummary, StoreError> {
        let computer = self.computer_summary(now)?;
        let authentication = match (
            self.selected_authentication_id,
            self.selected_authentication_name,
            self.selected_authentication_kind,
            self.selection_request_id,
            self.selected_at,
        ) {
            (None, None, None, None, None) => None,
            (Some(id), Some(name), Some(kind), Some(request_id), Some(selected_at)) => {
                Some(crate::AgentAuthenticationSelection {
                    authentication_id: id.to_dto(EntityKind::Authentication),
                    name,
                    kind: crate::AuthenticationKind::parse(&kind)?,
                    request_id,
                    selected_at,
                })
            }
            _ => return Err(StoreError::Integrity),
        };
        let handle = self.handle.ok_or(StoreError::Integrity)?;
        let palette_key = self.palette_key.ok_or(StoreError::Integrity)?;
        let image_asset_key = self.profile_asset_key.ok_or(StoreError::Integrity)?;
        Handle::parse(&handle).map_err(|_| StoreError::Integrity)?;
        AgentPalette::parse(&palette_key).map_err(|_| StoreError::Integrity)?;
        if !crate::profile_catalogue::valid_asset_key(&image_asset_key) {
            return Err(StoreError::Integrity);
        }
        Ok(AgentSummary {
            id: self
                .agent_id
                .ok_or(StoreError::Integrity)?
                .to_dto(EntityKind::Agent),
            team_id: self
                .team_id
                .ok_or(StoreError::Integrity)?
                .to_dto(EntityKind::Team),
            name: self.name.ok_or(StoreError::Integrity)?,
            handle,
            image_id: self
                .profile_image_id
                .ok_or(StoreError::Integrity)?
                .to_dto(EntityKind::ProfileImage),
            palette_key,
            image_asset_key,
            computer,
            authentication,
        })
    }

    fn computer_summary(&self, now: i64) -> Result<ComputerSummary, StoreError> {
        let parsed = |error| {
            let _ = error;
            StoreError::Integrity
        };
        let saved_environment = match self.saved_environment.as_str() {
            "VERIFIED" => SavedEnvironment::Verified,
            "MISSING" => SavedEnvironment::Missing,
            "UNKNOWN" => SavedEnvironment::Unknown,
            _ => return Err(StoreError::Integrity),
        };
        let management = if self.management_active(now) {
            ConnectionStatus::Connected
        } else {
            ConnectionStatus::Disconnected
        };
        let power = self.current_power(now)?;
        let stop_predecessor = self.current_action == "STOP";
        let retiring_old_execution = self.current_execution_id.is_some()
            && self.current_execution_id == self.expected_old_execution_id;
        let action =
            if stop_predecessor && self.desired_state == "RUNNING" && !retiring_old_execution {
                LifecycleAction::Start
            } else {
                LifecycleAction::from_str(&self.current_action).map_err(parsed)?
            };
        Ok(ComputerSummary {
            preparation_retry_available: self.kind == "CLOUD"
                && self.desired_state == "RUNNING"
                && !(stop_predecessor && retiring_old_execution)
                && self.current_phase == "BLOCKED"
                && self.current_execution_id.is_some()
                && self.prepare_admitted_at.is_none()
                && (if self.current_initial_allocation == Some(true) {
                    self.can_create
                } else {
                    self.can_start
                }) == Some(true)
                && management == ConnectionStatus::Connected,
            id: self.id.to_dto(EntityKind::Computer),
            owner_user_id: self.owner_user_id.to_dto(EntityKind::User),
            kind: ComputerKind::from_str(&self.kind).map_err(parsed)?,
            provider_id: self.provider_id.map(|id| id.to_dto(EntityKind::Provider)),
            desired: DesiredState::from_str(&self.desired_state).map_err(parsed)?,
            current_request_id: self.current_request_id.clone(),
            progress: LifecycleProgress {
                action,
                phase: LifecyclePhase::from_str(&self.current_phase).map_err(parsed)?,
                initial_start_dispatch_ms: self.initial_start_dispatch_at,
            },
            power,
            last_known_power: ObservedPower::from_str(&self.observed_power).map_err(parsed)?,
            management,
            power_observed_at: self.power_observed_at,
            saved_environment,
            capabilities: PowerCapabilities {
                start: self.can_start.unwrap_or(false),
                stop: self.can_stop.unwrap_or(false),
                restart: self.can_restart.unwrap_or(false),
            },
            saved_environment_current: self.environment_source_connection_id.is_some()
                && self.environment_source_connection_id == self.provider_connection_id,
        })
    }
}

pub(crate) fn provider_lock(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Postgres => "SELECT * FROM computer_providers WHERE id=? FOR NO KEY UPDATE",
        Dialect::Sqlite => "SELECT * FROM computer_providers WHERE id=?",
    }
}

pub(crate) fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}
pub(crate) fn valid_name(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 256 && !value.chars().any(char::is_control)
}

macro_rules! available_provider {
    ($connection:expr, $dialect:expr, $provider:expr, $owner:expr, $now:expr) => {{
        let q = $dialect.query("SELECT p.* FROM computer_providers p JOIN provider_keys k ON k.provider_id=p.id JOIN provider_connections pc ON pc.provider_id=p.id JOIN control_instances ci ON ci.id=pc.control_id WHERE p.id=? AND (p.owner_kind='SYSTEM' OR p.user_owner_id=?) AND (p.provider_kind='KUBERNETES' OR (p.owner_kind='SYSTEM' AND p.docker_daemon_id IS NOT NULL)) AND p.can_create=TRUE AND k.revoked_at IS NULL AND k.expires_at>? AND pc.expires_at>? AND ci.expires_at>? AND ci.draining=FALSE AND (pc.credential_hash=k.current_hash OR (pc.credential_hash=k.previous_hash AND k.previous_valid_until>?))");
        diesel::sql_query(q).bind::<IdentitySql,_>(*$provider).bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::User,$owner)?)
            .bind::<BigInt,_>($now).bind::<BigInt,_>($now).bind::<BigInt,_>($now).bind::<BigInt,_>($now)
            .get_result::<ProviderRow>($connection).await.optional()?.ok_or(StoreError::InvalidTransition)?
    }};
}

impl Store {
    pub async fn provider_inventory(
        &self,
        actor: &SecretDigest,
        after: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<Vec<ProviderInventorySummary>, StoreError> {
        if !(1..=50).contains(&limit) || after.is_some_and(|id| !valid_id(id)) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            if !user.is_admin {
                return Err(StoreError::Forbidden);
            }
            let rows = diesel::sql_query(dialect.query(
                "SELECT * FROM computer_providers WHERE (? IS NULL OR id>?) ORDER BY id LIMIT ?",
            ))
            .bind::<Nullable<IdentitySql>, _>(
                after
                    .map(|id| EntityId::from_dto(EntityKind::Provider, id))
                    .transpose()?,
            )
            .bind::<Nullable<IdentitySql>, _>(
                after
                    .map(|id| EntityId::from_dto(EntityKind::Provider, id))
                    .transpose()?,
            )
            .bind::<BigInt, _>(limit)
            .load::<ProviderRow>(connection)
            .await?;
            rows.into_iter()
                .map(|row| {
                    Ok(ProviderInventorySummary {
                        id: row.id.to_dto(EntityKind::Provider),
                        name: row.name,
                        kind: row
                            .provider_kind
                            .parse()
                            .map_err(|_| StoreError::Integrity)?,
                        capabilities: ProviderCapabilities {
                            create: row.can_create,
                            start: row.can_start,
                            stop: row.can_stop,
                            restart: row.can_restart,
                        },
                    })
                })
                .collect()
        })
    }
    pub async fn computer_inventory(
        &self,
        actor: &SecretDigest,
        provider: &str,
        after: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<Vec<ComputerInventorySummary>, StoreError> {
        if !valid_id(provider)
            || !(1..=50).contains(&limit)
            || after.is_some_and(|id| !valid_id(id))
        {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let directory_now = crate::directory::database_now!(connection, dialect);
            if !user.is_admin {
                return Err(StoreError::Forbidden);
            }
            // Reuse the evidence projection without private live Agent data.
            // Residual Computers remain independently discoverable.
            let query = format!(
                "SELECT NULL AS agent_id,NULL AS team_id,NULL AS name,NULL AS handle,NULL AS profile_image_id,NULL AS profile_asset_key,NULL AS palette_key,NULL AS selected_authentication_id,NULL AS selected_authentication_name,NULL AS selected_authentication_kind,NULL AS selection_request_id,NULL AS selected_at,{COMPUTER_PROJECTION}"
            );
            let query = format!(
                "{query} WHERE c.provider_id=? AND (? IS NULL OR c.id>?) ORDER BY c.id LIMIT ?"
            );
            let rows = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Provider, provider)?)
                .bind::<Nullable<IdentitySql>, _>(
                    after
                        .map(|id| EntityId::from_dto(EntityKind::Computer, id))
                        .transpose()?,
                )
                .bind::<Nullable<IdentitySql>, _>(
                    after
                        .map(|id| EntityId::from_dto(EntityKind::Computer, id))
                        .transpose()?,
                )
                .bind::<BigInt, _>(limit)
                .load::<AgentComputerRow>(connection)
                .await?;
            let mut result = Vec::with_capacity(rows.len());
            for row in rows {
                let cleanup = diesel::sql_query(dialect.query(
                    "SELECT agent_removed_at,cleanup_completed_at FROM computers WHERE id=?",
                ))
                .bind::<IdentitySql, _>(row.id)
                .get_result::<CleanupSummary>(connection)
                .await?;
                result.push(ComputerInventorySummary {
                    computer: row.computer_summary(directory_now)?,
                    residual: cleanup.agent_removed_at.is_some(),
                    cleanup_completed_at: cleanup.cleanup_completed_at,
                });
            }
            Ok(result)
        })
    }
    pub async fn resource_inventory(
        &self,
        actor: &SecretDigest,
        computer: &str,
        after: Option<&ResourceCursor>,
        limit: i64,
        now: i64,
    ) -> Result<Vec<crate::ManagedResource>, StoreError> {
        if !valid_id(computer) || !(1..=20).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            if !user.is_admin {
                return Err(StoreError::Forbidden);
            }
            let (kind, native_scope, name) = after.map_or(("", "", ""), |c| {
                (c.kind().as_str(), c.scope().as_str(), c.name())
            });
            diesel::sql_query(dialect.query("SELECT * FROM computer_resources WHERE computer_id=? AND (resource_kind>? OR (resource_kind=? AND native_scope>?) OR (resource_kind=? AND native_scope=? AND name>?)) ORDER BY resource_kind,native_scope,name LIMIT ?"))
                .bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::Computer,computer)?).bind::<Text,_>(kind).bind::<Text,_>(kind).bind::<Text,_>(native_scope).bind::<Text,_>(kind).bind::<Text,_>(native_scope).bind::<Text,_>(name).bind::<BigInt,_>(limit).load::<crate::native_resources::ResourceRow>(connection).await?
                .into_iter().map(crate::ManagedResource::try_from).collect()
        })
    }
    pub async fn configure_system_provider(
        &self,
        proof: &VerifiedSystemOwner,
        name: &str,
        capabilities: ProviderCapabilities,
        substrate: &ProviderSubstrate,
        now: i64,
    ) -> Result<(), StoreError> {
        if !valid_name(name) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, notify Catalog, |connection, dialect| {
            let assigned = EntityId::generate(now)?;
            diesel::sql_query(dialect.query("INSERT INTO computer_providers(id,registration_key,owner_kind,system_owner_id,name,provider_kind,docker_daemon_id,can_create,can_start,can_stop,can_restart,created_at) VALUES(?,?,'SYSTEM',?,?,?,?,?,?,?,?,?) ON CONFLICT(registration_key) DO NOTHING"))
                .bind::<IdentitySql,_>(assigned).bind::<Text,_>(proof.provider_id())
                .bind::<Text,_>(proof.owner_id()).bind::<Text,_>(name)
                .bind::<Text,_>(substrate.kind().as_str()).bind::<Nullable<Text>,_>(substrate.docker_daemon_id())
                .bind::<Bool,_>(capabilities.create).bind::<Bool,_>(capabilities.start)
                .bind::<Bool,_>(capabilities.stop).bind::<Bool,_>(capabilities.restart)
                .bind::<BigInt,_>(now).execute(connection).await?;
            let query = match dialect {
                Dialect::Postgres => {
                    "SELECT * FROM computer_providers WHERE registration_key=? FOR NO KEY UPDATE"
                }
                Dialect::Sqlite => "SELECT * FROM computer_providers WHERE registration_key=?",
            };
            let existing = diesel::sql_query(dialect.query(query))
                .bind::<Text, _>(proof.provider_id())
                .get_result::<ProviderRow>(connection)
                .await?;
            if existing.owner_kind != "SYSTEM"
                || existing.system_owner_id.as_deref() != Some(proof.owner_id())
            {
                return Err(StoreError::Forbidden);
            }
            if existing.provider_kind != substrate.kind().as_str()
                || existing
                    .docker_daemon_id
                    .as_deref()
                    .is_some_and(|bound| Some(bound) != substrate.docker_daemon_id())
            {
                return Err(StoreError::Conflict);
            }
            // The same scoped lock binds a previously unbound Docker target;
            // metadata updates can neither substitute nor clear that binding.
            diesel::sql_query(dialect.query("UPDATE computer_providers SET name=?,can_create=?,can_start=?,can_stop=?,can_restart=?,docker_daemon_id=COALESCE(docker_daemon_id,?) WHERE id=?"))
                    .bind::<Text,_>(name).bind::<Bool,_>(capabilities.create).bind::<Bool,_>(capabilities.start).bind::<Bool,_>(capabilities.stop).bind::<Bool,_>(capabilities.restart).bind::<Nullable<Text>,_>(substrate.docker_daemon_id()).bind::<IdentitySql,_>(existing.id).execute(connection).await?;
            Ok(())
        })
    }

    pub async fn available_providers(
        &self,
        actor: &SecretDigest,
        after: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<Vec<ProviderChoice>, StoreError> {
        if !(1..=100).contains(&limit) || after.is_some_and(|id| !valid_id(id)) {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let directory_now = crate::directory::database_now!(connection, dialect);
            let q = dialect.query("SELECT p.* FROM computer_providers p JOIN provider_keys k ON k.provider_id=p.id JOIN provider_connections pc ON pc.provider_id=p.id JOIN control_instances ci ON ci.id=pc.control_id WHERE (p.owner_kind='SYSTEM' OR p.user_owner_id=?) AND (p.provider_kind='KUBERNETES' OR (p.owner_kind='SYSTEM' AND p.docker_daemon_id IS NOT NULL)) AND p.can_create=TRUE AND k.revoked_at IS NULL AND k.expires_at>? AND pc.expires_at>? AND ci.expires_at>? AND ci.draining=FALSE AND (pc.credential_hash=k.current_hash OR (pc.credential_hash=k.previous_hash AND k.previous_valid_until>?)) AND (? IS NULL OR p.id>?) ORDER BY p.id LIMIT ?");
            let rows = diesel::sql_query(q)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .bind::<BigInt, _>(directory_now)
                .bind::<BigInt, _>(directory_now)
                .bind::<BigInt, _>(directory_now)
                .bind::<BigInt, _>(directory_now)
                .bind::<Nullable<IdentitySql>, _>(
                    after
                        .map(|id| EntityId::from_dto(EntityKind::Provider, id))
                        .transpose()?,
                )
                .bind::<Nullable<IdentitySql>, _>(
                    after
                        .map(|id| EntityId::from_dto(EntityKind::Provider, id))
                        .transpose()?,
                )
                .bind::<BigInt, _>(limit)
                .load::<ProviderRow>(connection)
                .await?;
            rows.into_iter()
                .map(|row| {
                    let kind = row.substrate()?.kind();
                    Ok(ProviderChoice {
                        id: row.id.to_dto(EntityKind::Provider),
                        name: row.name,
                        kind,
                    })
                })
                .collect()
        })
    }

    pub async fn create_cloud_agent(
        &self,
        actor: &SecretDigest,
        draft: &CreateCloudAgent,
        now: i64,
    ) -> Result<CreationOutcome, StoreError> {
        Ok(self
            .create_server_agent(
                actor,
                &CreateServerAgent {
                    team_id: &draft.team_id,
                    request_id: &draft.request_id,
                    environment: AgentEnvironment::Provider(&draft.provider_id),
                    name: &draft.name,
                    profile: &draft.profile,
                    authentication_id: &draft.authentication_id,
                },
                now,
            )
            .await?
            .outcome)
    }

    pub async fn create_server_agent(
        &self,
        actor: &SecretDigest,
        draft: &CreateServerAgent<'_>,
        now: i64,
    ) -> Result<ServerAgentCreation, StoreError> {
        if !valid_id(draft.request_id) || !valid_name(draft.name) {
            return Err(StoreError::InvalidInput);
        }
        Handle::parse(&draft.profile.handle).map_err(|_| StoreError::InvalidInput)?;
        AgentPalette::parse(&draft.profile.palette_key).map_err(|_| StoreError::InvalidInput)?;
        let team = EntityId::from_dto(EntityKind::Team, draft.team_id)?;
        let image = EntityId::from_dto(EntityKind::ProfileImage, &draft.profile.image_id)?;
        let authentication =
            EntityId::from_dto(EntityKind::Authentication, draft.authentication_id)?;
        let (purpose, target) = match draft.environment {
            AgentEnvironment::Provider(provider) => ("create-cloud-agent", provider.as_bytes()),
            AgentEnvironment::Mac(mac) => {
                ("create-mac-agent", mac.continuity.as_bytes().as_slice())
            }
        };
        let fingerprint = payload_fingerprint(
            purpose,
            &[
                draft.team_id.as_bytes(),
                target,
                draft.name.as_bytes(),
                draft.profile.handle.as_bytes(),
                draft.profile.image_id.as_bytes(),
                draft.profile.palette_key.as_bytes(),
                draft.authentication_id.as_bytes(),
            ],
        );
        operation!(self, notify_user owner_change, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let directory_now = crate::directory::database_now!(connection, dialect);
            owner_change = Some(user.id.clone());
            admit_agent_team!(connection, dialect, draft.team_id, &user.id);
            let owner = EntityId::from_dto(EntityKind::User, &user.id)?;
            if let Some(receipt) = diesel::sql_query(dialect.query("SELECT team_id,payload_hash,assigned_agent_id FROM agent_creation_receipts WHERE owner_user_id=? AND request_id=?"))
                .bind::<IdentitySql,_>(owner).bind::<Text,_>(draft.request_id).get_result::<CreationReceiptRow>(connection).await.optional()? {
                if receipt.team_id != team || receipt.payload_hash != fingerprint { return Err(StoreError::Conflict); }
                let query = format!("{} WHERE a.id=? AND a.owner_user_id=?", agent_query());
                let current = diesel::sql_query(dialect.query(&query)).bind::<IdentitySql,_>(receipt.assigned_agent_id).bind::<IdentitySql,_>(owner).get_result::<AgentComputerRow>(connection).await.optional()?;
                let Some(current) = current else {
                    return Ok(ServerAgentCreation {
                        outcome: CreationOutcome::Removed {
                            assigned_agent_id: receipt.assigned_agent_id.to_dto(EntityKind::Agent),
                        },
                        workspace_pending: false,
                    });
                };
                let workspace_pending = if let AgentEnvironment::Mac(mac) = draft.environment {
                    let bound = mac_computer!(connection, dialect, owner, mac)
                        .ok_or(StoreError::Conflict)?;
                    if bound.computer_id != current.id {
                        return Err(StoreError::Conflict);
                    }
                    mac_workspace_state!(connection, dialect, receipt.assigned_agent_id).state != "READY"
                } else {
                    false
                };
                return Ok(ServerAgentCreation {
                    outcome: CreationOutcome::Present(Box::new(current.summary(directory_now)?)),
                    workspace_pending,
                });
            }
            // Receipt replay needs no surviving catalogue entry. New creation
            // locks the eligible reference before Provider/Computer admission.
            let reference_sql = match dialect {
                Dialect::Postgres => {
                    "SELECT id FROM external_authentications WHERE id=? AND (owner_user_id=? OR owner_team_id=?) FOR UPDATE"
                }
                Dialect::Sqlite => {
                    "SELECT id FROM external_authentications WHERE id=? AND (owner_user_id=? OR owner_team_id=?)"
                }
            };
            diesel::sql_query(dialect.query(reference_sql))
                .bind::<IdentitySql, _>(authentication)
                .bind::<IdentitySql, _>(owner)
                .bind::<IdentitySql, _>(team)
                .get_result::<crate::external_auth::AuthenticationLock>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let image_row = diesel::sql_query(
                dialect.query("SELECT * FROM profile_images WHERE id=? AND item_type='AGENT'"),
            )
            .bind::<IdentitySql, _>(image)
            .get_result::<crate::profile_catalogue::CatalogueRow>(connection)
            .await
            .optional()?
            .ok_or(StoreError::InvalidInput)?;
            image_row.validate()?;
            let agent = EntityId::generate(now)?;
            let (computer, kind) = match draft.environment {
                AgentEnvironment::Provider(provider_id) => {
                    let target_provider = EntityId::from_dto(EntityKind::Provider, provider_id)?;
                    let provider = diesel::sql_query(dialect.query(provider_lock(dialect)))
                        .bind::<IdentitySql, _>(target_provider)
                        .get_result::<ProviderRow>(connection)
                        .await
                        .optional()?
                        .ok_or(StoreError::InvalidTransition)?;
                    if !provider.can_create
                        || (provider.owner_kind != "SYSTEM"
                            && provider.user_owner_id
                                != Some(EntityId::from_dto(EntityKind::User, &user.id)?))
                    {
                        return Err(StoreError::InvalidTransition);
                    }
                    let _eligible =
                        available_provider!(connection, dialect, &provider.id, &user.id, directory_now);
                    let _ = provider
                        .substrate()
                        .map_err(|_| StoreError::InvalidTransition)?;
                    let computer = EntityId::generate(now)?;
                    diesel::sql_query(dialect.query("INSERT INTO computers(id,owner_user_id,kind,provider_id,desired_state,current_request_id,current_payload_hash,current_action,current_phase,created_at) VALUES(?,?,'CLOUD',?,'RUNNING',?,?,'CREATE','ACCEPTED',?)"))
                        .bind::<IdentitySql,_>(computer).bind::<IdentitySql,_>(owner).bind::<IdentitySql,_>(target_provider).bind::<Text,_>(draft.request_id).bind::<Binary,_>(fingerprint.as_slice()).bind::<BigInt,_>(now).execute(connection).await?;
                    (computer, ComputerKind::Cloud)
                }
                AgentEnvironment::Mac(mac) => {
                    let computer = match mac_computer!(connection, dialect, owner, mac) {
                        Some(binding) => binding.computer_id,
                        None => {
                            let computer = EntityId::generate(now)?;
                            let fingerprint = payload_fingerprint("mac-computer", &[]);
                            diesel::sql_query(dialect.query("INSERT INTO computers(id,owner_user_id,kind,desired_state,current_request_id,current_payload_hash,current_action,current_phase,created_at) VALUES(?,?,'LOCAL','STOPPED','mac-assignment',?,'CREATE','COMPLETED',?)"))
                                .bind::<IdentitySql,_>(computer).bind::<IdentitySql,_>(owner)
                                .bind::<Binary,_>(fingerprint.as_slice()).bind::<BigInt,_>(now)
                                .execute(connection).await?;
                            diesel::sql_query(dialect.query("INSERT INTO mac_computer_bindings(computer_id,owner_user_id,proof_digest) VALUES(?,?,?)"))
                                .bind::<IdentitySql,_>(computer).bind::<IdentitySql,_>(owner)
                                .bind::<Binary,_>(mac.continuity.as_bytes().as_slice())
                                .execute(connection).await?;
                            computer
                        }
                    };
                    require_available!(connection,dialect,computer);
                    (computer, ComputerKind::Local)
                }
            };
            diesel::sql_query(dialect.query("INSERT INTO agents(id,owner_user_id,team_id,name,computer_id,computer_kind,created_at,handle,profile_image_id,palette_key) VALUES(?,?,?,?,?,?,?,?,?,?)"))
                .bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(owner).bind::<IdentitySql,_>(team).bind::<Text,_>(draft.name).bind::<IdentitySql,_>(computer)
                .bind::<Text,_>(kind.as_str()).bind::<BigInt,_>(now).bind::<Text,_>(&draft.profile.handle).bind::<IdentitySql,_>(image).bind::<Text,_>(&draft.profile.palette_key)
                .execute(connection).await.map_err(|error|StoreError::unique_field(error,"agents_handle_key","agents.handle",StoreError::HandleConflict))?;
            let workspace_pending = kind == ComputerKind::Local;
            if workspace_pending {
                diesel::sql_query(dialect.query("INSERT INTO mac_agent_workspaces(agent_id,computer_id,state) VALUES(?,?,'PENDING')"))
                    .bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(computer).execute(connection).await?;
            }
            diesel::sql_query(dialect.query("INSERT INTO agent_creation_receipts(owner_user_id,team_id,request_id,payload_hash,assigned_agent_id) VALUES(?,?,?,?,?)"))
                .bind::<IdentitySql,_>(owner).bind::<IdentitySql,_>(team).bind::<Text,_>(draft.request_id).bind::<Binary,_>(fingerprint.as_slice()).bind::<IdentitySql,_>(agent).execute(connection).await?;
            diesel::sql_query(dialect.query("INSERT INTO agent_authentication_selections(agent_id,authentication_id,current_request_id,selected_at) VALUES(?,?,?,?)"))
                .bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(authentication).bind::<Text,_>(draft.request_id).bind::<BigInt,_>(now).execute(connection).await?;
            let query = format!("{} WHERE a.id=? AND a.owner_user_id=?", agent_query());
            let row = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .get_result::<AgentComputerRow>(connection)
                .await?;
            Ok(ServerAgentCreation {
                outcome: CreationOutcome::Present(Box::new(row.summary(directory_now)?)),
                workspace_pending,
            })
        })
    }

    pub async fn mac_assignments(
        &self,
        actor: &SecretDigest,
        mac: &MacComputerProof,
        after: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<Vec<MacAssignment>, StoreError> {
        if !(1..=100).contains(&limit) {
            return Err(StoreError::InvalidInput);
        }
        let after = after
            .map(|id| EntityId::from_dto(EntityKind::Agent, id))
            .transpose()?;
        #[derive(diesel::QueryableByName)]
        struct Assignment {
            #[diesel(sql_type=Text)]
            name: String,
            #[diesel(sql_type=Text)]
            handle: String,
            #[diesel(sql_type=IdentitySql)]
            team_id: EntityId,
            #[diesel(sql_type = IdentitySql)]
            agent_id: EntityId,
            #[diesel(sql_type = Text)]
            state: String,
            #[diesel(sql_type = Nullable<IdentitySql>)]
            execution_id: Option<EntityId>,
        }
        operation!(self, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let owner = EntityId::from_dto(EntityKind::User, &user.id)?;
            let Some(bound) = mac_computer!(connection, dialect, owner, mac) else {
                return Ok(Vec::new());
            };
            let rows = diesel::sql_query(dialect.query(
                "SELECT w.agent_id,w.state,x.execution_id,a.name,a.handle,a.team_id
                 FROM mac_agent_workspaces w JOIN agents a ON a.id=w.agent_id
                 JOIN teams t ON t.id=a.team_id AND t.deletion_requested_at IS NULL
                 JOIN memberships m ON m.team_id=a.team_id AND m.user_id=a.owner_user_id
                 LEFT JOIN local_agent_executions x ON x.agent_id=a.id
                 WHERE w.computer_id=? AND a.owner_user_id=? AND (? IS NULL OR a.id>?)
                 ORDER BY a.id LIMIT ?",
            ))
            .bind::<IdentitySql, _>(bound.computer_id)
            .bind::<IdentitySql, _>(owner)
            .bind::<Nullable<IdentitySql>, _>(after)
            .bind::<Nullable<IdentitySql>, _>(after)
            .bind::<BigInt, _>(limit)
            .load::<Assignment>(connection)
            .await?;
            Ok(rows
                .into_iter()
                .map(|row| MacAssignment {
                    name: row.name,
                    handle: row.handle,
                    team_id: row.team_id.to_dto(EntityKind::Team),
                    agent_id: row.agent_id.to_dto(EntityKind::Agent),
                    computer_id: bound.computer_id.to_dto(EntityKind::Computer),
                    workspace_ready: row.state == "READY",
                    execution_id: row.execution_id.map(|id| id.to_dto(EntityKind::Execution)),
                })
                .collect())
        })
    }

    /// Publish the exact workspace result from the assigned Mac.
    pub async fn finish_mac_workspace(
        &self,
        actor: &SecretDigest,
        mac: &MacComputerProof,
        agent_id: &str,
        secret: Option<&[u8; 32]>,
        now: i64,
    ) -> Result<AgentSummary, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        operation!(self, notify Agent(agent_id), |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            lock_owned_agent_team!(connection, dialect, agent_id, &user.id);
            let owner = EntityId::from_dto(EntityKind::User, &user.id)?;
            let bound =
                mac_computer!(connection, dialect, owner, mac).ok_or(StoreError::NotFound)?;
            let query = format!(
                "{} WHERE a.id=? AND a.owner_user_id=? AND a.computer_id=?",
                agent_query()
            );
            let row = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(owner)
                .bind::<IdentitySql, _>(bound.computer_id)
                .get_result::<AgentComputerRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let installation = diesel::sql_query(crate::installation_identity::SELECT_FINGERPRINT).get_result::<crate::installation_identity::FingerprintRow>(connection).await?.value().map_err(|_|StoreError::Integrity)?;
            let binding_digest = secret.map(|key| assignment_digest(&installation,&user.id,bound.computer_id,agent_id,key));
            let current = mac_workspace_state!(connection, dialect, agent);
            if current.state == "READY" {
                if let Some(expected) = binding_digest
                    && current.binding_digest.as_deref() != Some(expected.as_slice())
                {
                    return Err(StoreError::Conflict);
                }
            } else {
                let state = if binding_digest.is_some() { "READY" } else { "FAILED" };
                diesel::sql_query(dialect.query("UPDATE mac_agent_workspaces SET state=?,binding_digest=? WHERE agent_id=? AND computer_id=?"))
                    .bind::<Text,_>(state)
                    .bind::<Nullable<Binary>,_>(binding_digest.as_ref().map(|value| value.as_slice()))
                    .bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(bound.computer_id)
                    .execute(connection).await?;
            }
            row.summary(now)
        })
    }

    pub async fn agent(
        &self,
        actor: &SecretDigest,
        agent_id: &str,
        now: i64,
    ) -> Result<AgentSummary, StoreError> {
        operation!(self, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let directory_now = crate::directory::database_now!(connection, dialect);
            lock_owned_agent_team!(connection, dialect, agent_id, &user.id);
            let query = format!("{} WHERE a.id=? AND a.owner_user_id=?", agent_query());
            diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .get_result::<AgentComputerRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?
                .summary(directory_now)
        })
    }

    /// Availability is a snapshot; the unique index decides final admission.
    pub async fn agent_handle_available(
        &self,
        actor: &SecretDigest,
        team_id: &str,
        candidate: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        Handle::parse(candidate).map_err(|_| StoreError::InvalidInput)?;
        operation!(self, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            admit_agent_team!(connection, dialect, team_id, &user.id);
            let found = diesel::sql_query(
                dialect.query("SELECT EXISTS(SELECT 1 FROM agents WHERE handle=?) AS found"),
            )
            .bind::<Text, _>(candidate)
            .get_result::<HandleExists>(connection)
            .await?;
            Ok(!found.found)
        })
    }

    pub async fn agent_in_team(
        &self,
        actor: &SecretDigest,
        team_id: &str,
        handle: &str,
        now: i64,
    ) -> Result<AgentSummary, StoreError> {
        Handle::parse(handle).map_err(|_| StoreError::InvalidInput)?;
        let team = EntityId::from_dto(EntityKind::Team, team_id)?;
        operation!(self, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let directory_now = crate::directory::database_now!(connection, dialect);
            admit_agent_team!(connection, dialect, team_id, &user.id);
            let query = format!(
                "{} WHERE a.team_id=? AND a.handle=? AND a.owner_user_id=?",
                agent_query()
            );
            diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(team)
                .bind::<Text, _>(handle)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .get_result::<AgentComputerRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?
                .summary(directory_now)
        })
    }

    pub async fn update_agent_profile(
        &self,
        actor: &SecretDigest,
        agent_id: &str,
        profile: &UpdateAgentProfile,
        expected: &UpdateAgentProfile,
        now: i64,
    ) -> Result<AgentSummary, StoreError> {
        if !valid_name(&profile.name) {
            return Err(StoreError::InvalidInput);
        }
        AgentPalette::parse(&profile.palette_key).map_err(|_| StoreError::InvalidInput)?;
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let image = EntityId::from_dto(EntityKind::ProfileImage, &profile.image_id)?;
        operation!(self, notify Agent(agent_id), |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let directory_now = crate::directory::database_now!(connection, dialect);
            lock_owned_agent_team!(connection, dialect, agent_id, &user.id);
            let owner = EntityId::from_dto(EntityKind::User, &user.id)?;
            let query = format!("{} WHERE a.id=? AND a.owner_user_id=?", agent_query());
            // Verify live Team membership and individual ownership before editing.
            let current = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(owner)
                .get_result::<AgentComputerRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?
                .summary(directory_now)?;
            current.require_profile(expected)?;
            let image_row = diesel::sql_query(
                dialect.query("SELECT * FROM profile_images WHERE id=? AND item_type='AGENT'"),
            )
            .bind::<IdentitySql, _>(image)
            .get_result::<crate::profile_catalogue::CatalogueRow>(connection)
            .await
            .optional()?
            .ok_or(StoreError::InvalidInput)?;
            image_row.validate()?;
            diesel::sql_query(dialect.query("UPDATE agents SET name=?,profile_image_id=?,palette_key=? WHERE id=? AND owner_user_id=?"))
                .bind::<Text,_>(&profile.name).bind::<IdentitySql,_>(image).bind::<Text,_>(&profile.palette_key)
                .bind::<IdentitySql,_>(agent).bind::<IdentitySql,_>(owner).execute(connection).await?;
            diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(owner)
                .get_result::<AgentComputerRow>(connection)
                .await?
                .summary(directory_now)
        })
    }

    /// Resume a proven-safe preparation on the same Agent and execution. The
    /// fresh owner Request ID fences repeated/stale retries without exposing
    /// internal execution or connection identities to the browser.
    pub async fn retry_preparation(
        &self,
        actor: &SecretDigest,
        agent_id: &str,
        request_id: &str,
        expected_request_id: &str,
        now: i64,
    ) -> Result<AgentSummary, StoreError> {
        if ![agent_id, request_id, expected_request_id]
            .into_iter()
            .all(valid_id)
        {
            return Err(StoreError::InvalidInput);
        }
        let fingerprint = payload_fingerprint(
            "computer-preparation-retry",
            &[agent_id.as_bytes(), expected_request_id.as_bytes()],
        );
        operation!(self, notify Agent(agent_id), |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let directory_now = crate::directory::database_now!(connection, dialect);
            lock_owned_agent_team!(connection, dialect, agent_id, &user.id);
            let query = format!("{} WHERE a.id=? AND a.owner_user_id=?", agent_query());
            let initial = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .get_result::<AgentComputerRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let provider_id = initial.provider_id.ok_or(StoreError::InvalidTransition)?;
            let _provider = diesel::sql_query(dialect.query(provider_lock(dialect)))
                .bind::<IdentitySql, _>(provider_id)
                .get_result::<ProviderRow>(connection)
                .await?;
            let locked = match dialect {
                Dialect::Postgres => format!("{query} FOR NO KEY UPDATE OF c"),
                Dialect::Sqlite => query.clone(),
            };
            let current = diesel::sql_query(dialect.query(&locked))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .get_result::<AgentComputerRow>(connection)
                .await?;
            if current.current_request_id == request_id {
                if current.current_payload_hash != fingerprint {
                    return Err(StoreError::Conflict);
                }
                return current.summary(directory_now);
            }
            if current.current_request_id != expected_request_id {
                return Err(StoreError::Conflict);
            }
            if current.kind != "CLOUD"
                || current.desired_state != "RUNNING"
                || current.current_phase != "BLOCKED"
                || current.prepare_admitted_at.is_some()
                || current.current_execution_id.is_none()
                || !current.management_active(directory_now)
                || (if current.current_initial_allocation == Some(true) {
                    current.can_create
                } else {
                    current.can_start
                }) != Some(true)
            {
                return Err(StoreError::InvalidTransition);
            }
            diesel::sql_query(dialect.query("UPDATE computers SET current_request_id=?,current_payload_hash=?,current_phase='STARTING',initial_start_dispatch_at=NULL WHERE id=? AND current_request_id=? AND current_execution_id=?"))
                .bind::<Text,_>(request_id).bind::<Binary,_>(fingerprint.as_slice())
                .bind::<IdentitySql,_>(current.id).bind::<Text,_>(expected_request_id)
                .bind::<IdentitySql,_>(current.current_execution_id.ok_or(StoreError::Integrity)?)
                .execute(connection).await?;
            diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .get_result::<AgentComputerRow>(connection)
                .await?
                .summary(directory_now)
        })
    }
    pub async fn request_lifecycle(
        &self,
        actor: &SecretDigest,
        agent_id: &str,
        request: &LifecycleRequest,
        now: i64,
    ) -> Result<AgentSummary, StoreError> {
        self.admit_lifecycle(agent_id, request, LifecycleAuthority::Owner { actor, now })
            .await
    }

    pub(crate) async fn admit_lifecycle(
        &self,
        agent_id: &str,
        request: &LifecycleRequest,
        authority: LifecycleAuthority<'_>,
    ) -> Result<AgentSummary, StoreError> {
        let queued_input = match authority {
            LifecycleAuthority::Owner { .. } => None,
            LifecycleAuthority::WaitingInput(value) => Some(EntityId::from_dto(
                EntityKind::ConversationOperation,
                value,
            )?),
        };
        if !valid_id(agent_id)
            || !valid_id(&request.request_id)
            || !valid_id(&request.expected_request_id)
            || request.action == LifecycleAction::Create
        {
            return Err(StoreError::InvalidInput);
        }
        let fingerprint = payload_fingerprint(
            "computer-lifecycle",
            &[
                agent_id.as_bytes(),
                request.action.as_str().as_bytes(),
                request.expected_request_id.as_bytes(),
            ],
        );
        operation!(self, notify Agent(agent_id), |connection, dialect| {
            let admitted: Result<AgentSummary, StoreError> = async {
            let (queued_actor, now) = if let Some(input) = queued_input {
                #[derive(diesel::QueryableByName)]
                struct InitialActor { #[diesel(sql_type=Nullable<IdentitySql>)] user_id: Option<EntityId> }
                let bound = diesel::sql_query(dialect.query("SELECT s.user_id FROM conversation_inputs i LEFT JOIN auth_sessions s ON s.id=i.submitting_session_id WHERE i.id=?"))
                    .bind::<IdentitySql,_>(input)
                    .get_result::<InitialActor>(connection).await.optional()?.ok_or(StoreError::InvalidTransition)?;
                let user_id = bound.user_id.ok_or(StoreError::Unauthenticated)?;
                diesel::sql_query(dialect.query(dialect.user_lock())).bind::<IdentitySql,_>(user_id)
                    .get_result::<crate::models::UserRow>(connection).await.optional()?.ok_or(StoreError::Unauthenticated)?;
                let now = crate::directory::database_now!(connection, dialect);
                #[derive(diesel::QueryableByName)]
                struct InitialProof { #[diesel(sql_type=Binary)] current_hash: Vec<u8> }
                let proof = diesel::sql_query(dialect.query("SELECT s.current_hash FROM conversation_inputs i JOIN auth_sessions s ON s.id=i.submitting_session_id WHERE i.id=? AND s.user_id=? AND s.revoked_at IS NULL AND s.expires_at>?"))
                    .bind::<IdentitySql,_>(input).bind::<IdentitySql,_>(user_id).bind::<BigInt,_>(now)
                    .get_result::<InitialProof>(connection).await.optional()?.ok_or(StoreError::Unauthenticated)?;
                (Some(SecretDigest::from_bytes(proof.current_hash.as_slice().try_into().map_err(|_|StoreError::Integrity)?)), now)
            } else {
                let LifecycleAuthority::Owner { now, .. } = authority else { return Err(StoreError::Integrity); };
                (None, now)
            };
            let actor = match (&authority, queued_actor.as_ref()) {
                (LifecycleAuthority::Owner { actor, .. }, None) => *actor,
                (LifecycleAuthority::WaitingInput(_), Some(actor)) => actor,
                _ => return Err(StoreError::Integrity),
            };
            let user = authenticate!(connection, dialect, actor, now);
            let directory_now = crate::directory::database_now!(connection, dialect);
            lock_owned_agent_team!(connection, dialect, agent_id, &user.id);
            let query = format!("{} WHERE a.id=? AND a.owner_user_id=?", agent_query());
            let initial = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .get_result::<AgentComputerRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let provider_id = initial.provider_id.ok_or(StoreError::InvalidTransition)?;
            let provider = diesel::sql_query(dialect.query(provider_lock(dialect)))
                .bind::<IdentitySql, _>(provider_id)
                .get_result::<ProviderRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::InvalidTransition)?;
            let locked = match dialect {
                Dialect::Postgres => format!("{query} FOR NO KEY UPDATE OF c"),
                Dialect::Sqlite => query.clone(),
            };
            let current = diesel::sql_query(dialect.query(&locked))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .get_result::<AgentComputerRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            if current.current_request_id == request.request_id {
                if current.current_payload_hash != fingerprint {
                    return Err(StoreError::Conflict);
                }
                return current.summary(directory_now);
            }
            if current.current_request_id != request.expected_request_id {
                return Err(StoreError::Conflict);
            }
            if current.kind != "CLOUD" || current.desired_state == "DELETING" {
                return Err(StoreError::InvalidTransition);
            }
            let now = if let Some(input) = queued_input {
                #[derive(diesel::QueryableByName)]
                struct InputFence { #[diesel(sql_type=BigInt)] accepted_at:i64 }
                let fence = match dialect {
                    Dialect::Postgres => "SELECT i.accepted_at FROM conversation_inputs i JOIN conversations c ON c.id=i.conversation_id WHERE i.id=? AND c.agent_id=? AND i.queue_state='PENDING' AND i.wake_predecessor=? FOR UPDATE OF i",
                    Dialect::Sqlite => "SELECT i.accepted_at FROM conversation_inputs i JOIN conversations c ON c.id=i.conversation_id WHERE i.id=? AND c.agent_id=? AND i.queue_state='PENDING' AND i.wake_predecessor=?",
                };
                let locked=diesel::sql_query(dialect.query(fence))
                    .bind::<IdentitySql,_>(input)
                    .bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                    .bind::<Text,_>(&request.expected_request_id)
                    .get_result::<InputFence>(connection).await.optional()?.ok_or(StoreError::InvalidTransition)?;
                // A lock wait can outlive lookup-time authority. Re-read the
                // bound session and DB time before granting this input's Start.
                let now = crate::directory::database_now!(connection, dialect);
                #[derive(diesel::QueryableByName)]
                struct WakeActor { #[diesel(sql_type=Binary)] current_hash: Vec<u8> }
                if locked.accepted_at.saturating_add(crate::conversations::input_queue::INPUT_LIFETIME_MS)<=now {
                    return Err(StoreError::InvalidTransition);
                }
                let proof = diesel::sql_query(dialect.query("SELECT s.current_hash FROM conversation_inputs i JOIN auth_sessions s ON s.id=i.submitting_session_id WHERE i.id=? AND s.revoked_at IS NULL AND s.expires_at>?"))
                    .bind::<IdentitySql,_>(input).bind::<BigInt,_>(now)
                    .get_result::<WakeActor>(connection).await.optional()?.ok_or(StoreError::Unauthenticated)?;
                let proof = SecretDigest::from_bytes(proof.current_hash.as_slice().try_into().map_err(|_|StoreError::Integrity)?);
                let current_user = authenticate!(connection, dialect, &proof, now);
                if current_user.id != user.id { return Err(StoreError::NotFound); }
                now
            } else {
                now
            };
            let directory_now = crate::directory::database_now!(connection, dialect);
            let action = LifecycleAction::from_str(&current.current_action)
                .map_err(|_| StoreError::Integrity)?;
            let phase = LifecyclePhase::from_str(&current.current_phase)
                .map_err(|_| StoreError::Integrity)?;
            if request.action == LifecycleAction::Start && action == LifecycleAction::Stop {
                // Target updates preserve the active Stop's receipt and native
                // effect identity rather than enqueue another operation.
                if current.desired_state == "RUNNING" {
                    return current.summary(directory_now);
                }
                if matches!(phase, LifecyclePhase::Retiring | LifecyclePhase::Uncertain)
                    && current.current_execution_id.is_some()
                    && current.current_execution_id == current.expected_old_execution_id
                {
                    if !provider.can_start
                        || !current.management_active(directory_now)
                        || current.saved_environment != "VERIFIED"
                        || current.environment_source_connection_id.is_none()
                        || current.environment_source_connection_id
                            != current.provider_connection_id
                    {
                        return Err(StoreError::InvalidTransition);
                    }
                    diesel::sql_query(dialect.query(
                        "UPDATE computers SET desired_state='RUNNING' WHERE id=? AND current_request_id=?",
                    ))
                    .bind::<IdentitySql, _>(current.id)
                    .bind::<Text, _>(&request.expected_request_id)
                    .execute(connection)
                    .await?;
                    return diesel::sql_query(dialect.query(&query))
                        .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                        .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                        .get_result::<AgentComputerRow>(connection)
                        .await?
                        .summary(directory_now);
                }
            }
            if request.action != LifecycleAction::Delete {
                let context = ComputerActionContext {
                    desired: DesiredState::from_str(&current.desired_state)
                        .map_err(|_| StoreError::Integrity)?,
                    power: current.current_power(directory_now)?,
                    management: if current.management_active(directory_now) {
                        ConnectionStatus::Connected
                    } else {
                        ConnectionStatus::Disconnected
                    },
                    capabilities: PowerCapabilities {
                        start: provider.can_start,
                        stop: provider.can_stop,
                        restart: provider.can_restart,
                    },
                    lifecycle: Some(LifecycleProgress {
                        action,
                        phase,
                        initial_start_dispatch_ms: current.initial_start_dispatch_at,
                    }),
                };
                if context.power_action(request.action) != ActionAvailability::Available {
                    return Err(StoreError::InvalidTransition);
                }
                if request.action == LifecycleAction::Start
                    && (current.current_execution_id.is_some()
                        || current.saved_environment != "VERIFIED"
                        || current.environment_source_connection_id
                            != current.provider_connection_id)
                {
                    return Err(StoreError::InvalidTransition);
                }
            }
            let phase = match request.action {
                // No execution has been allocated (or it has already been
                // retired). Do not dispatch a retirement without a target.
                LifecycleAction::Stop if current.current_execution_id.is_none() => LifecyclePhase::Completed,
                LifecycleAction::Restart if current.current_execution_id.is_none() => LifecyclePhase::Accepted,
                LifecycleAction::Stop | LifecycleAction::Restart => LifecyclePhase::Retiring,
                LifecycleAction::Delete => match crate::agent_cleanup::deletion_phase(
                    Some(&provider.provider_kind),
                    &current.current_phase,
                    current.prepare_admitted_at.is_some(),
                ) {
                    "UNCERTAIN" => LifecyclePhase::Uncertain,
                    _ => LifecyclePhase::Deleting,
                },
                _ => LifecyclePhase::Accepted,
            };
            let changed = diesel::sql_query(dialect.query("UPDATE computers SET desired_state=?,current_request_id=?,current_payload_hash=?,current_action=?,current_phase=?,initial_start_dispatch_at=NULL,prepare_admitted_at=NULL,expected_old_execution_id=current_execution_id WHERE id=? AND current_request_id=?"))
                .bind::<Text,_>(request.action.desired_state().as_str()).bind::<Text,_>(&request.request_id).bind::<Binary,_>(fingerprint.as_slice())
                .bind::<Text,_>(request.action.as_str()).bind::<Text,_>(phase.as_str()).bind::<IdentitySql,_>(current.id).bind::<Text,_>(&request.expected_request_id).execute(connection).await?;
            if changed != 1 {
                return Err(StoreError::Conflict);
            }
            if request.action == LifecycleAction::Delete {
                let never_prepared = current.current_execution_id.is_some()
                    && current.prepare_admitted_at.is_none()
                    && (current.initial_start_dispatch_at.is_none()
                        || current.current_phase == "BLOCKED");
                crate::agent_cleanup::revoke_deleted_computer!(
                    connection,
                    dialect,
                    &current.id,
                    current.current_execution_id,
                    never_prepared,
                    now
                );
            }
            diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .get_result::<AgentComputerRow>(connection)
                .await?
                .summary(directory_now)
            }.await;
            match admitted {
                Err(error @ (StoreError::Unauthenticated | StoreError::NotFound))
                    if queued_input.is_some() =>
                {
                    diesel::sql_query(dialect.query("UPDATE conversation_inputs SET queue_state='ERROR',wake_predecessor=NULL WHERE id=? AND readiness_waiting=TRUE AND queue_state='PENDING' AND conversation_id IN (SELECT id FROM conversations WHERE agent_id=?)"))
                        .bind::<Nullable<IdentitySql>,_>(queued_input)
                        .bind::<IdentitySql,_>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                        .execute(connection).await?;
                    Ok(Err(error))
                }
                Ok(value) => Ok(Ok(value)),
                Err(error) => Err(error),
            }
        })?
    }

    pub async fn force_remove_agent(
        &self,
        actor: &SecretDigest,
        agent_id: &str,
        expected_deletion_request_id: &str,
        now: i64,
    ) -> Result<AgentRemoval, StoreError> {
        if !valid_id(agent_id) || !valid_id(expected_deletion_request_id) {
            return Err(StoreError::InvalidInput);
        }
        let removed = operation!(self, notify_user owner_change, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            owner_change = Some(user.id.clone());
            lock_owned_agent_team!(connection, dialect, agent_id, &user.id);
            let query = format!("{} WHERE a.id=? AND a.owner_user_id=?", agent_query());
            let initial = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .get_result::<AgentComputerRow>(connection)
                .await
                .optional()?;
            let Some(initial) = initial else {
                return removed_agent_retry!(
                    connection,
                    dialect,
                    &user.id,
                    agent_id,
                    expected_deletion_request_id
                );
            };
            let provider_id = initial.provider_id.ok_or(StoreError::InvalidTransition)?;
            diesel::sql_query(dialect.query(provider_lock(dialect)))
                .bind::<IdentitySql, _>(provider_id)
                .get_result::<ProviderRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::InvalidTransition)?;
            let locked = match dialect {
                Dialect::Postgres => format!("{query} FOR NO KEY UPDATE OF c"),
                Dialect::Sqlite => query,
            };
            let current = diesel::sql_query(dialect.query(&locked))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .get_result::<AgentComputerRow>(connection)
                .await
                .optional()?;
            let Some(current) = current else {
                return removed_agent_retry!(
                    connection,
                    dialect,
                    &user.id,
                    agent_id,
                    expected_deletion_request_id
                );
            };
            if current.kind != "CLOUD"
                || current.desired_state != "DELETING"
                || current.current_request_id != expected_deletion_request_id
            {
                return Err(StoreError::InvalidTransition);
            }
            diesel::sql_query(dialect.query(
                "UPDATE computers SET agent_removed_at=?,removed_agent_id=? WHERE id=? AND desired_state='DELETING'",
            ))
            .bind::<BigInt, _>(now)
            .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
            .bind::<IdentitySql, _>(current.id)
            .execute(connection)
            .await?;
            diesel::sql_query(dialect.query("DELETE FROM agents WHERE id=? AND owner_user_id=?"))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Agent, agent_id)?)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .execute(connection)
                .await?;
            Ok(AgentRemoval::Removed)
        })?;
        self.collect_deleted_teams().await?;
        Ok(removed)
    }

    pub async fn agents(
        &self,
        actor: &SecretDigest,
        team_id: &str,
        after: Option<&str>,
        limit: i64,
        now: i64,
    ) -> Result<Vec<AgentSummary>, StoreError> {
        if !valid_id(team_id)
            || !(1..=100).contains(&limit)
            || after.is_some_and(|id| !valid_id(id))
        {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let user = authenticate!(connection, dialect, actor, now);
            let directory_now = crate::directory::database_now!(connection, dialect);
            admit_agent_team!(connection, dialect, team_id, &user.id);
            let query = format!(
                "{} WHERE a.owner_user_id=? AND a.team_id=? AND (? IS NULL OR a.id>?)
                 AND NOT EXISTS (SELECT 1 FROM mac_agent_workspaces w WHERE w.agent_id=a.id AND w.state<>'READY')
                 ORDER BY a.id LIMIT ?",
                agent_query()
            );
            let rows = diesel::sql_query(dialect.query(&query))
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::User, &user.id)?)
                .bind::<IdentitySql, _>(EntityId::from_dto(EntityKind::Team, team_id)?)
                .bind::<Nullable<IdentitySql>, _>(
                    after
                        .map(|id| EntityId::from_dto(EntityKind::Agent, id))
                        .transpose()?,
                )
                .bind::<Nullable<IdentitySql>, _>(
                    after
                        .map(|id| EntityId::from_dto(EntityKind::Agent, id))
                        .transpose()?,
                )
                .bind::<BigInt, _>(limit)
                .load::<AgentComputerRow>(connection)
                .await?;
            rows.into_iter()
                .map(|row| row.summary(directory_now))
                .collect()
        })
    }
}

pub(crate) fn assignment_digest(
    installation: &[u8; 16],
    owner: &str,
    computer: EntityId,
    agent: &str,
    secret: &[u8; 32],
) -> [u8; 32] {
    payload_fingerprint(
        "mac-workspace-assignment",
        &[
            &2u32.to_be_bytes(),
            installation,
            owner.as_bytes(),
            computer.to_dto(EntityKind::Computer).as_bytes(),
            agent.as_bytes(),
            secret,
        ],
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacMoveAction {
    Begin,
    Inspect,
    End,
}
#[derive(Debug)]
pub struct MacMove {
    pub id: String,
    pub action: MacMoveAction,
    pub participants: std::collections::BTreeMap<String, Option<String>>,
}
#[derive(Debug)]
pub struct MacMoveState {
    pub ended: bool,
    pub drained: bool,
    pub released: bool,
}
#[derive(diesel::QueryableByName)]
struct MoveRow {
    #[diesel(sql_type=Binary)]
    request_digest: Vec<u8>,
    #[diesel(sql_type=Bool)]
    ended: bool,
}
#[derive(diesel::QueryableByName)]
struct MoveMember {
    #[diesel(sql_type=IdentitySql)]
    agent_id: EntityId,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    execution_id: Option<EntityId>,
    #[diesel(sql_type=Bool)]
    busy: bool,
}
impl Store {
    pub async fn mac_maintenance(
        &self,
        actor: &SecretDigest,
        mac: &MacComputerProof,
        request: &MacMove,
        now: i64,
    ) -> Result<MacMoveState, StoreError> {
        self.move_transition(Some((actor, mac)), None, request, now)
            .await
    }
    pub async fn local_maintenance(
        &self,
        owner: &crate::LocalOwner,
        request: &MacMove,
        now: i64,
    ) -> Result<MacMoveState, StoreError> {
        self.move_transition(None, Some(self.local_owner_identity(owner)?), request, now)
            .await
    }
    async fn move_transition(
        &self,
        remote: Option<(&SecretDigest, &MacComputerProof)>,
        local: Option<EntityId>,
        request: &MacMove,
        now: i64,
    ) -> Result<MacMoveState, StoreError> {
        if !valid_id(&request.id) || request.participants.len() > 10000 {
            return Err(StoreError::InvalidInput);
        }
        let bytes =
            serde_json::to_vec(&request.participants).map_err(|_| StoreError::InvalidInput)?;
        let digest = payload_fingerprint("mac-move-v2", &[&bytes]);
        operation!(self, notify_after changes, |connection, dialect| {
                   let (owner, computer) = if let Some((actor, mac)) = remote {
                       let user = authenticate!(connection, dialect, actor, now);
                       let owner = EntityId::from_dto(EntityKind::User, &user.id)?;
                       if mac.expected_computer_id.is_none() {
                           return Err(StoreError::InvalidInput);
                       }
                       (
                           owner,
                           mac_computer!(connection, dialect, owner, mac)
                               .ok_or(StoreError::NotFound)?
                               .computer_id,
                       )
                   } else {
                       let owner = local.ok_or(StoreError::InvalidInput)?;
                       let computer = diesel::sql_query(
                           dialect
                               .query("SELECT computer_id FROM standalone_installations WHERE user_id=?"),
                       )
                       .bind::<IdentitySql, _>(owner)
                       .get_result::<MacComputerBinding>(connection)
                       .await?
                       .computer_id;
                       (owner, computer)
                   };
                   if matches!(dialect, Dialect::Postgres) {
                       diesel::sql_query(
                           dialect.query("SELECT TRUE AS paused FROM computers WHERE id=? FOR UPDATE"),
                       )
                       .bind::<IdentitySql, _>(computer)
                       .get_result::<Gate>(connection)
                       .await?;
                   }
                   let row=diesel::sql_query(dialect.query("SELECT request_digest,ended FROM mac_workspace_moves WHERE computer_id=? AND move_id=?")).bind::<IdentitySql,_>(computer).bind::<Text,_>(&request.id).get_result::<MoveRow>(connection).await.optional()?;
                   if let Some(row) = &row {
                       if row.request_digest != digest {
                           return Err(StoreError::Conflict);
                       }
                       if row.ended {
                           return Ok(MacMoveState {
                               ended: true,
                               drained: false,
                               released: false,
                           });
                       }
                   } else if request.action == MacMoveAction::Inspect {
                       return Err(StoreError::NotFound);
                   }
                   if request.action != MacMoveAction::Inspect {
                       changes.push(chapchoo_changes::Change::Account(owner.to_dto(EntityKind::User)));
                   }
                   if request.action == MacMoveAction::End {
                       diesel::sql_query(dialect.query("INSERT INTO mac_workspace_moves(computer_id,move_id,request_digest,ended) VALUES(?,?,?,TRUE) ON CONFLICT(computer_id,move_id) DO UPDATE SET ended=TRUE")).bind::<IdentitySql,_>(computer).bind::<Text,_>(&request.id).bind::<Binary,_>(digest.as_slice()).execute(connection).await?;
                       return Ok(MacMoveState {
                           ended: true,
                           drained: false,
                           released: false,
                       });
                   }
                   let members=diesel::sql_query(dialect.query("SELECT a.id AS agent_id,x.execution_id,
 (EXISTS(SELECT 1 FROM conversations c WHERE c.agent_id=a.id AND (
 EXISTS(SELECT 1 FROM conversation_inputs i WHERE i.conversation_id=c.id AND i.queue_state='PENDING' AND i.deleted_at IS NULL)
 OR EXISTS(SELECT 1 FROM conversation_input_delivery d JOIN conversation_inputs i ON i.id=d.operation_id WHERE i.conversation_id=c.id AND d.delivery_state='POSSIBLE' AND d.execution_id=x.execution_id)
 OR EXISTS(SELECT 1 FROM conversation_continuation_inputs ci WHERE ci.conversation_id=c.id AND ci.execution_id=x.execution_id AND ci.delivery_state<>'CLOSED')
 OR EXISTS(SELECT 1 FROM conversation_requests r WHERE r.conversation_id=c.id AND r.is_open)
 OR EXISTS(SELECT 1 FROM conversation_native_state n WHERE n.conversation_id=c.id AND n.foreground<>'IDLE' AND n.execution_id=x.execution_id)))) AS busy
 FROM agents a JOIN memberships m ON m.user_id=a.owner_user_id AND m.team_id=a.team_id
 JOIN teams t ON t.id=m.team_id AND t.deletion_requested_at IS NULL
 LEFT JOIN local_agent_executions x ON x.agent_id=a.id WHERE a.computer_id=? AND a.owner_user_id=?"))
        .bind::<IdentitySql,_>(computer).bind::<IdentitySql,_>(owner).load::<MoveMember>(connection).await?;
                   if members.len() != request.participants.len() {
                       return Err(StoreError::Conflict);
                   }
                   for member in &members {
                       let expected = request
                           .participants
                           .get(&member.agent_id.to_dto(EntityKind::Agent))
                           .ok_or(StoreError::Conflict)?;
                       let current = member
                           .execution_id
                           .map(|id| id.to_dto(EntityKind::Execution));
                       if (row.is_none() || current.is_some()) && *expected != current {
                           return Err(StoreError::Conflict);
                       }
                   }
                   if row.is_none() {
                       require_available!(connection, dialect, computer);
                       diesel::sql_query(dialect.query("INSERT INTO mac_workspace_moves(computer_id,move_id,request_digest,ended) VALUES(?,?,?,FALSE)")).bind::<IdentitySql,_>(computer).bind::<Text,_>(&request.id).bind::<Binary,_>(digest.as_slice()).execute(connection).await?;
                   }
                   Ok(MacMoveState {
                       ended: false,
                       drained: members.iter().all(|m| !m.busy),
                       released: members.iter().all(|m| m.execution_id.is_none()),
                   })
               })
    }
}
