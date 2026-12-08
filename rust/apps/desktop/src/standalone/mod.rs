mod background;
mod bridge;
mod commands;
mod execution;
mod installation;
mod retirement;

use chapchoo_persistence::{LocalOwner, Store, StoreError};
use chapchoo_service::{AcceptanceTime, ServiceError};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::Manager;

use self::background::DesktopState;
use self::bridge::commands_to_worker;
use self::execution::Host;

type DesktopResult<T> = Result<T, DesktopError>;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, thiserror::Error)]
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
    #[error("Enable Chapchoo in System Settings under Login Items & Extensions and try again.")]
    BackgroundApproval,
    #[error("Chapchoo could not connect to its background runtime.")]
    BackgroundUnavailable,
    #[error("Codex did not accept Stop for this work.")]
    StopRejected,
    #[error("Chapchoo could not confirm that Codex received Stop.")]
    StopUncertain,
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

pub(super) fn run() -> tauri::Result<()> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init();
    if background::is_worker() {
        return background::run_worker();
    }
    tauri::Builder::default()
        .setup(|app| {
            app.manage(DesktopState::new()?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands_to_worker::desktop_start,
            commands_to_worker::desktop_agents,
            commands_to_worker::desktop_connections,
            commands_to_worker::desktop_register_key,
            commands_to_worker::desktop_start_device,
            commands_to_worker::desktop_poll_device,
            commands_to_worker::desktop_cancel_device,
            commands_to_worker::desktop_open_device,
            commands_to_worker::desktop_profiles,
            commands_to_worker::desktop_create_agent,
            commands_to_worker::desktop_codex_source,
            commands_to_worker::desktop_conversation,
            commands_to_worker::desktop_read_message,
            commands_to_worker::desktop_send,
            commands_to_worker::desktop_retry,
            commands_to_worker::desktop_resume,
            commands_to_worker::desktop_stop,
            commands_to_worker::desktop_answer,
        ])
        .run(tauri::generate_context!())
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
