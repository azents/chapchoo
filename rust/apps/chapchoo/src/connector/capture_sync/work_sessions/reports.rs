//! Each worker receives only its own private report capability.

use super::*;
use chapchoo_harness::NativeMcpDeclaration;
use http_body_util::{BodyExt, Full, combinators::BoxBody};
use hyper::{
    Request as HttpRequest, Response as HttpResponse, StatusCode,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
        PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use serde_json::json;
use std::{convert::Infallible, sync::RwLock};
use tower::Service;

const REPORT_TOOL: &str = "report";
type Body = BoxBody<Bytes, Infallible>;

pub(super) struct Reporter {
    route: Arc<RwLock<ReportRoute>>,
    stop: CancellationToken,
}
struct ReportRoute {
    client: ConnectorCaptureClient<Channel>,
    generation: captured::WorkSessionGeneration,
}
#[derive(Clone)]
struct Handler {
    credential: Arc<BearerSecret>,
    route: Arc<RwLock<ReportRoute>>,
    stop: CancellationToken,
}

impl Reporter {
    pub(super) async fn start(
        client: ConnectorCaptureClient<Channel>,
        generation: captured::WorkSessionGeneration,
        key: &BearerSecret,
    ) -> Result<(Self, NativeMcpDeclaration), AppError> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = listener.local_addr()?;
        let bearer = BearerSecret::generate()?;
        let digest = bearer.digest();
        let declaration =
            NativeMcpDeclaration::work_reports(&format!("http://{address}/mcp"), bearer)?;
        let route = Arc::new(RwLock::new(ReportRoute { client, generation }));
        let stop = CancellationToken::new();
        let handler = Handler {
            credential: Arc::new(BearerSecret::parse(key.expose().to_owned())?),
            route: route.clone(),
            stop: stop.clone(),
        };
        let mut config = StreamableHttpServerConfig::default();
        config.legacy_session_mode = true;
        config.allowed_hosts = vec![address.to_string()];
        config.allowed_origins = vec![format!("http://{address}")];
        config.max_request_body_bytes = 32 * 1024;
        config.sse_retry = None;
        config.sse_keep_alive = None;
        config.cancellation_token = stop.clone();
        let sdk = StreamableHttpService::new(
            move || Ok(handler.clone()),
            Arc::new(LocalSessionManager::default()),
            config,
        );
        let shutdown = stop.clone();
        tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = connections.join_next(), if !connections.is_empty() => {},
                    incoming = listener.accept() => {
                        let Ok((socket, _)) = incoming else { break };
                        if connections.len() >= 8 {
                            continue;
                        }
                        let sdk = sdk.clone();
                        let digest = digest.clone();
                        connections.spawn(async move {
                            let inner = service_fn(move |mut request: HttpRequest<Incoming>| {
                                let mut endpoint = sdk.clone();
                                let allowed = {
                                    let mut values = request.headers().get_all("authorization").iter();
                                    values.next().and_then(|header| header.to_str().ok())
                                        .and_then(|header| header.strip_prefix("Bearer "))
                                        .and_then(|token| BearerSecret::parse(token.to_owned()).ok())
                                        .is_some_and(|token| values.next().is_none() && digest.matches(&token))
                                };
                                request.headers_mut().remove("authorization");
                                async move {
                                    if !allowed {
                                        return Ok::<_, Infallible>(response(StatusCode::UNAUTHORIZED));
                                    }
                                    if request.uri().path() != "/mcp" || request.uri().query().is_some() {
                                        return Ok(response(StatusCode::NOT_FOUND));
                                    }
                                    endpoint.call(request).await
                                }
                            });
                            let _ = http1::Builder::new()
                                .timer(TokioTimer::new())
                                .header_read_timeout(Duration::from_secs(5))
                                .max_buf_size(16 * 1024)
                                .serve_connection(TokioIo::new(socket), inner)
                                .await;
                        });
                    }
                }
            }
            connections.shutdown().await;
        });
        Ok((Self { route, stop }, declaration))
    }

    pub(super) fn refresh(
        &self,
        client: &ConnectorCaptureClient<Channel>,
        generation: &captured::WorkSessionGeneration,
    ) -> Result<(), AppError> {
        *self
            .route
            .write()
            .map_err(|_| "Worker report route unavailable")? = ReportRoute {
            client: client.clone(),
            generation: generation.clone(),
        };
        Ok(())
    }
}

impl Drop for Reporter {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

fn response(status: StatusCode) -> HttpResponse<Body> {
    let mut response = HttpResponse::new(Full::new(Bytes::new()).boxed());
    *response.status_mut() = status;
    response
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    event_id: String,
    kind: ReportKind,
    body: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ReportKind {
    Progress,
    Question,
    Result,
    Failure,
}

impl From<ReportKind> for captured::WorkSessionReportKind {
    fn from(value: ReportKind) -> Self {
        match value {
            ReportKind::Progress => Self::Progress,
            ReportKind::Question => Self::Question,
            ReportKind::Result => Self::Result,
            ReportKind::Failure => Self::Failure,
        }
    }
}

impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_protocol_version(ProtocolVersion::V_2025_06_18)
            .with_server_info(Implementation::new(
                "chapchoo-work-reports",
                env!("CARGO_PKG_VERSION"),
            ))
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        serde_json::from_value(json!({
            "tools": [{
                "name": REPORT_TOOL,
                "description": "Send a private progress update, question, result or failure to the main Agent. Reuse the event ID if retrying the same report.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "event_id": {"type": "string"},
                        "kind": {"type": "string", "enum": ["progress", "question", "result", "failure"]},
                        "body": {"type": "string"}
                    },
                    "required": ["event_id", "kind", "body"],
                    "additionalProperties": false
                }
            }]
        }))
        .map_err(|_| ErrorData::internal_error("Work report tool could not load", None))
    }

    async fn call_tool(
        &self,
        invocation: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if invocation.name != REPORT_TOOL
            || invocation.input_responses.is_some()
            || invocation.request_state.is_some()
        {
            return Err(ErrorData::invalid_params("Invalid report invocation", None));
        }
        let report: Report = serde_json::from_value(serde_json::Value::Object(
            invocation.arguments.unwrap_or_default(),
        ))
        .map_err(|_| ErrorData::invalid_params("Invalid report arguments", None))?;
        if self.stop.is_cancelled() {
            return Err(report_unavailable());
        }
        let (mut client, generation) = {
            let route = self.route.read().map_err(|_| report_unavailable())?;
            (route.client.clone(), route.generation.clone())
        };
        let outbound = super::request(
            captured::WorkSessionReport {
                generation: Some(generation),
                source_event_id: report.event_id,
                kind: captured::WorkSessionReportKind::from(report.kind) as i32,
                body: report.body,
            },
            &self.credential,
        )
        .map_err(|_| report_unavailable())?;
        let accepted = client
            .accept_work_session_report(outbound)
            .await
            .map_err(|_| report_unavailable())?
            .into_inner();
        Ok(CallToolResult::structured(json!({
            "report_id": accepted.inbox_id,
            "message": "Report stored for the main Agent.",
        }))
        .into())
    }
}

fn report_unavailable() -> ErrorData {
    ErrorData::internal_error(
        "Report receipt is unavailable. Retry using the same event ID.",
        None,
    )
}
