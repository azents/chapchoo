mod commands;
mod execution;
mod installation;
mod retirement;

use chapchoo_persistence::{LocalOwner, Store, StoreError};
use chapchoo_service::{AcceptanceTime, ServiceError};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{Manager, RunEvent};
use tokio::sync::Mutex;

use self::execution::Host;

type DesktopResult<T> = Result<T, DesktopError>;

#[derive(Clone, Copy, Debug, Serialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
enum DesktopError {
    #[error("Please allow Chapchoo to use its installation key in Keychain, then try again.")]
    Keychain,
    #[error("Chapchoo is open in another process.")]
    AlreadyOpen,
    #[error("Chapchoo could not open its local storage.")]
    Storage,
    #[error("The Agent workspace could not be prepared. Retry the same save.")]
    Workspace,
    #[error("The previous Codex process could not be confirmed stopped.")]
    Retirement,
    #[error("Codex could not start. Check the selected runtime in Settings.")]
    Runtime,
    #[error("Install Codex, then retry or select Chapchoo-managed Codex.")]
    LocalCodexMissing,
    #[error("Update local Codex to a supported version, or select Chapchoo-managed Codex.")]
    LocalCodexIncompatible,
    #[error("The supplied fields are invalid.")]
    InvalidInput,
    #[error("This item is no longer available.")]
    NotFound,
    #[error("The requested operation conflicts with a saved value.")]
    Conflict,
    #[error("The requested operation is temporarily unavailable.")]
    Unavailable,
}

impl From<StoreError> for DesktopError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::NotFound => Self::NotFound,
            StoreError::InvalidInput => Self::InvalidInput,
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
            chapchoo_service::DomainReason::Conflict => Self::Conflict,
            _ => Self::Unavailable,
        }
    }
}

fn now() -> DesktopResult<i64> {
    Ok(AcceptanceTime::System.now()?)
}

struct DesktopState {
    path: PathBuf,
    host: Mutex<Option<Arc<Host>>>,
    closing: AtomicBool,
}

impl DesktopState {
    async fn host(&self) -> DesktopResult<Arc<Host>> {
        let mut host = self.host.lock().await;
        if self.closing.load(Ordering::Acquire) {
            return Err(DesktopError::Unavailable);
        }
        if let Some(host) = host.as_ref() {
            host.check()?;
            return Ok(host.clone());
        }
        let opened = Arc::new(Host::open(self.path.clone()).await?);
        *host = Some(opened.clone());
        Ok(opened)
    }
}

pub(super) fn run() -> tauri::Result<()> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init();
    let app = tauri::Builder::default()
        .setup(|app| {
            let path = app.path().app_local_data_dir()?;
            app.manage(DesktopState {
                path,
                host: Mutex::new(None),
                closing: AtomicBool::new(false),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::desktop_start,
            commands::desktop_agents,
            commands::desktop_connections,
            commands::desktop_register_key,
            commands::desktop_start_device,
            commands::desktop_poll_device,
            commands::desktop_cancel_device,
            commands::desktop_open_device,
            commands::desktop_profiles,
            commands::desktop_create_agent,
            commands::desktop_codex_source,
            commands::desktop_conversation,
            commands::desktop_read_message,
            commands::desktop_send,
            commands::desktop_input_status,
            commands::desktop_retry,
            commands::desktop_answer,
        ])
        .build(tauri::generate_context!())?;
    app.run(|app, event| {
        let RunEvent::ExitRequested {
            api, code: None, ..
        } = event
        else {
            return;
        };
        api.prevent_exit();
        let state = app.state::<DesktopState>();
        if state.closing.swap(true, Ordering::AcqRel) {
            return;
        }
        let app = app.clone();
        let _shutdown = tauri::async_runtime::spawn(async move {
            let state = app.state::<DesktopState>();
            let host = state.host.lock().await.take();
            if let Some(host) = host {
                host.shutdown().await;
            }
            app.exit(0);
        });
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
    let outcome = tokio::task::spawn_blocking(move || {
        chapchoo_harness::NativeStorage::open_local_agent(&root, &agent)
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
