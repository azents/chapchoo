use chapchoo_crypto::{BearerSecret, CredentialCipher, RootKey, SecretDigest};
use chapchoo_persistence::{
    ComputerDisplayOverrides, SESSION_ABSOLUTE_ENV, SESSION_VALIDITY_ENV, START_DELAY_ENV,
    SessionPolicy, SessionPolicyOverrides, Store, postgres_ready, prepare_postgres, prepare_sqlite,
    sqlite_ready,
};
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::{
    env,
    ffi::OsString,
    fmt,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::AppError;

#[derive(Debug, Parser)]
#[command(
    name = "chapchoo",
    version,
    about = "Chapchoo foreground backend, bundled web and operator commands"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Prepare the configured database schema and fixed secret-key binding.
    Prepare,
    #[command(name = "github-computer", hide = true)]
    GitHubComputer {
        program: OsString,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        parameters: Vec<OsString>,
    },
    /// Grant administrator authority to one existing account using local operator access.
    GrantAdmin {
        #[arg(long)]
        email: String,
    },
    /// Run selected backend and bundled web components in the foreground.
    Serve(ServeOptions),
    /// Run the execution-bound Computer Connector without product DB authority.
    ComputerConnector(ConnectorOptions),
    /// Run a scoped Kubernetes Computer Provider without product DB authority.
    ComputerProvider(ProviderOptions),
    /// Run a Docker Computer Provider using the selected daemon, without DB authority.
    DockerProvider(DockerProviderOptions),
    /// Mint or install an identity-bound bootstrap credential using server root authority.
    ProviderCredential(ProviderCredentialOptions),
}
#[derive(Debug, Args)]
pub struct ProviderCredentialOptions {
    #[arg(long)]
    pub provider_id: String,
    #[arg(long, conflicts_with = "output_file", requires_all = ["namespace", "in_cluster"])]
    pub secret_name: Option<String>,
    #[arg(long, requires = "secret_name")]
    pub namespace: Option<String>,
    #[arg(long, requires = "secret_name")]
    pub in_cluster: bool,
    #[arg(
        long,
        conflicts_with = "secret_name",
        required_unless_present = "secret_name"
    )]
    pub output_file: Option<PathBuf>,
}
#[derive(Debug, Args)]
pub struct DockerProviderOptions {
    #[arg(long, env = "CHAPCHOO_CONTROL_ENDPOINT")]
    pub endpoint: String,
    #[arg(long, env = "CHAPCHOO_PROVIDER_ID")]
    pub provider_id: String,
    #[arg(long, env = "CHAPCHOO_PROVIDER_NAME")]
    pub name: String,
    #[arg(long, env = "CHAPCHOO_COMPUTER_IMAGE")]
    pub image: String,
    #[arg(
        long,
        env = "CHAPCHOO_COMPUTER_IMAGE_PULL_POLICY",
        default_value = "IfNotPresent"
    )]
    pub image_pull_policy: String,
    #[arg(
        long,
        env = "CHAPCHOO_COMPUTER_SAVED_MOUNT",
        default_value = "/workspace"
    )]
    pub saved_mount: String,
    #[arg(long, env = "CHAPCHOO_DOCKER_NETWORK")]
    pub network: Option<String>,
    #[arg(long, env = "CHAPCHOO_DOCKER_NANO_CPUS", default_value = "1000000000")]
    pub nano_cpus: i64,
    #[arg(
        long,
        env = "CHAPCHOO_DOCKER_MEMORY_BYTES",
        default_value = "1073741824"
    )]
    pub memory_bytes: i64,
    #[arg(long, env = "CHAPCHOO_CONTAINER_CONTROL_ENDPOINT")]
    pub connector_endpoint: Option<String>,
    #[arg(long, env = "CHAPCHOO_DOCKER_HOST")]
    pub docker_host: Option<String>,
    #[arg(long, env = "CHAPCHOO_DOCKER_TLS", requires = "docker_host")]
    pub docker_tls: bool,
    #[arg(long, env = "CHAPCHOO_DOCKER_TLS_SKIP_VERIFY", requires = "docker_tls")]
    pub docker_tls_skip_verify: bool,
    #[arg(long, env = "CHAPCHOO_DOCKER_CA_FILE", requires = "docker_tls")]
    pub docker_ca_file: Option<PathBuf>,
    #[arg(long, env = "CHAPCHOO_DOCKER_CERT_FILE", requires_all = ["docker_tls", "docker_key_file"])]
    pub docker_cert_file: Option<PathBuf>,
    #[arg(long, env = "CHAPCHOO_DOCKER_KEY_FILE", requires_all = ["docker_tls", "docker_cert_file"])]
    pub docker_key_file: Option<PathBuf>,
    #[arg(long, env = "CHAPCHOO_DOCKER_API_VERSION", requires = "docker_host")]
    pub docker_api_version: Option<String>,
}
#[derive(Debug, Args)]
pub struct ProviderOptions {
    #[arg(long, env = "CHAPCHOO_CONTROL_ENDPOINT")]
    pub endpoint: String,
    #[arg(long, env = "CHAPCHOO_PROVIDER_ID")]
    pub provider_id: String,
    #[arg(long, env = "CHAPCHOO_PROVIDER_NAME")]
    pub name: String,
    #[arg(long, env = "CHAPCHOO_KUBERNETES_NAMESPACE")]
    pub namespace: String,
    #[arg(long, env = "CHAPCHOO_COMPUTER_IMAGE")]
    pub image: String,
    #[arg(
        long,
        env = "CHAPCHOO_COMPUTER_IMAGE_PULL_POLICY",
        default_value = "IfNotPresent"
    )]
    pub image_pull_policy: String,
    #[arg(long, env = "CHAPCHOO_COMPUTER_STORAGE_CLASS")]
    pub storage_class: Option<String>,
    #[arg(
        long,
        env = "CHAPCHOO_COMPUTER_STORAGE_REQUEST",
        default_value = "10Gi"
    )]
    pub storage_request: String,
    #[arg(
        long,
        env = "CHAPCHOO_COMPUTER_SAVED_MOUNT",
        default_value = "/workspace"
    )]
    pub saved_mount: String,
    #[arg(long, env = "CHAPCHOO_COMPUTER_SERVICE_ACCOUNT")]
    pub service_account: String,
    #[arg(long, env = "CHAPCHOO_COMPUTER_CPU_REQUEST", default_value = "100m")]
    pub cpu_request: String,
    #[arg(
        long,
        env = "CHAPCHOO_COMPUTER_MEMORY_REQUEST",
        default_value = "128Mi"
    )]
    pub memory_request: String,
    #[arg(long, env = "CHAPCHOO_COMPUTER_CPU_LIMIT", default_value = "1")]
    pub cpu_limit: String,
    #[arg(long, env = "CHAPCHOO_COMPUTER_MEMORY_LIMIT", default_value = "1Gi")]
    pub memory_limit: String,
    #[arg(
        long,
        conflicts_with = "kubeconfig",
        required_unless_present = "kubeconfig"
    )]
    pub in_cluster: bool,
    #[arg(
        long,
        env = "CHAPCHOO_KUBECONFIG",
        conflicts_with = "in_cluster",
        required_unless_present = "in_cluster"
    )]
    pub kubeconfig: Option<PathBuf>,
}
#[derive(Debug, Args)]
pub struct ConnectorOptions {
    #[arg(long, env = "CHAPCHOO_CONTROL_ENDPOINT")]
    pub endpoint: String,
    #[arg(long, env = "CHAPCHOO_CONNECTOR_SESSION_ID")]
    pub session_id: String,
    #[arg(long, env = "CHAPCHOO_COMPUTER_SAVED_ROOT")]
    pub saved_root: PathBuf,
    #[arg(long, env = "CHAPCHOO_DOCKER_SAVED_VOLUME", hide = true)]
    pub docker_saved_volume: Option<String>,
}
pub fn connector_initial_key() -> Result<BearerSecret, ConfigError> {
    BearerSecret::parse(required("CHAPCHOO_CONNECTOR_INITIAL_KEY")?)
        .map_err(|_| ConfigError::Variable("CHAPCHOO_CONNECTOR_INITIAL_KEY"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum BackendGroup {
    Client,
    Admin,
    Control,
}
impl BackendGroup {
    pub fn domain(self) -> chapchoo_rpc::ServiceGroup {
        match self {
            Self::Client => chapchoo_rpc::ServiceGroup::Client,
            Self::Admin => chapchoo_rpc::ServiceGroup::Admin,
            Self::Control => chapchoo_rpc::ServiceGroup::Control,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum WebSelection {
    General,
    Admin,
    Both,
}

#[derive(Debug, Args)]
pub struct ServeOptions {
    /// Explicit local Docker Provider composition. Its auth endpoint never opens a socket.
    #[arg(long)]
    pub standalone_docker: bool,
    /// Select a service union; use --groups with no values for web-only operation.
    #[arg(long, value_enum, value_delimiter=',', num_args=0.., default_values=["client","admin","control"])]
    pub groups: Vec<BackendGroup>,
    /// Confirm that this restricted service union is the installation's only backend.
    #[arg(long)]
    pub single_backend: bool,
    #[arg(long, env = "CHAPCHOO_LISTEN", default_value = "127.0.0.1:50051")]
    pub listen: SocketAddr,
    #[arg(long, env = "CHAPCHOO_PEER_LISTEN")]
    pub peer_listen: Option<SocketAddr>,
    #[arg(long, env = "CHAPCHOO_PEER_ADVERTISE")]
    pub peer_advertise: Option<String>,
    #[arg(long, value_enum)]
    pub web: Option<WebSelection>,
    #[arg(
        long,
        env = "CHAPCHOO_GENERAL_WEB_LISTEN",
        default_value = "127.0.0.1:3003"
    )]
    pub general_web_listen: SocketAddr,
    #[arg(
        long,
        env = "CHAPCHOO_ADMIN_WEB_LISTEN",
        default_value = "127.0.0.1:3004"
    )]
    pub admin_web_listen: SocketAddr,
}

pub fn standalone_docker_options(endpoint: &str) -> Result<DockerProviderOptions, AppError> {
    let id = optional("CHAPCHOO_PROVIDER_ID")?.unwrap_or_else(|| "standalone-docker".to_owned());
    let name =
        optional("CHAPCHOO_PROVIDER_NAME")?.unwrap_or_else(|| "Standalone Docker".to_owned());
    match Cli::try_parse_from([
        "chapchoo",
        "docker-provider",
        "--endpoint",
        endpoint,
        "--provider-id",
        &id,
        "--name",
        &name,
    ])?
    .command
    {
        Command::DockerProvider(options) => Ok(options),
        _ => Err(ConfigError::NoComponents.into()),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error(
        "Partial service groups require CHAPCHOO_CHANGE_REDIS_URL or an explicit --single-backend for an isolated installation"
    )]
    MissingChangeTransport,
    #[error("Required configuration is missing or malformed: {0}")]
    Variable(&'static str),
    #[error("Select exactly one of CHAPCHOO_SQLITE_PATH or CHAPCHOO_POSTGRES_URL")]
    DatabaseSelection,
    #[error("Co-selected public, peer and web listeners must use different addresses")]
    SameListener,
    #[error("Network peers require the Control group and both listen and advertised endpoints")]
    PeerConfiguration,
    #[error("Select at least one backend or bundled web component")]
    NoComponents,
    #[error("The selected bundled Node runtime or web artifacts are unavailable")]
    WebArtifacts,
    #[error("Bundled web process groups are not supported on this platform")]
    WebPlatform,
    #[error("A selected component exited unexpectedly")]
    ComponentExit,
    #[error("Selected-component startup deadline was exceeded")]
    StartupTimeout,
    #[error("Owned cleanup deadline was exceeded; committed operations are not undone")]
    CleanupTimeout,
}

#[derive(Clone)]
enum Database {
    Sqlite(PathBuf),
    Postgres(String),
}

/// Cloning shares immutable backend-only configuration, never request identity.
#[derive(Clone)]
pub struct BackendConfig {
    database: Database,
    pub cipher: Arc<CredentialCipher>,
    readiness_capacity: Arc<tokio::sync::Semaphore>,
}

impl fmt::Debug for BackendConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BackendConfig([REDACTED])")
    }
}

fn optional(name: &'static str) -> Result<Option<String>, ConfigError> {
    match env::var(name) {
        Ok(value) if !value.is_empty() => Ok(Some(value)),
        Ok(_) | Err(env::VarError::NotUnicode(_)) => Err(ConfigError::Variable(name)),
        Err(env::VarError::NotPresent) => Ok(None),
    }
}

fn required(name: &'static str) -> Result<String, ConfigError> {
    optional(name)?.ok_or(ConfigError::Variable(name))
}

/// Pin the effective request origin as well as the configured SDK endpoint.
/// The configured address is supplied by deployment; SDK endpoint resolution
/// or retries cannot grant authority to send credential-bearing requests elsewhere.
struct AttachmentS3Origin(url::Origin);

impl fmt::Debug for AttachmentS3Origin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AttachmentS3Origin([REDACTED])")
    }
}

impl AttachmentS3Origin {
    fn check(&self, uri: &str) -> Result<(), AppError> {
        if url::Url::parse(uri).is_ok_and(|url| {
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.origin() == self.0
        }) {
            return Ok(());
        }
        Err("Attachment storage request did not use the deployment origin".into())
    }
}

impl aws_sdk_s3::config::Intercept for AttachmentS3Origin {
    fn name(&self) -> &'static str {
        "ChapchooAttachmentS3Origin"
    }

    fn read_before_signing(
        &self,
        context: &aws_sdk_s3::config::interceptors::BeforeTransmitInterceptorContextRef<'_>,
        _: &aws_sdk_s3::config::RuntimeComponents,
        _: &mut aws_sdk_s3::config::ConfigBag,
    ) -> Result<(), AppError> {
        self.check(context.request().uri())
    }

    fn read_before_transmit(
        &self,
        context: &aws_sdk_s3::config::interceptors::BeforeTransmitInterceptorContextRef<'_>,
        _: &aws_sdk_s3::config::RuntimeComponents,
        _: &mut aws_sdk_s3::config::ConfigBag,
    ) -> Result<(), AppError> {
        self.check(context.request().uri())
    }
}

pub(super) fn attachment_s3_client(
    endpoint: &url::Url,
    region: String,
    access: String,
    secret: String,
    token: Option<String>,
) -> aws_sdk_s3::Client {
    use aws_sdk_s3::config::{BehaviorVersion, Credentials, Region};
    aws_sdk_s3::Client::from_conf(
        aws_sdk_s3::Config::builder()
            .behavior_version(BehaviorVersion::latest())
            .endpoint_url(endpoint.as_str())
            .force_path_style(true)
            .interceptor(AttachmentS3Origin(endpoint.origin()))
            .region(Region::new(region))
            .credentials_provider(Credentials::new(
                access,
                secret,
                token,
                None,
                "chapchoo-attachments",
            ))
            .build(),
    )
}

fn session_overrides(
    read: impl Fn(&'static str) -> Result<Option<String>, ConfigError>,
) -> Result<SessionPolicyOverrides, ConfigError> {
    let days = |name| -> Result<Option<i64>, ConfigError> {
        read(name)?
            .map(|value| {
                value
                    .parse::<i64>()
                    .ok()
                    .filter(|days| *days > 0 && days.checked_mul(86_400_000).is_some())
                    .ok_or(ConfigError::Variable(name))
            })
            .transpose()
    };
    SessionPolicyOverrides::from_days(days(SESSION_VALIDITY_ENV)?, days(SESSION_ABSOLUTE_ENV)?)
        .map_err(|_| ConfigError::Variable(SESSION_VALIDITY_ENV))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebApp {
    General,
    Admin,
}

pub struct WebConfig {
    pub app: WebApp,
    pub listen: SocketAddr,
    pub public_url: url::Url,
    pub backend_url: url::Url,
    pub peer_web_url: Option<url::Url>,
    pub node: PathBuf,
    pub script: PathBuf,
    pub directory: PathBuf,
}

const DESKTOP_CLIENT_API_URL: &str = "CHAPCHOO_DESKTOP_CLIENT_API_URL";
const DESKTOP_CONTROL_API_URL: &str = "CHAPCHOO_DESKTOP_CONTROL_API_URL";

impl fmt::Debug for WebConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("WebConfig([REDACTED])")
    }
}

impl WebApp {
    fn public_variable(self) -> &'static str {
        match self {
            Self::General => "CHAPCHOO_GENERAL_WEB_URL",
            Self::Admin => "CHAPCHOO_ADMIN_WEB_URL",
        }
    }

    fn backend_variable(self) -> &'static str {
        match self {
            Self::General => "CHAPCHOO_GENERAL_BACKEND_URL",
            Self::Admin => "CHAPCHOO_ADMIN_BACKEND_URL",
        }
    }
}

fn endpoint(value: &str, name: &'static str) -> Result<url::Url, ConfigError> {
    let url = url::Url::parse(value).map_err(|_| ConfigError::Variable(name))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(ConfigError::Variable(name));
    }
    Ok(url)
}

fn navigation_endpoint(value: &str, name: &'static str) -> Result<url::Url, ConfigError> {
    let url = endpoint(value, name)?;
    let loopback = match url.host() {
        Some(url::Host::Domain("localhost")) => true,
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    };
    let path = url.path().strip_suffix('/').unwrap_or(url.path());
    if (url.scheme() == "http" && !loopback)
        || path.contains("//")
        || path.contains([';', '%', '\\'])
    {
        return Err(ConfigError::Variable(name));
    }
    Ok(url)
}

impl WebConfig {
    fn parse(
        app: WebApp,
        listen: SocketAddr,
        public: &str,
        backend: &str,
        root: &Path,
    ) -> Result<Self, ConfigError> {
        let public_url = endpoint(public, app.public_variable())?;
        let backend_url = endpoint(backend, app.backend_variable())?;
        let loopback = match public_url.host() {
            Some(url::Host::Domain("localhost")) => true,
            Some(url::Host::Ipv4(address)) => address.is_loopback(),
            Some(url::Host::Ipv6(address)) => address.is_loopback(),
            _ => false,
        };
        let path = public_url
            .path()
            .strip_suffix('/')
            .unwrap_or(public_url.path());
        if listen.port() == 0
            || (public_url.scheme() == "http" && (!loopback || !listen.ip().is_loopback()))
            || path.contains("//")
            || path.contains([';', '%', '\\'])
        {
            return Err(ConfigError::Variable(app.public_variable()));
        }
        if backend_url.path() != "/" {
            return Err(ConfigError::Variable(app.backend_variable()));
        }
        let (scope, application) = match app {
            WebApp::General => ("general", "web"),
            WebApp::Admin => ("admin", "admin-web"),
        };
        let directory = root
            .join("web")
            .join(scope)
            .join("typescript/apps")
            .join(application);
        Ok(Self {
            app,
            listen,
            public_url,
            backend_url,
            peer_web_url: None,
            node: root.join("runtime/bin/node"),
            script: directory.join("server.mjs"),
            directory,
        })
    }

    pub fn health_path(&self) -> String {
        let base = self
            .public_url
            .path()
            .strip_suffix('/')
            .unwrap_or(self.public_url.path());
        format!("{base}/health")
    }

    pub fn environment(&self) -> Vec<(OsString, OsString)> {
        web_environment(self, env::vars_os())
    }
}

fn web_environment(
    config: &WebConfig,
    parent: impl IntoIterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    // Never inherit backend credentials, Node preload/TLS-disable settings or
    // arbitrary application environment. Additional CA certificates are public
    // trust configuration consumed through Node's supported TLS mechanism.
    let allowed = [
        "PATH",
        "HOME",
        "LANG",
        "LC_ALL",
        "TZ",
        "TMPDIR",
        "NODE_EXTRA_CA_CERTS",
    ];
    let mut environment: Vec<_> = parent
        .into_iter()
        .filter(|(name, _)| {
            name.to_str().is_some_and(|name| {
                allowed.contains(&name)
                    || (matches!(config.app, WebApp::General)
                        && matches!(name, DESKTOP_CLIENT_API_URL | DESKTOP_CONTROL_API_URL))
            })
        })
        .collect();
    for (name, value) in [
        ("NODE_ENV", "production".to_owned()),
        ("NEXT_TELEMETRY_DISABLED", "1".to_owned()),
        ("TURBO_TELEMETRY_DISABLED", "1".to_owned()),
        ("HOSTNAME", config.listen.ip().to_string()),
        ("PORT", config.listen.port().to_string()),
        ("CHAPCHOO_WEB_HOST", config.listen.ip().to_string()),
        ("CHAPCHOO_PUBLIC_URL", config.public_url.to_string()),
        ("CHAPCHOO_BACKEND_URL", config.backend_url.to_string()),
    ] {
        environment.push((OsString::from(name), OsString::from(value)));
    }
    environment.push((
        OsString::from(config.app.public_variable()),
        OsString::from(config.public_url.as_str()),
    ));
    if let Some(peer) = &config.peer_web_url {
        let name = match config.app {
            WebApp::General => WebApp::Admin.public_variable(),
            WebApp::Admin => WebApp::General.public_variable(),
        };
        environment.push((OsString::from(name), OsString::from(peer.as_str())));
    }
    environment
}

fn link_selected_webs(selected: &mut [WebConfig]) {
    // Selected applications already have validated public URLs, including the
    // supported local defaults. A standalone app still needs an explicit peer.
    let general = selected
        .iter()
        .find(|config| config.app == WebApp::General)
        .map(|config| config.public_url.clone());
    let admin = selected
        .iter()
        .find(|config| config.app == WebApp::Admin)
        .map(|config| config.public_url.clone());
    for config in selected {
        if config.peer_web_url.is_none() {
            config.peer_web_url = match config.app {
                WebApp::General => admin.clone(),
                WebApp::Admin => general.clone(),
            };
        }
    }
}

pub fn web_configs(options: &ServeOptions) -> Result<Vec<WebConfig>, AppError> {
    let Some(selection) = options.web else {
        return Ok(Vec::new());
    };
    if !cfg!(unix) {
        return Err(ConfigError::WebPlatform.into());
    }
    let executable = env::current_exe()?;
    let root = executable.parent().ok_or(ConfigError::WebArtifacts)?;
    let mut selected = Vec::new();
    for app in [WebApp::General, WebApp::Admin] {
        let (enabled, listen, public_default) = match app {
            WebApp::General => (
                matches!(selection, WebSelection::General | WebSelection::Both),
                options.general_web_listen,
                "http://localhost:3003",
            ),
            WebApp::Admin => (
                matches!(selection, WebSelection::Admin | WebSelection::Both),
                options.admin_web_listen,
                "http://localhost:3004",
            ),
        };
        if !enabled {
            continue;
        }
        let public = optional(app.public_variable())?.unwrap_or_else(|| public_default.to_owned());
        let backend = required(app.backend_variable())?;
        let mut config = WebConfig::parse(app, listen, &public, &backend, root)?;
        let peer_app = match app {
            WebApp::General => WebApp::Admin,
            WebApp::Admin => WebApp::General,
        };
        config.peer_web_url = optional(peer_app.public_variable())?
            .map(|value| navigation_endpoint(&value, peer_app.public_variable()))
            .transpose()?;
        if !config.node.is_file() || !config.script.is_file() {
            return Err(ConfigError::WebArtifacts.into());
        }
        selected.push(config);
    }
    link_selected_webs(&mut selected);
    Ok(selected)
}

impl BackendConfig {
    pub fn load() -> Result<Self, AppError> {
        let database = match (
            optional("CHAPCHOO_SQLITE_PATH")?,
            optional("CHAPCHOO_POSTGRES_URL")?,
        ) {
            (Some(path), None) => Database::Sqlite(PathBuf::from(path)),
            (None, Some(url)) => {
                let parsed = url::Url::parse(&url)
                    .map_err(|_| ConfigError::Variable("CHAPCHOO_POSTGRES_URL"))?;
                if !matches!(parsed.scheme(), "postgres" | "postgresql") {
                    return Err(ConfigError::Variable("CHAPCHOO_POSTGRES_URL").into());
                }
                Database::Postgres(url)
            }
            _ => return Err(ConfigError::DatabaseSelection.into()),
        };
        let key = RootKey::parse(required("CHAPCHOO_SECRET_KEY")?)
            .map_err(|_| ConfigError::Variable("CHAPCHOO_SECRET_KEY"))?;
        Ok(Self {
            database,
            cipher: Arc::new(CredentialCipher::new(key)?),
            readiness_capacity: Arc::new(tokio::sync::Semaphore::new(2)),
        })
    }

    pub async fn prepare(&self) -> Result<(), AppError> {
        let config = self.clone();
        tokio::task::spawn_blocking(move || {
            let display = preparation_display();
            match &config.database {
                Database::Sqlite(path) => prepare_sqlite(path, &config.cipher, display),
                Database::Postgres(url) => prepare_postgres(url, &config.cipher, display),
            }
        })
        .await??;
        Ok(())
    }

    pub async fn ready(&self) -> Result<(), AppError> {
        let permit = self.readiness_capacity.clone().try_acquire_owned()?;
        let config = self.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            match &config.database {
                Database::Sqlite(path) => sqlite_ready(path, &config.cipher),
                Database::Postgres(url) => postgres_ready(url, &config.cipher),
            }
        })
        .await??;
        Ok(())
    }

    pub async fn connect(&self) -> Result<Store, AppError> {
        Ok(match &self.database {
            Database::Sqlite(path) => {
                Store::connect_sqlite(path.clone(), self.cipher.clone()).await?
            }
            Database::Postgres(url) => {
                Store::connect_postgres(url.clone(), self.cipher.clone()).await?
            }
        })
    }
}

fn preparation_display()
-> Result<chapchoo_domain::DisplaySettings, chapchoo_domain::InvalidDisplaySettings> {
    use chapchoo_domain::{DisplaySettings, InvalidDisplaySettings};
    let zone = jiff::tz::TimeZone::try_system().map_err(|_| InvalidDisplaySettings)?;
    let name = zone.iana_name().ok_or(InvalidDisplaySettings)?;
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|key| env::var(key).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default();
    DisplaySettings::from_locale(&locale, name)
}

pub struct ApplicationConfig {
    pub change_redis_url: Option<String>,
    pub accounts: chapchoo_service::AccountsConfig,
    pub session_overrides: SessionPolicyOverrides,
    pub computer_display_overrides: ComputerDisplayOverrides,
    pub blob_overrides: Arc<chapchoo_persistence::BlobOverrides>,
    pub blob_deployed_private_fields: Option<String>,
    pub password_capacity: usize,
    pub mail: Option<MailConfig>,
    pub provider_bootstrap: chapchoo_rpc::ProviderBootstrapConfig,
    pub computers: chapchoo_service::ComputerPolicy,
}

pub struct MailConfig {
    pub sender: String,
    pub host: String,
    pub port: u16,
    pub security: chapchoo_mail::SmtpSecurity,
    pub credentials: Option<(String, String)>,
}

impl MailConfig {
    fn load_with(
        read: impl Fn(&'static str) -> Result<Option<String>, ConfigError>,
    ) -> Result<Option<Self>, AppError> {
        let sender = read("CHAPCHOO_SMTP_SENDER")?;
        let host = read("CHAPCHOO_SMTP_HOST")?;
        let port = read("CHAPCHOO_SMTP_PORT")?;
        let tls = read("CHAPCHOO_SMTP_TLS")?;
        let username = read("CHAPCHOO_SMTP_USERNAME")?;
        let password = read("CHAPCHOO_SMTP_PASSWORD")?;
        if [&sender, &host, &port, &tls, &username, &password]
            .iter()
            .all(|value| value.is_none())
        {
            return Ok(None);
        }
        let sender = sender.ok_or(ConfigError::Variable("CHAPCHOO_SMTP_SENDER"))?;
        chapchoo_domain::EmailAddress::parse(&sender)
            .map_err(|_| ConfigError::Variable("CHAPCHOO_SMTP_SENDER"))?;
        let host = host.ok_or(ConfigError::Variable("CHAPCHOO_SMTP_HOST"))?;
        let security = match tls.as_deref().unwrap_or("starttls") {
            "starttls" => chapchoo_mail::SmtpSecurity::StartTls,
            "implicit" => chapchoo_mail::SmtpSecurity::ImplicitTls,
            "loopback-plaintext" => chapchoo_mail::SmtpSecurity::LoopbackPlaintext,
            _ => return Err(ConfigError::Variable("CHAPCHOO_SMTP_TLS").into()),
        };
        let port = match port {
            Some(value) => value
                .parse::<u16>()
                .ok()
                .filter(|port| *port > 0)
                .ok_or(ConfigError::Variable("CHAPCHOO_SMTP_PORT"))?,
            None => match security {
                chapchoo_mail::SmtpSecurity::StartTls => 587,
                chapchoo_mail::SmtpSecurity::ImplicitTls => 465,
                chapchoo_mail::SmtpSecurity::LoopbackPlaintext => 25,
            },
        };
        let credentials = match (username, password) {
            (None, None) => None,
            (Some(username), Some(password)) if !username.is_empty() && !password.is_empty() => {
                Some((username, password))
            }
            _ => {
                return Err(ConfigError::Variable(
                    "CHAPCHOO_SMTP_USERNAME / CHAPCHOO_SMTP_PASSWORD",
                )
                .into());
            }
        };
        let config = Self {
            sender,
            host,
            port,
            security,
            credentials,
        };
        chapchoo_mail::SmtpMailer::new(
            config.sender.clone(),
            config.host.clone(),
            config.port,
            config.security,
            config.credentials.clone(),
        )?;
        Ok(Some(config))
    }
}

fn milliseconds(name: &'static str, default: i64) -> Result<i64, ConfigError> {
    optional(name)?.map_or(Ok(default), |v| {
        v.parse().map_err(|_| ConfigError::Variable(name))
    })
}
fn computer_display_overrides(
    read: impl Fn(&'static str) -> Result<Option<String>, ConfigError>,
) -> Result<ComputerDisplayOverrides, ConfigError> {
    let value = read(START_DELAY_ENV)?
        .map(|value| value.parse::<i64>())
        .transpose()
        .map_err(|_| ConfigError::Variable(START_DELAY_ENV))?;
    ComputerDisplayOverrides::from_milliseconds(value)
        .map_err(|_| ConfigError::Variable(START_DELAY_ENV))
}

impl ApplicationConfig {
    pub fn load() -> Result<Self, AppError> {
        let setup_proof: Option<SecretDigest> = optional("CHAPCHOO_SETUP_PROOF")?
            .map(|value| BearerSecret::parse(value).map(|proof| proof.digest()))
            .transpose()
            .map_err(|_| ConfigError::Variable("CHAPCHOO_SETUP_PROOF"))?;
        let password_capacity = optional("CHAPCHOO_PASSWORD_WORKERS")?
            .map(|value| value.parse::<usize>())
            .transpose()
            .map_err(|_| ConfigError::Variable("CHAPCHOO_PASSWORD_WORKERS"))?
            .unwrap_or(4);
        if !(1..=256).contains(&password_capacity) {
            return Err(ConfigError::Variable("CHAPCHOO_PASSWORD_WORKERS").into());
        }
        let mail = MailConfig::load_with(optional)?;
        let computers = chapchoo_service::ComputerPolicy {
            directory: chapchoo_service::DirectoryPolicy {
                control_validity_ms: milliseconds("CHAPCHOO_CONTROL_VALIDITY_MS", 60_000)?,
                component_validity_ms: milliseconds("CHAPCHOO_COMPONENT_VALIDITY_MS", 60_000)?,
            },
            keys: chapchoo_service::ComponentKeyPolicy {
                validity_ms: milliseconds("CHAPCHOO_COMPONENT_KEY_VALIDITY_MS", 86_400_000)?,
                proactive_after_ms: milliseconds("CHAPCHOO_COMPONENT_KEY_REFRESH_MS", 43_200_000)?,
                overlap_ms: milliseconds("CHAPCHOO_COMPONENT_KEY_OVERLAP_MS", 300_000)?,
            },
            heartbeat_ms: u32::try_from(milliseconds("CHAPCHOO_CONTROL_HEARTBEAT_MS", 20_000)?)
                .map_err(|_| ConfigError::Variable("CHAPCHOO_CONTROL_HEARTBEAT_MS"))?,
            provider_keys: chapchoo_service::ComputerPolicy::default().provider_keys,
        }
        .validate()?;
        let provider_bootstrap = optional("CHAPCHOO_PROVIDER_BOOTSTRAP_CONFIG")?
            .map(|value| serde_json::from_str(&value))
            .transpose()
            .map_err(|_| ConfigError::Variable("CHAPCHOO_PROVIDER_BOOTSTRAP_CONFIG"))?
            .unwrap_or_default();
        Ok(Self {
            accounts: chapchoo_service::AccountsConfig {
                general_web_url: optional("CHAPCHOO_GENERAL_WEB_URL")?
                    .unwrap_or_else(|| "http://localhost:3003".to_owned()),
                setup_proof,
                session_policy: SessionPolicy::default(),
            },
            session_overrides: session_overrides(optional)?,
            computer_display_overrides: computer_display_overrides(optional)?,
            blob_overrides: Arc::new(chapchoo_persistence::BlobOverrides::capture(|name| {
                env::var_os(name)
            })),
            blob_deployed_private_fields: env::var("CHAPCHOO_ATTACHMENT_DEPLOYED_PRIVATE_FIELDS")
                .ok(),
            change_redis_url: optional("CHAPCHOO_CHANGE_REDIS_URL")?,
            password_capacity,
            mail,
            provider_bootstrap,
            computers,
        })
    }
}

impl fmt::Debug for ApplicationConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ApplicationConfig([REDACTED])")
    }
}

impl fmt::Debug for MailConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("MailConfig([REDACTED])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashMap, ffi::OsStr};

    #[test]
    fn attachment_s3_origin_requires_exact_https_host_and_port() -> Result<(), AppError> {
        let trusted =
            AttachmentS3Origin(url::Url::parse("https://s3.example.invalid:9443")?.origin());
        assert!(
            trusted
                .check("https://s3.example.invalid:9443/fixture?list-type=2")
                .is_ok()
        );
        for denied in [
            "http://s3.example.invalid:9443/fixture",
            "https://s3.example.invalid/fixture",
            "https://different.example.invalid:9443/fixture",
            "https://user@s3.example.invalid:9443/fixture",
        ] {
            assert!(trusted.check(denied).is_err());
        }
        Ok(())
    }

    #[tokio::test]
    async fn attachment_s3_sdk_rejects_unapproved_origin_before_transmission()
    -> Result<(), AppError> {
        use aws_sdk_s3::config::{BehaviorVersion, Credentials, Region, retry::RetryConfig};
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let client = aws_sdk_s3::Client::from_conf(
            aws_sdk_s3::Config::builder()
                .behavior_version(BehaviorVersion::latest())
                .endpoint_url(format!("https://{}", listener.local_addr()?))
                .force_path_style(true)
                .interceptor(AttachmentS3Origin(
                    url::Url::parse("https://s3.example.invalid")?.origin(),
                ))
                .region(Region::new("us-east-1"))
                .credentials_provider(Credentials::new("fixture", "fixture", None, None, "test"))
                .retry_config(RetryConfig::disabled())
                .build(),
        );
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::select! {
                biased;
                _ = listener.accept() => Err("An unapproved credential-bearing request opened a connection"),
                result = client.list_objects_v2().bucket("fixture").send() => Ok(result),
            }
        })
        .await??;
        let error = match result {
            Err(error) => error,
            Ok(_) => return Err("The SDK accepted an unapproved origin".into()),
        };
        assert!(
            aws_sdk_s3::error::DisplayErrorContext(&error)
                .to_string()
                .contains("Attachment storage request did not use the deployment origin")
        );
        Ok(())
    }

    fn smtp(values: &[(&'static str, &str)]) -> Result<Option<MailConfig>, AppError> {
        MailConfig::load_with(|name| {
            Ok(values
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned()))
        })
    }

    #[test]
    fn smtp_is_optional_secure_and_rejects_partial_or_invalid_configuration() -> Result<(), AppError>
    {
        assert!(smtp(&[])?.is_none());
        let base = [
            ("CHAPCHOO_SMTP_SENDER", "sender@example.invalid"),
            ("CHAPCHOO_SMTP_HOST", "smtp.example.invalid"),
        ];
        let config = smtp(&base)?.ok_or("Expected SMTP config")?;
        assert_eq!(config.port, 587);
        assert_eq!(config.security, chapchoo_mail::SmtpSecurity::StartTls);
        assert!(config.credentials.is_none());
        for (name, value) in [
            ("CHAPCHOO_SMTP_PORT", "0"),
            ("CHAPCHOO_SMTP_PORT", "65536"),
            ("CHAPCHOO_SMTP_PORT", "-1"),
            ("CHAPCHOO_SMTP_TLS", "opportunistic"),
            ("CHAPCHOO_SMTP_TLS", "loopback-plaintext"),
            ("CHAPCHOO_SMTP_USERNAME", "fixture-user"),
            ("CHAPCHOO_SMTP_PASSWORD", "fixture-password"),
        ] {
            let mut values = base.to_vec();
            values.push((name, value));
            assert!(smtp(&values).is_err());
        }
        assert!(smtp(&base[..1]).is_err());
        let mut implicit = base.to_vec();
        implicit.push(("CHAPCHOO_SMTP_TLS", "implicit"));
        assert_eq!(smtp(&implicit)?.ok_or("Expected SMTP config")?.port, 465);
        implicit.extend([
            ("CHAPCHOO_SMTP_USERNAME", "fixture-user"),
            ("CHAPCHOO_SMTP_PASSWORD", "fixture-password"),
        ]);
        let authenticated = smtp(&implicit)?.ok_or("Expected SMTP config")?;
        assert!(authenticated.credentials.is_some());
        assert!(!format!("{authenticated:?}").contains("fixture-password"));
        Ok(())
    }

    fn web(public: &str, listen: &str, backend: &str) -> Result<WebConfig, AppError> {
        Ok(WebConfig::parse(
            WebApp::General,
            listen.parse()?,
            public,
            backend,
            Path::new("/owned-bundle"),
        )?)
    }

    #[test]
    fn web_transport_matches_actual_listener_and_compiled_path_policy() -> Result<(), AppError> {
        for (public, listen) in [
            ("http://localhost:3003", "127.0.0.1:3003"),
            ("http://127.0.0.2:3003/app", "127.0.0.1:3003"),
            ("http://[::1]:3003/app/", "[::1]:3003"),
            ("https://web.example.invalid/app", "0.0.0.0:3003"),
        ] {
            let config = web(public, listen, "https://rpc.example.invalid")?;
            assert!(config.node.ends_with("runtime/bin/node"));
            assert!(
                config
                    .script
                    .ends_with("web/general/typescript/apps/web/server.mjs")
            );
        }
        assert_eq!(
            web(
                "http://localhost:3003/app/",
                "127.0.0.1:3003",
                "http://127.0.0.1:50051"
            )?
            .health_path(),
            "/app/health"
        );
        Ok(())
    }

    #[test]
    fn unsafe_web_origins_binds_and_client_endpoints_fail_before_launch() {
        for (public, listen, backend) in [
            (
                "http://example.invalid",
                "127.0.0.1:3003",
                "http://localhost:50051",
            ),
            (
                "http://localhost:3003",
                "0.0.0.0:3003",
                "http://localhost:50051",
            ),
            (
                "http://localhost:3003",
                "127.0.0.1:0",
                "http://localhost:50051",
            ),
            (
                "https://web.example.invalid/a//b",
                "0.0.0.0:3003",
                "http://localhost:50051",
            ),
            (
                "https://web.example.invalid/%2f",
                "0.0.0.0:3003",
                "http://localhost:50051",
            ),
            (
                "https://web.example.invalid/a;b",
                "0.0.0.0:3003",
                "http://localhost:50051",
            ),
            (
                "https://user:secret@web.example.invalid",
                "0.0.0.0:3003",
                "http://localhost:50051",
            ),
            (
                "https://web.example.invalid?key=value",
                "0.0.0.0:3003",
                "http://localhost:50051",
            ),
            (
                "https://web.example.invalid",
                "0.0.0.0:3003",
                "http://rpc.example.invalid/path",
            ),
            (
                "https://web.example.invalid",
                "0.0.0.0:3003",
                "http://user:secret@rpc.example.invalid",
            ),
        ] {
            assert!(web(public, listen, backend).is_err());
        }
    }

    #[test]
    fn bundled_webs_link_resolved_public_urls_without_peer_backend_access() -> Result<(), AppError>
    {
        let general = web(
            "http://localhost:3003",
            "127.0.0.1:3003",
            "http://127.0.0.1:50051",
        )?;
        let admin = WebConfig::parse(
            WebApp::Admin,
            "127.0.0.1:3004"
                .parse()
                .map_err(|_| ConfigError::WebArtifacts)?,
            "http://localhost:3004",
            "http://127.0.0.1:50052",
            Path::new("/owned-installation"),
        )?;
        let general_url = general.public_url.clone();
        let admin_url = admin.public_url.clone();
        let admin_backend = admin.backend_url.clone();
        let mut standalone = vec![admin];
        link_selected_webs(&mut standalone);
        assert!(standalone[0].peer_web_url.is_none());
        standalone.push(general);
        link_selected_webs(&mut standalone);
        assert_eq!(standalone[0].peer_web_url, Some(general_url));
        assert_eq!(standalone[1].peer_web_url, Some(admin_url));
        assert_eq!(standalone[0].backend_url, admin_backend);
        let explicit = Some(navigation_endpoint(
            "https://separate.example.invalid/app",
            WebApp::General.public_variable(),
        )?);
        standalone[0].peer_web_url = explicit.clone();
        link_selected_webs(&mut standalone);
        assert_eq!(standalone[0].peer_web_url, explicit);
        Ok(())
    }

    #[test]
    fn web_environment_does_not_inherit_backend_or_preload_authority() -> Result<(), AppError> {
        let mut config = web(
            "http://localhost:3003",
            "127.0.0.1:3003",
            "http://127.0.0.1:50051",
        )?;
        config.app = WebApp::Admin;
        config.peer_web_url = Some(navigation_endpoint(
            "https://example.invalid/app",
            WebApp::General.public_variable(),
        )?);
        let parent = [
            ("PATH", "/usr/bin:/bin"),
            ("HOME", "/owned-home"),
            ("NODE_EXTRA_CA_CERTS", "/public-certs/fixture-ca.pem"),
            ("CHAPCHOO_POSTGRES_URL", "database-canary"),
            ("CHAPCHOO_SECRET_KEY", "key-canary"),
            ("CHAPCHOO_SETUP_PROOF", "proof-canary"),
            ("CHAPCHOO_GENERAL_BACKEND_URL", "http://general-api.invalid"),
            (
                DESKTOP_CLIENT_API_URL,
                "https://desktop-client.example.invalid",
            ),
            (
                DESKTOP_CONTROL_API_URL,
                "https://desktop-control.example.invalid",
            ),
            ("AWS_SECRET_ACCESS_KEY", "aws-canary"),
            ("CHAPCHOO_SMTP_PASSWORD", "smtp-canary"),
            ("NODE_OPTIONS", "--require untrusted-preload"),
            ("NODE_TLS_REJECT_UNAUTHORIZED", "0"),
            ("LD_PRELOAD", "untrusted-native-preload"),
            ("HOSTNAME", "untrusted-inherited-bind"),
        ]
        .map(|(name, value)| (OsString::from(name), OsString::from(value)));
        let environment: HashMap<_, _> = web_environment(&config, parent.clone())
            .into_iter()
            .collect();
        for name in [
            "CHAPCHOO_POSTGRES_URL",
            "CHAPCHOO_SECRET_KEY",
            "CHAPCHOO_SETUP_PROOF",
            "CHAPCHOO_GENERAL_BACKEND_URL",
            DESKTOP_CLIENT_API_URL,
            DESKTOP_CONTROL_API_URL,
            "AWS_SECRET_ACCESS_KEY",
            "CHAPCHOO_SMTP_PASSWORD",
            "NODE_OPTIONS",
            "NODE_TLS_REJECT_UNAUTHORIZED",
            "LD_PRELOAD",
        ] {
            assert!(!environment.contains_key(OsStr::new(name)));
        }
        assert_eq!(
            environment.get(OsStr::new("HOSTNAME")),
            Some(&OsString::from("127.0.0.1"))
        );
        assert_eq!(
            environment.get(OsStr::new("PORT")),
            Some(&OsString::from("3003"))
        );
        assert!(environment.contains_key(OsStr::new("NODE_EXTRA_CA_CERTS")));
        assert_eq!(
            environment.get(OsStr::new("CHAPCHOO_GENERAL_WEB_URL")),
            Some(&OsString::from("https://example.invalid/app"))
        );
        config.app = WebApp::General;
        let general: HashMap<_, _> = web_environment(&config, parent).into_iter().collect();
        assert_eq!(
            general.get(OsStr::new(DESKTOP_CLIENT_API_URL)),
            Some(&OsString::from("https://desktop-client.example.invalid"))
        );
        assert_eq!(
            general.get(OsStr::new(DESKTOP_CONTROL_API_URL)),
            Some(&OsString::from("https://desktop-control.example.invalid")),
        );
        let unpublished: HashMap<_, _> = web_environment(
            &config,
            [(OsString::from(DESKTOP_CLIENT_API_URL), OsString::new())],
        )
        .into_iter()
        .collect();
        assert_eq!(
            unpublished.get(OsStr::new(DESKTOP_CLIENT_API_URL)),
            Some(&OsString::new())
        );
        for value in [
            "http://remote.invalid",
            "https://example.invalid/a//b",
            "https://example.invalid/%2f",
            "https://example.invalid/a;b",
            "https://user:secret@example.invalid",
        ] {
            assert!(navigation_endpoint(value, WebApp::General.public_variable()).is_err());
        }
        Ok(())
    }

    #[test]
    fn cli_retains_backend_selection_and_explicitly_admits_web_only() -> Result<(), AppError> {
        let cli = Cli::try_parse_from(["chapchoo", "serve", "--groups", "--web", "general"])?;
        match cli.command {
            Command::Serve(options) => {
                assert!(options.groups.is_empty());
                assert_eq!(options.web, Some(WebSelection::General));
            }
            _ => return Err("Expected selected component command".into()),
        }
        assert!(Cli::try_parse_from(["chapchoo", "serve", "--web", "unknown"]).is_err());
        Ok(())
    }
}
