//! Physical ownership of a separate Codex App Server for compatible work sessions.

use super::*;
use chapchoo_domain::{ConversationModelTuning, ConversationPermissionMode};
use std::{
    fs::OpenOptions,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::PathBuf,
};

const START_TIMEOUT: Duration = Duration::from_secs(30);

pub struct NativeWorkerPreparation {
    owner: NativeAuthenticationBinding,
    storage: NativeStorage,
    executable: PathBuf,
    search_path: std::ffi::OsString,
    #[cfg(target_os = "macos")]
    mac: bool,
}

pub struct NativeWorkerGroup {
    connection: app_server::InitializedConnection,
    process: WorkerProcess,
    owner: NativeAuthenticationBinding,
    storage: NativeStorage,
}

pub struct NativeWorkerSession {
    thread: app_server::LiveThread,
    capture: crate::CaptureLog,
    observations: Arc<Observations>,
    process_closed: CancellationToken,
}

macro_rules! redacted {
    ($name:ident) => {
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "([REDACTED])"))
            }
        }
    };
}
redacted!(NativeWorkerPreparation);
redacted!(NativeWorkerGroup);
redacted!(NativeWorkerSession);

struct WorkerProcess {
    child: Child,
    driver: JoinHandle<Result<(), Error>>,
    end: CancellationToken,
    storage: NativeStorage,
    _lease: fs::File,
    #[cfg(target_os = "macos")]
    mac: Option<macos_scope::MacScope>,
}

impl NativeWorkerPreparation {
    pub(super) fn for_live(
        live: &Live,
        storage: &NativeStorage,
        scope: &PhysicalRuntime,
    ) -> Result<Self, Error> {
        #[cfg(not(target_os = "macos"))]
        let _ = scope;
        if !matches!(live.session, Some(Session::AppServer(_))) {
            return Err(Error::UnsupportedRuntime);
        }
        Ok(Self {
            owner: live._authentication.clone(),
            storage: storage.clone(),
            executable: live._installation.executable().to_owned(),
            search_path: live._installation.search_path()?,
            #[cfg(target_os = "macos")]
            mac: matches!(scope, PhysicalRuntime::Mac(_)),
        })
    }

    /// Start a worker process using material acquired for the verified Agent application.
    pub async fn start(
        self,
        authorization: crate::NativeAuthentication,
    ) -> Result<NativeWorkerGroup, Error> {
        if !authentication::same_application(&self.owner, &authorization.binding) {
            return Err(Error::Authentication);
        }
        let storage = self
            .storage
            .work_session_runtime(&self.owner.authentication_id)?;
        let lease = worker_lease(&storage)?;
        let mut command = storage.command(&self.executable)?;
        #[cfg(target_os = "macos")]
        let mut mac = self.mac.then(macos_scope::MacScope::new);
        #[cfg(target_os = "macos")]
        if mac.is_some() {
            command = macos_scope::command(&storage, &self.executable)?;
        }
        command
            .args(["-c", "cli_auth_credentials_store=\"file\"", "app-server"])
            .current_dir(self.storage.workspace())
            .env("PATH", &self.search_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        self.storage.attachment_workspace()?;
        if authorization.credentials.initial_api_key().is_some() {
            storage.clear_credentials()?;
        } else {
            storage.publish_credentials(&authorization.credentials)?;
        }
        let child = command.spawn().map_err(|_| Error::CodexSpawnFailed);
        let mut child = match child {
            Ok(child) => child,
            Err(error) => return Err(with_cleanup(error, storage.clear_credentials())),
        };
        #[cfg(target_os = "macos")]
        if let Some(scope) = &mut mac {
            let tracked = scope
                .track(
                    child.id().ok_or(Error::Process)?,
                    &self.storage,
                    tokio::time::Instant::now() + START_TIMEOUT,
                )
                .await;
            if let Err(error) = tracked {
                let result = scope.retire().await;
                if result.is_ok() {
                    let _ = child.wait().await;
                }
                return Err(with_cleanup(
                    error,
                    result.and_then(|()| storage.clear_credentials()),
                ));
            }
        }

        let stdout = child.stdout.take().ok_or(Error::Process)?;
        let stdin = child.stdin.take().ok_or(Error::Process)?;
        let end = CancellationToken::new();
        #[cfg(target_os = "macos")]
        let native_permissions = self.mac;
        #[cfg(not(target_os = "macos"))]
        let native_permissions = false;
        let (ready, driver) = app_server::InitializedConnection::connect_worker(
            stdout,
            stdin,
            end.clone(),
            authorization.credentials.initial_api_key(),
            native_permissions,
        );
        let stopped = end.clone();
        let driver = tokio::spawn(async move {
            let _lifetime = stopped.drop_guard();
            driver.await
        });
        let process = WorkerProcess {
            child,
            driver,
            end,
            storage,
            _lease: lease,
            #[cfg(target_os = "macos")]
            mac,
        };
        let initialized = tokio::time::timeout(START_TIMEOUT, ready)
            .await
            .map_err(|_| Error::Protocol)
            .and_then(|result| result);
        match initialized {
            Ok(connection) => Ok(NativeWorkerGroup {
                connection,
                process,
                owner: authorization.binding,
                storage: self.storage,
            }),
            Err(error) => Err(with_cleanup(error, process.finish().await)),
        }
    }
}

impl NativeWorkerGroup {
    pub fn compatible_with(&self, owner: &NativeAuthenticationBinding) -> bool {
        !self.process.end.is_cancelled() && authentication::same_application(&self.owner, owner)
    }

    pub async fn open(
        &self,
        owner: &NativeAuthenticationBinding,
        session_id: &str,
        directory: Option<&str>,
        retained: Option<NativeConversationId>,
        tools: &[&crate::NativeMcpDeclaration],
    ) -> Result<NativeWorkerSession, Error> {
        if !self.compatible_with(owner) {
            return Err(Error::NotAdmitted);
        }
        self.storage.attachment_workspace()?;
        let workspace = self.storage.workspace();
        let cwd = directory.map_or_else(|| workspace.clone(), |value| workspace.join(value));
        let cwd = cwd.canonicalize().map_err(|_| Error::Storage)?;
        if !cwd.starts_with(&workspace) || !cwd.is_dir() {
            return Err(Error::Storage);
        }
        let (capture, context) = if let Some(session) = retained {
            let capture = crate::CaptureLog::open_work_session(&self.storage, session_id)?;
            if capture.native_session()?.as_ref() != Some(&session) {
                return Err(Error::CaptureConflict);
            }
            (
                capture,
                NativeContext::Resume {
                    session,
                    replay: CaptureReplay::AlreadyCaptured,
                },
            )
        } else {
            (
                crate::CaptureLog::create_work_session(&self.storage, session_id)?,
                NativeContext::New,
            )
        };
        let observations = Arc::new(Observations::default());
        let thread = tokio::time::timeout(
            START_TIMEOUT,
            self.connection.open_work_session(
                &cwd,
                &context,
                tools,
                capture.clone(),
                observations.clone(),
            ),
        )
        .await
        .map_err(|_| Error::DeliveryUncertain)??;
        observations.enable_normal_endings()?;
        Ok(NativeWorkerSession {
            thread,
            capture,
            observations,
            process_closed: self.process.end.clone(),
        })
    }

    pub fn is_closed(&self) -> bool {
        self.process.end.is_cancelled()
    }

    pub async fn finish(self) -> Result<(), Error> {
        self.process.finish().await
    }

    /// Report the kernel-confirmed exit even if credential cleanup fails afterward.
    pub async fn finish_observing_exit(self, exited: impl FnOnce()) -> Result<(), Error> {
        self.process.finish_observing_exit(exited).await
    }
}

impl NativeWorkerSession {
    pub fn is_closed(&self) -> bool {
        self.process_closed.is_cancelled()
    }

    pub fn target(&self) -> Result<NativeTextTarget, Error> {
        self.observations
            .current()?
            .target
            .ok_or(Error::NotAdmitted)
    }

    pub fn capture(&self) -> crate::CaptureLog {
        self.capture.clone()
    }

    pub fn observation(&self) -> Result<NativeObservation, Error> {
        self.observations.current()
    }

    pub fn normal_ending(&self) -> Result<Option<NativeNormalEnding>, Error> {
        self.observations.normal_ending()
    }

    pub async fn send(&self, text: &ConversationText) -> Result<String, Error> {
        let tuning = ConversationModelTuning {
            permission_mode: Some(ConversationPermissionMode::AskForApproval),
            ..Default::default()
        };
        let receipt = self
            .thread
            .enqueue_typed_prompt(text, None, &tuning, None, None)?
            .await?;
        Ok(receipt.turn)
    }

    pub async fn apply_instruction(
        &self,
        turn: Option<&str>,
        marker: &str,
        text: &ConversationText,
    ) -> Result<String, Error> {
        self.thread
            .apply_work_instruction(turn, marker, text)?
            .await
    }

    pub fn pending(&self) -> Result<Vec<InteractiveRequest>, Error> {
        self.thread.pending()
    }

    pub fn permission_remaining_ms(
        &self,
        responder: &str,
        position: &chapchoo_domain::SourcePosition,
    ) -> Result<Option<i64>, Error> {
        self.thread.permission_remaining_ms(responder, position)
    }

    pub fn answer(
        &self,
        answer: InteractiveResponse,
        occurrence: &chapchoo_domain::SourcePosition,
    ) -> Result<(), Error> {
        self.thread.respond(answer, Some(occurrence))
    }

    pub async fn stop(&self, expected: &NativeWorkTarget) -> Result<(), Error> {
        if self.observation()?.work.as_ref() != Some(expected) {
            return Err(Error::NotAdmitted);
        }
        self.thread.interrupt_work_session(&expected.work_id).await
    }
}

impl WorkerProcess {
    async fn finish(self) -> Result<(), Error> {
        self.finish_observing_exit(|| {}).await
    }

    async fn finish_observing_exit(mut self, exited: impl FnOnce()) -> Result<(), Error> {
        self.end.cancel();
        #[cfg(target_os = "macos")]
        if let Some(scope) = &mut self.mac {
            scope.retire().await?;
        }
        if self
            .child
            .try_wait()
            .map_err(|_| Error::RetirementUnknown)?
            .is_none()
        {
            self.child
                .start_kill()
                .map_err(|_| Error::RetirementUnknown)?;
        }
        self.child
            .wait()
            .await
            .map_err(|_| Error::RetirementUnknown)?;
        exited();
        if tokio::time::timeout(Duration::from_secs(1), &mut self.driver)
            .await
            .is_err()
        {
            self.driver.abort();
            let _ = self.driver.await;
        }
        self.storage.clear_credentials()
    }
}

fn worker_lease(storage: &NativeStorage) -> Result<fs::File, Error> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(nix::libc::O_NOFOLLOW)
        .open(storage.root().join("worker.lock"))
        .map_err(|_| Error::Storage)?;
    let metadata = file.metadata().map_err(|_| Error::Storage)?;
    if !metadata.is_file()
        || metadata.nlink() != 1
        || metadata.mode() & 0o077 != 0
        || metadata.uid() != getuid().as_raw()
    {
        return Err(Error::Storage);
    }
    file.try_lock().map_err(|_| Error::NotAdmitted)?;
    Ok(file)
}

fn with_cleanup(primary: Error, cleanup: Result<(), Error>) -> Error {
    match cleanup {
        Ok(()) => primary,
        Err(secondary) => Error::CleanupFailed {
            primary: Box::new(primary),
            secondary: Box::new(secondary),
        },
    }
}

#[cfg(test)]
mod tests;
