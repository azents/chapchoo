use super::{
    DesktopError, DesktopResult, Host,
    bridge::Request,
    installation::{directory, installation_key, private_lock},
};
use chapchoo_crypto::{LocalIpcDirection, LocalIpcKey};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use smappservice_rs::{AppService, ServiceStatus, ServiceType};
use std::{
    fs,
    io::ErrorKind,
    os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    signal::unix::{SignalKind, signal},
    sync::{Mutex, OwnedSemaphorePermit, Semaphore},
    task::JoinSet,
    time::{Instant, sleep, timeout},
};
use zeroize::Zeroizing;

const IDENTIFIER: &str = "io.chapchoo.desktop";
const PLIST: &str = "io.chapchoo.desktop.runtime.plist";
const WORKER_ARGUMENT: &str = "--standalone-worker";
const SOCKET_DIRECTORY: &str = "io.chapchoo.runtime";
const SOCKET: &str = "runtime-v1.sock";
// Preserve the 16 MiB work payload under worst-case JSON escaping.
const MAX_FRAME: usize = (6 * 16 * 1024 * 1024) + (64 * 1024);
const MAX_RESPONSE: usize = 2 * 1024 * 1024;
const FRAME_BUDGET: usize = MAX_FRAME + (8 * 1024 * 1024);
const IO_TIMEOUT: Duration = Duration::from_secs(45);

pub(super) struct DesktopState {
    socket: PathBuf,
    activation: Mutex<()>,
    key: Mutex<Option<Arc<LocalIpcKey>>>,
}

impl DesktopState {
    pub(super) fn new() -> DesktopResult<Self> {
        Ok(Self {
            socket: socket_path()?,
            activation: Mutex::new(()),
            key: Mutex::new(None),
        })
    }

    async fn stream(&self) -> DesktopResult<UnixStream> {
        let socket = &self.socket;
        match UnixStream::connect(socket).await {
            Ok(stream) => return Ok(stream),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::NotFound | ErrorKind::ConnectionRefused
                ) => {}
            Err(_) => return Err(DesktopError::BackgroundUnavailable),
        }
        let _activation = self.activation.lock().await;
        if let Ok(stream) = UnixStream::connect(socket).await {
            return Ok(stream);
        }
        tokio::task::spawn_blocking(start_background_service)
            .await
            .map_err(|_| DesktopError::BackgroundUnavailable)??;

        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            if let Ok(stream) = UnixStream::connect(socket).await {
                return Ok(stream);
            }
            if Instant::now() >= deadline {
                return Err(DesktopError::BackgroundUnavailable);
            }
            sleep(Duration::from_millis(100)).await;
        }
    }

    async fn key(&self) -> DesktopResult<Arc<LocalIpcKey>> {
        let mut cached = self.key.lock().await;
        if let Some(key) = cached.as_ref() {
            return Ok(key.clone());
        }
        let key = Arc::new(
            tokio::task::spawn_blocking(|| {
                installation_key(true)?
                    .local_ipc_key()
                    .map_err(|_| DesktopError::Keychain)
            })
            .await
            .map_err(|_| DesktopError::Keychain)??,
        );
        *cached = Some(key.clone());
        Ok(key)
    }

    pub(super) async fn call(&self, request: Request) -> DesktopResult<Value> {
        let mut stream = self.stream().await?;
        ensure_peer(&stream)?;
        let challenge = read_json::<DesktopResult<[u8; 32]>>(&mut stream).await??;
        let key = self.key().await?;
        exchange(&mut stream, &key, &challenge, &request).await
    }
}

async fn exchange(
    stream: &mut UnixStream,
    key: &LocalIpcKey,
    challenge: &[u8; 32],
    request: &Request,
) -> DesktopResult<Value> {
    write_sealed(stream, key, challenge, LocalIpcDirection::Request, request).await?;
    read_sealed::<DesktopResult<Value>>(stream, key, challenge, LocalIpcDirection::Response, None)
        .await?
}

fn start_background_service() -> DesktopResult<()> {
    let binary = std::env::current_exe().map_err(|_| DesktopError::BackgroundUnavailable)?;
    let packaged = binary
        .parent()
        .and_then(Path::parent)
        .is_some_and(|contents| contents.join("Library/LaunchAgents").join(PLIST).is_file());
    if !packaged && cfg!(debug_assertions) {
        use std::os::unix::process::CommandExt;
        std::process::Command::new(binary)
            .arg(WORKER_ARGUMENT)
            .process_group(0)
            .spawn()
            .map_err(|_| DesktopError::BackgroundUnavailable)?;
        return Ok(());
    }
    if !packaged {
        return Err(DesktopError::BackgroundUnavailable);
    }
    let service = AppService::new(ServiceType::Agent { plist_name: PLIST });
    match service.status() {
        ServiceStatus::Enabled => Ok(()),
        ServiceStatus::RequiresApproval => Err(DesktopError::BackgroundApproval),
        ServiceStatus::NotRegistered | ServiceStatus::NotFound => {
            let registration = service.register();
            match service.status() {
                ServiceStatus::Enabled => Ok(()),
                ServiceStatus::RequiresApproval => Err(DesktopError::BackgroundApproval),
                status => registration.map_err(|error| {
                    tracing::warn!(%status, %error, "Could not register the Chapchoo LaunchAgent");
                    DesktopError::BackgroundUnavailable
                }),
            }
        }
    }
}

fn socket_path() -> DesktopResult<PathBuf> {
    // Darwin's Unix socket address has a fixed limit, independent of home-directory length.
    let output = std::process::Command::new("/usr/bin/getconf")
        .arg("DARWIN_USER_TEMP_DIR")
        .output()
        .map_err(|_| DesktopError::BackgroundUnavailable)?;
    let path = std::str::from_utf8(&output.stdout)
        .map(|value| Path::new(value.trim_end_matches('\n')))
        .map_err(|_| DesktopError::BackgroundUnavailable)?;
    if !output.status.success() || !path.is_absolute() {
        return Err(DesktopError::BackgroundUnavailable);
    }
    // WebKit creates an independent temporary directory named after the bundle ID.
    Ok(path.join(SOCKET_DIRECTORY).join(SOCKET))
}

pub(super) fn is_worker() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == WORKER_ARGUMENT)
}

pub(super) fn run_worker() -> tauri::Result<()> {
    let root = dirs::data_local_dir()
        .ok_or_else(|| std::io::Error::other("Cannot resolve the Standalone data directory"))?
        .join(IDENTIFIER);
    let runtime = tokio::runtime::Runtime::new()?;
    runtime
        .block_on(serve(root))
        .map_err(|error| std::io::Error::other(error.to_string()).into())
}

async fn serve(root: PathBuf) -> DesktopResult<()> {
    let root = directory(&root)?;
    let _owner = private_lock(&root.join("runtime-listener.lock"))?;
    let path = socket_path()?;
    directory(path.parent().ok_or(DesktopError::BackgroundUnavailable)?)?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_socket() && metadata.uid() == uid() => {
            fs::remove_file(&path).map_err(|_| DesktopError::BackgroundUnavailable)?;
        }
        Ok(_) => return Err(DesktopError::BackgroundUnavailable),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(_) => return Err(DesktopError::BackgroundUnavailable),
    }
    let listener = UnixListener::bind(&path).map_err(|_| DesktopError::BackgroundUnavailable)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
        .map_err(|_| DesktopError::BackgroundUnavailable)?;
    let mut terminate =
        signal(SignalKind::terminate()).map_err(|_| DesktopError::BackgroundUnavailable)?;
    let mut interrupt =
        signal(SignalKind::interrupt()).map_err(|_| DesktopError::BackgroundUnavailable)?;
    let host = Arc::new(Mutex::new(None));
    let limit = Arc::new(Semaphore::new(32));
    let frame_budget = Arc::new(Semaphore::new(FRAME_BUDGET));
    let admission = Arc::new(AtomicBool::new(true));
    let mut connections = JoinSet::new();
    let mut health = tokio::time::interval(Duration::from_secs(1));
    health.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let result = loop {
        tokio::select! {
            biased;
            _ = terminate.recv() => break Ok(()),
            _ = interrupt.recv() => break Ok(()),
            _ = health.tick() => {
                if host.try_lock().is_ok_and(|slot| {
                    slot.as_ref().is_some_and(|host: &Arc<Host>| host.check().is_err())
                }) {
                    break Err(DesktopError::BackgroundUnavailable);
                }
            }
            _ = connections.join_next(), if !connections.is_empty() => {}
            outcome = listener.accept() => {
                let (stream, _) = match outcome {
                    Ok(connection) => connection,
                    Err(_) => break Err(DesktopError::BackgroundUnavailable),
                };
                if let Ok(permit) = limit.clone().try_acquire_owned()
                    && ensure_peer(&stream).is_ok()
                {
                    let host = host.clone();
                    let root = root.clone();
                    let admission = admission.clone();
                    let frame_budget = frame_budget.clone();
                    connections.spawn(async move {
                        let _permit = permit;
                        let _result = process(stream, &host, root, &admission, &frame_budget).await;
                    });
                }
            }
        }
    };
    admission.store(false, Ordering::Release);
    drop(listener);
    let _drained = timeout(Duration::from_secs(5), async {
        while connections.join_next().await.is_some() {}
    })
    .await;
    connections.shutdown().await;
    if let Some(host) = host.lock().await.take() {
        host.shutdown().await;
    }
    result
}

async fn process(
    mut stream: UnixStream,
    host: &Mutex<Option<Arc<Host>>>,
    root: PathBuf,
    admission: &AtomicBool,
    frame_budget: &Arc<Semaphore>,
) -> DesktopResult<()> {
    let domain = {
        let mut guard = host.lock().await;
        if let Some(open) = guard.as_ref() {
            Ok(open.clone())
        } else {
            Host::open(root).await.map(|open| {
                let open = Arc::new(open);
                *guard = Some(open.clone());
                open
            })
        }
    };
    match domain {
        Ok(host) => serve_request(&mut stream, &host, admission, frame_budget).await,
        Err(error) => write_json(&mut stream, &Err::<[u8; 32], _>(error)).await,
    }
}

async fn serve_request(
    stream: &mut UnixStream,
    host: &Host,
    admission: &AtomicBool,
    frame_budget: &Arc<Semaphore>,
) -> DesktopResult<()> {
    let challenge = LocalIpcKey::challenge().map_err(|_| DesktopError::BackgroundUnavailable)?;
    write_json(stream, &Ok::<_, DesktopError>(challenge)).await?;
    let request: Request = read_sealed(
        stream,
        &host.ipc_key,
        &challenge,
        LocalIpcDirection::Request,
        Some(frame_budget),
    )
    .await?;
    let result = if admission.load(Ordering::Acquire) {
        request.dispatch(host).await
    } else {
        Err(DesktopError::BackgroundUnavailable)
    };
    write_sealed(
        stream,
        &host.ipc_key,
        &challenge,
        LocalIpcDirection::Response,
        &result,
    )
    .await
}

#[cfg(test)]
pub(super) async fn fixture_call(host: &Host, request: Request) -> DesktopResult<Value> {
    let (mut client, mut worker) =
        UnixStream::pair().map_err(|_| DesktopError::BackgroundUnavailable)?;
    let client = async {
        ensure_peer(&client)?;
        let challenge = read_json::<DesktopResult<[u8; 32]>>(&mut client).await??;
        exchange(&mut client, &host.ipc_key, &challenge, &request).await
    };
    let admission = AtomicBool::new(true);
    let frame_budget = Arc::new(Semaphore::new(FRAME_BUDGET));
    let (reply, ()) = tokio::try_join!(
        client,
        serve_request(&mut worker, host, &admission, &frame_budget)
    )?;
    Ok(reply)
}

fn uid() -> u32 {
    rustix::process::getuid().as_raw()
}

fn ensure_peer(stream: &UnixStream) -> DesktopResult<()> {
    if stream.peer_cred().is_ok_and(|peer| peer.uid() == uid()) {
        Ok(())
    } else {
        Err(DesktopError::BackgroundUnavailable)
    }
}

async fn read_frame(
    stream: &mut UnixStream,
    maximum: usize,
    budget: Option<&Arc<Semaphore>>,
) -> DesktopResult<(Vec<u8>, Option<OwnedSemaphorePermit>)> {
    timeout(IO_TIMEOUT, async {
        let size = stream
            .read_u32()
            .await
            .map_err(|_| DesktopError::BackgroundUnavailable)?;
        let length = usize::try_from(size).map_err(|_| DesktopError::BackgroundUnavailable)?;
        if length == 0 || length > maximum {
            return Err(DesktopError::BackgroundUnavailable);
        }
        let capacity = budget
            .map(|budget| {
                budget
                    .clone()
                    .try_acquire_many_owned(size)
                    .map_err(|_| DesktopError::BackgroundUnavailable)
            })
            .transpose()?;
        let mut frame = Vec::with_capacity(length.min(64 * 1024));
        if stream
            .take(u64::from(size))
            .read_to_end(&mut frame)
            .await
            .map_err(|_| DesktopError::BackgroundUnavailable)?
            != length
        {
            return Err(DesktopError::BackgroundUnavailable);
        }
        Ok((frame, capacity))
    })
    .await
    .map_err(|_| DesktopError::BackgroundUnavailable)?
}

async fn write_frame(stream: &mut UnixStream, frame: &[u8]) -> DesktopResult<()> {
    let length = u32::try_from(frame.len()).map_err(|_| DesktopError::BackgroundUnavailable)?;
    if frame.is_empty() || frame.len() > MAX_FRAME {
        return Err(DesktopError::BackgroundUnavailable);
    }
    timeout(IO_TIMEOUT, async {
        stream.write_u32(length).await?;
        stream.write_all(frame).await
    })
    .await
    .map_err(|_| DesktopError::BackgroundUnavailable)?
    .map_err(|_| DesktopError::BackgroundUnavailable)
}

async fn write_json<T: Serialize>(stream: &mut UnixStream, value: &T) -> DesktopResult<()> {
    let bytes = serde_json::to_vec(value).map_err(|_| DesktopError::BackgroundUnavailable)?;
    write_frame(stream, &bytes).await
}

async fn read_json<T: DeserializeOwned>(stream: &mut UnixStream) -> DesktopResult<T> {
    let (frame, _) = read_frame(stream, 4096, None).await?;
    serde_json::from_slice(&frame).map_err(|_| DesktopError::BackgroundUnavailable)
}

async fn write_sealed<T: Serialize>(
    stream: &mut UnixStream,
    key: &LocalIpcKey,
    challenge: &[u8; 32],
    direction: LocalIpcDirection,
    value: &T,
) -> DesktopResult<()> {
    let bytes =
        Zeroizing::new(serde_json::to_vec(value).map_err(|_| DesktopError::BackgroundUnavailable)?);
    if bytes.len() > frame_limit(direction) - 64 {
        return Err(match direction {
            LocalIpcDirection::Request => DesktopError::InvalidInput,
            LocalIpcDirection::Response => DesktopError::BackgroundUnavailable,
        });
    }
    let frame = key
        .seal(challenge, direction, &bytes)
        .map_err(|_| DesktopError::BackgroundUnavailable)?;
    write_frame(stream, &frame).await
}

async fn read_sealed<T: DeserializeOwned>(
    stream: &mut UnixStream,
    key: &LocalIpcKey,
    challenge: &[u8; 32],
    direction: LocalIpcDirection,
    budget: Option<&Arc<Semaphore>>,
) -> DesktopResult<T> {
    let (frame, _capacity) = read_frame(stream, frame_limit(direction), budget).await?;
    let bytes = key
        .open(challenge, direction, &frame)
        .map_err(|_| DesktopError::BackgroundUnavailable)?;
    serde_json::from_slice(&bytes).map_err(|_| DesktopError::BackgroundUnavailable)
}

fn frame_limit(direction: LocalIpcDirection) -> usize {
    match direction {
        LocalIpcDirection::Request => MAX_FRAME,
        LocalIpcDirection::Response => MAX_RESPONSE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn worker_transport_accepts_frames_above_the_former_two_mib_limit() -> DesktopResult<()> {
        let (mut sender, mut receiver) =
            UnixStream::pair().map_err(|_| DesktopError::BackgroundUnavailable)?;
        let payload = vec![b'a'; 3 * 1024 * 1024];
        let budget = Arc::new(Semaphore::new(FRAME_BUDGET));
        let ((), (received, capacity)) = tokio::try_join!(
            write_frame(&mut sender, &payload),
            read_frame(&mut receiver, MAX_FRAME, Some(&budget)),
        )?;
        assert!(payload == received);
        assert_eq!(budget.available_permits(), FRAME_BUDGET - payload.len());
        drop(capacity);
        assert_eq!(budget.available_permits(), FRAME_BUDGET);
        Ok(())
    }
}
