//! Native notification authorization, local delivery and scoped opening.
use super::{
    connections::{ClientState, authorized},
    operations::Scope,
    registry::AccountKey,
};
use crate::standalone::DesktopState;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chapchoo_crypto::BearerSecret;
use chapchoo_protocol::conversations::{
    BindNotificationDestinationRequest, InputTarget, LocalNotification, MessageAfter, MessageRole,
    MessageScope, NotificationClient, NotificationPlatform, NotificationReference,
    NotificationRegistration, OwnerConversation, OwnerConversationRequest,
    OwnerIndependentInputPiece, OwnerInputPiece, OwnerMessagesRequest,
    conversations_client::ConversationsClient, conversations_server::Conversations,
    input_target::Target, message_page_frame::Part, notification_reference::Source,
    owner_input_progress::Outcome, owner_messages_request::Window,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io,
    path::Path,
    process::Stdio,
    time::Duration,
};
use tauri::{AppHandle, Emitter as _, Manager as _, State};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    process::{ChildStdin, Command},
    sync::{broadcast, mpsc, watch},
};
use tokio_stream::StreamExt as _;
use tokio_util::task::AbortOnDropHandle;
use tonic::{Code, Request, Status};

type NativeResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum NotificationScope {
    Local,
    Connected { scope: NotificationAccount },
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NotificationAccount {
    account: AccountKey,
    client_api_url: String,
}

pub(crate) struct NativeNotifications {
    scopes: watch::Sender<BTreeSet<NotificationScope>>,
    removals: broadcast::Sender<AlertRemoval>,
}

impl Default for NativeNotifications {
    fn default() -> Self {
        Self {
            scopes: watch::channel(BTreeSet::new()).0,
            removals: broadcast::channel(32).0,
        }
    }
}

#[tauri::command]
pub(crate) fn desktop_notification_scopes(
    state: State<'_, NativeNotifications>,
    scopes: BTreeSet<NotificationScope>,
) {
    state.scopes.send_if_modified(|current| {
        if *current == scopes {
            return false;
        }
        *current = scopes;
        true
    });
}

#[derive(Serialize)]
struct Alert<'a> {
    identifier: &'a str,
    thread: &'a str,
    title: &'a str,
    preview: Option<&'a str>,
    message: bool,
}

#[derive(Deserialize)]
struct Action {
    kind: String,
    identifier: Option<String>,
    reply: Option<String>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Opening {
    account: Option<AccountKey>,
    agent_id: String,
    team_id: String,
    conversation_id: String,
    receipt_order: Option<String>,
    receipt_id: Option<String>,
    permission_id: Option<String>,
    reply_id: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
struct PresentedAlert {
    identifier: String,
    scope: NotificationScope,
    target: Opening,
}

const MAX_PRESENTED_ALERTS: usize = 256;

fn read_presented(path: &Path) -> VecDeque<PresentedAlert> {
    use std::io::Read as _;
    let Ok(file) = std::fs::File::open(path) else {
        return VecDeque::new();
    };
    let mut bytes = Vec::new();
    if file.take(1_048_577).read_to_end(&mut bytes).is_err() || bytes.len() > 1_048_576 {
        return VecDeque::new();
    }
    let mut entries: VecDeque<PresentedAlert> = serde_json::from_slice(&bytes).unwrap_or_default();
    entries.drain(..entries.len().saturating_sub(MAX_PRESENTED_ALERTS));
    entries
}

fn save_presented(path: &Path, entries: &VecDeque<PresentedAlert>) -> NativeResult<()> {
    use std::io::Write as _;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing notification directory"))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut temp, entries)?;
    temp.flush()?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

async fn remove_delivered(input: &mut ChildStdin, identifiers: &[String]) -> NativeResult<()> {
    let mut bytes = serde_json::to_vec(&serde_json::json!({ "remove": identifiers }))?;
    bytes.push(b'\n');
    input.write_all(&bytes).await?;
    Ok(())
}

#[derive(Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum AlertRemoval {
    Read {
        account: Option<AccountKey>,
        agent_id: String,
        conversation_id: String,
        first: Option<String>,
        last: String,
    },
    Muted {
        account: Option<AccountKey>,
        agent_id: String,
    },
    Retired {
        installation: String,
        account: Option<String>,
    },
}

impl AlertRemoval {
    fn retires(&self, bound: &AccountKey) -> bool {
        let Self::Retired {
            installation,
            account,
        } = self
        else {
            return false;
        };
        bound.installation_address == *installation
            && account.as_ref().is_none_or(|id| id == &bound.account_id)
    }

    fn matches(&self, target: &Opening) -> bool {
        match self {
            Self::Read {
                account,
                agent_id,
                conversation_id,
                first,
                last,
            } => {
                let order = target
                    .receipt_order
                    .as_deref()
                    .and_then(|value| value.parse::<i64>().ok());
                target.account == *account
                    && target.agent_id == *agent_id
                    && target.conversation_id == *conversation_id
                    && order.is_some_and(|order| {
                        last.parse::<i64>().is_ok_and(|last| order <= last)
                            && first.as_ref().is_none_or(|first| {
                                first.parse::<i64>().is_ok_and(|first| order >= first)
                            })
                    })
            }
            Self::Muted { account, agent_id } => {
                target.account == *account && target.agent_id == *agent_id
            }
            Self::Retired { .. } => target
                .account
                .as_ref()
                .is_some_and(|bound| self.retires(bound)),
        }
    }
}

#[tauri::command]
pub(crate) fn desktop_remove_native_alerts(
    state: State<'_, NativeNotifications>,
    removal: AlertRemoval,
) {
    let _ = state.removals.send(removal);
}

impl NativeNotifications {
    pub(super) fn remove_account_alerts(&self, installation: String, account: Option<String>) {
        let removal = AlertRemoval::Retired {
            installation,
            account,
        };
        self.scopes.send_if_modified(|scopes| {
            let previous = scopes.len();
            scopes.retain(|scope| match scope {
                NotificationScope::Local => true,
                NotificationScope::Connected { scope } => !removal.retires(&scope.account),
            });
            scopes.len() != previous
        });
        let _ = self.removals.send(removal);
    }

    pub(crate) fn start(app: AppHandle) {
        let _worker = tauri::async_runtime::spawn(async move {
            let Ok(executable) = std::env::current_exe() else {
                return;
            };
            let helper = executable.with_file_name("chapchoo-notification-center");
            if !helper.is_file() {
                return;
            }
            let closed = app.state::<DesktopState>().notification_shutdown();
            let scopes = app.state::<Self>().scopes.subscribe();
            loop {
                let result = run(&app, &helper, scopes.clone()).await;
                if result.is_err() {
                    tracing::warn!("Native notification presentation stopped");
                }
                tokio::select! {
                    _ = closed.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_secs(30)) => {},
                }
            }
        });
    }
}

async fn run(
    app: &AppHandle,
    helper: &Path,
    mut scopes: watch::Receiver<BTreeSet<NotificationScope>>,
) -> NativeResult<()> {
    let closed = app.state::<DesktopState>().notification_shutdown();
    tokio::select! {
        _ = closed.cancelled() => return Ok(()),
        ready = scopes.wait_for(|scopes| !scopes.is_empty()) => { ready?; },
    }
    let mut child = Command::new(helper)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("Missing native input"))?;
    let output = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Missing native output"))?;
    let mut actions = BufReader::new(output).lines();
    let Some(first) = actions.next_line().await? else {
        return Ok(());
    };
    if serde_json::from_str::<Action>(&first)?.kind != "ready" {
        return Ok(());
    }
    let directory = app.path().app_local_data_dir()?;
    std::fs::create_dir_all(&directory)?;
    let journal = directory.join("notification-targets-v1.json");
    let mut presented = read_presented(&journal);
    let (deliver, mut deliveries) = mpsc::channel(8);
    let _delivery_task = AbortOnDropHandle::new(tokio::spawn(watch_scopes(
        app.clone(),
        scopes.clone(),
        deliver,
    )));
    let mut removals = app.state::<NativeNotifications>().removals.subscribe();
    loop {
        tokio::select! {
            _ = closed.cancelled() => break,
            action = actions.next_line() => {
                let Some(action) = action? else { break };
                if action.len() <= 32_768
                    && let Ok(action) = serde_json::from_str::<Action>(&action)
                {
                    show(app, action, &presented).await;
                }
            }
            removal = removals.recv() => {
                let Ok(removal) = removal else { continue };
                let mut removed = Vec::new();
                presented.retain(|entry| {
                    if removal.matches(&entry.target) {
                        removed.push(entry.identifier.clone());
                        return false;
                    }
                    true
                });
                if !removed.is_empty() {
                    save_presented(&journal, &presented)?;
                    remove_delivered(&mut input, &removed).await?;
                }
            }
            delivery = deliveries.recv() => {
                let Some((authority, item)) = delivery else { break };
                if !scopes.borrow().contains(&authority) { continue }
                let Some(reference) = item.reference.clone() else { continue };
                let identifier = BearerSecret::generate()?.expose().to_owned();
                let Some(opening) = opening(authority.clone(), reference) else { continue };
                let group = serde_json::to_vec(&(&opening.account, &opening.conversation_id))?;
                let thread = URL_SAFE_NO_PAD.encode(Sha256::digest(group));
                let mut bytes = serde_json::to_vec(&Alert {
                    identifier: &identifier,
                    thread: &thread,
                    title: &item.agent_name,
                    preview: item.preview.as_deref(),
                    message: opening.receipt_id.is_some(),
                })?;
                if presented.len() >= MAX_PRESENTED_ALERTS
                    && let Some(oldest) = presented.front()
                {
                    remove_delivered(&mut input, std::slice::from_ref(&oldest.identifier)).await?;
                    presented.pop_front();
                }
                presented.push_back(PresentedAlert { identifier, scope: authority, target: opening });
                save_presented(&journal, &presented)?;
                bytes.push(b'\n');
                input.write_all(&bytes).await?;
            }
        }
    }
    Ok(())
}

async fn watch_scopes(
    app: AppHandle,
    mut scopes: watch::Receiver<BTreeSet<NotificationScope>>,
    delivery: mpsc::Sender<(NotificationScope, LocalNotification)>,
) {
    let mut workers = BTreeMap::new();
    loop {
        let active = scopes.borrow_and_update().clone();
        workers.retain(|scope, _| active.contains(scope));
        for scope in active {
            workers.entry(scope.clone()).or_insert_with(|| {
                let (app, delivery) = (app.clone(), delivery.clone());
                AbortOnDropHandle::new(tokio::spawn(async move {
                    let _ = poll(&app, scope, &delivery).await;
                }))
            });
        }
        if scopes.changed().await.is_err() {
            return;
        }
    }
}

enum SourceClient {
    Local(Box<chapchoo_rpc::ConversationServices>),
    Connected(
        Box<(
            ConversationsClient<tonic::transport::Channel>,
            super::registry::Credential,
        )>,
    ),
}

impl SourceClient {
    async fn open(app: &AppHandle, scope: &NotificationScope) -> NativeResult<Self> {
        match scope {
            NotificationScope::Local => {
                let host = app.state::<DesktopState>().host().await?;
                Ok(Self::Local(Box::new(host.client_conversations()?)))
            }
            NotificationScope::Connected { scope } => {
                let (channel, credential) = app
                    .state::<ClientState>()
                    .channel_for(&scope.account, &scope.client_api_url)
                    .await?;
                Ok(Self::Connected(Box::new((
                    ConversationsClient::new(channel),
                    credential,
                ))))
            }
        }
    }

    async fn bind(&mut self, installation_id: String) -> NativeResult<NotificationRegistration> {
        let request = BindNotificationDestinationRequest {
            client: Some(NotificationClient {
                platform: NotificationPlatform::Mac as i32,
                application_id: "com.chapchoo.desktop".to_owned(),
                ..Default::default()
            }),
            installation_id,
            choice_id: "local".to_owned(),
            ..Default::default()
        };
        let result = match self {
            Self::Local(api) => {
                api.bind_notification_destination(Request::new(request))
                    .await?
            }
            Self::Connected(state) => {
                state
                    .0
                    .bind_notification_destination(native_request(&state.1, request)?)
                    .await?
            }
        };
        Ok(result.into_inner())
    }

    async fn current(&mut self, agent_id: String) -> NativeResult<OwnerConversation> {
        let request = OwnerConversationRequest { agent_id };
        let response = match self {
            Self::Local(api) => api.current(Request::new(request)).await?,
            Self::Connected(state) => state.0.current(native_request(&state.1, request)?).await?,
        };
        Ok(response.into_inner())
    }

    async fn reply(&mut self, record: &SavedReply, order: i64, receipt: &str) -> NativeResult<()> {
        let target = &record.target;
        let current = self.current(target.agent_id.clone()).await?;
        let capture = current
            .conversation
            .filter(|capture| capture.conversation_id == target.conversation_id)
            .ok_or_else(|| io::Error::other("Notification conversation changed"))?;
        let request = OwnerMessagesRequest {
            scope: Some(MessageScope {
                agent_id: target.agent_id.clone(),
                conversation_id: target.conversation_id.clone(),
            }),
            window: Some(Window::After(MessageAfter {
                order: order - 1,
                through: Some(order),
            })),
            limit: 1,
            team_id: Some(target.team_id.clone()),
            ..Default::default()
        };
        let first = match self {
            Self::Local(api) => api
                .read_message_page(Request::new(request))
                .await?
                .into_inner()
                .next()
                .await
                .transpose()?,
            Self::Connected(state) => {
                state
                    .0
                    .read_message_page(native_request(&state.1, request)?)
                    .await?
                    .into_inner()
                    .message()
                    .await?
            }
        };
        let part = first.and_then(|frame| frame.part);
        if !matches!(part, Some(Part::Region(region))
        if region.conversation_id.as_ref() == Some(&target.conversation_id)
            && region.messages.iter().any(|message| {
                message.id == receipt && message.receipt_order == order
                    && message.role == MessageRole::Agent as i32
            }))
        {
            return Err(io::Error::other("Notification message unavailable").into());
        }
        let request_id = target
            .reply_id
            .clone()
            .ok_or_else(|| io::Error::other("Missing notification reply identity"))?;
        let attempt = SavedReplyAttempt {
            request_id: request_id.clone(),
            snapshot_id: capture.snapshot_id,
        };
        let recorded = attempt.clone();
        let key = request_id.clone();
        if !edit_replies(move |replies| {
            let Some(saved) = replies
                .iter_mut()
                .find(|entry| entry.target.reply_id.as_deref() == Some(&key))
            else {
                return Ok(false);
            };
            if saved.retry.is_some() || saved.removal_requested {
                return Ok(false);
            }
            saved.attempt_target = Some(recorded);
            Ok(true)
        })
        .await?
        {
            return Err(io::Error::other("Notification reply is no longer active").into());
        }
        let request = OwnerIndependentInputPiece {
            piece: Some(OwnerInputPiece {
                agent_id: target.agent_id.clone(),
                conversation_id: Some(target.conversation_id.clone()),
                request_id: request_id.clone(),
                target: Some(InputTarget {
                    target: Some(
                        attempt
                            .snapshot_id
                            .map_or(Target::NotStarted(()), Target::SnapshotId),
                    ),
                }),
                total_bytes: u32::try_from(record.text.len())?,
                offset: 0,
                content: record.text.as_bytes().to_vec(),
            }),
            ..Default::default()
        };
        let response = match self {
            Self::Local(api) => api.submit_independent_input(Request::new(request)).await?,
            Self::Connected(state) => {
                state
                    .0
                    .submit_independent_input(native_request(&state.1, request)?)
                    .await?
            }
        };
        if !matches!(response.into_inner().outcome, Some(Outcome::Accepted(acceptance))
            if acceptance.request_id == request_id && acceptance.conversation_id == target.conversation_id)
        {
            return Err(io::Error::other("Notification reply acceptance is uncertain").into());
        }
        Ok(())
    }

    async fn wait(
        &mut self,
        registration: NotificationRegistration,
    ) -> Result<LocalNotification, Status> {
        let result = match self {
            Self::Local(api) => {
                api.wait_for_local_notification(Request::new(registration))
                    .await?
            }
            Self::Connected(state) => {
                state
                    .0
                    .wait_for_local_notification(native_request(&state.1, registration)?)
                    .await?
            }
        };
        Ok(result.into_inner())
    }
}

fn native_request<T>(
    credential: &super::registry::Credential,
    body: T,
) -> Result<Request<T>, Status> {
    let mut request = authorized(credential, body)
        .map_err(|_| Status::unauthenticated("Notification account authorization failed"))?;
    request.set_timeout(Duration::from_secs(13));
    Ok(request)
}

async fn poll(
    app: &AppHandle,
    scope: NotificationScope,
    sender: &mpsc::Sender<(NotificationScope, LocalNotification)>,
) -> NativeResult<()> {
    let mut registration: Option<NotificationRegistration> = None;
    let mut wait = Duration::from_secs(1);
    loop {
        let establish = async {
            let mut source = SourceClient::open(app, &scope).await?;
            let active = match &registration {
                Some(current) => current.clone(),
                None => {
                    let installation = BearerSecret::generate()?.expose().to_owned();
                    source.bind(installation).await?
                }
            };
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((source, active))
        };
        if let Ok(Ok((mut source, active))) =
            tokio::time::timeout(Duration::from_secs(15), establish).await
        {
            registration = Some(active.clone());
            while let Ok(result) =
                tokio::time::timeout(Duration::from_secs(14), source.wait(active.clone())).await
            {
                let item = match result {
                    Ok(item) => item,
                    Err(status) => {
                        // Waiting renews the lease. Only an unavailable registration requires a new one.
                        if status.code() == Code::NotFound {
                            registration = None;
                        }
                        break;
                    }
                };
                wait = Duration::from_secs(1);
                if item.reference.is_some() && sender.send((scope.clone(), item)).await.is_err() {
                    return Ok(());
                }
            }
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(30));
    }
}

fn opening(authority: NotificationScope, reference: NotificationReference) -> Option<Opening> {
    let account = match authority {
        NotificationScope::Connected { scope } => Some(scope.account),
        NotificationScope::Local => None,
    };
    let (receipt_id, permission_id) = match reference.source? {
        Source::ReceiptId(id) => (Some(id), None),
        Source::PermissionOccurrenceId(id) => (None, Some(id)),
    };
    Some(Opening {
        account,
        agent_id: reference.agent_id,
        team_id: reference.team_id,
        conversation_id: reference.conversation_id,
        receipt_order: reference.receipt_order.map(|order| order.to_string()),
        receipt_id,
        permission_id,
        reply_id: None,
    })
}

async fn show(app: &AppHandle, action: Action, presented: &VecDeque<PresentedAlert>) {
    let Some(identifier) = action.identifier else {
        return;
    };
    let Some(PresentedAlert {
        scope, mut target, ..
    }) = presented
        .iter()
        .find(|entry| entry.identifier == identifier)
        .cloned()
    else {
        return;
    };
    if action.kind == "reply" {
        let Some(order) = target
            .receipt_order
            .as_deref()
            .and_then(|order| order.parse::<i64>().ok())
            .filter(|order| *order > 0)
        else {
            return;
        };
        let Some(receipt) = target.receipt_id.clone() else {
            return;
        };
        let Some(reply) = action
            .reply
            .filter(|text| !text.trim().is_empty() && text.len() <= 16_384 && !text.contains('\0'))
        else {
            return;
        };
        let Ok(reply_id) = BearerSecret::generate() else {
            return;
        };
        let reply_id = reply_id.expose().to_owned();
        target.reply_id = Some(reply_id.clone());
        let record = SavedReply {
            target,
            text: reply,
            attempted: true,
            attempt_target: None,
            retry: None,
            removal_requested: false,
        };
        let stored = record.clone();
        if edit_replies(move |replies| {
            replies.push(stored);
            Ok(())
        })
        .await
        .is_err()
        {
            return;
        }
        let app = app.clone();
        std::mem::drop(tokio::spawn(async move {
            let delivery = async {
                let mut client = SourceClient::open(&app, &scope).await?;
                client.reply(&record, order, &receipt).await
            };
            if let Ok(Ok(())) = tokio::time::timeout(Duration::from_secs(10), delivery).await {
                let _ = edit_replies(move |records| {
                    records.retain(|value| value.target.reply_id.as_deref() != Some(&reply_id));
                    Ok(())
                })
                .await;
            } else {
                let _ = app.emit("native-notification-reply-saved", record.target);
            }
        }));
        return;
    } else if action.kind != "open" {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
        let _ = window.emit("native-notification", target);
    }
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedReplyAttempt {
    request_id: String,
    snapshot_id: Option<String>,
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedReply {
    target: Opening,
    text: String,
    attempted: bool,
    #[serde(default)]
    attempt_target: Option<SavedReplyAttempt>,
    #[serde(default)]
    retry: Option<SavedReplyAttempt>,
    #[serde(default)]
    removal_requested: bool,
}

const REPLIES_SERVICE: &str = "com.chapchoo.desktop.notification-reply";
static REPLIES_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

async fn edit_replies<T: Send + 'static>(
    update: impl FnOnce(&mut Vec<SavedReply>) -> NativeResult<T> + Send + 'static,
) -> NativeResult<T> {
    use security_framework::passwords::{get_generic_password, set_generic_password};
    use security_framework_sys::base::errSecItemNotFound;
    use zeroize::Zeroizing;
    tokio::task::spawn_blocking(move || {
        let _lock = REPLIES_LOCK
            .lock()
            .map_err(|_| io::Error::other("Saved replies unavailable"))?;
        let mut records: Vec<SavedReply> = match get_generic_password(REPLIES_SERVICE, "pending") {
            Ok(bytes) => serde_json::from_slice(&Zeroizing::new(bytes))?,
            Err(error) if error.code() == errSecItemNotFound => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        let before = records.clone();
        let result = update(&mut records)?;
        if before != records {
            set_generic_password(
                REPLIES_SERVICE,
                "pending",
                &Zeroizing::new(serde_json::to_vec(&records)?),
            )?;
        }
        Ok(result)
    })
    .await?
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReplyScope {
    account: Option<AccountKey>,
    host: Option<Scope>,
    agent_id: String,
    conversation_id: String,
}

impl ReplyScope {
    fn matches(&self, record: &SavedReply) -> bool {
        record.target.account == self.account
            && record.target.agent_id == self.agent_id
            && record.target.conversation_id == self.conversation_id
    }
    async fn authorize(&self, app: &AppHandle) -> Result<(), &'static str> {
        let authorized = async {
            let mut client = match (&self.account, &self.host) {
                (None, None) => SourceClient::open(app, &NotificationScope::Local).await?,
                (Some(account), Some(host))
                    if account == &host.account && host.agent(&self.agent_id) =>
                {
                    let (channel, credential) = host.connect(&app.state::<ClientState>()).await?;
                    SourceClient::Connected(Box::new((
                        ConversationsClient::new(channel),
                        credential,
                    )))
                }
                _ => return Err(io::Error::other("Saved reply scope is unavailable").into()),
            };
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(
                client.current(self.agent_id.clone()).await?.conversation,
            )
        };
        let current = tokio::time::timeout(Duration::from_secs(5), authorized).await;
        if matches!(current, Ok(Ok(Some(value))) if value.conversation_id == self.conversation_id) {
            Ok(())
        } else {
            Err("saved_replies_unavailable")
        }
    }
}

#[tauri::command]
pub(crate) async fn desktop_notification_replies(
    app: AppHandle,
    scope: ReplyScope,
) -> Result<Vec<SavedReply>, &'static str> {
    let target = scope.clone();
    let records: Vec<_> = edit_replies(move |records| {
        Ok(records
            .iter()
            .filter(|value| target.matches(value))
            .cloned()
            .collect())
    })
    .await
    .map_err(|_| "saved_replies_unavailable")?;
    if !records.is_empty() {
        scope.authorize(&app).await?;
    }
    Ok(records)
}

#[tauri::command]
pub(crate) async fn desktop_notification_reply_claim(
    app: AppHandle,
    scope: ReplyScope,
    id: String,
    snapshot_id: Option<String>,
) -> Result<Option<SavedReply>, &'static str> {
    scope.authorize(&app).await?;
    edit_replies(move |records| {
        let entry = records
            .iter_mut()
            .find(|value| scope.matches(value) && value.target.reply_id.as_deref() == Some(&id));
        let Some(entry) = entry.filter(|entry| !entry.removal_requested) else {
            return Ok(None);
        };
        entry.retry = Some(SavedReplyAttempt {
            request_id: BearerSecret::generate()?.expose().to_owned(),
            snapshot_id,
        });
        Ok(Some(entry.clone()))
    })
    .await
    .map_err(|_| "saved_replies_unavailable")
}

#[tauri::command]
pub(crate) async fn desktop_notification_reply_remove(
    app: AppHandle,
    scope: ReplyScope,
    id: String,
) -> Result<(), &'static str> {
    scope.authorize(&app).await?;
    edit_replies(move |records| {
        records
            .retain(|value| !scope.matches(value) || value.target.reply_id.as_deref() != Some(&id));
        Ok(())
    })
    .await
    .map_err(|_| "saved_replies_unavailable")
}

#[tauri::command]
pub(crate) async fn desktop_notification_reply_mark_removal(
    scope: ReplyScope,
    id: String,
) -> Result<(), &'static str> {
    edit_replies(move |records| {
        if let Some(reply) = records
            .iter_mut()
            .find(|reply| scope.matches(reply) && reply.target.reply_id.as_deref() == Some(&id))
        {
            reply.removal_requested = true;
        }
        Ok(())
    })
    .await
    .map_err(|_| "saved_replies_unavailable")
}

pub(super) async fn retire_account(installation: String, account: Option<String>) {
    let result = edit_replies(move |records| {
        records.retain(|reply| {
            !reply.target.account.as_ref().is_some_and(|bound| {
                bound.installation_address == installation
                    && account.as_ref().is_none_or(|id| id == &bound.account_id)
            })
        });
        Ok(())
    })
    .await;
    if result.is_err() {
        tracing::warn!("Could not retire saved notification replies");
    }
}
