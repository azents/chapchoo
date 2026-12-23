//! Private launch configuration and one-request credential delivery.
use chapchoo_crypto::ExternalSecret;
use std::{
    env,
    ffi::{OsStr, OsString},
    fmt, fs, io,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    process::Command,
    task::JoinHandle,
};
use zeroize::Zeroizing;

use crate::NativeToolsError;
use crate::server_tools::NativeToolsFuture;

const SOCKET_ENV: &str = "CHAPCHOO_GITHUB_CREDENTIAL_SOCKET";
const HELPER_ENV: &str = "CHAPCHOO_GITHUB_CREDENTIAL_HELPER";
const GH_EXECUTABLE_ENV: &str = "CHAPCHOO_MANAGED_GH";
const MAX_TOKEN: usize = 8192;

#[derive(Clone, Copy, Debug)]
pub enum NativeGitHubProgram {
    Git,
    Gh,
}
pub type NativeGitHubRequest =
    Arc<dyn Fn(NativeGitHubProgram) -> NativeToolsFuture<'static, ExternalSecret> + Send + Sync>;

pub struct NativeGitHubAccess {
    pub helper: PathBuf,
    pub account: Option<NativeGitHubAccount>,
}

pub struct NativeGitHubAccount {
    pub login: String,
    pub actor_id: u64,
    pub request: NativeGitHubRequest,
}

impl fmt::Debug for NativeGitHubAccess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NativeGitHubAccess([REDACTED])")
    }
}

impl fmt::Debug for NativeGitHubAccount {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NativeGitHubAccount([REDACTED])")
    }
}

#[cfg(target_os = "macos")]
use super::macos_scope::Identity as ProcessIdentity;

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, PartialEq, Eq)]
struct ProcessIdentity {
    pid: u32,
    started: u64,
}

#[cfg(target_os = "linux")]
impl ProcessIdentity {
    fn for_pid(pid: u32) -> io::Result<Self> {
        process(pid)
            .map(|(identity, _)| identity)
            .ok_or_else(|| io::Error::other("GitHub credential process is unavailable"))
    }

    fn contains(self, pid: u32) -> bool {
        let Ok(peer) = Self::for_pid(pid) else {
            return false;
        };
        let mut current = peer;
        for _ in 0..64 {
            let Some((live, parent_id)) = process(current.pid) else {
                return false;
            };
            if live != current {
                return false;
            }
            if current == self {
                return Self::for_pid(peer.pid).is_ok_and(|live| live == peer);
            }
            let Ok(parent) = Self::for_pid(parent_id) else {
                return false;
            };
            if parent.started > current.started {
                return false;
            }
            current = parent;
        }
        false
    }
}

#[cfg(target_os = "linux")]
fn process(pid: u32) -> Option<(ProcessIdentity, u32)> {
    let entry = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut fields = entry.rsplit_once(") ")?.1.split_ascii_whitespace();
    if fields.next()? == "Z" {
        return None;
    }
    let parent = fields.next()?.parse().ok()?;
    let started = fields.nth(17)?.parse().ok()?;
    Some((ProcessIdentity { pid, started }, parent))
}

pub(super) struct Listener {
    _directory: tempfile::TempDir,
    task: JoinHandle<()>,
    process: Arc<OnceLock<ProcessIdentity>>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Listener {
    pub(super) fn bind(&self, pid: u32) -> io::Result<()> {
        let process = ProcessIdentity::for_pid(pid)
            .map_err(|_| io::Error::other("GitHub credential process is unavailable"))?;
        self.process
            .set(process)
            .map_err(|_| io::Error::other("GitHub credential process is already set"))
    }

    pub(super) fn start(
        access: NativeGitHubAccess,
        command: &mut Command,
        launch: &Path,
        path: OsString,
    ) -> io::Result<(Option<Self>, OsString)> {
        let path = configure(&access, command, launch, path)?;
        let listener = access
            .account
            .and_then(|account| Self::listen(account.request).ok());
        if let Some(listener) = &listener {
            command.env(SOCKET_ENV, listener._directory.path().join("credential"));
        }
        Ok((listener, path))
    }

    fn listen(request: NativeGitHubRequest) -> io::Result<Self> {
        let directory = tempfile::Builder::new()
            .prefix("chapchoo-github-")
            .tempdir_in("/tmp")?;
        let socket_path = directory.path().join("credential");
        let socket = UnixListener::bind(&socket_path)?;
        fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600))?;
        let process = Arc::new(OnceLock::<ProcessIdentity>::new());
        let proof = process.clone();
        let task = tokio::spawn(async move {
            let mut clients = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    _=clients.join_next(), if !clients.is_empty()=>{},
                    accepted=socket.accept()=>match accepted {
                        Ok((stream, _)) if clients.len() < 16 => {
                            let peer = stream.peer_cred().ok().and_then(|credentials| {
                                if credentials.uid() != nix::unistd::getuid().as_raw() {
                                    return None;
                                }
                                u32::try_from(credentials.pid()?).ok()
                            });
                            let Some((pid, owner)) = peer.zip(proof.get().copied()) else {
                                continue;
                            };
                            if !owner.contains(pid) {
                                continue;
                            }
                            let request = request.clone();
                            clients.spawn(async move {
                                let _ = tokio::time::timeout(
                                    Duration::from_secs(20),
                                    serve(stream, request, owner, pid),
                                )
                                .await;
                            });
                        }
                        Ok(_)=>{},
                        Err(_)=>break,
                    },
                }
            }
        });
        Ok(Self {
            _directory: directory,
            task,
            process,
        })
    }
}

fn configure(
    access: &NativeGitHubAccess,
    command: &mut Command,
    launch: &Path,
    path: OsString,
) -> io::Result<OsString> {
    let bin = launch.join("git-tools");
    fs::create_dir(&bin)?;
    let launcher = bin.join("gh");
    fs::write(
        &launcher,
        b"#!/bin/sh\nexec \"$CHAPCHOO_GITHUB_CREDENTIAL_HELPER\" github-computer gh \"$@\"\n",
    )?;
    fs::set_permissions(launcher, fs::Permissions::from_mode(0o700))?;
    let managed_path = env::join_paths(std::iter::once(bin).chain(env::split_paths(&path)))
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;

    command
        .env(HELPER_ENV, &access.helper)
        .env_remove(SOCKET_ENV)
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_CONFIG_DIR", launch.join("gh-config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    if let Some(gh) = find_gh(&path) {
        command.env(GH_EXECUTABLE_ENV, gh);
    }
    let helper = r#"!f() { "$CHAPCHOO_GITHUB_CREDENTIAL_HELPER" github-computer git "$@"; }; f"#;
    let mut settings = vec![
        ("credential.https://github.com.helper", ""),
        ("credential.https://github.com.helper", helper),
    ];
    let author_email;
    if let Some(account) = &access.account {
        author_email = format!(
            "{}+{}@users.noreply.github.com",
            account.actor_id, account.login
        );
        settings.extend([
            ("user.name", account.login.as_str()),
            ("user.email", author_email.as_str()),
        ]);
    }
    command.env("GIT_CONFIG_COUNT", settings.len().to_string());
    for (index, (name, value)) in settings.into_iter().enumerate() {
        command
            .env(format!("GIT_CONFIG_KEY_{index}"), name)
            .env(format!("GIT_CONFIG_VALUE_{index}"), value);
    }
    Ok(managed_path)
}

fn find_gh(path: &OsStr) -> Option<PathBuf> {
    let search = env::split_paths(path).filter(|root| root.is_absolute());
    #[cfg(target_os = "macos")]
    let search = search.chain([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    search.map(|root| root.join("gh")).find(|candidate| {
        fs::metadata(candidate)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    })
}

async fn serve(
    mut stream: UnixStream,
    request: NativeGitHubRequest,
    owner: ProcessIdentity,
    pid: u32,
) -> Result<(), NativeToolsError> {
    let code = stream
        .read_u8()
        .await
        .map_err(|error| NativeToolsError::new(error.into()))?;
    let program = match code {
        1 => NativeGitHubProgram::Git,
        2 => NativeGitHubProgram::Gh,
        _ => {
            return Err(NativeToolsError::new(
                io::Error::other("Invalid GitHub credential request").into(),
            ));
        }
    };
    let token = request(program).await?;
    if !owner.contains(pid) {
        return Err(NativeToolsError::new(
            io::Error::other("GitHub credential process is unavailable").into(),
        ));
    }
    let len = u32::try_from(token.expose().len())
        .ok()
        .filter(|len| *len > 0 && (*len as usize) <= MAX_TOKEN)
        .ok_or_else(|| {
            NativeToolsError::new(io::Error::other("Invalid GitHub credential size").into())
        })?;
    stream
        .write_u32(len)
        .await
        .map_err(|error| NativeToolsError::new(error.into()))?;
    stream
        .write_all(token.expose())
        .await
        .map_err(|error| NativeToolsError::new(error.into()))?;
    Ok(())
}

async fn credential(program: NativeGitHubProgram) -> io::Result<Zeroizing<Vec<u8>>> {
    let path = env::var_os(SOCKET_ENV)
        .ok_or_else(|| io::Error::other("GitHub Computer authentication is unavailable"))?;
    request_credential(Path::new(&path), program).await
}

async fn request_credential(
    path: &Path,
    program: NativeGitHubProgram,
) -> io::Result<Zeroizing<Vec<u8>>> {
    let mut stream = UnixStream::connect(path).await?;
    stream
        .write_u8(match program {
            NativeGitHubProgram::Git => 1,
            NativeGitHubProgram::Gh => 2,
        })
        .await?;
    let length = stream.read_u32().await? as usize;
    if !(1..=MAX_TOKEN).contains(&length) {
        return Err(io::Error::other("Invalid GitHub credentials"));
    }
    let mut token = Zeroizing::new(vec![0; length]);
    stream.read_exact(&mut token).await?;
    if !token.iter().all(u8::is_ascii_graphic) {
        return Err(io::Error::other("Invalid GitHub credentials"));
    }
    Ok(token)
}

/// Host selectors supported by gh can be present in paths, options or
/// repository context. Preserve only the github.com scope.
fn github_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("github.com") || host.eq_ignore_ascii_case("api.github.com")
}

fn url_host(value: &str) -> Option<String> {
    if value.contains("://") {
        return Some(reqwest::Url::parse(value).ok()?.host_str()?.to_owned());
    }
    if let Some((host, _)) = value.split_once(':')
        && let Some((_, host)) = host.rsplit_once('@')
    {
        return Some(host.to_owned());
    }
    let (host, path) = value.split_once('/')?;
    (host.contains('.') && path.contains('/')).then(|| host.to_owned())
}

fn gh_target_options(
    args: &[OsString],
    host: Option<&OsStr>,
    repo: Option<&OsStr>,
) -> io::Result<bool> {
    fn denied() -> io::Error {
        io::Error::other("Managed GitHub authentication is only available for github.com")
    }
    if host.is_some_and(|value| !value.to_str().is_some_and(github_host)) {
        return Err(denied());
    }

    let mut explicit_repository = false;
    if let Some(repo) = repo {
        let repo = repo.to_str().ok_or_else(denied)?;
        if url_host(repo).is_some_and(|host| !github_host(&host)) {
            return Err(denied());
        }
        explicit_repository = true;
    }
    let mut args = args.iter().peekable();
    while let Some(value) = args.next() {
        let value = value.to_str().ok_or_else(denied)?;
        if let Some(host) = value.strip_prefix("--hostname=").or_else(|| {
            value
                .strip_prefix("-h")
                .map(|host| host.trim_start_matches('='))
                .filter(|host| !host.is_empty())
        }) {
            if !github_host(host) {
                return Err(denied());
            }
        } else if value == "--hostname" || value == "-h" && args.peek().is_some() {
            if !args
                .next()
                .and_then(|value| value.to_str())
                .is_some_and(github_host)
            {
                return Err(denied());
            }
        } else if let Some(repo) = value
            .strip_prefix("--repo=")
            .or_else(|| value.strip_prefix("-R").filter(|value| !value.is_empty()))
        {
            if url_host(repo).is_some_and(|host| !github_host(&host)) {
                return Err(denied());
            }
            explicit_repository = true;
        } else if matches!(value, "--repo" | "-R") {
            let repo = args
                .next()
                .and_then(|value| value.to_str())
                .ok_or_else(denied)?;
            if url_host(repo).is_some_and(|host| !github_host(&host)) {
                return Err(denied());
            }
            explicit_repository = true;
        } else if matches!(
            value,
            "--body"
                | "-b"
                | "--title"
                | "-t"
                | "--jq"
                | "-q"
                | "--template"
                | "--raw-field"
                | "-f"
                | "--field"
                | "-F"
                | "--header"
                | "-H"
        ) {
            // Values resembling options still need host validation.
            if args
                .peek()
                .and_then(|value| value.to_str())
                .is_some_and(|value| !value.starts_with('-'))
            {
                let _ = args.next();
            }
        } else if url_host(value).is_some_and(|host| !github_host(&host)) {
            return Err(denied());
        }
    }
    Ok(explicit_repository)
}

async fn verify_gh_repository(args: &[OsString]) -> io::Result<()> {
    if gh_target_options(
        args,
        env::var_os("GH_HOST").as_deref(),
        env::var_os("GH_REPO").as_deref(),
    )? {
        return Ok(());
    }
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        Command::new("/usr/bin/git")
            .args(["remote", "-v"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| io::Error::other("GitHub repository inspection timed out"))??;
    // gh also supports commands that work outside a repository.
    if !result.status.success() {
        return Ok(());
    }
    let remotes = std::str::from_utf8(&result.stdout)
        .map_err(|_| io::Error::other("Could not inspect GitHub repository context"))?;
    if !github_remotes(remotes) {
        return Err(io::Error::other(
            "Select a github.com repository with --repo to use managed authentication",
        ));
    }
    Ok(())
}

fn github_remotes(remotes: &str) -> bool {
    !remotes
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter_map(|(_, remote)| remote.split_ascii_whitespace().next())
        .any(|remote| !url_host(remote).is_some_and(|host| github_host(&host)))
}

pub async fn run_native_git_hub_helper(
    program: &OsStr,
    parameters: Vec<OsString>,
) -> io::Result<()> {
    match program.to_str() {
        Some("git") => {
            if parameters.first().and_then(|value| value.to_str()) != Some("get") {
                return Ok(());
            }
            let mut request = Zeroizing::new(Vec::new());
            let mut input = tokio::io::stdin();
            let mut bytes = [0; 1024];
            while request.len() <= MAX_TOKEN {
                let read = input.read(&mut bytes).await?;
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&bytes[..read]);
                if request.ends_with(b"\n\n") {
                    break;
                }
            }
            let payload = std::str::from_utf8(&request)
                .map_err(|_| io::Error::other("Invalid Git authentication request"))?;
            let valid = request.len() <= MAX_TOKEN
                && payload
                    .lines()
                    .filter_map(|line| line.strip_prefix("protocol="))
                    .collect::<Vec<_>>()
                    == ["https"]
                && payload
                    .lines()
                    .filter_map(|line| line.strip_prefix("host="))
                    .collect::<Vec<_>>()
                    == ["github.com"];
            if !valid {
                return Ok(());
            }
            let token = tokio::time::timeout(
                Duration::from_secs(20),
                credential(NativeGitHubProgram::Git),
            )
            .await
            .map_err(|_| io::Error::other("GitHub Computer authentication timed out"))??;
            let mut stdout = tokio::io::stdout();
            stdout
                .write_all(b"username=x-access-token\npassword=")
                .await?;
            stdout.write_all(&token).await?;
            stdout.write_all(b"\n\n").await?;
            stdout.flush().await
        }
        Some("gh") => {
            let path = env::var_os(GH_EXECUTABLE_ENV)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .ok_or_else(|| io::Error::other("The GitHub CLI is unavailable"))?;
            verify_gh_repository(&parameters).await?;
            let token =
                tokio::time::timeout(Duration::from_secs(20), credential(NativeGitHubProgram::Gh))
                    .await
                    .map_err(|_| io::Error::other("GitHub Computer authentication timed out"))??;
            let token = std::str::from_utf8(&token)
                .map_err(|_| io::Error::other("Invalid GitHub credentials"))?;
            Err(std::process::Command::new(path)
                .args(parameters)
                .env("GH_HOST", "github.com")
                .env_remove("GITHUB_TOKEN")
                .env_remove("GH_ENTERPRISE_TOKEN")
                .env_remove("GITHUB_ENTERPRISE_TOKEN")
                .env("GH_TOKEN", token)
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .exec())
        }
        _ => Err(io::Error::other("Invalid GitHub credential program")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn managed_gh_only_accepts_github_com_targets() -> io::Result<()> {
        let options = |args: &[&str], host, repo| {
            gh_target_options(
                &args.iter().map(OsString::from).collect::<Vec<_>>(),
                host,
                repo,
            )
        };
        assert!(options(
            &["pr", "view", "--repo", "github.com/org/project"],
            None,
            None
        )?);
        assert!(options(
            &["api", "repos/org/project"],
            None,
            Some(OsStr::new("org/project"))
        )?);
        assert!(
            options(
                &[
                    "api",
                    "repos/org/project",
                    "--hostname",
                    "enterprise.ghe.com"
                ],
                None,
                None
            )
            .is_err()
        );
        assert!(
            options(
                &["pr", "view", "-R=enterprise.ghe.com/org/project"],
                None,
                None
            )
            .is_err()
        );
        assert!(
            options(
                &[
                    "pr",
                    "view",
                    "https://enterprise.ghe.com/org/project/pull/3"
                ],
                None,
                None
            )
            .is_err()
        );
        assert!(
            options(
                &["pr", "view"],
                None,
                Some(OsStr::new("enterprise.ghe.com/org/project"))
            )
            .is_err()
        );
        assert!(options(&["api", "-b", "--hostname=enterprise.ghe.com"], None, None).is_err());
        assert!(!options(
            &["issue", "comment", "2", "--body", "https://example.org"],
            None,
            None
        )?);
        for args in [
            vec!["auth", "status", "-h", "enterprise.ghe.com"],
            vec!["auth", "status", "-h=enterprise.ghe.com"],
            vec!["auth", "status", "-henterprise.ghe.com"],
        ] {
            assert!(options(&args, None, None).is_err());
        }
        assert!(github_remotes(
            "origin\tgit@github.com:org/project.git (fetch)\n"
        ));
        assert!(!github_remotes(
            "origin\thttps://enterprise.ghe.com/org/project.git (fetch)\n"
        ));
        Ok(())
    }

    #[test]
    fn unavailable_inspection_keeps_managed_tools_isolated() -> io::Result<()> {
        let launch = tempfile::tempdir()?;
        let mut command = Command::new("/bin/sh");
        let (listener, path) = Listener::start(
            NativeGitHubAccess {
                helper: env::current_exe()?,
                account: None,
            },
            &mut command,
            launch.path(),
            "/usr/bin:/bin".into(),
        )?;
        assert!(listener.is_none());
        assert_eq!(
            env::split_paths(&path).next(),
            Some(launch.path().join("git-tools"))
        );
        let values = command
            .as_std()
            .get_envs()
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(values.get(OsStr::new(SOCKET_ENV)), Some(&None));
        assert_eq!(
            values.get(OsStr::new("GIT_CONFIG_NOSYSTEM")),
            Some(&Some(OsStr::new("1")))
        );
        assert!(launch.path().join("git-tools/gh").is_file());
        Ok(())
    }

    #[tokio::test]
    async fn the_socket_only_serves_the_launch_tree() -> Result<(), Box<dyn std::error::Error>> {
        let launch = tempfile::tempdir()?;
        let executable = env::current_exe()?;
        let mut command = Command::new(&executable);
        command
            .args([
                "--exact",
                "runtime::github_computer::tests::credential_child",
                "--ignored",
            ])
            .stdin(Stdio::piped())
            .kill_on_drop(true);
        let calls = Arc::new(AtomicUsize::new(0));
        let request: NativeGitHubRequest = {
            let calls = calls.clone();
            Arc::new(move |_| {
                let calls = calls.clone();
                Box::pin(async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    ExternalSecret::new(b"fixture-token".to_vec())
                        .map_err(|error| NativeToolsError::new(error.into()))
                })
            })
        };
        let (listener, _) = Listener::start(
            NativeGitHubAccess {
                helper: executable,
                account: Some(NativeGitHubAccount {
                    login: "fixture".into(),
                    actor_id: 17,
                    request,
                }),
            },
            &mut command,
            launch.path(),
            OsString::new(),
        )?;
        let fake_gh = launch.path().join("fake-gh");
        fs::write(
            &fake_gh,
            b"#!/bin/sh\n[ \"$GH_HOST\" = github.com ] && [ \"$GH_TOKEN\" = fixture-token ]\n",
        )?;
        fs::set_permissions(&fake_gh, fs::Permissions::from_mode(0o700))?;
        command.env(GH_EXECUTABLE_ENV, fake_gh);
        let listener = listener.ok_or("GitHub socket unavailable")?;
        let mut child = command.spawn()?;
        listener.bind(child.id().ok_or("Missing child process")?)?;
        let path = listener._directory.path().join("credential");
        assert!(
            request_credential(&path, NativeGitHubProgram::Git)
                .await
                .is_err()
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        let mut stdin = child.stdin.take().ok_or("Missing test pipe")?;
        stdin.write_all(b"1").await?;
        stdin.shutdown().await?;
        assert!(
            tokio::time::timeout(Duration::from_secs(5), child.wait())
                .await??
                .success()
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        drop(listener);
        assert!(
            request_credential(&path, NativeGitHubProgram::Gh)
                .await
                .is_err()
        );
        Ok(())
    }

    #[tokio::test]
    #[ignore = "started by the launch socket test"]
    async fn credential_child() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(tokio::io::stdin().read_u8().await?, b'1');
        let run = |args: &[&str]| {
            run_native_git_hub_helper(OsStr::new("gh"), args.iter().map(OsString::from).collect())
        };
        assert!(
            run(&["api", "--hostname", "enterprise.ghe.com", "user"])
                .await
                .is_err()
        );
        run(&["api", "--repo", "github.com/org/repo", "user"]).await?;
        Ok(())
    }
}
