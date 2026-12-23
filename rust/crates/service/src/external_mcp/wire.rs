//! Strict HTTP request and response boundary for the SDK worker.

use super::{
    MAX_CATALOGUE_BYTES,
    invocation::{DispatchAuthority, ExternalMcpRejection},
};
use futures_util::{StreamExt, stream::BoxStream};
use parking_lot::Mutex;
use reqwest::{
    StatusCode,
    header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue},
};
use rmcp::{
    RoleClient,
    model::{
        ClientJsonRpcMessage, ClientRequest, ErrorCode, ErrorData, RequestId, ResultType,
        ServerJsonRpcMessage, ServerResult,
    },
    transport::{
        Transport,
        streamable_http_client::{
            HttpStatusError, StreamableHttpClient, StreamableHttpError, StreamableHttpPostResponse,
        },
    },
};
use sse_stream::{Error as SseError, Sse, SseStream};
use std::{
    collections::HashMap,
    future::ready,
    io,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};
use tokio::sync::OwnedSemaphorePermit;

type HttpError = StreamableHttpError<reqwest::Error>;
type SseBody = BoxStream<'static, Result<Sse, SseError>>;

const VERSION_HEADER: &str = "mcp-protocol-version";

fn modern_rejection(code: ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::UNSUPPORTED_PROTOCOL_VERSION
            | ErrorCode::MISSING_REQUIRED_CLIENT_CAPABILITY
            | ErrorCode::HEADER_MISMATCH
    )
}

#[derive(PartialEq, Eq)]
enum Method {
    Discover,
    List,
    Call,
}

fn outside_profile() -> HttpError {
    HttpError::UnexpectedServerResponse("outside the MCP request profile".into())
}

/// Witness of the typed reply before rmcp has filtered its catalogue.
/// Discovery sends one request at a time and stops on the first failed page.
#[derive(Clone, Default)]
pub(super) struct ListWitness(Arc<Mutex<Option<(RequestId, usize)>>>);

impl ListWitness {
    fn remember(&self, message: &ServerJsonRpcMessage, request_id: &RequestId) {
        if let ServerJsonRpcMessage::Response(response) = message
            && &response.id == request_id
            && let ServerResult::ListToolsResult(page) = &response.result
        {
            *self.0.lock() = Some((response.id.clone(), page.tools.len()));
        }
    }

    fn matches_page(&self, request: &RequestId, count: usize) -> bool {
        self.0
            .lock()
            .take()
            .is_some_and(|(id, raw_count)| id == *request && count == raw_count)
    }
}

#[derive(Clone)]
pub(super) struct ProfileHttp {
    client: reqwest::Client,
    // The SDK owns clones of this adapter beyond the caller's deadline. An
    // SSE body also keeps a lease until it is dropped by the SDK.
    slot: Arc<OwnedSemaphorePermit>,
    lists: ListWitness,
    dispatch: Option<Arc<SingleDispatch>>,
}

#[derive(Default)]
pub(super) struct SingleDispatch {
    state: AtomicU8,
    authority: Option<DispatchAuthority>,
    rejection: Mutex<Option<ExternalMcpRejection>>,
}

impl SingleDispatch {
    const READY: u8 = 0;
    const POSSIBLE: u8 = 1;
    const CLOSED: u8 = 2;

    pub(super) fn new(authority: Option<DispatchAuthority>) -> Self {
        Self {
            authority,
            ..Self::default()
        }
    }

    pub(super) fn is_github(&self) -> bool {
        self.authority.is_some()
    }

    pub(super) fn rejection(&self) -> Option<ExternalMcpRejection> {
        self.rejection.lock().take()
    }

    async fn admit(&self) -> bool {
        let Some(authority) = &self.authority else {
            return self.begin();
        };
        match authority.begin(self).await {
            Ok(()) => true,
            Err(reason) => {
                *self.rejection.lock() = Some(reason);
                false
            }
        }
    }

    pub(super) fn begin(&self) -> bool {
        self.state
            .compare_exchange(
                Self::READY,
                Self::POSSIBLE,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    /// Close a still-unsent attempt, including when a worker is behind the
    /// waiting deadline. Never turn a possible dispatch back into unsent.
    pub(super) fn close(&self) -> bool {
        self.state.compare_exchange(
            Self::READY,
            Self::CLOSED,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) == Err(Self::POSSIBLE)
    }
}

impl ProfileHttp {
    pub(super) fn new(
        client: reqwest::Client,
        slot: Arc<OwnedSemaphorePermit>,
        lists: ListWitness,
        dispatch: Option<Arc<SingleDispatch>>,
    ) -> Self {
        Self {
            client,
            slot,
            lists,
            dispatch,
        }
    }

    fn method(&self, message: &ClientJsonRpcMessage) -> Result<(Method, RequestId), HttpError> {
        let ClientJsonRpcMessage::Request(request) = message else {
            return Err(outside_profile());
        };
        let method = match &request.request {
            ClientRequest::DiscoverRequest(_) => Method::Discover,
            ClientRequest::ListToolsRequest(_) => Method::List,
            ClientRequest::CallToolRequest(_) if self.dispatch.is_some() => Method::Call,
            _ => return Err(outside_profile()),
        };
        Ok((method, request.id.clone()))
    }

    fn typed_reply(
        &self,
        method: Method,
        id: &RequestId,
        message: ServerJsonRpcMessage,
    ) -> Result<StreamableHttpPostResponse, HttpError> {
        if method == Method::Discover
            && matches!(
                &message,
                ServerJsonRpcMessage::Error(error) if modern_rejection(error.error.code)
                    && error.id.as_ref() != Some(id)
            )
        {
            return Err(HttpError::UnexpectedServerResponse(
                "uncorrelated MCP negotiation response".into(),
            ));
        }
        if method == Method::List {
            self.lists.remember(&message, id);
        }
        Ok(StreamableHttpPostResponse::Json(message, None))
    }
}

impl StreamableHttpClient for ProfileHttp {
    type Error = reqwest::Error;

    async fn post_message(
        &self,
        uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session_id: Option<Arc<str>>,
        auth_header: Option<String>,
        custom_headers: HashMap<HeaderName, HeaderValue>,
    ) -> Result<StreamableHttpPostResponse, HttpError> {
        let (method, id) = self.method(&message)?;
        if auth_header.is_some() || session_id.is_some() {
            return Err(outside_profile());
        }
        let mut headers = HeaderMap::new();
        for (name, value) in custom_headers {
            match name.as_str() {
                "mcp-method" | VERSION_HEADER => {
                    headers.insert(name, value);
                }
                name_text
                    if method == Method::Call
                        && (name_text == "mcp-name" || name_text.starts_with("mcp-param-")) =>
                {
                    headers.insert(name, value);
                }
                _ => return Err(HttpError::ReservedHeaderConflict(name.to_string())),
            }
        }
        let outgoing = self
            .client
            .post(uri.as_ref())
            .headers(headers)
            .header(ACCEPT, "application/json, text/event-stream")
            .json(&message)
            .build()
            .map_err(HttpError::Client)?;
        if method == Method::Call {
            let dispatch = self.dispatch.as_ref().ok_or_else(outside_profile)?;
            if !dispatch.admit().await {
                return Err(HttpError::UnexpectedServerResponse(
                    "MCP tool dispatch already closed".into(),
                ));
            }
        }
        let mut response = self
            .client
            .execute(outgoing)
            .await
            .map_err(HttpError::Client)?;
        let status = response.status();
        let failure = || HttpError::HttpStatus(HttpStatusError::new(status.as_u16(), None));
        if status.is_success() && status != StatusCode::OK {
            return Err(failure());
        }
        if status.is_redirection() || matches!(status.as_u16(), 401 | 403 | 429) {
            return Err(failure());
        }
        let media = media_type(response.headers());
        if media == Some(Media::Sse) && status.is_success() {
            let slot = self.slot.clone();
            let chunks = response
                .bytes_stream()
                .scan(Some(0usize), move |used, chunk| {
                    let _lease = &slot;
                    let Some(total) = used.as_mut() else {
                        return ready(None);
                    };
                    let chunk = chunk.map_err(io::Error::other).and_then(|bytes| {
                        *total = total.saturating_add(bytes.len());
                        if *total > MAX_CATALOGUE_BYTES {
                            Err(io::Error::other("MCP response body exceeded its limit"))
                        } else {
                            Ok(bytes)
                        }
                    });
                    if chunk.is_err() {
                        *used = None;
                    }
                    ready(Some(chunk))
                });
            let reply =
                StreamableHttpPostResponse::Sse(SseStream::from_bytes_stream(chunks).boxed(), None);
            if method != Method::Call {
                let (message, _) = reply.expect_initialized::<reqwest::Error>().await?;
                return self.typed_reply(method, &id, message);
            }
            return Ok(reply);
        }
        if media != Some(Media::Json) {
            return Err(if status.is_success() {
                HttpError::UnexpectedContentType(None)
            } else {
                failure()
            });
        }
        let body = read_body(&mut response).await?;
        let parsed = if status.is_success() {
            serde_json::from_slice(&body)?
        } else {
            match serde_json::from_slice(&body) {
                Ok(error @ ServerJsonRpcMessage::Error(_)) => error,
                _ => return Err(failure()),
            }
        };
        self.typed_reply(method, &id, parsed)
    }

    async fn delete_session(
        &self,
        _: Arc<str>,
        _: Arc<str>,
        _: Option<String>,
        _: HashMap<HeaderName, HeaderValue>,
    ) -> Result<(), HttpError> {
        Err(HttpError::ServerDoesNotSupportDeleteSession)
    }

    async fn get_stream(
        &self,
        _: Arc<str>,
        _: Option<Arc<str>>,
        _: Option<String>,
        _: Option<String>,
        _: HashMap<HeaderName, HeaderValue>,
    ) -> Result<SseBody, HttpError> {
        // The discovery profile uses POST responses only.
        Err(HttpError::ServerDoesNotSupportSse)
    }
}

async fn read_body(response: &mut reqwest::Response) -> Result<Vec<u8>, HttpError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(HttpError::Client)? {
        if body.len().saturating_add(chunk.len()) > MAX_CATALOGUE_BYTES {
            return Err(HttpError::ResponseBodyTooLarge {
                max_size: MAX_CATALOGUE_BYTES,
            });
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[derive(PartialEq)]
enum Media {
    Json,
    Sse,
}

fn media_type(headers: &HeaderMap) -> Option<Media> {
    let mut values = headers.get_all(CONTENT_TYPE).iter();
    let media: mime::Mime = values.next()?.to_str().ok()?.parse().ok()?;
    if values.next().is_some() || media.suffix().is_some() {
        return None;
    }
    match (media.type_().as_str(), media.subtype().as_str()) {
        ("application", "json") => Some(Media::Json),
        ("text", "event-stream") => Some(Media::Sse),
        _ => None,
    }
}

// rmcp negotiates the supported version list but does not validate or retain
// the discover result discriminator when it projects peer information.
pub(super) struct CompleteDiscovery<T>(pub(super) T, pub(super) ListWitness);

impl<T: Transport<RoleClient>> Transport<RoleClient> for CompleteDiscovery<T> {
    type Error = T::Error;

    fn send(
        &mut self,
        message: ClientJsonRpcMessage,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        self.0.send(message)
    }

    async fn receive(&mut self) -> Option<ServerJsonRpcMessage> {
        let message = self.0.receive().await?;
        match message {
            ServerJsonRpcMessage::Response(response)
                if matches!(&response.result, ServerResult::DiscoverResult(result)
                    if result.result_type != ResultType::COMPLETE) =>
            {
                Some(ServerJsonRpcMessage::error(
                    ErrorData::invalid_request("incomplete MCP discovery result", None),
                    Some(response.id),
                ))
            }
            ServerJsonRpcMessage::Response(response)
                if matches!(&response.result, ServerResult::ListToolsResult(page)
                    if !self.1.matches_page(&response.id, page.tools.len())) =>
            {
                Some(ServerJsonRpcMessage::error(
                    ErrorData::invalid_request("MCP tool list was not preserved", None),
                    Some(response.id),
                ))
            }
            other => Some(other),
        }
    }

    fn close(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send {
        self.0.close()
    }
}
