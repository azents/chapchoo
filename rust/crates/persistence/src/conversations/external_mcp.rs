//! Saved MCP configuration scoped to an authenticated execution.

use super::{records::source_conversation, system_prompts::selected_preparation, *};
use crate::{ConnectorSource, McpTestTarget, computers::integrations::SecretRow};
use diesel::QueryableByName;

const PAGE_SIZE: u16 = 16;

pub(super) mod github;
mod keys;
pub use github::{GitHubConnectionIdentity, SavedGitHubConnection};

#[derive(Debug)]
pub struct SavedComputerGitHub {
    pub integration_id: String,
    pub settings_key: SecretDigest,
    pub connection: SavedGitHubConnection,
}

#[derive(Debug)]
pub enum BoundExternalMcpTarget {
    Mcp(McpTestTarget),
    GitHub(Box<SavedGitHubConnection>),
}

pub(super) enum SavedTargetRow {
    Mcp(SecretRow),
    GitHub(Box<github::GitHubBindingRow>),
}

impl SavedTargetRow {
    pub(super) fn key(
        &self,
        store: &Store,
        agent: &str,
        id: &str,
    ) -> Result<SecretDigest, StoreError> {
        match self {
            Self::Mcp(row) => row.settings_key(&store.cipher, agent, id),
            Self::GitHub(row) => row.settings_key(store, agent, id),
        }
    }

    fn open(
        self,
        store: &Store,
        agent: &str,
        id: &str,
    ) -> Result<BoundExternalMcpTarget, StoreError> {
        match self {
            Self::Mcp(row) => Ok(BoundExternalMcpTarget::Mcp(row.into_target(
                &store.cipher,
                agent,
                id,
            )?)),
            Self::GitHub(row) => Ok(BoundExternalMcpTarget::GitHub(Box::new(
                row.open(store, agent, id)?,
            ))),
        }
    }
}

macro_rules! external_target {
    ($connection:expr,$dialect:expr,$agent:expr,$integration:expr,$kind:expr) => {{
        $crate::conversations::external_mcp::external_target!(
            $connection,
            $dialect,
            $agent,
            $integration,
            $kind,
            false
        )
    }};
    ($connection:expr,$dialect:expr,$agent:expr,$integration:expr,$kind:expr,$lock_grant:expr) => {{
        match $kind {
            "MCP" => diesel::sql_query($dialect.query($crate::computers::integrations::SECRET_ROW))
                .bind::<IdentitySql, _>($agent)
                .bind::<IdentitySql, _>($integration)
                .get_result::<$crate::computers::integrations::SecretRow>($connection)
                .await
                .optional()?
                .map($crate::conversations::external_mcp::SavedTargetRow::Mcp),
            "GITHUB" => $crate::conversations::external_mcp::github::github_binding!(
                $connection,
                $dialect,
                $agent,
                $integration,
                $lock_grant
            )
            .map(Box::new)
            .map($crate::conversations::external_mcp::SavedTargetRow::GitHub),
            _ => None,
        }
    }};
}

pub(super) use external_target;

#[derive(Debug)]
pub struct McpExecutionScope<'a> {
    pub agent_id: &'a str,
    pub conversation_id: &'a str,
    pub execution_id: &'a str,
}

#[derive(Debug)]
pub struct McpPreparationScope<'a> {
    pub execution: McpExecutionScope<'a>,
    pub operation_id: &'a str,
}

#[derive(Debug)]
pub struct McpAppliedScope<'a> {
    pub preparation: McpPreparationScope<'a>,
    pub target: &'a ConversationDeliveryTarget,
}

/// Identities for retention only; this carries no tool authority.
#[derive(Debug)]
pub struct McpRetainedSelection<'a> {
    pub preparation: McpPreparationScope<'a>,
    pub session_id: &'a str,
    pub control_id: &'a str,
    pub connection_id: &'a str,
}

#[derive(diesel::QueryableByName)]
struct RetentionRow {
    #[diesel(sql_type = diesel::sql_types::Bool)]
    retained: bool,
}

#[derive(diesel::QueryableByName)]
struct AppliedPreparation {
    #[diesel(sql_type = IdentitySql)]
    operation_id: EntityId,
}

#[derive(Debug)]
pub struct SavedMcpConnection {
    pub integration_id: String,
    pub model_slot: u64,
    pub settings_key: SecretDigest,
    pub target: BoundExternalMcpTarget,
}

#[derive(Debug)]
pub struct SavedMcpPage {
    pub items: Vec<SavedMcpConnection>,
    pub next_after: Option<String>,
}

#[derive(diesel::QueryableByName)]
pub(super) struct IntegrationRow {
    #[diesel(sql_type = IdentitySql)]
    pub(super) id: EntityId,
    #[diesel(sql_type = Text)]
    pub(super) kind: String,
}

impl McpExecutionScope<'_> {
    fn ids(&self) -> Result<(EntityId, EntityId, EntityId), StoreError> {
        Ok((
            EntityId::from_dto(EntityKind::Agent, self.agent_id)?,
            EntityId::from_dto(EntityKind::Conversation, self.conversation_id)?,
            EntityId::from_dto(EntityKind::Execution, self.execution_id)?,
        ))
    }
}

macro_rules! check_mcp_execution {
    ($connection:expr, $dialect:expr, $source:expr, $agent:expr, $conversation:expr, $execution:expr) => {{
        let row = source_conversation!($connection, $dialect, $source, $conversation);
        let route = connector!($connection, $dialect, $source);
        if row.agent_id != $agent || route._execution_id != $execution {
            return Err(StoreError::NotFound);
        }
    }};
}

macro_rules! check_mcp_preparation {
    ($connection:expr, $dialect:expr, $source:expr, $agent:expr, $conversation:expr, $execution:expr, $preparation:expr) => {{
        check_mcp_execution!(
            $connection,
            $dialect,
            $source,
            $agent,
            $conversation,
            $execution
        );
        let current = selected_preparation!($connection, $dialect, $conversation)
            .ok_or(StoreError::InvalidTransition)?;
        if current.operation_id != $preparation
            || current.execution_id != Some($execution)
            || current.preparation_state != "POSSIBLE"
        {
            return Err(StoreError::InvalidTransition);
        }
    }};
}

macro_rules! current_work_stopping {
    ($connection:expr, $dialect:expr, $conversation:expr, $execution:expr) => {{
        diesel::sql_query($dialect.query(
            "SELECT EXISTS(
                SELECT 1 FROM conversation_stops s
                JOIN conversation_native_state n ON n.conversation_id=s.conversation_id
                AND n.execution_id=s.execution_id AND n.work_id=s.work_id
                AND n.source_snapshot=s.source_snapshot AND n.native_session_id=s.native_session_id
                WHERE s.conversation_id=? AND s.execution_id=?
                AND s.stop_state IN ('POSSIBLE','CANCEL_PUBLISHED')
            ) AS retained",
        ))
        .bind::<IdentitySql, _>($conversation)
        .bind::<IdentitySql, _>($execution)
        .get_result::<RetentionRow>($connection)
        .await?
        .retained
    }};
}

struct GitHubDispatchGate<'a> {
    grant_revision: Option<&'a str>,
    claim: &'a (dyn Fn() -> bool + Sync),
}

macro_rules! applied_mcp_preparation {
    ($connection:expr, $dialect:expr, $execution:expr, $conversation:expr,
        $agent:expr, $operation:expr, $connection_id:expr, $target:expr) => {{
        diesel::sql_query($dialect.query(
                "SELECT COALESCE(p.external_predecessor_id,e.operation_id) AS operation_id
                 FROM conversations c
                 JOIN agent_conversations a ON a.agent_id=c.agent_id AND a.conversation_id=c.id
                 LEFT JOIN project_instruction_evidence e
                   ON e.conversation_id=c.id AND e.agent_id=c.agent_id AND e.operation_id=c.current_preparation_operation_id
                   AND e.applied_at IS NOT NULL AND e.applied_snapshot=c.source_snapshot AND e.applied_native_session=c.native_session_id
                   AND e.execution_id=?
                 LEFT JOIN conversation_startups p
                   ON p.operation_id=c.current_preparation_operation_id AND p.conversation_id=c.id
                   AND (p.preparation_state='POSSIBLE' OR
                        (p.preparation_state='READY' AND p.external_selection_reused=TRUE AND e.operation_id IS NOT NULL))
                   AND p.execution_id=?
                   AND p.intended_snapshot=c.source_snapshot AND p.intended_native_session=c.native_session_id
                 LEFT JOIN conversation_startups s
                   ON s.operation_id=COALESCE(p.external_predecessor_id,e.operation_id)
                   AND s.conversation_id=c.id AND s.execution_id=COALESCE(e.execution_id,p.execution_id)
                 LEFT JOIN conversation_input_preparation i
                   ON i.operation_id=COALESCE(p.external_predecessor_id,e.operation_id)
                   AND i.execution_id=COALESCE(e.execution_id,p.execution_id)
                 WHERE c.id=? AND c.agent_id=? AND COALESCE(p.external_predecessor_id,e.operation_id)=?
                   AND COALESCE(s.external_ready_connection_id,i.ready_connection_id)=?
                   AND c.source_state='READY' AND c.source_snapshot=? AND c.native_session_id=?",
            ))
            .bind::<IdentitySql, _>($execution)
            .bind::<IdentitySql, _>($execution)
            .bind::<IdentitySql, _>($conversation)
            .bind::<IdentitySql, _>($agent)
            .bind::<IdentitySql, _>($operation)
            .bind::<IdentitySql, _>($connection_id)
            .bind::<Text, _>($target.snapshot.as_str())
            .bind::<Text, _>($target.native_session.as_str())
            .get_result::<AppliedPreparation>($connection)
            .await
            .optional()
    }};
}

impl Store {
    /// Keep only selections whose preparation and component route still exist.
    pub async fn retained_mcp_selections(
        &self,
        selections: &[McpRetainedSelection<'_>],
    ) -> Result<Vec<bool>, StoreError> {
        if selections.len() > 32 {
            return Err(StoreError::InvalidInput);
        }
        operation!(self, |connection, dialect| {
            let mut retained = Vec::with_capacity(selections.len());
            let sql = dialect.query(
                "SELECT EXISTS(
                  SELECT 1 FROM conversations c
                  JOIN agent_conversations ac ON ac.agent_id=c.agent_id AND ac.conversation_id=c.id
                  JOIN agents a ON a.id=c.agent_id JOIN computers co ON co.id=a.computer_id
                  JOIN current_connector_executions b ON b.computer_id=co.id AND (b.local_agent_id IS NULL OR b.local_agent_id=a.id)
                  JOIN connector_connections r ON r.computer_id=co.id
                  JOIN connector_sessions s ON s.id=r.session_id AND s.execution_id=b.execution_id
                  LEFT JOIN conversation_startups p ON p.operation_id=c.current_preparation_operation_id
                    AND p.conversation_id=c.id AND p.execution_id=b.execution_id
                    AND (p.preparation_state='POSSIBLE' OR (p.preparation_state='READY' AND p.external_selection_reused=TRUE))
                    AND c.source_state='READY'
                    AND p.intended_snapshot=c.source_snapshot AND p.intended_native_session=c.native_session_id
                  WHERE c.id=? AND c.agent_id=?
                    AND ? IN (c.current_preparation_operation_id,p.external_predecessor_id)
                    AND b.execution_id=? AND r.session_id=? AND r.control_id=? AND r.connection_id=?
                    AND s.revoked_at IS NULL AND co.desired_state<>'DELETING'
                ) AS retained",
            );
            for selection in selections {
                let (agent, conversation, execution) = selection.preparation.execution.ids()?;
                let operation = EntityId::from_dto(
                    EntityKind::ConversationOperation,
                    selection.preparation.operation_id,
                )?;
                let row = diesel::sql_query(&sql)
                    .bind::<IdentitySql, _>(conversation)
                    .bind::<IdentitySql, _>(agent)
                    .bind::<IdentitySql, _>(operation)
                    .bind::<IdentitySql, _>(execution)
                    .bind::<IdentitySql, _>(EntityId::from_dto(
                        EntityKind::ConnectorSession,
                        selection.session_id,
                    )?)
                    .bind::<IdentitySql, _>(EntityId::from_dto(
                        EntityKind::ControlInstance,
                        selection.control_id,
                    )?)
                    .bind::<IdentitySql, _>(EntityId::from_dto(
                        EntityKind::Connection,
                        selection.connection_id,
                    )?)
                    .get_result::<RetentionRow>(connection)
                    .await?;
                retained.push(row.retained);
            }
            Ok(retained)
        })
    }

    /// Authenticate the route before disclosing any selected catalogue facts.
    /// Actual dispatch still requires `admit_mcp_settings_for_call`.
    pub async fn check_mcp_execution_route(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpExecutionScope<'_>,
    ) -> Result<(), StoreError> {
        let (agent, conversation, execution) = scope.ids()?;
        operation!(self, |connection, dialect| {
            check_mcp_execution!(connection, dialect, source, agent, conversation, execution);
            Ok(())
        })
    }

    /// Match exact candidates after discovery without re-opening credentials.
    /// This observation does not grant native application or tool execution.
    /// Return only the selected GitHub identity of the current authenticated
    /// execution, after verifying the Agent's Computer opt-in.
    pub async fn github_settings_for_computer(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpExecutionScope<'_>,
    ) -> Result<SavedComputerGitHub, StoreError> {
        self.inspect_github_computer_selection(source, scope)
            .await?
            .ok_or(StoreError::Forbidden)
    }

    pub async fn inspect_github_computer_selection(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpExecutionScope<'_>,
    ) -> Result<Option<SavedComputerGitHub>, StoreError> {
        let (agent, conversation, execution) = scope.ids()?;
        let selected = operation!(self, |connection, dialect| {
            check_mcp_execution!(connection, dialect, source, agent, conversation, execution);
            let Some(integration) = diesel::sql_query(dialect.query(
                "SELECT id,kind FROM agent_integrations WHERE agent_id=? AND kind='GITHUB'",
            ))
            .bind::<IdentitySql, _>(agent)
            .get_result::<IntegrationRow>(connection)
            .await
            .optional()?
            else {
                return Ok(None);
            };
            let row = external_target!(connection, dialect, agent, integration.id, "GITHUB")
                .ok_or(StoreError::NotFound)?;
            Ok(Some((integration.id, row)))
        })?;
        let Some((integration, row)) = selected else {
            return Ok(None);
        };
        let integration_id = integration.to_dto(EntityKind::AgentIntegration);
        let settings_key = row.key(self, scope.agent_id, &integration_id)?;
        match row.open(self, scope.agent_id, &integration_id)? {
            BoundExternalMcpTarget::GitHub(connection) if connection.computer_authentication => {
                Ok(Some(SavedComputerGitHub {
                    integration_id,
                    settings_key,
                    connection: *connection,
                }))
            }
            BoundExternalMcpTarget::GitHub(_) => Ok(None),
            BoundExternalMcpTarget::Mcp(_) => Err(StoreError::Integrity),
        }
    }

    pub async fn current_mcp_preparation_candidates(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpPreparationScope<'_>,
        candidates: &[(&str, &SecretDigest)],
    ) -> Result<Vec<bool>, StoreError> {
        if candidates.len() > usize::from(PAGE_SIZE) {
            return Err(StoreError::InvalidInput);
        }
        let (agent, conversation, execution) = scope.execution.ids()?;
        let preparation =
            EntityId::from_dto(EntityKind::ConversationOperation, scope.operation_id)?;
        operation!(self, |connection, dialect| {
            check_mcp_preparation!(
                connection,
                dialect,
                source,
                agent,
                conversation,
                execution,
                preparation
            );
            let mut current = Vec::with_capacity(candidates.len());
            for (id, expected) in candidates {
                let integration = EntityId::from_dto(EntityKind::AgentIntegration, id)?;
                let current_row = diesel::sql_query(
                    dialect
                        .query("SELECT id,kind FROM agent_integrations WHERE agent_id=? AND id=?"),
                )
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(integration)
                .get_result::<IntegrationRow>(connection)
                .await
                .optional()?;
                let target = if let Some(current) = current_row {
                    external_target!(
                        connection,
                        dialect,
                        agent,
                        integration,
                        current.kind.as_str()
                    )
                } else {
                    None
                };
                let matches = match target {
                    Some(target) => target
                        .key(self, scope.execution.agent_id, id)?
                        .matches_digest(expected),
                    None => false,
                };
                current.push(matches);
            }
            Ok(current)
        })
    }

    /// Capture candidates for server-owned preparation, not a tool grant.
    /// A discovery result cannot publish against superseded settings.
    pub async fn capture_mcp_settings_for_preparation(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpPreparationScope<'_>,
        after: Option<&str>,
    ) -> Result<SavedMcpPage, StoreError> {
        let (agent, conversation, execution) = scope.execution.ids()?;
        let preparation =
            EntityId::from_dto(EntityKind::ConversationOperation, scope.operation_id)?;
        let cursor = after
            .map(|id| EntityId::from_dto(EntityKind::AgentIntegration, id))
            .transpose()?;
        let (rows, next_after) = operation!(self, |connection, dialect| {
            check_mcp_preparation!(
                connection,
                dialect,
                source,
                agent,
                conversation,
                execution,
                preparation
            );
            let id_type = match dialect {
                Dialect::Postgres => "UUID",
                Dialect::Sqlite => "BLOB",
            };
            let sql=format!(
                "SELECT id,kind FROM agent_integrations WHERE agent_id=? AND kind IN ('MCP','GITHUB')
                   AND (CAST(? AS {id_type}) IS NULL OR id>?) ORDER BY id LIMIT ?",
            );
            let mut entries = diesel::sql_query(dialect.query(&sql))
                .bind::<IdentitySql, _>(agent)
                .bind::<Nullable<IdentitySql>, _>(cursor)
                .bind::<Nullable<IdentitySql>, _>(cursor)
                .bind::<BigInt, _>(i64::from(PAGE_SIZE) + 1)
                .load::<IntegrationRow>(connection)
                .await?;
            let more = entries.len() > usize::from(PAGE_SIZE);
            entries.truncate(usize::from(PAGE_SIZE));
            let next_after = if more {
                entries
                    .last()
                    .map(|row| row.id.to_dto(EntityKind::AgentIntegration))
            } else {
                None
            };
            let mut rows = Vec::with_capacity(entries.len());
            for row in entries {
                let Some(target) =
                    external_target!(connection, dialect, agent, row.id, row.kind.as_str())
                else {
                    continue;
                };
                let slot = keys::get_or_reserve!(connection, dialect, agent, row.id)?;
                rows.push((row.id, slot, target));
            }
            Ok((rows, next_after))
        })?;
        let items = rows
            .into_iter()
            .map(|(id, model_slot, row)| {
                let integration_id = id.to_dto(EntityKind::AgentIntegration);
                Ok(SavedMcpConnection {
                    model_slot,
                    settings_key: row.key(self, scope.execution.agent_id, &integration_id)?,
                    target: row.open(self, scope.execution.agent_id, &integration_id)?,
                    integration_id,
                })
            })
            .collect::<Result<_, StoreError>>()?;
        Ok(SavedMcpPage { items, next_after })
    }

    /// A Stop applies to the current work occurrence and its execution only.
    pub async fn github_work_stopping(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpAppliedScope<'_>,
    ) -> Result<bool, StoreError> {
        let (agent, conversation, execution) = scope.preparation.execution.ids()?;
        operation!(self, |connection, dialect| {
            check_mcp_execution!(connection, dialect, source, agent, conversation, execution);
            Ok(current_work_stopping!(
                connection,
                dialect,
                conversation,
                execution
            ))
        })
    }

    /// Verify the exact grant that minted the bearer, separately from catalogue identity.
    pub async fn verify_github_bearer(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpExecutionScope<'_>,
        integration_id: &str,
        settings: &SecretDigest,
        grant_revision: Option<&str>,
        computer_revision: Option<&str>,
    ) -> Result<(), StoreError> {
        let (agent, conversation, execution) = scope.ids()?;
        let integration = EntityId::from_dto(EntityKind::AgentIntegration, integration_id)?;
        operation!(self, |connection, dialect| {
            check_mcp_execution!(connection, dialect, source, agent, conversation, execution);
            let github = github::github_binding!(connection, dialect, agent, integration, true)
                .ok_or(StoreError::NotFound)?;
            if !github
                .settings_key(self, scope.agent_id, integration_id)?
                .matches_digest(settings)
                || github.grant_revision() != grant_revision
                || computer_revision.is_some_and(|revision| {
                    github.revision() != revision || !github.computer_authentication()
                })
            {
                return Err(StoreError::Conflict);
            }
            if computer_revision.is_some()
                && current_work_stopping!(connection, dialect, conversation, execution)
            {
                return Err(StoreError::InvalidTransition);
            }
            Ok(())
        })
    }

    /// Generic admission preserves the configured target for its caller.
    pub async fn admit_mcp_settings_for_call(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpAppliedScope<'_>,
        integration: &str,
        settings: &SecretDigest,
    ) -> Result<BoundExternalMcpTarget, StoreError> {
        let (row, _) = self
            .admit_external_call(source, scope, integration, settings, None)
            .await?;
        row.open(self, scope.preparation.execution.agent_id, integration)
    }

    /// Verify which integration produced a captured pre-dispatch rejection.
    /// Receipt projection has no access to provider credentials.
    pub async fn is_applied_github_capture(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpAppliedScope<'_>,
        integration: &str,
    ) -> Result<bool, StoreError> {
        let (agent, conversation, execution) = scope.preparation.execution.ids()?;
        let operation = EntityId::from_dto(
            EntityKind::ConversationOperation,
            scope.preparation.operation_id,
        )?;
        let integration = EntityId::from_dto(EntityKind::AgentIntegration, integration)?;
        let connection_id = EntityId::from_dto(EntityKind::Connection, source.connection_id)?;
        operation!(self, |connection, dialect| {
            check_mcp_execution!(connection, dialect, source, agent, conversation, execution);
            let registered = diesel::sql_query(dialect.query(
                "SELECT id,kind FROM agent_integrations WHERE agent_id=? AND id=? AND kind='GITHUB'",
            ))
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(integration)
            .get_result::<IntegrationRow>(connection)
            .await
            .optional()?
            .is_some();
            let applied = applied_mcp_preparation!(
                connection,
                dialect,
                execution,
                conversation,
                agent,
                operation,
                connection_id,
                scope.target
            )?;
            Ok(registered && applied.is_some_and(|row| row.operation_id == operation))
        })
    }

    /// The one-shot claim is made under the same Agent team lock that admits Stop.
    /// The transport owns any external I/O after leaving the transaction.
    pub async fn begin_github_dispatch(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpAppliedScope<'_>,
        integration: &str,
        settings: &SecretDigest,
        grant_revision: Option<&str>,
        claim: impl Fn() -> bool + Sync,
    ) -> Result<bool, StoreError> {
        let (_, started) = self
            .admit_external_call(
                source,
                scope,
                integration,
                settings,
                Some(GitHubDispatchGate {
                    grant_revision,
                    claim: &claim,
                }),
            )
            .await?;
        Ok(started)
    }

    async fn admit_external_call(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpAppliedScope<'_>,
        integration_id: &str,
        expected_settings: &SecretDigest,
        gate: Option<GitHubDispatchGate<'_>>,
    ) -> Result<(SavedTargetRow, bool), StoreError> {
        let (agent, conversation, execution) = scope.preparation.execution.ids()?;
        let operation = EntityId::from_dto(
            EntityKind::ConversationOperation,
            scope.preparation.operation_id,
        )?;
        let agent_id = scope.preparation.execution.agent_id;
        let integration = EntityId::from_dto(EntityKind::AgentIntegration, integration_id)?;
        let connection_id = EntityId::from_dto(EntityKind::Connection, source.connection_id)?;
        operation!(self, |connection, dialect| {
            check_mcp_execution!(connection, dialect, source, agent, conversation, execution);
            let lock = match dialect {
                Dialect::Postgres => {
                    "SELECT id,kind FROM agent_integrations WHERE agent_id=? AND id=? AND kind IN ('MCP','GITHUB') FOR NO KEY UPDATE"
                }
                Dialect::Sqlite => {
                    "SELECT id,kind FROM agent_integrations WHERE agent_id=? AND id=? AND kind IN ('MCP','GITHUB')"
                }
            };
            let locked = diesel::sql_query(dialect.query(lock))
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(integration)
                .get_result::<IntegrationRow>(connection)
                .await
                .optional()?
                .ok_or(StoreError::NotFound)?;
            // A possible exact-context refresh can prepare the next supply
            // without revoking the predecessor still serving the current turn.
            // Ready may explicitly preserve that same applied selection.
            let applied = applied_mcp_preparation!(
                connection,
                dialect,
                execution,
                conversation,
                agent,
                operation,
                connection_id,
                scope.target
            )?;
            if !applied.is_some_and(|row| row.operation_id == operation) {
                return Err(StoreError::InvalidTransition);
            }
            // Read after locking, not from a join snapshot that preceded an
            // update or deletion that held the PostgreSQL row lock.
            let row = external_target!(
                connection,
                dialect,
                agent,
                locked.id,
                locked.kind.as_str(),
                gate.is_some()
            )
            .ok_or(StoreError::NotFound)?;
            let key = row.key(self, agent_id, integration_id)?;
            if !key.matches_digest(expected_settings) {
                return Err(StoreError::Conflict);
            }
            let started = if let Some(gate) = gate {
                let SavedTargetRow::GitHub(github) = &row else {
                    return Err(StoreError::Conflict);
                };
                if github.grant_revision() != gate.grant_revision {
                    return Err(StoreError::Conflict);
                }
                !current_work_stopping!(connection, dialect, conversation, execution)
                    && (gate.claim)()
            } else {
                false
            };
            Ok((row, started))
        })
    }
}
