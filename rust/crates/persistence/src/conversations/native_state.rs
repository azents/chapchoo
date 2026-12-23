//! Current native work is an explicit captured observation, not reconstructed authority.
use super::*;
use chapchoo_domain::NativeChatActivity;
use serde::{Deserialize, Serialize};

const CHAT_ACTIVITY_LEASE_MS: i64 = 3_000;

#[derive(Debug)]
pub struct NativeActivitySample {
    pub sequence: i64,
    pub activity: Option<NativeChatActivity>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatProgress {
    Thinking,
    Computer,
    Writing,
    External(Option<String>),
    GitHub,
    OtherBuiltin,
}

#[derive(diesel::QueryableByName)]
struct ActivityRow {
    #[diesel(sql_type=Text)]
    activity: String,
    #[diesel(sql_type=Nullable<Text>)]
    display_name: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    integration_kind: Option<String>,
}

impl ActivityRow {
    fn presentation(self) -> Result<ChatProgress, StoreError> {
        Ok(match self.activity.as_str() {
            "THINKING" => ChatProgress::Thinking,
            "COMPUTER" => ChatProgress::Computer,
            "WRITING" => ChatProgress::Writing,
            "EXTERNAL" if self.integration_kind.as_deref() == Some("GITHUB") => {
                ChatProgress::GitHub
            }
            "EXTERNAL" => ChatProgress::External(self.display_name),
            "OTHER_BUILTIN" => ChatProgress::OtherBuiltin,
            _ => return Err(StoreError::Integrity),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConversationPreparationFreshness {
    Current,
    TransientLookupFailure,
}
/// Nonsecret facts selected by one physical native start, not saved settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationNativePreparation {
    pub freshness: ConversationPreparationFreshness,
    pub node: String,
    pub adapter: String,
    pub codex: String,
    #[serde(default)]
    pub github_computer_revision: Option<String>,
}
impl ConversationNativePreparation {
    fn validate(&self) -> Result<(), StoreError> {
        if self.codex.is_empty() || self.node.is_empty() != self.adapter.is_empty() {
            return Err(StoreError::InvalidInput);
        }
        if self
            .github_computer_revision
            .as_deref()
            .is_some_and(|revision| {
                revision.is_empty()
                    || revision.len() > 128
                    || !revision.bytes().all(|byte| byte.is_ascii_graphic())
            })
        {
            return Err(StoreError::InvalidInput);
        }
        for version in [&self.node, &self.adapter, &self.codex] {
            if version.len() > 256 || version.chars().any(char::is_control) {
                return Err(StoreError::InvalidInput);
            }
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationForeground {
    Idle,
    Running,
    RequiresAction,
    OtherActive,
}
impl ConversationForeground {
    fn database(self) -> &'static str {
        match self {
            Self::Idle => "IDLE",
            Self::Running => "RUNNING",
            Self::RequiresAction => "REQUIRES_ACTION",
            Self::OtherActive => "OTHER_ACTIVE",
        }
    }
    fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "IDLE" => Ok(Self::Idle),
            "RUNNING" => Ok(Self::Running),
            "REQUIRES_ACTION" => Ok(Self::RequiresAction),
            "OTHER_ACTIVE" => Ok(Self::OtherActive),
            _ => Err(StoreError::Integrity),
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct ConversationNativeObservation {
    pub target: ConversationDeliveryTarget,
    pub position: SourcePosition,
    pub foreground: ConversationForeground,
    pub work_id: Option<String>,
    pub preparation: Option<ConversationNativePreparation>,
    pub authentication_id: Option<String>,
    /// A later physical start may reuse a retained capture; freezing belongs to the native owner.
    pub applied_supply: Option<HarnessSupply>,
    pub chat_progress: Option<ChatProgress>,
}
impl fmt::Debug for ConversationNativeObservation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConversationNativeObservation([REDACTED])")
    }
}
#[derive(diesel::QueryableByName)]
pub(super) struct NativeRow {
    #[diesel(sql_type=IdentitySql)]
    pub(super) execution_id: EntityId,
    #[diesel(sql_type=Text)]
    source_snapshot: String,
    #[diesel(sql_type=Text)]
    native_session_id: String,
    #[diesel(sql_type=BigInt)]
    ordinal: i64,
    #[diesel(sql_type=Text)]
    occurrence_id: String,
    #[diesel(sql_type=Text)]
    foreground: String,
    #[diesel(sql_type=Nullable<Text>)]
    work_id: Option<String>,
    #[diesel(sql_type=Nullable<Binary>)]
    preparation_payload: Option<Vec<u8>>,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    authentication_id: Option<EntityId>,
    #[diesel(sql_type=Nullable<Text>)]
    applied_supply_kind: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    applied_executable_path: Option<String>,
}
impl NativeRow {
    pub(super) fn observation(&self) -> Result<ConversationNativeObservation, StoreError> {
        Ok(ConversationNativeObservation {
            target: ConversationDeliveryTarget {
                snapshot: SnapshotId::parse(self.source_snapshot.clone())
                    .map_err(|_| StoreError::Integrity)?,
                native_session: NativeConversationId::parse(self.native_session_id.clone())
                    .map_err(|_| StoreError::Integrity)?,
            },
            position: SourcePosition::new(
                self.ordinal,
                EventOccurrenceId::parse(self.occurrence_id.clone())
                    .map_err(|_| StoreError::Integrity)?,
            )
            .map_err(|_| StoreError::Integrity)?,
            foreground: ConversationForeground::parse(&self.foreground)?,
            work_id: self.work_id.clone(),
            preparation: self
                .preparation_payload
                .as_deref()
                .map(|bytes| {
                    let value: ConversationNativePreparation =
                        serde_json::from_slice(bytes).map_err(|_| StoreError::Integrity)?;
                    value.validate().map_err(|_| StoreError::Integrity)?;
                    Ok::<_, StoreError>(value)
                })
                .transpose()?,
            authentication_id: self
                .authentication_id
                .map(|id| id.to_dto(EntityKind::Authentication)),
            applied_supply: match (
                self.applied_supply_kind.as_deref(),
                &self.applied_executable_path,
            ) {
                (None, None) => None,
                (Some("MANAGED"), None) => Some(HarnessSupply::Managed),
                (Some("EXISTING"), Some(path)) => Some(HarnessSupply::Existing(
                    ExistingCodexPath::parse(path.clone()).map_err(|_| StoreError::Integrity)?,
                )),
                _ => return Err(StoreError::Integrity),
            },
            chat_progress: None,
        })
    }
}
#[derive(diesel::QueryableByName)]
struct Pair {
    #[diesel(sql_type=BigInt)]
    ordinal: i64,
}
macro_rules! native_state {
    ($connection:expr,$dialect:expr,$conversation:expr) => {{
        diesel::sql_query(
            $dialect.query("SELECT n.*,d.preparation_payload,d.authentication_id,s.supply_kind AS applied_supply_kind,s.executable_path AS applied_executable_path FROM conversation_native_state n LEFT JOIN conversation_native_details d ON d.conversation_id=n.conversation_id LEFT JOIN conversation_applied_supply s ON s.conversation_id=n.conversation_id WHERE n.conversation_id=?"),
        )
        .bind::<IdentitySql, _>($conversation)
        .get_result::<$crate::conversations::native_state::NativeRow>($connection)
        .await
        .optional()?
    }};
}
pub(super) use native_state;
impl Store {
    pub async fn observe_conversation_native(
        &self,
        source: &crate::ConnectorSource<'_>,
        conversation_id: &str,
        observation: &ConversationNativeObservation,
        activity: Option<&NativeActivitySample>,
    ) -> Result<(), StoreError> {
        let activity = activity
            .map(|sample| {
                if sample.sequence <= 0
                    || (sample.activity.is_some()
                        && observation.foreground != ConversationForeground::Running)
                {
                    return Err(StoreError::InvalidInput);
                }
                let (kind, integration) = match &sample.activity {
                    None => (None, None),
                    Some(NativeChatActivity::Thinking) => (Some("THINKING"), None),
                    Some(NativeChatActivity::Computer) => (Some("COMPUTER"), None),
                    Some(NativeChatActivity::Writing) => (Some("WRITING"), None),
                    Some(NativeChatActivity::External(id)) => (
                        Some("EXTERNAL"),
                        id.as_deref()
                            .map(|id| EntityId::from_dto(EntityKind::AgentIntegration, id))
                            .transpose()?,
                    ),
                    Some(NativeChatActivity::OtherBuiltin) => (Some("OTHER_BUILTIN"), None),
                };
                Ok((sample.sequence, kind, integration))
            })
            .transpose()?;
        if let Some(preparation) = &observation.preparation {
            preparation.validate()?;
        }
        let authentication = observation
            .authentication_id
            .as_deref()
            .map(|id| EntityId::from_dto(EntityKind::Authentication, id))
            .transpose()?;
        if observation.foreground == ConversationForeground::Idle {
            if observation.work_id.is_some() {
                return Err(StoreError::InvalidInput);
            }
        } else {
            request_id(
                observation
                    .work_id
                    .as_deref()
                    .ok_or(StoreError::InvalidInput)?,
            )?;
        }
        let id = EntityId::from_dto(EntityKind::Conversation, conversation_id)?;
        operation!(self, notify_after events, |connection, dialect| {
            let row = super::records::source_conversation!(connection, dialect, source, id);
            let route = connector!(connection, dialect, source);
            if let Some(preparation) = &observation.preparation
                && preparation.node.is_empty() != route.local_agent_id.is_some()
            {
                return Err(StoreError::InvalidInput);
            }
            super::delivery::current(&row, row.agent_id, &observation.target)?;
            let pair=diesel::sql_query(dialect.query("SELECT ordinal FROM conversation_event_pairs WHERE conversation_id=? AND occurrence_id=?"))
                .bind::<IdentitySql,_>(id).bind::<Text,_>(observation.position.occurrence().as_str()).get_result::<Pair>(connection).await.optional()?;
            if pair.is_none_or(|pair| pair.ordinal != observation.position.ordinal()) {
                return Err(StoreError::InvalidTransition);
            }
            let mut changed = true;
            let mut preparation = observation.preparation.clone();
            let mut authentication = authentication;
            let mut supply = observation.applied_supply.clone();
            if let Some(previous) = native_state!(connection, dialect, id) {
                let old = previous.observation()?;
                if previous.execution_id == route._execution_id && old.target == observation.target
                {
                    if old.position.ordinal() > observation.position.ordinal() {
                        return Ok(());
                    }
                    if old.position.ordinal() == observation.position.ordinal()
                        && (old.position != observation.position
                            || old.foreground != observation.foreground
                            || old.work_id != observation.work_id
                            || old
                                .preparation
                                .as_ref()
                                .zip(preparation.as_ref())
                                .is_some_and(|(a, b)| {
                                    // A new launcher can report a different socket outcome
                                    // while using the same retained capture position.
                                    a.freshness != b.freshness || a.node != b.node
                                        || a.adapter != b.adapter || a.codex != b.codex
                                })
                            || previous
                                .authentication_id
                                .zip(authentication)
                                .is_some_and(|(a, b)| a != b)
                            || old
                                .applied_supply
                                .as_ref()
                                .zip(supply.as_ref())
                                .is_some_and(|(a, b)| a != b))
                    {
                        return Err(StoreError::Conflict);
                    }
                    changed = old.position != observation.position
                        || old.work_id != observation.work_id
                        || old.foreground != observation.foreground
                        || preparation.as_ref().is_some_and(|v| Some(v) != old.preparation.as_ref())
                        || authentication.is_some_and(|v| Some(v) != previous.authentication_id)
                        || supply.as_ref().is_some_and(|v| Some(v) != old.applied_supply.as_ref());
                    preparation = preparation.or(old.preparation);
                    authentication = authentication.or(previous.authentication_id);
                    supply = supply.or(old.applied_supply);
                }
            }
            diesel::sql_query(dialect.query("INSERT INTO conversation_native_state(conversation_id,execution_id,source_snapshot,native_session_id,ordinal,occurrence_id,foreground,work_id) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(conversation_id) DO UPDATE SET execution_id=excluded.execution_id,source_snapshot=excluded.source_snapshot,native_session_id=excluded.native_session_id,ordinal=excluded.ordinal,occurrence_id=excluded.occurrence_id,foreground=excluded.foreground,work_id=excluded.work_id"))
                .bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(route._execution_id).bind::<Text,_>(observation.target.snapshot.as_str()).bind::<Text,_>(observation.target.native_session.as_str())
                .bind::<BigInt,_>(observation.position.ordinal()).bind::<Text,_>(observation.position.occurrence().as_str()).bind::<Text,_>(observation.foreground.database()).bind::<Nullable<Text>,_>(observation.work_id.as_deref()).execute(connection).await?;
            if let Some((sequence, kind, integration)) = activity {
                let connection_id =
                    EntityId::from_dto(EntityKind::Connection, source.connection_id)?;
                let now = crate::directory::database_now!(connection, dialect);
                let expires = now + CHAT_ACTIVITY_LEASE_MS;
                #[derive(diesel::QueryableByName)]
                struct Prior {
                    #[diesel(sql_type=Nullable<Text>)]
                    activity: Option<String>,
                    #[diesel(sql_type=Nullable<IdentitySql>)]
                    integration_id: Option<EntityId>,
                }
                let previous = if !changed && observation.foreground == ConversationForeground::Running {
                    diesel::sql_query(dialect.query("SELECT activity,integration_id FROM conversation_chat_activity WHERE conversation_id=? AND connection_id=? AND expires_at>?"))
                        .bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(connection_id).bind::<BigInt,_>(now)
                        .get_result::<Prior>(connection).await.optional()?
                } else { None };
                let written = diesel::sql_query(dialect.query(
                    "INSERT INTO conversation_chat_activity(conversation_id,execution_id,connection_id,source_snapshot,native_session_id,position_ordinal,work_id,sample_sequence,expires_at,activity,integration_id)
                     VALUES(?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(conversation_id) DO UPDATE SET execution_id=excluded.execution_id,connection_id=excluded.connection_id,
                     source_snapshot=excluded.source_snapshot,native_session_id=excluded.native_session_id,position_ordinal=excluded.position_ordinal,work_id=excluded.work_id,
                     sample_sequence=excluded.sample_sequence,expires_at=excluded.expires_at,activity=excluded.activity,integration_id=excluded.integration_id
                     WHERE conversation_chat_activity.connection_id<>excluded.connection_id OR conversation_chat_activity.sample_sequence<excluded.sample_sequence",
                ))
                .bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(route._execution_id).bind::<IdentitySql,_>(connection_id)
                .bind::<Text,_>(observation.target.snapshot.as_str()).bind::<Text,_>(observation.target.native_session.as_str())
                .bind::<BigInt,_>(observation.position.ordinal()).bind::<Nullable<Text>,_>(observation.work_id.as_deref())
                .bind::<BigInt,_>(sequence).bind::<BigInt,_>(expires).bind::<Nullable<Text>,_>(kind)
                .bind::<Nullable<IdentitySql>,_>(integration).execute(connection).await?;
                changed |= written > 0 && (kind, integration) != (
                    previous.as_ref().and_then(|old| old.activity.as_deref()),
                    previous.as_ref().and_then(|old| old.integration_id),
                );
            }
            if changed {
                events.push(chapchoo_changes::Change::Conversation(conversation_id.to_owned()));
            }
            if preparation.is_some() || authentication.is_some() {
                let payload = preparation
                    .as_ref()
                    .map(serde_json::to_vec)
                    .transpose()
                    .map_err(|_| StoreError::Integrity)?;
                diesel::sql_query(dialect.query("INSERT INTO conversation_native_details(conversation_id,preparation_payload,authentication_id) VALUES(?,?,?) ON CONFLICT(conversation_id) DO UPDATE SET preparation_payload=excluded.preparation_payload,authentication_id=excluded.authentication_id"))
                    .bind::<IdentitySql,_>(id).bind::<Nullable<Binary>,_>(payload).bind::<Nullable<IdentitySql>,_>(authentication).execute(connection).await?;
            } else {
                diesel::sql_query(
                    dialect
                        .query("DELETE FROM conversation_native_details WHERE conversation_id=?"),
                )
                .bind::<IdentitySql, _>(id)
                .execute(connection)
                .await?;
            }
            if let Some(supply) = &supply {
                let (kind, path) = match supply {
                    HarnessSupply::Managed => ("MANAGED", None),
                    HarnessSupply::Existing(path) => ("EXISTING", Some(path.as_str())),
                };
                diesel::sql_query(dialect.query("INSERT INTO conversation_applied_supply(conversation_id,supply_kind,executable_path) VALUES(?,?,?) ON CONFLICT(conversation_id) DO UPDATE SET supply_kind=excluded.supply_kind,executable_path=excluded.executable_path"))
                    .bind::<IdentitySql,_>(id).bind::<Text,_>(kind).bind::<Nullable<Text>,_>(path).execute(connection).await?;
            } else {
                diesel::sql_query(
                    dialect
                        .query("DELETE FROM conversation_applied_supply WHERE conversation_id=?"),
                )
                .bind::<IdentitySql, _>(id)
                .execute(connection)
                .await?;
            }
            Ok(())
        })
    }
    /// An observed state is not a guarantee of present process liveness. A Stop
    /// still carries this exact work identity and checks the actual native owner.
    pub async fn conversation_native_observation<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        agent_id: &str,
        conversation_id: &str,
        now: i64,
    ) -> Result<Option<ConversationNativeObservation>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let id = EntityId::from_dto(EntityKind::Conversation, conversation_id)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let owner = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            let row = conversation!(connection, dialect, id);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let execution = super::authority::current_agent_execution!(
                connection,
                dialect,
                owner.computer_id,
                agent
            );
            let Some(observed) = native_state!(connection, dialect, id) else {
                return Ok(None);
            };
            if execution != Some(observed.execution_id) {
                return Ok(None);
            }
            let mut view = observed.observation()?;
            if view.foreground == ConversationForeground::Running
                && let Some(work) = view.work_id.as_deref()
            {
                let clock = crate::directory::database_now!(connection, dialect);
                view.chat_progress = diesel::sql_query(dialect.query(
                    "SELECT a.activity,i.display_name,i.kind AS integration_kind FROM conversation_chat_activity a
                     JOIN connector_connections r ON r.connection_id=a.connection_id AND r.computer_id=?
                     JOIN connector_sessions s ON s.id=r.session_id AND s.execution_id=a.execution_id AND s.revoked_at IS NULL
                     JOIN control_instances ct ON ct.id=r.control_id AND ct.draining=FALSE
                     JOIN conversation_native_state n ON n.conversation_id=a.conversation_id AND n.execution_id=a.execution_id
                       AND n.source_snapshot=a.source_snapshot AND n.native_session_id=a.native_session_id AND n.ordinal=a.position_ordinal AND n.work_id=a.work_id
                     LEFT JOIN agent_integrations i ON i.id=a.integration_id AND i.agent_id=?
                     WHERE a.conversation_id=? AND a.execution_id=? AND a.source_snapshot=? AND a.native_session_id=?
                       AND a.position_ordinal=? AND a.work_id=? AND n.foreground='RUNNING' AND a.activity IS NOT NULL
                       AND a.expires_at>? AND r.expires_at>? AND ct.expires_at>? AND s.expires_at>?",
                ))
                .bind::<IdentitySql,_>(owner.computer_id).bind::<IdentitySql,_>(agent)
                .bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(observed.execution_id)
                .bind::<Text,_>(view.target.snapshot.as_str()).bind::<Text,_>(view.target.native_session.as_str())
                .bind::<BigInt,_>(view.position.ordinal()).bind::<Text,_>(work)
                .bind::<BigInt,_>(clock).bind::<BigInt,_>(clock).bind::<BigInt,_>(clock).bind::<BigInt,_>(clock)
                .get_result::<ActivityRow>(connection).await.optional()?
                .map(ActivityRow::presentation).transpose()?;
            }
            Ok(Some(view))
        })
    }
}
