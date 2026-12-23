use super::{
    CompleteMcpCatalogue, McpDiscoveryFailure, connect,
    github::{GitHubToolCredentials, GitHubUse},
    http::OutboundMcpHttp,
    list_pages,
    wire::SingleDispatch,
};
use crate::{MAX_TOOL_PAYLOAD, ServerToolFailure, ServiceError};
use chapchoo_crypto::SecretDigest;
use chapchoo_persistence::{
    BoundExternalMcpTarget, ConnectorSource, ConversationDeliveryTarget, McpAppliedScope,
    McpExecutionScope, McpPreparationScope, McpTestTarget, Store, StoreError,
};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, JsonObject,
};
use std::{fmt, sync::Arc, time::Duration};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::Instant,
};

pub(super) const INVOCATION_TIMEOUT: Duration = Duration::from_secs(20);
const INVOCATIONS_PER_PROCESS: usize = 16;

/// Exact catalogue and saved settings selected by the server's preparation
/// owner. The component RPC must not construct this directly from its request.
pub struct ExternalMcpCall<'a> {
    pub integration_id: &'a str,
    pub settings_key: &'a SecretDigest,
    pub selected: &'a CompleteMcpCatalogue,
    pub tool: &'a str,
    pub arguments_json: &'a [u8],
}

impl fmt::Debug for ExternalMcpCall<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ExternalMcpCall([REDACTED])")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ExternalMcpRejection {
    Authority,
    Cancelled,
    GitHubAuthentication,
    UnknownTool,
    InvalidArguments,
    Capacity,
    Upstream(McpDiscoveryFailure),
}

pub enum ExternalMcpCallOutcome {
    NotExecuted(ExternalMcpRejection),
    Completed { result_json: Vec<u8> },
    ToolFailed { result_json: Vec<u8> },
    Failed(ServerToolFailure),
}

impl fmt::Debug for ExternalMcpCallOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotExecuted(reason) => f.debug_tuple("NotExecuted").field(reason).finish(),
            Self::Completed { .. } => f.write_str("Completed([REDACTED])"),
            Self::ToolFailed { .. } => f.write_str("ToolFailed([REDACTED])"),
            Self::Failed(reason) => f.debug_tuple("Failed").field(reason).finish(),
        }
    }
}

pub(super) struct DispatchAuthority {
    store: Store,
    session: String,
    control: String,
    connection: String,
    credential: SecretDigest,
    agent: String,
    conversation: String,
    execution: String,
    operation: String,
    target: ConversationDeliveryTarget,
    integration: String,
    settings: SecretDigest,
    grant_revision: Option<String>,
    deadline: Instant,
}

impl DispatchAuthority {
    pub(super) async fn begin(&self, gate: &SingleDispatch) -> Result<(), ExternalMcpRejection> {
        let source = ConnectorSource {
            session_id: &self.session,
            control_id: &self.control,
            connection_id: &self.connection,
            credential: &self.credential,
        };
        let scope = McpAppliedScope {
            preparation: McpPreparationScope {
                execution: McpExecutionScope {
                    agent_id: &self.agent,
                    conversation_id: &self.conversation,
                    execution_id: &self.execution,
                },
                operation_id: &self.operation,
            },
            target: &self.target,
        };
        let begun = tokio::time::timeout_at(
            self.deadline,
            self.store.begin_github_dispatch(
                &source,
                &scope,
                &self.integration,
                &self.settings,
                self.grant_revision.as_deref(),
                || Instant::now() < self.deadline && gate.begin(),
            ),
        )
        .await
        .map_err(|_| ExternalMcpRejection::Upstream(McpDiscoveryFailure::TimedOut))?
        .map_err(|_| ExternalMcpRejection::Authority)?;
        if Instant::now() >= self.deadline {
            Err(ExternalMcpRejection::Upstream(
                McpDiscoveryFailure::TimedOut,
            ))
        } else if begun {
            Ok(())
        } else {
            Err(ExternalMcpRejection::Cancelled)
        }
    }
}

struct DispatchWaiter(Arc<SingleDispatch>);

impl Drop for DispatchWaiter {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[derive(Clone, Debug)]
pub struct ExternalMcpInvocation {
    store: Store,
    http: OutboundMcpHttp,
    capacity: Arc<Semaphore>,
    github: GitHubToolCredentials,
}

impl ExternalMcpInvocation {
    pub fn new(store: Store) -> Self {
        Self::with_github(store, GitHubToolCredentials::new())
    }

    pub(super) fn with_github(store: Store, github: GitHubToolCredentials) -> Self {
        Self {
            github,
            store,
            http: OutboundMcpHttp::new(),
            capacity: Arc::new(Semaphore::new(INVOCATIONS_PER_PROCESS)),
        }
    }

    pub async fn invoke(
        &self,
        source: &ConnectorSource<'_>,
        scope: &McpAppliedScope<'_>,
        call: ExternalMcpCall<'_>,
        deadline: Instant,
    ) -> Result<ExternalMcpCallOutcome, ServiceError> {
        use ExternalMcpCallOutcome::NotExecuted;
        use ExternalMcpRejection::{Authority, Capacity, InvalidArguments, UnknownTool, Upstream};
        let Some(tool) = call.selected.tool(call.tool) else {
            return Ok(NotExecuted(UnknownTool));
        };
        if call.arguments_json.len() > MAX_TOOL_PAYLOAD {
            return Ok(NotExecuted(InvalidArguments));
        }
        let arguments = match serde_json::from_slice::<JsonObject>(call.arguments_json) {
            Ok(arguments) => arguments,
            _ => return Ok(NotExecuted(InvalidArguments)),
        };
        let Ok(slot) = self.capacity.clone().try_acquire_owned() else {
            return Ok(NotExecuted(Capacity));
        };
        let target = match self
            .store
            .admit_mcp_settings_for_call(source, scope, call.integration_id, call.settings_key)
            .await
        {
            Ok(target) => target,
            Err(
                StoreError::NotFound
                | StoreError::Conflict
                | StoreError::Unauthenticated
                | StoreError::InvalidTransition,
            ) => {
                return Ok(NotExecuted(Authority));
            }
            Err(error) => return Err(error.into()),
        };
        let github = matches!(&target, BoundExternalMcpTarget::GitHub(_));
        let (target, grant_revision) = match self
            .github
            .target(
                target,
                GitHubUse {
                    store: &self.store,
                    connector: source,
                    execution: &scope.preparation.execution,
                    integration_id: call.integration_id,
                    settings: call.settings_key,
                },
                deadline,
            )
            .await
        {
            Ok(target) => target,
            Err(McpDiscoveryFailure::Authentication) if github => {
                return Ok(NotExecuted(ExternalMcpRejection::GitHubAuthentication));
            }
            Err(reason) => return Ok(NotExecuted(Upstream(reason))),
        };
        let authority = github.then(|| DispatchAuthority {
            store: self.store.clone(),
            session: source.session_id.to_owned(),
            control: source.control_id.to_owned(),
            connection: source.connection_id.to_owned(),
            credential: source.credential.clone(),
            agent: scope.preparation.execution.agent_id.to_owned(),
            conversation: scope.preparation.execution.conversation_id.to_owned(),
            execution: scope.preparation.execution.execution_id.to_owned(),
            operation: scope.preparation.operation_id.to_owned(),
            target: scope.target.clone(),
            integration: call.integration_id.to_owned(),
            settings: call.settings_key.clone(),
            grant_revision,
            deadline,
        });
        if Instant::now() >= deadline {
            return Ok(NotExecuted(Upstream(McpDiscoveryFailure::TimedOut)));
        }
        let client = match self.http.client(&target) {
            Ok(client) => client,
            Err(reason) => return Ok(NotExecuted(Upstream(reason))),
        };
        let input_schema = tool.input_schema.clone();
        let params = CallToolRequestParams::new(call.tool.to_owned()).with_arguments(arguments);
        // A lost waiter closes unsent GitHub work. A possible dispatch stays
        // owned by the SDK until physical completion.
        let dispatch = Arc::new(SingleDispatch::new(authority));
        let _waiter = github.then(|| DispatchWaiter(dispatch.clone()));
        let task = tokio::spawn(run(
            client,
            target,
            slot,
            params,
            input_schema,
            deadline,
            dispatch,
        ));
        Ok(task.await.unwrap_or(ExternalMcpCallOutcome::Failed(
            ServerToolFailure::UnverifiedResult,
        )))
    }
}

pub(super) async fn run(
    client: reqwest::Client,
    target: McpTestTarget,
    slot: OwnedSemaphorePermit,
    params: CallToolRequestParams,
    input_schema: Arc<JsonObject>,
    deadline: Instant,
    dispatch: Arc<SingleDispatch>,
) -> ExternalMcpCallOutcome {
    use ExternalMcpCallOutcome::{Failed, NotExecuted};
    let operation = async {
        let service = connect(
            client,
            target.endpoint.url().as_str(),
            slot,
            Some(dispatch.clone()),
        )
        .await?;
        async {
            if !service
                .peer_info()
                .is_some_and(|info| info.capabilities.tools.is_some())
            {
                return Err(McpDiscoveryFailure::MissingToolsCapability);
            }
            // The SDK computes protocol-owned Mcp-Param headers from a list on
            // this connection. For annotated schemas, verify the same schema
            // before letting it derive those headers.
            if input_schema.values().any(uses_mcp_header) {
                let current = list_pages(&service).await?;
                if !current
                    .tool(&params.name)
                    .is_some_and(|tool| tool.input_schema == input_schema)
                {
                    return Err(McpDiscoveryFailure::InvalidResponse);
                }
            }
            let response = service
                .call_tool_once(params)
                .await
                .map_err(super::list_failure)?;
            Ok(match response {
                CallToolResponse::Complete(result) => supported_result(result),
                _ => Failed(ServerToolFailure::UnsupportedResult),
            })
        }
        // The SDK owner retains the permit through session cleanup. Do not
        // replace a definitive result with a failure while cleanup is pending.
        .await
    };
    let result = tokio::time::timeout_at(deadline, operation).await;
    let possible = dispatch.close();
    match result {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(_)) | Err(_) if possible => Failed(ServerToolFailure::UnverifiedResult),
        _ if let Some(reason) = dispatch.rejection() => NotExecuted(reason),
        Ok(Err(McpDiscoveryFailure::Authentication)) if dispatch.is_github() => {
            NotExecuted(ExternalMcpRejection::GitHubAuthentication)
        }
        Ok(Err(reason)) => NotExecuted(ExternalMcpRejection::Upstream(reason)),
        Err(_) => NotExecuted(ExternalMcpRejection::Upstream(
            McpDiscoveryFailure::TimedOut,
        )),
    }
}

fn uses_mcp_header(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(values) => {
            values.contains_key("x-mcp-header") || values.values().any(uses_mcp_header)
        }
        serde_json::Value::Array(values) => values.iter().any(uses_mcp_header),
        _ => false,
    }
}

fn supported_result(mut result: CallToolResult) -> ExternalMcpCallOutcome {
    use ExternalMcpCallOutcome::{Completed, Failed, ToolFailed};
    let unsupported = Failed(ServerToolFailure::UnsupportedResult);
    if result
        .content
        .iter()
        .any(|block| !matches!(block, ContentBlock::Text(_)))
    {
        return unsupported;
    }
    // Upstream protocol metadata is not a native result or credential source.
    result.meta = None;
    for block in &mut result.content {
        if let ContentBlock::Text(text) = block {
            *block = ContentBlock::text(std::mem::take(&mut text.text));
        }
    }
    let Ok(result_json) = serde_json::to_vec(&result) else {
        return unsupported;
    };
    if result_json.len() > MAX_TOOL_PAYLOAD {
        return unsupported;
    }
    if result.is_error == Some(true) {
        ToolFailed { result_json }
    } else {
        Completed { result_json }
    }
}
