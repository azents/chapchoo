use super::*;
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CancelledNotificationParam, Implementation,
        InitializeRequestParams, InitializeResult, ListToolsResult, PaginatedRequestParams,
        ProtocolVersion, RequestId, ServerCapabilities, ServerConfig,
    },
    service::{NotificationContext, RequestContext},
};
use std::{borrow::Cow, collections::HashMap, sync::atomic::Ordering, time::Duration};
use tokio::sync::oneshot;

#[derive(Default)]
pub(super) struct Cancel {
    sent: Mutex<bool>,
    changed: Notify,
}
impl Cancel {
    pub(super) fn notify(&self) {
        *lock(&self.sent) = true;
        self.changed.notify_waiters();
    }
    pub(super) fn before_cancel<T>(&self, emit: impl FnOnce() -> T) -> Option<T> {
        let sent = lock(&self.sent);
        (!*sent).then(emit)
    }
    pub(super) async fn cancelled(&self) {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if *lock(&self.sent) {
                return;
            }
            changed.await;
        }
    }
}
#[derive(Clone)]
pub(super) struct Handler {
    state: Arc<State>,
    // Request IDs are local to this SDK protocol session, not the capability.
    controls: Arc<Mutex<HashMap<RequestId, Arc<Cancel>>>>,
}
redacted!(Handler);
impl Handler {
    pub(super) fn new(state: Arc<State>) -> Self {
        Self {
            state,
            controls: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}
pub(super) fn validate_catalog(catalog: &ListToolsResult) -> Result<(), AppError> {
    let mut names = catalog.tools.iter().map(|tool| tool.name.as_ref());
    let base = std::iter::once("send").chain(chapchoo_domain::AGENT_TASK_MANAGEMENT_TOOLS);
    let base_matches = base
        .into_iter()
        .all(|expected| names.next() == Some(expected));
    let optional = names.collect::<Vec<_>>();
    if catalog.next_cursor.is_some()
        || !base_matches
        || (!optional.is_empty() && optional != chapchoo_domain::DELEGATED_WORK_TOOLS)
    {
        return Err("The expected server tool catalog is unavailable".into());
    }
    Ok(())
}
fn unavailable() -> ErrorData {
    ErrorData::internal_error("Tool result unavailable; an effect may have occurred", None)
}
impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_protocol_version(ProtocolVersion::V_2025_06_18)
            .with_server_info(Implementation::new("chapchoo", env!("CARGO_PKG_VERSION")))
    }
    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&[ProtocolVersion::V_2025_06_18])
    }
    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        if request.protocol_version != ProtocolVersion::V_2025_06_18 {
            return Err(ErrorData::invalid_request("Unsupported MCP profile", None));
        }
        context.peer.set_peer_info(request.clone());
        let response = self.negotiate_initialize(&request)?;
        if response.protocol_version != ProtocolVersion::V_2025_06_18 {
            return Err(ErrorData::invalid_request("Unsupported MCP profile", None));
        }
        self.state.initialized.store(true, Ordering::Release);
        self.state.observed.notify_waiters();
        Ok(response)
    }
    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if request.is_some_and(|request| request.cursor.is_some()) {
            return Err(ErrorData::invalid_params(
                "The catalog has no continuation",
                None,
            ));
        }
        let (catalog, voice_hangup) = if self.state.external.is_some() {
            (self.state.catalog.clone(), false)
        } else {
            let missing =
                |_| ErrorData::internal_error("Current tool catalog is unavailable", None);
            let route = self.state.route.snapshot().map_err(missing)?;
            let (catalog, backend_supports_files, voice_hangup) =
                rpc::catalog(&route, &self.state.recipient)
                    .await
                    .map_err(missing)?;
            if self.state.agent_files.is_some() && !backend_supports_files {
                return Err(ErrorData::internal_error(
                    "Attachment tool lane is unavailable",
                    None,
                ));
            }
            (catalog, voice_hangup && self.state.voice_hangup)
        };
        // Definitions remain fixed for this actual native owner's lifetime.
        if catalog != self.state.catalog {
            return Err(ErrorData::internal_error(
                "Tool declarations changed; this owner cannot use them",
                None,
            ));
        }
        if !self.state.catalogued.swap(true, Ordering::AcqRel) && self.state.external.is_some() {
            // This is an observation of native adoption, not launch readiness
            // or proof that upstream admission will succeed.
            tracing::debug!("Native MCP client read an optional catalogue");
        }
        self.state.observed.notify_waiters();
        native_catalog(catalog, self.state.advertises_files(), voice_hangup)
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if self.state.stop.is_cancelled() {
            return Err(ErrorData::internal_error(
                "MCP owner retired; call was not admitted",
                None,
            ));
        }
        if request.input_responses.is_some() || request.request_state.is_some() {
            return Err(ErrorData::invalid_params(
                "This MCP profile has no continuation",
                None,
            ));
        }
        let mut input = request.arguments.unwrap_or_default();
        let arguments = serde_json::to_vec(&input)
            .map_err(|_| ErrorData::invalid_params("Invalid tool arguments", None))?;
        if arguments.len() > chapchoo_service::MAX_TOOL_PAYLOAD {
            return Err(ErrorData::invalid_params(
                "Encoded tool arguments are too large",
                None,
            ));
        }
        let argument_charge = arguments.len();
        let (arguments, files) = if self.state.external.is_none() && request.name == "send" {
            split_send(&mut input, arguments, self.state.advertises_files())?
        } else {
            (arguments, None)
        };
        let permit = self.state.work.clone().try_acquire_owned().map_err(|_| {
            ErrorData::internal_error("Local tool capacity exhausted; call was not admitted", None)
        })?;
        // Retain both arguments and the largest possible complete result, in
        // addition to the HTTP body's separately reserved memory.
        let bytes = self
            .state
            .bytes
            .clone()
            .try_acquire_many_owned(
                u32::try_from(argument_charge + chapchoo_service::MAX_TOOL_PAYLOAD).map_err(
                    |_| ErrorData::invalid_params("Tool representation is too large", None),
                )?,
            )
            .map_err(|_| {
                ErrorData::internal_error(
                    "Local tool memory exhausted; call was not admitted",
                    None,
                )
            })?;
        let mut tasks = self
            .state
            .calls
            .try_lock()
            .map_err(|_| ErrorData::internal_error("Local tool admission is closing", None))?;
        while let Some(result) = tasks.try_join_next() {
            self.state.collect(result);
        }
        let cancel = Arc::new(Cancel::default());
        {
            let mut controls = lock(&self.controls);
            if controls.len() >= 128 || controls.contains_key(&context.id) {
                return Err(ErrorData::invalid_request(
                    "Duplicate or excessive MCP request ID",
                    None,
                ));
            }
            controls.insert(context.id.clone(), cancel.clone());
        }
        let controls = self.controls.clone();
        let id = context.id;
        let state = self.state.clone();
        // Snapshot only already-dispatched inputs. Future inputs must not
        // indefinitely extend a call's receipt dependency set.
        let ordering =
            (state.external.is_none() && request.name == "send").then(|| state.ordering.snapshot());
        let (sender, receiver) = oneshot::channel();
        tasks.spawn(async move {
            let _permit = permit;
            let _bytes = bytes;
            let invocation = async {
                if let Some(external) = &state.external {
                    return external
                        .invoke(&state, request.name.into_owned(), arguments, &cancel)
                        .await;
                }
                if let Some(paths) = files {
                    let receipts = ordering
                        .ok_or_else(attachment::not_published)?
                        .map_err(|_| attachment::not_published())?;
                    return attachment::invoke(&state, cancel, receipts, arguments, paths).await;
                }
                if let Some(ordering) = ordering {
                    tokio::select! {
                        result = ordering.map_err(|_| unavailable())?.ready() => result.map_err(|_| unavailable())?,
                        _ = cancel.cancelled() => return Err(unavailable()),
                    }
                }
                rpc::invoke(&state, request.name.into_owned(), arguments, cancel).await
            };
            let result = tokio::select! {
                result = tokio::time::timeout(Duration::from_secs(50), invocation) =>
                    result.unwrap_or_else(|_| Err(unavailable())),
                _ = state.stop.cancelled() => Err(unavailable()),
            };
            lock(&controls).remove(&id);
            // Dropping the SDK handler waiter is not a cancellation signal.
            let _ = sender.send(result);
        });
        drop(tasks);
        receiver.await.map_err(|_| unavailable())?.map(Into::into)
    }
    async fn on_cancelled(
        &self,
        notification: CancelledNotificationParam,
        _: NotificationContext<RoleServer>,
    ) {
        if let Some(id) = notification.request_id
            && let Some(cancel) = lock(&self.controls).get(&id)
        {
            cancel.notify();
        }
    }
}

fn native_catalog(
    mut catalog: ListToolsResult,
    attachment_capable: bool,
    voice_hangup: bool,
) -> Result<ListToolsResult, ErrorData> {
    // Compare the unmodified backend catalog against launch evidence first.
    // Only the local built-in relay may augment the native declaration.
    if attachment_capable {
        attachment::advertise(&mut catalog)
            .map_err(|_| ErrorData::internal_error("Invalid attachment tool declaration", None))?;
    }
    if voice_hangup {
        catalog.tools.push(serde_json::from_value(serde_json::json!({
            "name": "hang_up",
            "description": "End the active voice call in this Chat when asked. Takes no arguments and does not end Conversation Work.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        })).map_err(|_| ErrorData::internal_error("Invalid voice tool declaration", None))?);
    }
    Ok(catalog)
}

type SendArguments = (Vec<u8>, Option<Vec<String>>);

fn split_send(
    input: &mut rmcp::model::JsonObject,
    original: Vec<u8>,
    attachment_capable: bool,
) -> Result<SendArguments, ErrorData> {
    let Some(value) = input.remove("files") else {
        return Ok((original, None));
    };
    if !attachment_capable {
        return Err(ErrorData::invalid_params(
            "File publication is unavailable for this owner; nothing was published",
            None,
        ));
    }
    let paths = attachment::selectors(value)?;
    let invalid =
        || ErrorData::invalid_params("File publication requires a valid Chat message", None);
    let arguments = serde_json::to_vec(input).map_err(|_| invalid())?;
    if !chapchoo_domain::SendAction::from_json(&arguments)
        .is_some_and(|send| send.message().is_some())
    {
        return Err(invalid());
    }
    Ok((arguments, Some(paths)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn attachment_send_is_additive_and_never_falls_back_to_text() -> Result<(), AppError> {
        let mut input = rmcp::model::JsonObject::new();
        input.insert("action".into(), json!("finish"));
        input.insert("message".into(), json!("Text  unchanged"));
        let original = serde_json::to_vec(&input)?;
        for enabled in [false, true] {
            assert_eq!(
                split_send(&mut input, original.clone(), enabled)?,
                (original.clone(), None)
            );
        }
        let mut disabled = input.clone();
        disabled.insert("files".into(), json!(["b.txt", "a.txt"]));
        assert!(split_send(&mut disabled, Vec::new(), false).is_err());
        input.insert("files".into(), json!(["b.txt", "a.txt"]));
        assert_eq!(
            split_send(&mut input, Vec::new(), true)?,
            (original, Some(vec!["b.txt".into(), "a.txt".into()]))
        );
        for value in [
            json!({"action":"ignore","files":["a"]}),
            json!({"action":"continue","tasks":[],"files":["a"]}),
            json!({"action":"finish","message":"x","files":[]}),
            json!({"action":"finish","message":"x","files":null}),
            json!({"action":"finish","message":"x","files":["a","a"]}),
            json!({"action":"finish","message":"x","files":["a","../b"]}),
            json!({"action":"finish","message":"x","files":["a","/b"]}),
        ] {
            assert!(split_send(&mut serde_json::from_value(value)?, Vec::new(), true).is_err());
        }
        Ok(())
    }

    #[test]
    fn only_capable_native_catalog_exposes_file_selectors() -> Result<(), AppError> {
        let catalog: ListToolsResult = serde_json::from_slice(
            &chapchoo_service::ConversationToolBackend::catalog_definition()?,
        )?;
        assert_eq!(native_catalog(catalog.clone(), false, false)?, catalog);
        let extended = native_catalog(catalog.clone(), true, true)?;
        assert_eq!(
            extended.tools.last().ok_or("Missing voice tool")?.name,
            "hang_up"
        );
        assert!(catalog.tools[0].input_schema["properties"]["files"].is_null());
        assert_eq!(
            extended.tools[0].input_schema["properties"]["files"]["type"],
            "array"
        );
        assert_eq!(
            extended.tools[0].input_schema["required"],
            catalog.tools[0].input_schema["required"]
        );
        Ok(())
    }
}
