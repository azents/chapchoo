pub(crate) mod chat;
mod commands;
pub(crate) mod execution;
mod installation;
mod invoke;
mod notifications;
mod recovery;
mod remote;
mod voice;

use chapchoo_persistence::{LocalOwner, Store, StoreError};
use chapchoo_service::{AcceptanceTime, ServiceError};
use serde::Serialize;
use std::{path::PathBuf, sync::Arc};
use tauri::{Manager, RunEvent, WindowEvent};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use self::{execution::Host, installation::Installation};

type DesktopResult<T> = Result<T, DesktopError>;
const MAIN_WINDOW: &str = "main";

#[derive(Clone, Copy, Debug, Serialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DesktopError {
    #[error("Please allow Chapchoo to use its installation key in Keychain, then try again.")]
    Keychain,
    #[error("Chapchoo is open in another process.")]
    AlreadyOpen,
    #[error("Chapchoo could not open its local storage.")]
    Storage,
    #[error("The Agent workspace could not be prepared. Retry the same save.")]
    Workspace,
    #[error("Codex could not start. Check the selected runtime in Settings.")]
    Runtime,
    #[error("Install Codex, then retry or select Chapchoo-managed Codex.")]
    LocalCodexMissing,
    #[error("Update local Codex to a supported version, or select Chapchoo-managed Codex.")]
    LocalCodexIncompatible,
    #[error("The attachment exceeds the per-file limit.")]
    AttachmentFileBytes,
    #[error("The attachments exceed the per-message byte limit.")]
    AttachmentMessageBytes,
    #[error("The message exceeds the attachment count limit.")]
    AttachmentCount,
    #[error("The supplied fields are invalid.")]
    InvalidInput,
    #[error("This item is no longer available.")]
    NotFound,
    #[error("The requested operation conflicts with a saved value.")]
    Conflict,
    #[error("The message could not be accepted. Try sending it again.")]
    InputNotAdmitted,
    #[error("The requested operation is temporarily unavailable.")]
    Unavailable,
}

impl From<chapchoo_domain::AttachmentLimitExceeded> for DesktopError {
    fn from(limit: chapchoo_domain::AttachmentLimitExceeded) -> Self {
        use chapchoo_domain::AttachmentLimitExceeded as Limit;
        match limit {
            Limit::FileBytes => Self::AttachmentFileBytes,
            Limit::MessageBytes => Self::AttachmentMessageBytes,
            Limit::Count => Self::AttachmentCount,
        }
    }
}

impl From<StoreError> for DesktopError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::NotFound => Self::NotFound,
            StoreError::InvalidInput => Self::InvalidInput,
            StoreError::AttachmentLimit(limit) => limit.into(),
            StoreError::Conflict | StoreError::HandleConflict => Self::Conflict,
            _ => Self::Unavailable,
        }
    }
}

impl From<ServiceError> for DesktopError {
    fn from(error: ServiceError) -> Self {
        match error.reason() {
            chapchoo_service::DomainReason::NotFound => Self::NotFound,
            chapchoo_service::DomainReason::InvalidInput => Self::InvalidInput,
            chapchoo_service::DomainReason::AttachmentLimit(limit) => limit.into(),
            chapchoo_service::DomainReason::Conflict
            | chapchoo_service::DomainReason::InvalidTransition => Self::Conflict,
            _ => Self::Unavailable,
        }
    }
}

fn now() -> DesktopResult<i64> {
    Ok(AcceptanceTime::System.now()?)
}

pub(crate) struct DesktopState {
    path: PathBuf,
    installation: tokio::sync::OnceCell<Installation>,
    runtime: Arc<Mutex<recovery::Runtime>>,
    changed: Arc<tokio::sync::Notify>,
    closing: CancellationToken,
}

impl DesktopState {
    pub(crate) fn notification_shutdown(&self) -> CancellationToken {
        self.closing.clone()
    }
}

pub(crate) async fn mac_native_owner(
    app: &tauri::AppHandle,
    storage: chapchoo_harness::NativeStorage,
) -> DesktopResult<chapchoo_harness::NativeOwner> {
    app.state::<DesktopState>()
        .host()
        .await?
        .native_mac_owner(storage)
}

pub(super) fn run() -> tauri::Result<()> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init();
    // A stale registration from a development build can still invoke its retired entry point.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == "--standalone-worker")
    {
        return Ok(());
    }
    use tauri::webview::{PermissionKind, PermissionResponse};
    let app = tauri::Builder::default()
        .on_permission_request(|webview, kind| match kind {
            PermissionKind::Microphone if webview.label() == MAIN_WINDOW => {
                PermissionResponse::Default
            }
            PermissionKind::Microphone | PermissionKind::Camera => PermissionResponse::Deny,
            _ => PermissionResponse::Default,
        })
        .setup(|app| {
            let path = app.path().app_local_data_dir()?;
            app.manage(crate::client::connections::ClientState::new(
                path.join("client"),
                app.path().app_cache_dir()?.join("client"),
            ));
            app.manage(crate::client::files::Transfers::default());
            app.manage(crate::client::mac_host::MacHost::default());
            app.manage(crate::client::notifications::NativeNotifications::default());
            app.manage(crate::workspaces::Controls::default());
            app.manage(DesktopState {
                path,
                installation: tokio::sync::OnceCell::new(),
                runtime: Arc::default(),
                changed: Arc::default(),
                closing: CancellationToken::new(),
            });
            app.manage(remote::Remote::default());
            let supervisor = app.handle().clone();
            let _supervisor = tauri::async_runtime::spawn(async move {
                let state = supervisor.state::<DesktopState>();
                state
                    .supervise(|host| state.observe_local_changes(supervisor.clone(), host))
                    .await;
            });
            remote::restore(app.handle().clone());
            crate::client::mac_host::MacHost::start(app.handle().clone());
            crate::client::notifications::NativeNotifications::start(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == MAIN_WINDOW
                && let WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                if let Err(error) = window.hide() {
                    tracing::warn!(%error, "Could not close the Chapchoo window");
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            crate::workspaces::workspace_list,
            crate::workspaces::workspace_preview,
            crate::workspaces::workspace_reveal,
            crate::workspaces::workspace_review,
            crate::workspaces::workspace_confirm,
            crate::workspaces::workspace_recover,
            crate::workspaces::workspace_locate,
            crate::toolbar::desktop_toolbar,
            remote::desktop_remote,
            crate::client::connections::desktop_validate_connection,
            crate::client::connections::desktop_client_cancel_validation,
            crate::client::connections::desktop_client_login,
            crate::client::connections::desktop_client_connections,
            crate::client::connections::desktop_client_rename_server,
            crate::client::connections::desktop_client_disconnect,
            crate::client::connections::desktop_client_workspaces,
            crate::client::connections::desktop_client_select_workspace,
            crate::client::mac_host::desktop_mac_host_available,
            crate::client::mac_host::desktop_create_mac_agent,
            crate::client::changes::desktop_client_watch,
            crate::client::changes::desktop_client_unwatch,
            crate::client::operations::desktop_client_call,
            crate::client::message_cache::desktop_chat_outbox_key,
            crate::client::operations::desktop_client_unread_total,
            crate::client::notifications::desktop_notification_scopes,
            crate::client::notifications::desktop_remove_native_alerts,
            crate::client::notifications::desktop_notification_replies,
            crate::client::notifications::desktop_notification_reply_claim,
            crate::client::notifications::desktop_notification_reply_remove,
            crate::client::notifications::desktop_notification_reply_mark_removal,
            crate::client::github::desktop_github_call,
            invoke::desktop_local_github_call,
            crate::client::tasks::desktop_task_call,
            invoke::desktop_local_task_call,
            crate::client::operations::desktop_client_message_page,
            crate::client::files::desktop_client_begin_upload,
            crate::client::files::desktop_client_upload_piece,
            crate::client::files::desktop_client_finish_upload,
            crate::client::files::desktop_client_cancel_upload,
            crate::client::files::desktop_client_original,
            invoke::desktop_start,
            invoke::desktop_agents,
            invoke::desktop_connections,
            invoke::desktop_register_key,
            invoke::desktop_start_device,
            invoke::desktop_poll_device,
            invoke::desktop_cancel_device,
            invoke::desktop_open_device,
            invoke::desktop_profiles,
            invoke::desktop_create_agent,
            invoke::desktop_update_agent_profile,
            invoke::desktop_get_system_prompt,
            invoke::desktop_save_system_prompt,
            invoke::desktop_check_agent_handle,
            invoke::desktop_codex_source,
            invoke::chat_prepare,
            invoke::chat_current,
            voice::desktop_local_voice,
            notifications::desktop_local_notification_state,
            notifications::desktop_notification_badge,
            invoke::chat_messages,
            invoke::chat_records,
            invoke::chat_latest_plan,
            invoke::chat_fields,
            invoke::chat_read_field,
            invoke::chat_live_requests,
            invoke::chat_historical_answer,
            invoke::chat_answer,
            invoke::chat_answer_result,
            invoke::chat_read_answer,
            invoke::chat_stop,
            invoke::chat_stop_result,
            invoke::chat_inputs,
            invoke::chat_read_input,
            invoke::chat_delete_input,
            invoke::chat_send,
            invoke::chat_retry_input,
            invoke::chat_input_acceptance,
            invoke::chat_input_status,
            invoke::chat_read_attempt,
            invoke::chat_close_attempt,
            invoke::chat_resume_input,
            invoke::chat_model,
            invoke::chat_save_model,
            invoke::chat_model_result,
            invoke::chat_system_prompt,
            invoke::chat_open_external,
            invoke::chat_begin_upload,
            invoke::chat_upload_piece,
            invoke::chat_finish_upload,
            invoke::chat_cancel_upload,
            invoke::chat_preview_file,
            invoke::chat_probe_original,
            invoke::chat_open_original,
            invoke::chat_save_original,
        ])
        .build(tauri::generate_context!())?;
    app.run(|app, event| {
        let state = app.state::<DesktopState>();
        match event {
            RunEvent::ExitRequested {
                api, code: None, ..
            } => {
                api.prevent_exit();
                if state.closing.is_cancelled() {
                    return;
                }
                app.state::<crate::client::mac_host::MacHost>().close();
                state.closing.cancel();
                let app = app.clone();
                let _shutdown = tauri::async_runtime::spawn(async move {
                    let mac = app.state::<crate::client::mac_host::MacHost>();
                    let local = async {
                        remote::shutdown(&app).await;
                        let host = app
                            .state::<DesktopState>()
                            .runtime
                            .lock()
                            .await
                            .current
                            .take();
                        if let Some(host) = host {
                            host.shutdown().await;
                        }
                    };
                    tokio::join!(mac.shutdown(), local);
                    app.exit(0);
                });
            }
            RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } if !state.closing.is_cancelled() => {
                if let Some(window) = app.get_webview_window(MAIN_WINDOW)
                    && let Err(error) = window.show().and_then(|()| window.set_focus())
                {
                    tracing::warn!(%error, "Could not reopen the Chapchoo window");
                }
            }
            _ => (),
        }
    });
    Ok(())
}

async fn prepare_workspace(
    root: PathBuf,
    store: &Store,
    owner: &LocalOwner,
    intent: &chapchoo_persistence::LocalWorkspaceIntent,
) -> DesktopResult<()> {
    let agent = intent.agent_id();
    let profile = crate::workspaces::Profile::new(&intent.name, &intent.handle);
    let outcome = tokio::task::spawn_blocking(move || {
        crate::workspaces::resolve(&root, &agent, Some(profile), None)
    })
    .await;
    let ready = matches!(outcome, Ok(Ok(_)));
    let preparation = if ready {
        chapchoo_persistence::WorkspacePreparation::Ready
    } else {
        chapchoo_persistence::WorkspacePreparation::Failed
    };
    store
        .finish_local_workspace(owner, intent, preparation)
        .await?;
    if !ready {
        return Err(DesktopError::Workspace);
    }
    Ok(())
}
