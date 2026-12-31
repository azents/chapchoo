//! Setup uncertainty exists before a source is READY and is not input delivery.
use super::*;
use diesel::sql_types::Bool;

pub struct ConversationInputPreparation<'a> {
    pub agent_id: &'a str,
    pub conversation_id: &'a str,
    pub operation_id: &'a str,
}
struct ExternalReuse<'a> {
    execution: EntityId,
    kind: LiveReuse<'a>,
}
enum LiveReuse<'a> {
    Reconnect,
    Optional {
        settings: Option<&'a [(String, SecretDigest)]>,
        applied_operation: Option<EntityId>,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationPreparationFailure {
    NotAdmitted,
    /// Explicit failure before native launch, not a generic transport/session error.
    BeforeNativeLaunch,
    NativeRejected,
    SourceUnavailable,
    RetirementUnknown,
    CodexSpawnFailed,
    CodexExecutableMissing,
}
impl ConversationPreparationFailure {
    pub fn launch_failure(self) -> Option<CodexLaunchFailure> {
        match self {
            Self::CodexSpawnFailed => Some(CodexLaunchFailure::SpawnFailed),
            Self::CodexExecutableMissing => Some(CodexLaunchFailure::ExecutableMissing),
            _ => None,
        }
    }

    pub fn safe_before_launch_rejection(self) -> bool {
        matches!(self, Self::NotAdmitted | Self::BeforeNativeLaunch)
            || self.launch_failure().is_some()
    }

    fn database(self) -> &'static str {
        match self {
            Self::NotAdmitted => "NOT_ADMITTED",
            Self::BeforeNativeLaunch | Self::CodexSpawnFailed | Self::CodexExecutableMissing => {
                "BEFORE_NATIVE_LAUNCH"
            }
            Self::NativeRejected => "NATIVE_REJECTED",
            Self::SourceUnavailable => "SOURCE_UNAVAILABLE",
            Self::RetirementUnknown => "RETIREMENT_UNKNOWN",
        }
    }
    fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "NOT_ADMITTED" => Ok(Self::NotAdmitted),
            "BEFORE_NATIVE_LAUNCH" => Ok(Self::BeforeNativeLaunch),
            "NATIVE_REJECTED" => Ok(Self::NativeRejected),
            "SOURCE_UNAVAILABLE" => Ok(Self::SourceUnavailable),
            "RETIREMENT_UNKNOWN" => Ok(Self::RetirementUnknown),
            _ => Err(StoreError::Integrity),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexLaunchFailure {
    SpawnFailed,
    ExecutableMissing,
}
impl CodexLaunchFailure {
    fn database(self) -> &'static str {
        match self {
            Self::SpawnFailed => "SPAWN_FAILED",
            Self::ExecutableMissing => "EXECUTABLE_MISSING",
        }
    }
    fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "SPAWN_FAILED" => Ok(Self::SpawnFailed),
            "EXECUTABLE_MISSING" => Ok(Self::ExecutableMissing),
            _ => Err(StoreError::Integrity),
        }
    }
    fn preparation_failure(self) -> ConversationPreparationFailure {
        match self {
            Self::SpawnFailed => ConversationPreparationFailure::CodexSpawnFailed,
            Self::ExecutableMissing => ConversationPreparationFailure::CodexExecutableMissing,
        }
    }
}
#[derive(diesel::QueryableByName)]
struct LaunchFailureRow {
    #[diesel(sql_type=Text)]
    failure_kind: String,
}
#[derive(Clone, PartialEq, Eq)]
pub enum ConversationPreparationOutcome {
    /// A setup result, not current liveness, captured-source completion or input consumption.
    SessionReady(ConversationDeliveryTarget),
    Failed(ConversationPreparationFailure),
}
#[derive(Clone, PartialEq, Eq)]
pub enum ConversationPreparationState {
    PossibleForwarding,
    Known(ConversationPreparationOutcome),
}
pub struct ConversationPreparationFacts {
    pub execution_id: String,
    pub requested_supply: HarnessSupply,
    pub selection_request_id: Option<String>,
    pub fresh_native_allowed: bool,
    pub require_retained_source: bool,
    pub state: ConversationPreparationState,
}
pub enum ConversationPreparationAdmission {
    Granted {
        grant: ConversationForwardingGrant,
        requested_supply: HarnessSupply,
        selection_request_id: Option<String>,
        fresh_native_allowed: bool,
        require_retained_source: bool,
    },
    Existing(ConversationPreparationFacts),
    /// Setup is already owned by a connection startup. Do not grant another one.
    ObservedStartup {
        operation_id: String,
        facts: ConversationPreparationFacts,
    },
    SharedReadyInput {
        operation_id: String,
        target: ConversationDeliveryTarget,
    },
}
macro_rules! safe_debug {($($name:ty),+)=>{$(impl fmt::Debug for $name {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result {f.write_str(concat!(stringify!($name),"([REDACTED])"))}
})+};}
safe_debug!(
    ConversationInputPreparation<'_>,
    ConversationPreparationOutcome,
    ConversationPreparationState,
    ConversationPreparationFacts,
    ConversationPreparationAdmission
);

#[derive(diesel::QueryableByName)]
pub(crate) struct PreparationRow {
    #[diesel(sql_type=IdentitySql)]
    execution_id: EntityId,
    #[diesel(sql_type=Text)]
    supply_kind: String,
    #[diesel(sql_type=Nullable<Text>)]
    executable_path: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    selection_request_id: Option<String>,
    #[diesel(sql_type=Text)]
    preparation_state: String,
    #[diesel(sql_type=Nullable<Text>)]
    ready_snapshot: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    ready_native_session: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    failure_kind: Option<String>,
    #[diesel(sql_type=Nullable<Text>)]
    launch_failure: Option<String>,
    #[diesel(sql_type=diesel::sql_types::Bool)]
    fresh_native_allowed: bool,
    #[diesel(sql_type=diesel::sql_types::Bool)]
    require_retained_source: bool,
}
impl PreparationRow {
    fn state(&self) -> Result<ConversationPreparationState, StoreError> {
        use ConversationPreparationOutcome as Outcome;
        use ConversationPreparationState as State;
        Ok(
            match (
                self.preparation_state.as_str(),
                &self.ready_snapshot,
                &self.ready_native_session,
                &self.failure_kind,
            ) {
                ("POSSIBLE", None, None, None) => State::PossibleForwarding,
                ("READY", Some(snapshot), Some(native), None) => {
                    State::Known(Outcome::SessionReady(ConversationDeliveryTarget {
                        snapshot: SnapshotId::parse(snapshot.clone())
                            .map_err(|_| StoreError::Integrity)?,
                        native_session: NativeConversationId::parse(native.clone())
                            .map_err(|_| StoreError::Integrity)?,
                    }))
                }
                ("FAILED", None, None, Some(kind)) => {
                    State::Known(Outcome::Failed(match self.launch_failure.as_deref() {
                        Some(value) if kind == "BEFORE_NATIVE_LAUNCH" => {
                            CodexLaunchFailure::parse(value)?.preparation_failure()
                        }
                        Some(_) => return Err(StoreError::Integrity),
                        None => ConversationPreparationFailure::parse(kind)?,
                    }))
                }
                _ => return Err(StoreError::Integrity),
            },
        )
    }
    pub(crate) fn facts(&self) -> Result<ConversationPreparationFacts, StoreError> {
        let supply = match (self.supply_kind.as_str(), &self.executable_path) {
            ("MANAGED", None) => HarnessSupply::Managed,
            ("EXISTING", Some(path)) => HarnessSupply::Existing(
                ExistingCodexPath::parse(path.clone()).map_err(|_| StoreError::Integrity)?,
            ),
            _ => return Err(StoreError::Integrity),
        };
        Ok(ConversationPreparationFacts {
            execution_id: self.execution_id.to_dto(EntityKind::Execution),
            requested_supply: supply,
            selection_request_id: self.selection_request_id.clone(),
            fresh_native_allowed: self.fresh_native_allowed,
            require_retained_source: self.require_retained_source,
            state: self.state()?,
        })
    }
}
#[derive(diesel::QueryableByName)]
struct InputTarget {
    #[diesel(sql_type=Nullable<Text>)]
    target_snapshot: Option<String>,
}
#[derive(diesel::QueryableByName)]
struct SetupInput {
    #[diesel(sql_type = Nullable<Text>)]
    target_snapshot: Option<String>,
    #[diesel(sql_type = BigInt)]
    accepted_at: i64,
    #[diesel(sql_type = Text)]
    queue_state: String,
}
#[derive(diesel::QueryableByName)]
struct PriorStartup {
    #[diesel(sql_type=BigInt)]
    n: i64,
}
#[derive(diesel::QueryableByName)]
struct StartupHead {
    #[diesel(sql_type=IdentitySql)]
    operation_id: EntityId,
    #[diesel(sql_type=IdentitySql)]
    execution_id: EntityId,
    #[diesel(sql_type=Nullable<IdentitySql>)]
    ready_connection_id: Option<EntityId>,
}
pub(super) fn startup_attempt_sql(predicate: &str) -> String {
    format!(
        "SELECT CAST(count(*) AS BIGINT) AS n FROM (
            SELECT p.preparation_state,p.failure_kind,p.fresh_native_allowed
            FROM conversation_input_preparation p
            JOIN conversation_inputs i ON i.id=p.operation_id
            WHERE i.conversation_id=?
            UNION ALL
            SELECT preparation_state,failure_kind,fresh_native_allowed
            FROM conversation_startups
            WHERE conversation_id=?
        ) attempts WHERE {predicate}"
    )
}
macro_rules! input {
    ($connection:expr,$dialect:expr,$conversation:expr,$operation:expr) => {{
        diesel::sql_query($dialect.query(
            "SELECT target_snapshot FROM conversation_inputs WHERE conversation_id=? AND id=?",
        ))
        .bind::<IdentitySql, _>($conversation)
        .bind::<IdentitySql, _>($operation)
        .get_result::<InputTarget>($connection)
        .await
        .optional()?
        .ok_or(StoreError::NotFound)?
    }};
}
macro_rules! preparation {
    ($connection:expr,$dialect:expr,$operation:expr) => {{
        diesel::sql_query(
            $dialect.query("SELECT * FROM conversation_input_preparation WHERE operation_id=?"),
        )
        .bind::<IdentitySql, _>($operation)
        .get_result::<PreparationRow>($connection)
        .await
        .optional()?
    }};
}
fn ids(
    draft: &ConversationInputPreparation<'_>,
) -> Result<(EntityId, EntityId, EntityId), StoreError> {
    Ok((
        EntityId::from_dto(EntityKind::Agent, draft.agent_id)?,
        EntityId::from_dto(EntityKind::Conversation, draft.conversation_id)?,
        EntityId::from_dto(EntityKind::ConversationOperation, draft.operation_id)?,
    ))
}
impl Store {
    /// Native dequeue validates the sealed server intent again. A Control call
    /// alone cannot create setup permission or change its saved supply choice.
    pub async fn check_conversation_input_preparation(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationInputPreparation<'_>,
        supply: &HarnessSupply,
        fresh: Option<(bool, bool)>,
        target: Option<&ConversationDeliveryTarget>,
    ) -> Result<(), StoreError> {
        let (agent, id, operation) = ids(draft)?;
        operation!(self, |connection, dialect| {
            let row = super::records::source_conversation!(connection, dialect, source, id);
            let route = connector!(connection, dialect, source);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let input = diesel::sql_query(dialect.query(
                "SELECT target_snapshot,accepted_at,queue_state FROM conversation_inputs WHERE conversation_id=? AND id=?",
            ))
            .bind::<IdentitySql, _>(id)
            .bind::<IdentitySql, _>(operation)
            .get_result::<SetupInput>(connection)
            .await
            .optional()?;
            let startup_query = "SELECT execution_id,supply_kind,executable_path,selection_request_id,preparation_state,ready_snapshot,ready_native_session,failure_kind,launch_failure,fresh_native_allowed,require_retained_source FROM conversation_startups WHERE conversation_id=? AND operation_id=?";
            let startup_query = match dialect {
                Dialect::Postgres => format!("{startup_query} FOR UPDATE"),
                Dialect::Sqlite => startup_query.to_owned(),
            };
            let startup = diesel::sql_query(dialect.query(&startup_query))
                .bind::<IdentitySql, _>(id)
                .bind::<IdentitySql, _>(operation)
                .get_result::<PreparationRow>(connection)
                .await
                .optional()?;
            let previous = match (input.is_some(), startup) {
                (true, Some(_)) => return Err(StoreError::Integrity),
                (true, None) => {
                    preparation!(connection, dialect, operation).ok_or(StoreError::NotFound)?
                }
                (false, Some(startup)) => startup,
                (false, None) => return Err(StoreError::NotFound),
            };
            if let Some(input) = &input {
                let now = crate::directory::database_now!(connection, dialect);
                if input.queue_state != "PENDING"
                    || input
                        .accepted_at
                        .saturating_add(super::input_queue::INPUT_LIFETIME_MS)
                        <= now
                {
                    return Err(StoreError::InvalidTransition);
                }
            } else {
                if !super::authority::input_ready!(
                    connection,
                    dialect,
                    route.computer_id,
                    Some(agent)
                ) {
                    return Err(StoreError::InvalidTransition);
                }
                let intent = diesel::sql_query(dialect.query(
                    "SELECT intended_snapshot,intended_native_session,expires_at FROM conversation_startups WHERE operation_id=?",
                ))
                .bind::<IdentitySql, _>(operation)
                .get_result::<super::startup::StartupIntent>(connection)
                .await?;
                if intent.expires_at <= crate::directory::database_now!(connection, dialect) {
                    return Err(StoreError::InvalidTransition);
                }
                match (
                    intent.intended_snapshot.as_deref(),
                    intent.intended_native_session.as_deref(),
                    fresh,
                    target,
                ) {
                    (None, None, Some(_), None) => {}
                    (Some(snapshot), Some(native), None, Some(target))
                        if target.snapshot.as_str() == snapshot
                            && target.native_session.as_str() == native => {}
                    _ => return Err(StoreError::Conflict),
                }
            }
            if previous.execution_id != route._execution_id
                || &previous.facts()?.requested_supply != supply
                || !matches!(
                    previous.state()?,
                    ConversationPreparationState::PossibleForwarding
                )
            {
                return Err(StoreError::Conflict);
            }
            let selected = system_prompts::selected_preparation!(connection, dialect, id)
                .ok_or(StoreError::InvalidTransition)?;
            if selected.operation_id != operation {
                return Err(StoreError::InvalidTransition);
            }
            let submitted = input
                .as_ref()
                .and_then(|input| input.target_snapshot.as_deref());
            match (submitted, fresh, target) {
                (None, Some((allowed, require_retained)), None)
                    if allowed == previous.fresh_native_allowed
                        && require_retained == previous.require_retained_source
                        && (row.source_snapshot.is_none()
                            || (input.is_none() && row.source_state == "LOADING")) => {}
                (Some(snapshot), None, Some(target))
                    if snapshot == target.snapshot.as_str()
                        && row.source_snapshot.as_deref() == Some(snapshot)
                        && row.native_session_id.as_deref()
                            == Some(target.native_session.as_str())
                        && row.source_state == "READY" => {}
                (None, None, Some(target))
                    if !previous.fresh_native_allowed
                        && row.source_state == "READY"
                        && row.source_snapshot.as_deref() == Some(target.snapshot.as_str())
                        && row.native_session_id.as_deref()
                            == Some(target.native_session.as_str()) => {}
                _ => return Err(StoreError::InvalidTransition),
            }
            if input.is_none() {
                let now = crate::directory::database_now!(connection, dialect);
                let admitted = diesel::sql_query(dialect.query(
                    "UPDATE conversation_startups SET native_admitted=TRUE
                     WHERE operation_id=? AND preparation_state='POSSIBLE' AND expires_at>?",
                ))
                .bind::<IdentitySql, _>(operation)
                .bind::<BigInt, _>(now)
                .execute(connection)
                .await?;
                if admitted != 1 {
                    return Err(StoreError::InvalidTransition);
                }
            }
            Ok(())
        })
    }
    /// Capture saved supply and possible setup forwarding atomically. No source
    /// READY/native message identity is fabricated to obtain this separate grant.
    pub async fn begin_conversation_input_preparation(
        &self,
        actor: &SecretDigest,
        expected: &crate::ResolvedRoute,
        draft: &ConversationInputPreparation<'_>,
        now: i64,
        claim_id: &str,
    ) -> Result<ConversationPreparationAdmission, StoreError> {
        self.begin_conversation_input_preparation_for(
            super::authority::OwnerAuthority::Product {
                actor: actor.into(),
                now,
            },
            expected,
            draft,
            claim_id,
            None,
        )
        .await
    }
    pub async fn queued_begin_conversation_input_preparation(
        &self,
        authority: &ConversationInputAuthority,
        expected: &crate::ResolvedRoute,
        draft: &ConversationInputPreparation<'_>,
    ) -> Result<ConversationPreparationAdmission, StoreError> {
        self.queued_begin_configured_input_preparation(authority, expected, draft, None)
            .await
    }

    pub async fn queued_begin_configured_input_preparation(
        &self,
        authority: &ConversationInputAuthority,
        expected: &crate::ResolvedRoute,
        draft: &ConversationInputPreparation<'_>,
        required: Option<&chapchoo_domain::ExecutionConfiguration<'_>>,
    ) -> Result<ConversationPreparationAdmission, StoreError> {
        if authority.input_id != draft.operation_id {
            return Err(StoreError::InvalidInput);
        }
        self.begin_conversation_input_preparation_for(
            super::authority::OwnerAuthority::Queued(authority),
            expected,
            draft,
            &authority.claim_id,
            required,
        )
        .await
    }
    async fn begin_conversation_input_preparation_for(
        &self,
        authority: super::authority::OwnerAuthority<'_>,
        expected: &crate::ResolvedRoute,
        draft: &ConversationInputPreparation<'_>,
        claim_id: &str,
        required: Option<&chapchoo_domain::ExecutionConfiguration<'_>>,
    ) -> Result<ConversationPreparationAdmission, StoreError> {
        let (agent, id, operation) = ids(draft)?;
        operation!(self, |connection, dialect| {
            let Some((owner, _now)) = super::authority::owned_authority!(
                self,
                connection,
                dialect,
                &authority,
                agent,
                Some(id)
            ) else {
                return Err(StoreError::InvalidTransition);
            };
            let (route, session_id) = super::delivery::dispatch_route!(
                connection,
                dialect,
                expected,
                owner.computer_id,
                agent
            );
            let row = conversation!(connection, dialect, id);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let input = input!(connection, dialect, id, operation);
            if let Some(previous) = preparation!(connection, dialect, operation) {
                if previous.execution_id != route._execution_id {
                    return Err(StoreError::Conflict);
                }
                return Ok(ConversationPreparationAdmission::Existing(
                    previous.facts()?,
                ));
            }
            if !super::authority::input_ready!(connection, dialect, owner.computer_id, Some(agent))
            {
                return Err(StoreError::InvalidTransition);
            }
            super::input_queue::require_consumer!(connection, dialect, operation, claim_id);
            let mut retired = false;
            let covered = loop {
                let head = diesel::sql_query(dialect.query(
                    "SELECT operation_id,execution_id,ready_connection_id FROM conversation_startups WHERE conversation_id=? ORDER BY admitted_at DESC, operation_id DESC LIMIT 1",
                ))
                .bind::<IdentitySql, _>(id)
                .get_result::<StartupHead>(connection)
                .await
                .optional()?;
                let Some(head) = head else {
                    break None;
                };
                let facts = diesel::sql_query(dialect.query(
                    "SELECT execution_id,supply_kind,executable_path,selection_request_id,preparation_state,ready_snapshot,ready_native_session,failure_kind,launch_failure,fresh_native_allowed,require_retained_source FROM conversation_startups WHERE operation_id=?",
                ))
                .bind::<IdentitySql, _>(head.operation_id)
                .get_result::<PreparationRow>(connection)
                .await?
                .facts()?;
                let intent = diesel::sql_query(dialect.query(
                    "SELECT intended_snapshot,intended_native_session,expires_at FROM conversation_startups WHERE operation_id=?",
                ))
                .bind::<IdentitySql, _>(head.operation_id)
                .get_result::<super::startup::StartupIntent>(connection)
                .await?;
                let intended = match (
                    intent.intended_snapshot.as_deref(),
                    intent.intended_native_session.as_deref(),
                ) {
                    (Some(snapshot), Some(native)) => Some((snapshot, native)),
                    (None, None) => None,
                    _ => return Err(StoreError::Integrity),
                };
                let action = super::startup::recover_startup(
                    Some(&facts),
                    head.execution_id == route._execution_id,
                    head.ready_connection_id
                        == Some(EntityId::from_dto(
                            EntityKind::Connection,
                            &expected.component.connection_id,
                        )?),
                    &row.source_state,
                    row.source_snapshot.as_deref(),
                    row.native_session_id.as_deref(),
                    intended,
                )?;
                if !matches!(action, super::startup::StartupRecovery::RetirePrevious) {
                    if super::startup::startup_covers_input(
                        &facts,
                        head.execution_id == route._execution_id,
                        head.ready_connection_id
                            == Some(EntityId::from_dto(
                                EntityKind::Connection,
                                &expected.component.connection_id,
                            )?),
                        &row.source_state,
                        row.source_snapshot.as_deref(),
                        row.native_session_id.as_deref(),
                        input.target_snapshot.as_deref(),
                    ) {
                        break Some((
                            head.operation_id.to_dto(EntityKind::ConversationOperation),
                            facts,
                        ));
                    }
                    break None;
                }
                if retired {
                    return Err(StoreError::Conflict);
                }
                let changed = diesel::sql_query(dialect.query(
                    "UPDATE conversation_startups SET preparation_state='FAILED',failure_kind='RETIREMENT_UNKNOWN' WHERE operation_id=? AND preparation_state='POSSIBLE'",
                ))
                .bind::<IdentitySql, _>(head.operation_id)
                .execute(connection)
                .await?;
                if changed != 1 {
                    return Err(StoreError::Conflict);
                }
                retired = true;
            };
            let selected = system_prompts::selected_preparation!(connection, dialect, id);
            let configuration_current = if let (Some(required), Some(selected)) =
                (required, &selected)
                && selected.preparation_state == "READY"
                && super::input_admissions::is_independent_admission!(
                    connection, dialect, id, operation
                ) {
                #[derive(diesel::QueryableByName)]
                struct AppliedConfiguration {
                    #[diesel(sql_type=Text)]
                    sources_json: String,
                    #[diesel(sql_type=Binary)]
                    tool_catalog: Vec<u8>,
                }
                let evidence = diesel::sql_query(dialect.query(
                    "SELECT sources_json,tool_catalog FROM project_instruction_evidence
                     WHERE conversation_id=? AND operation_id=? AND applied_at IS NOT NULL",
                ))
                .bind::<IdentitySql, _>(id)
                .bind::<IdentitySql, _>(selected.operation_id)
                .get_result::<AppliedConfiguration>(connection)
                .await
                .optional()?;
                if let Some(evidence) = evidence {
                    let instructions = serde_json::from_str(&evidence.sources_json)
                        .map_err(|_| StoreError::Integrity)?;
                    chapchoo_domain::ExecutionConfiguration {
                        instructions: &instructions,
                        tools: &evidence.tool_catalog,
                    }
                    .initialization_for(required)
                        != chapchoo_domain::Initialization::BeforeInput
                } else {
                    false
                }
            } else {
                true
            };
            if let Some((operation_id, facts)) = covered {
                if configuration_current
                    && selected.as_ref().is_some_and(|selected| {
                        selected
                            .operation_id
                            .to_dto(EntityKind::ConversationOperation)
                            == operation_id
                    })
                {
                    return Ok(ConversationPreparationAdmission::ObservedStartup {
                        operation_id,
                        facts,
                    });
                }
                if matches!(
                    facts.state,
                    ConversationPreparationState::PossibleForwarding
                ) {
                    return Err(StoreError::InvalidTransition);
                }
            }
            if configuration_current
                && super::input_admissions::is_independent_admission!(
                    connection, dialect, id, operation
                )
            {
                let connection_id =
                    EntityId::from_dto(EntityKind::Connection, &expected.component.connection_id)?;
                let selection = super::supply::current_supply!(connection, dialect, agent);
                let request_id = selection
                    .saved
                    .as_ref()
                    .map(|receipt| receipt.request_id.as_str());
                #[derive(diesel::QueryableByName)]
                struct ReadyInput {
                    #[diesel(sql_type=IdentitySql)]
                    operation_id: EntityId,
                    #[diesel(sql_type=Text)]
                    ready_snapshot: String,
                    #[diesel(sql_type=Text)]
                    ready_native_session: String,
                }
                let shared = diesel::sql_query(dialect.query(
                    "SELECT p.operation_id,p.ready_snapshot,p.ready_native_session
                     FROM chat_input_ready_preparations p
                     JOIN conversations c ON c.id=p.conversation_id AND c.current_preparation_operation_id=p.operation_id
                     JOIN project_instruction_evidence e ON e.operation_id=p.operation_id AND e.conversation_id=c.id
                     LEFT JOIN agent_system_prompts prompt ON prompt.agent_id=c.agent_id
                     WHERE p.conversation_id=? AND p.execution_id=? AND p.connection_id=?
                       AND c.source_state='READY' AND p.ready_snapshot=c.source_snapshot AND p.ready_native_session=c.native_session_id
                       AND (p.selection_request_id=? OR (p.selection_request_id IS NULL AND ? IS NULL))
                       AND (? IS NULL OR p.ready_snapshot=?)
                       AND e.applied_at IS NOT NULL AND e.owner_content=COALESCE(prompt.content,'')",
                ))
                .bind::<IdentitySql, _>(id)
                .bind::<IdentitySql, _>(route._execution_id)
                .bind::<IdentitySql, _>(connection_id)
                .bind::<Nullable<Text>, _>(request_id)
                .bind::<Nullable<Text>, _>(request_id)
                .bind::<Nullable<Text>, _>(input.target_snapshot.as_deref())
                .bind::<Nullable<Text>, _>(input.target_snapshot.as_deref())
                .get_result::<ReadyInput>(connection)
                .await
                .optional()?;
                if let Some(shared) = shared {
                    return Ok(ConversationPreparationAdmission::SharedReadyInput {
                        operation_id: shared
                            .operation_id
                            .to_dto(EntityKind::ConversationOperation),
                        target: ConversationDeliveryTarget {
                            snapshot: SnapshotId::parse(shared.ready_snapshot)
                                .map_err(|_| StoreError::Integrity)?,
                            native_session: NativeConversationId::parse(
                                shared.ready_native_session,
                            )
                            .map_err(|_| StoreError::Integrity)?,
                        },
                    });
                }
            }
            if selected.is_some_and(|selected| {
                selected.execution_id == Some(route._execution_id)
                    && selected.preparation_state == "POSSIBLE"
            }) {
                return Err(StoreError::InvalidTransition);
            }
            let target = input
                .target_snapshot
                .map(SnapshotId::parse)
                .transpose()
                .map_err(|_| StoreError::Integrity)?;
            let valid = match (&row.source()?, &target) {
                (ConversationSource::NotStarted, None) => true,
                (ConversationSource::Ready { snapshot, .. }, Some(target)) => snapshot == target,
                // A first NotStarted input may resume the retained source when
                // connection startup does not already own that setup.
                (ConversationSource::Ready { .. }, None) => true,
                _ => false,
            };
            if !valid {
                return Err(StoreError::InvalidTransition);
            }
            let prior=diesel::sql_query(dialect.query(&startup_attempt_sql("NOT (preparation_state='FAILED' AND (failure_kind IN ('NOT_ADMITTED','BEFORE_NATIVE_LAUNCH','NATIVE_REJECTED') OR (failure_kind='SOURCE_UNAVAILABLE' AND fresh_native_allowed=FALSE)))")))
                .bind::<IdentitySql,_>(id).bind::<IdentitySql,_>(id).get_result::<PriorStartup>(connection).await?;
            // Seal positive fresh-context permission once, rather than deriving
            // it later from a missing local owner or lost transport result.
            // A settled explicit rejection is not a native context. A failed
            // resume-only lookup cannot create one either. Unresolved starts,
            // retirement uncertainty and session-ready outcomes remain barriers.
            let fresh_native_allowed =
                target.is_none() && row.native_session_id.is_none() && prior.n == 0;
            let rejected = diesel::sql_query(dialect.query(&startup_attempt_sql(
                "preparation_state='FAILED' AND failure_kind='NATIVE_REJECTED'",
            )))
            .bind::<IdentitySql, _>(id)
            .bind::<IdentitySql, _>(id)
            .get_result::<PriorStartup>(connection)
            .await?;
            // Rejection can follow restoration too. Recovery may use the retained
            // capture, but never manufacture its replacement if that copy is lost.
            let require_retained_source = rejected.n > 0;
            let selection = super::supply::current_supply!(connection, dialect, agent);
            let selection_request_id = selection.saved.map(|receipt| receipt.request_id);
            let (kind, path) = match &selection.supply {
                HarnessSupply::Managed => ("MANAGED", None),
                HarnessSupply::Existing(path) => ("EXISTING", Some(path.as_str())),
            };
            super::input_queue::require_consumer!(connection, dialect, operation, claim_id);
            diesel::sql_query(dialect.query("INSERT INTO conversation_input_preparation(operation_id,execution_id,supply_kind,executable_path,selection_request_id,fresh_native_allowed,require_retained_source,preparation_state) VALUES(?,?,?,?,?,?,?,'POSSIBLE')"))
                .bind::<IdentitySql,_>(operation).bind::<IdentitySql,_>(route._execution_id).bind::<Text,_>(kind).bind::<Nullable<Text>,_>(path)
                .bind::<Nullable<Text>,_>(selection_request_id.as_deref()).bind::<diesel::sql_types::Bool,_>(fresh_native_allowed).bind::<diesel::sql_types::Bool,_>(require_retained_source).execute(connection).await?;
            diesel::sql_query(
                dialect.query(
                    "UPDATE conversations SET current_preparation_operation_id=? WHERE id=?",
                ),
            )
            .bind::<IdentitySql, _>(operation)
            .bind::<IdentitySql, _>(id)
            .execute(connection)
            .await?;
            diesel::sql_query(
                dialect.query("DELETE FROM project_instruction_evidence WHERE agent_id=?"),
            )
            .bind::<IdentitySql, _>(agent)
            .execute(connection)
            .await?;
            Ok(ConversationPreparationAdmission::Granted {
                grant: ConversationForwardingGrant {
                    execution_id: route._execution_id.to_dto(EntityKind::Execution),
                    connector_session_id: session_id,
                },
                requested_supply: selection.supply,
                selection_request_id,
                fresh_native_allowed,
                require_retained_source,
            })
        })
    }
    /// Publish only an actual setup observation. Even READY grants no text replay
    /// and says nothing about later scope liveness or model work completion.
    pub async fn complete_conversation_input_preparation(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationInputPreparation<'_>,
        outcome: &ConversationPreparationOutcome,
    ) -> Result<(), StoreError> {
        let connection = matches!(outcome, ConversationPreparationOutcome::SessionReady(_))
            .then_some(source.connection_id);
        self.report_conversation_input_preparation(
            source,
            draft,
            outcome,
            connection,
            connection.is_some(),
        )
        .await
    }
    /// The live route authenticates delivery of the report, but the actual
    /// application may have happened on a previous connection of this owner.
    pub async fn report_conversation_input_preparation(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationInputPreparation<'_>,
        outcome: &ConversationPreparationOutcome,
        application_connection_id: Option<&str>,
        external_tools_applied: bool,
    ) -> Result<(), StoreError> {
        self.record_preparation(
            source,
            draft,
            outcome,
            application_connection_id,
            external_tools_applied,
            None,
        )
        .await
        .map(|_| ())
    }

    /// Record a read-only reuse of the exact applied owner only while the entire
    /// integration set still matches the bounded selection. No invocation or
    /// input grant is created by this transaction.
    pub async fn confirm_mcp_reuse(
        &self,
        source: &crate::ConnectorSource<'_>,
        scope: &super::external_mcp::McpAppliedScope<'_>,
        settings: Option<&[(String, SecretDigest)]>,
        applied_operation: Option<&str>,
    ) -> Result<bool, StoreError> {
        if settings.is_some_and(|items| items.len() > 128) {
            return Err(StoreError::InvalidInput);
        }
        self.record_live_reuse(
            source,
            scope,
            LiveReuse::Optional {
                settings,
                applied_operation: applied_operation
                    .map(|id| EntityId::from_dto(EntityKind::ConversationOperation, id))
                    .transpose()?,
            },
        )
        .await
    }

    /// Confirm native readiness for a retained startup independently of optional tools.
    pub async fn confirm_native_reconnect(
        &self,
        source: &crate::ConnectorSource<'_>,
        scope: &super::external_mcp::McpAppliedScope<'_>,
    ) -> Result<bool, StoreError> {
        self.record_live_reuse(source, scope, LiveReuse::Reconnect)
            .await
    }

    async fn record_live_reuse(
        &self,
        source: &crate::ConnectorSource<'_>,
        scope: &super::external_mcp::McpAppliedScope<'_>,
        kind: LiveReuse<'_>,
    ) -> Result<bool, StoreError> {
        self.record_preparation(
            source,
            &ConversationInputPreparation {
                agent_id: scope.preparation.execution.agent_id,
                conversation_id: scope.preparation.execution.conversation_id,
                operation_id: scope.preparation.operation_id,
            },
            &ConversationPreparationOutcome::SessionReady(scope.target.clone()),
            Some(source.connection_id),
            false,
            Some(ExternalReuse {
                execution: EntityId::from_dto(
                    EntityKind::Execution,
                    scope.preparation.execution.execution_id,
                )?,
                kind,
            }),
        )
        .await
    }

    async fn record_preparation(
        &self,
        source: &crate::ConnectorSource<'_>,
        draft: &ConversationInputPreparation<'_>,
        outcome: &ConversationPreparationOutcome,
        application_connection_id: Option<&str>,
        external_tools_applied: bool,
        reuse: Option<ExternalReuse<'_>>,
    ) -> Result<bool, StoreError> {
        let (agent, id, operation) = ids(draft)?;
        let application_connection = match (outcome, application_connection_id) {
            (ConversationPreparationOutcome::SessionReady(_), Some(connection)) => {
                Some(EntityId::from_dto(EntityKind::Connection, connection)?)
            }
            (_, None) => None,
            _ => return Err(StoreError::InvalidInput),
        };
        let external_connection = if external_tools_applied {
            Some(application_connection.ok_or(StoreError::InvalidInput)?)
        } else {
            None
        };
        let (state, snapshot, native, failure) = match outcome {
            ConversationPreparationOutcome::SessionReady(target) => (
                "READY",
                Some(target.snapshot.as_str()),
                Some(target.native_session.as_str()),
                None,
            ),
            ConversationPreparationOutcome::Failed(kind) => {
                ("FAILED", None, None, Some(kind.database()))
            }
        };
        let launch_failure = match outcome {
            ConversationPreparationOutcome::Failed(kind) => {
                kind.launch_failure().map(CodexLaunchFailure::database)
            }
            ConversationPreparationOutcome::SessionReady(_) => None,
        };
        operation!(self, notify Conversation(draft.conversation_id), |connection, dialect| {
            // This takes the same verified team lock as integration mutation.
            let row = super::records::source_conversation!(connection, dialect, source, id);
            let route = connector!(connection, dialect, source);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let input_exists = diesel::sql_query(dialect.query(
                "SELECT target_snapshot FROM conversation_inputs WHERE conversation_id=? AND id=?",
            ))
            .bind::<IdentitySql, _>(id)
            .bind::<IdentitySql, _>(operation)
            .get_result::<InputTarget>(connection)
            .await
            .optional()?
            .is_some();
            let startup_query = "SELECT execution_id,supply_kind,executable_path,selection_request_id,preparation_state,ready_snapshot,ready_native_session,failure_kind,launch_failure,fresh_native_allowed,require_retained_source FROM conversation_startups WHERE conversation_id=? AND operation_id=?";
            let startup_query = match dialect {
                Dialect::Postgres => format!("{startup_query} FOR UPDATE"),
                Dialect::Sqlite => startup_query.to_owned(),
            };
            let startup_exists = diesel::sql_query(dialect.query(&startup_query))
            .bind::<IdentitySql, _>(id)
            .bind::<IdentitySql, _>(operation)
            .get_result::<PreparationRow>(connection)
            .await
            .optional()?;
            let previous = match (input_exists, startup_exists) {
                (true, Some(_)) => return Err(StoreError::Integrity),
                (true, None) => preparation!(connection, dialect, operation)
                    .ok_or(StoreError::InvalidTransition)?,
                (false, Some(startup)) => startup,
                (false, None) => return Err(StoreError::InvalidTransition),
            };
            if previous.execution_id != route._execution_id {
                return Err(StoreError::Conflict);
            }
            let mut retain_external_selection = false;
            if let Some(ExternalReuse { execution, kind }) = reuse {
                #[derive(diesel::QueryableByName)]
                struct ReuseEvidence {
                    #[diesel(sql_type = Nullable<IdentitySql>)]
                    external_input_id: Option<EntityId>,
                    #[diesel(sql_type = Nullable<IdentitySql>)]
                    ready_connection_id: Option<EntityId>,
                    #[diesel(sql_type = Nullable<IdentitySql>)]
                    external_ready_connection_id: Option<EntityId>,
                    #[diesel(sql_type = Nullable<IdentitySql>)]
                    predecessor_external_connection: Option<EntityId>,
                    #[diesel(sql_type = Nullable<IdentitySql>)]
                    applied_predecessor: Option<EntityId>,
                    #[diesel(sql_type = Bool)]
                    retained_launch_on_previous_connection: bool,
                }
                if input_exists || execution != route._execution_id || row.source_state != "READY" {
                    return Ok(false);
                }
                let reuse = diesel::sql_query(dialect.query(
                    "SELECT s.external_input_id,s.ready_connection_id,s.external_ready_connection_id,
                       p.external_ready_connection_id AS predecessor_external_connection,p.operation_id AS applied_predecessor,
                       EXISTS (
                         SELECT 1 FROM execution_authentication_applications a
                         JOIN conversation_startups l ON l.operation_id=a.operation_id
                         JOIN project_instruction_evidence e ON e.operation_id=s.operation_id
                           AND e.agent_id=a.agent_id AND e.conversation_id=a.conversation_id
                           AND e.execution_id=a.execution_id
                         WHERE a.conversation_id=s.conversation_id AND a.execution_id=s.execution_id
                           AND a.agent_id=? AND a.is_current=TRUE
                           AND l.preparation_state='READY' AND l.ready_connection_id<>?
                           AND l.ready_snapshot=s.intended_snapshot AND l.ready_native_session=s.intended_native_session
                       ) AS retained_launch_on_previous_connection
                     FROM conversation_startups s LEFT JOIN conversation_startups p ON p.operation_id=s.external_predecessor_id
                     AND p.conversation_id=s.conversation_id AND p.execution_id=s.execution_id
                     AND p.preparation_state='READY' AND p.ready_snapshot=s.intended_snapshot AND p.ready_native_session=s.intended_native_session
                     WHERE s.operation_id=? AND s.conversation_id=?"
                )).bind::<IdentitySql,_>(agent)
                    .bind::<IdentitySql,_>(application_connection.ok_or(StoreError::InvalidInput)?)
                    .bind::<IdentitySql,_>(operation).bind::<IdentitySql,_>(id)
                    .get_result::<ReuseEvidence>(connection).await?;
                if reuse.external_ready_connection_id.is_some() {
                    return Ok(false);
                }
                if previous.state()? == ConversationPreparationState::Known(outcome.clone()) {
                    return Ok(reuse.ready_connection_id == application_connection);
                }
                let selected = system_prompts::selected_preparation!(connection, dialect, id)
                    .ok_or(StoreError::InvalidTransition)?;
                if selected.operation_id != operation
                    || selected.execution_id != Some(execution)
                    || selected.preparation_state != "POSSIBLE"
                {
                    return Ok(false);
                }
                match kind {
                    LiveReuse::Reconnect
                        if reuse.external_input_id.is_none()
                            && reuse.retained_launch_on_previous_connection
                            && reuse.applied_predecessor.is_none() =>
                    {
                        if !super::authority::input_ready!(connection, dialect, route.computer_id, Some(agent)) {
                            return Ok(false);
                        }
                    }
                    LiveReuse::Optional { settings: Some(settings), applied_operation }
                        if reuse.external_input_id.is_some() =>
                    {
                        match applied_operation {
                            Some(applied)
                                if reuse.applied_predecessor == Some(applied)
                                    && reuse.predecessor_external_connection == application_connection =>
                            {
                                retain_external_selection = true;
                            }
                            None if reuse.predecessor_external_connection != application_connection => {}
                            _ => return Ok(false),
                        }
                        let expected = settings
                            .iter()
                            .map(|(id, digest)| (id.as_str(), digest))
                            .collect::<std::collections::BTreeMap<_, _>>();
                        if expected.len() != settings.len() {
                            return Err(StoreError::InvalidInput);
                        }
                        let current = diesel::sql_query(dialect.query(
                            "SELECT id,kind FROM agent_integrations WHERE agent_id=? AND kind IN ('MCP','GITHUB') ORDER BY id LIMIT 129"
                        )).bind::<IdentitySql,_>(agent).load::<super::external_mcp::IntegrationRow>(connection).await?;
                        if current.len() != settings.len() {
                            return Ok(false);
                        }
                        for row in current {
                            let id = row.id.to_dto(EntityKind::AgentIntegration);
                            let Some(digest) = expected.get(id.as_str()) else {
                                return Ok(false);
                            };
                            let Some(target)=super::external_mcp::external_target!(
                                connection,dialect,agent,row.id,row.kind.as_str()
                            ) else {return Ok(false);};
                            if !target.key(self,draft.agent_id,&id)?.matches_digest(digest) {
                                return Ok(false);
                            }
                        }
                    }
                    _ => return Ok(false),
                }
            }
            if !input_exists && let ConversationPreparationOutcome::SessionReady(target) = outcome {
                let intent = diesel::sql_query(dialect.query(
                    "SELECT intended_snapshot,intended_native_session,expires_at FROM conversation_startups WHERE operation_id=?",
                ))
                .bind::<IdentitySql, _>(operation)
                .get_result::<super::startup::StartupIntent>(connection)
                .await?;
                match (
                    intent.intended_snapshot.as_deref(),
                    intent.intended_native_session.as_deref(),
                ) {
                    (None, None) if previous.fresh_native_allowed => {}
                    (Some(snapshot), Some(native))
                        if target.snapshot.as_str() == snapshot
                            && target.native_session.as_str() == native => {}
                    _ => return Err(StoreError::Conflict),
                }
            }
            if let ConversationPreparationOutcome::SessionReady(target) = outcome
                && (row
                    .source_snapshot
                    .as_deref()
                    .is_some_and(|snapshot| snapshot != target.snapshot.as_str())
                    || row
                        .native_session_id
                        .as_deref()
                        .is_some_and(|native| native != target.native_session.as_str()))
            {
                return Err(StoreError::Conflict);
            }
            let failed_before_launch = matches!(
                outcome,
                ConversationPreparationOutcome::Failed(failure) if failure.safe_before_launch_rejection()
            );
            match previous.state()? {
                ConversationPreparationState::Known(previous) if &previous == outcome => {
                    return Ok(true);
                }
                ConversationPreparationState::Known(ConversationPreparationOutcome::Failed(
                    ConversationPreparationFailure::RetirementUnknown,
                )) if !input_exists && failed_before_launch => {}
                ConversationPreparationState::Known(_) => return Err(StoreError::Conflict),
                ConversationPreparationState::PossibleForwarding => {}
            }
            if input_exists {
                diesel::sql_query(dialect.query("UPDATE conversation_input_preparation SET preparation_state=?,ready_snapshot=?,ready_native_session=?,failure_kind=?,launch_failure=?,ready_connection_id=? WHERE operation_id=?"))
                    .bind::<Text,_>(state).bind::<Nullable<Text>,_>(snapshot).bind::<Nullable<Text>,_>(native).bind::<Nullable<Text>,_>(failure)
                    .bind::<Nullable<Text>,_>(launch_failure)
                    .bind::<Nullable<IdentitySql>,_>(external_connection).bind::<IdentitySql,_>(operation).execute(connection).await?;
                if state == "FAILED" {
                    diesel::sql_query(
                        dialect
                            .query("UPDATE conversation_inputs SET queue_state='ERROR',failure_cause=COALESCE(failure_cause,'PREPARATION_FAILED') WHERE id=?"),
                    )
                    .bind::<IdentitySql, _>(operation)
                    .execute(connection)
                    .await?;
                }
            } else {
                // A native-only report keeps the existing Chat readiness
                // semantics but carries no optional tool application proof.
                let ready_connection = if state == "READY" {
                    Some(application_connection.unwrap_or(EntityId::from_dto(
                        EntityKind::Connection,
                        source.connection_id,
                    )?))
                } else {
                    None
                };
                let now = crate::directory::database_now!(connection, dialect);
                let unsettled_retirement = failure == Some("RETIREMENT_UNKNOWN");
                let changed = diesel::sql_query(dialect.query(
                    "UPDATE conversation_startups SET preparation_state=?,ready_snapshot=?,ready_native_session=?,failure_kind=?,launch_failure=?,ready_connection_id=?,external_ready_connection_id=?,external_selection_reused=?
                     WHERE operation_id=? AND (
                       (preparation_state='POSSIBLE' AND (expires_at>? OR ? OR (native_admitted AND ?)))
                       OR (preparation_state='FAILED' AND failure_kind='RETIREMENT_UNKNOWN' AND expires_at<=? AND ?)
                     )"
                ))
                    .bind::<Text,_>(state).bind::<Nullable<Text>,_>(snapshot).bind::<Nullable<Text>,_>(native).bind::<Nullable<Text>,_>(failure)
                    .bind::<Nullable<Text>,_>(launch_failure)
                    .bind::<Nullable<IdentitySql>,_>(ready_connection).bind::<Nullable<IdentitySql>,_>(external_connection)
                    .bind::<Bool,_>(retain_external_selection)
                    .bind::<IdentitySql,_>(operation)
                    .bind::<BigInt,_>(now)
                    .bind::<Bool,_>(failed_before_launch)
                    .bind::<Bool,_>(unsettled_retirement)
                    .bind::<BigInt,_>(now)
                    .bind::<Bool,_>(failed_before_launch)
                    .execute(connection).await?;
                if changed != 1 {
                    return Err(StoreError::InvalidTransition);
                }
            }
            if let Some(failure) = launch_failure {
                // The current launch result survives removal of its initiating message.
                diesel::sql_query(dialect.query(
                    "INSERT INTO conversation_codex_launch_failures(conversation_id,operation_id,execution_id,failure_kind) SELECT id,?,?,? FROM conversations WHERE id=? AND current_preparation_operation_id=? ON CONFLICT(conversation_id) DO UPDATE SET operation_id=excluded.operation_id,execution_id=excluded.execution_id,failure_kind=excluded.failure_kind",
                ))
                .bind::<IdentitySql,_>(operation)
                .bind::<IdentitySql,_>(previous.execution_id)
                .bind::<Text,_>(failure)
                .bind::<IdentitySql,_>(id)
                .bind::<IdentitySql,_>(operation)
                .execute(connection).await?;
            }
            if state == "READY" {
                let applied_at = crate::directory::database_now!(connection, dialect);
                diesel::sql_query(dialect.query(
                    "UPDATE project_instruction_evidence SET applied_snapshot=?,applied_native_session=?,applied_at=?,input_applied_connection_id=? WHERE operation_id=? AND execution_id=?",
                ))
                .bind::<Nullable<Text>, _>(snapshot)
                .bind::<Nullable<Text>, _>(native)
                .bind::<BigInt, _>(applied_at)
                .bind::<Nullable<IdentitySql>, _>(application_connection.filter(|_| input_exists && route.local_agent_id == Some(agent)))
                .bind::<IdentitySql, _>(operation)
                .bind::<IdentitySql, _>(route._execution_id)
                .execute(connection)
                .await?;
                if input_exists && super::input_admissions::is_independent_admission!(connection, dialect, id, operation) {
                    let connection_id = EntityId::from_dto(EntityKind::Connection, source.connection_id)?;
                    diesel::sql_query(dialect.query(
                        "INSERT INTO chat_input_ready_preparations(
                            conversation_id,operation_id,execution_id,connection_id,
                            selection_request_id,ready_snapshot,ready_native_session
                         ) VALUES(?,?,?,?,?,?,?) ON CONFLICT(conversation_id) DO UPDATE SET
                            operation_id=excluded.operation_id,execution_id=excluded.execution_id,connection_id=excluded.connection_id,
                            selection_request_id=excluded.selection_request_id,ready_snapshot=excluded.ready_snapshot,
                            ready_native_session=excluded.ready_native_session",
                    ))
                    .bind::<IdentitySql, _>(id)
                    .bind::<IdentitySql, _>(operation)
                    .bind::<IdentitySql, _>(route._execution_id)
                    .bind::<IdentitySql, _>(connection_id)
                    .bind::<Nullable<Text>, _>(previous.selection_request_id.as_deref())
                    .bind::<Text, _>(snapshot.ok_or(StoreError::Integrity)?)
                    .bind::<Text, _>(native.ok_or(StoreError::Integrity)?)
                    .execute(connection)
                    .await?;
                    diesel::sql_query(dialect.query(
                        "UPDATE conversation_inputs SET publication_ready_connection_id=? WHERE id=?
                          AND queue_state='PENDING' AND NOT EXISTS (
                              SELECT 1 FROM chat_input_file_links f WHERE f.operation_id=conversation_inputs.id
                          )",
                    ))
                    .bind::<IdentitySql, _>(connection_id)
                    .bind::<IdentitySql, _>(operation)
                    .execute(connection)
                    .await?;
                }
            }
            Ok(true)
        })
    }
    /// Project a failure only for the current conversation, preparation and execution.
    pub async fn codex_launch_failure<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        agent_id: &str,
        conversation_id: &str,
        now: i64,
    ) -> Result<Option<CodexLaunchFailure>, StoreError> {
        let agent = EntityId::from_dto(EntityKind::Agent, agent_id)?;
        let conversation = EntityId::from_dto(EntityKind::Conversation, conversation_id)?;
        let actor = actor.into();
        operation!(self, |connection, dialect| {
            let owner = super::authority::product_owned_agent!(
                self, connection, dialect, actor, agent, now
            );
            if !super::authority::input_ready!(connection, dialect, owner.computer_id, Some(agent))
            {
                return Ok(None);
            }
            diesel::sql_query(dialect.query(
                "SELECT f.failure_kind FROM conversation_codex_launch_failures f
                 JOIN conversations c ON c.id=f.conversation_id AND c.current_preparation_operation_id=f.operation_id
                 JOIN agent_conversations a ON a.conversation_id=c.id AND a.agent_id=c.agent_id
                 JOIN current_connector_executions b ON b.computer_id=? AND b.execution_id=f.execution_id
                     AND (b.local_agent_id IS NULL OR b.local_agent_id=a.agent_id)
                 WHERE c.id=? AND c.agent_id=?",
            ))
            .bind::<IdentitySql,_>(owner.computer_id)
            .bind::<IdentitySql,_>(conversation)
            .bind::<IdentitySql,_>(agent)
            .get_result::<LaunchFailureRow>(connection)
            .await
            .optional()?
            .map(|value| CodexLaunchFailure::parse(&value.failure_kind))
            .transpose()
        })
    }

    /// Missing preparation facts do not authorize setup; this is a private read.
    pub async fn conversation_input_preparation<'a>(
        &self,
        actor: impl Into<crate::OwnerAdmission<'a>>,
        draft: &ConversationInputPreparation<'_>,
        now: i64,
    ) -> Result<Option<ConversationPreparationFacts>, StoreError> {
        self.conversation_input_preparation_for(
            super::authority::OwnerAuthority::Product {
                actor: actor.into(),
                now,
            },
            draft,
        )
        .await
    }
    pub async fn queued_conversation_input_preparation(
        &self,
        authority: &ConversationInputAuthority,
        draft: &ConversationInputPreparation<'_>,
    ) -> Result<Option<ConversationPreparationFacts>, StoreError> {
        if authority.input_id != draft.operation_id {
            return Err(StoreError::InvalidInput);
        }
        self.conversation_input_preparation_for(
            super::authority::OwnerAuthority::Queued(authority),
            draft,
        )
        .await
    }
    async fn conversation_input_preparation_for(
        &self,
        authority: super::authority::OwnerAuthority<'_>,
        draft: &ConversationInputPreparation<'_>,
    ) -> Result<Option<ConversationPreparationFacts>, StoreError> {
        let (agent, id, operation) = ids(draft)?;
        operation!(self, |connection, dialect| {
            let Some((_owner, _now)) = super::authority::owned_authority!(
                self,
                connection,
                dialect,
                &authority,
                agent,
                Some(id)
            ) else {
                return Ok(None);
            };
            let row = conversation!(connection, dialect, id);
            if row.agent_id != agent {
                return Err(StoreError::NotFound);
            }
            let _ = input!(connection, dialect, id, operation);
            preparation!(connection, dialect, operation)
                .map(|row| row.facts())
                .transpose()
        })
    }
}
