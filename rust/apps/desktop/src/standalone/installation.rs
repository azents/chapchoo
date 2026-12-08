use super::{DesktopError, DesktopResult};
use chapchoo_crypto::{BearerSecret, CredentialCipher, LocalIpcKey, RootKey};
use chapchoo_domain::{DisplaySettings, InvalidDisplaySettings};
use chapchoo_persistence::{Store, prepare_sqlite};
use rustix::fs::{Mode, OFlags};
use security_framework::passwords::{get_generic_password, set_generic_password};
use security_framework_sys::base::errSecItemNotFound;
use std::{
    fs::{self, DirBuilder, File},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};
use zeroize::Zeroizing;

const KEYCHAIN_SERVICE: &str = "io.chapchoo.desktop";
const KEYCHAIN_ACCOUNT: &str = "installation-root";

pub(super) struct Installation {
    pub root: PathBuf,
    pub cache: PathBuf,
    pub store: Store,
    pub lock: File,
    pub ipc_key: LocalIpcKey,
}

impl Installation {
    pub(super) async fn open(path: PathBuf) -> DesktopResult<Self> {
        Self::open_with_key(path, installation_key).await
    }

    pub(super) async fn open_with_key(
        path: PathBuf,
        key: impl FnOnce(bool) -> DesktopResult<RootKey> + Send + 'static,
    ) -> DesktopResult<Self> {
        let (root, cache, database, cipher, lock, ipc_key) =
            tokio::task::spawn_blocking(move || {
                let root = directory(&path)?;
                let cache = directory(&root.join("runtime-cache"))?;
                let lock = private_lock(&root.join("desktop.lock"))?;
                let database = root.join("chapchoo.sqlite3");
                let exists = match fs::symlink_metadata(&database) {
                    Ok(metadata) if metadata.is_file() && metadata.nlink() == 1 => true,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
                    _ => return Err(DesktopError::Storage),
                };
                let key = key(exists)?;
                let ipc_key = key.local_ipc_key().map_err(|_| DesktopError::Keychain)?;
                let cipher =
                    Arc::new(CredentialCipher::new(key).map_err(|_| DesktopError::Storage)?);
                prepare_sqlite(&database, &cipher, display()).map_err(|_| DesktopError::Storage)?;
                Ok::<_, DesktopError>((root, cache, database, cipher, lock, ipc_key))
            })
            .await
            .map_err(|_| DesktopError::Storage)??;
        let store = Store::connect_sqlite(database, cipher).await?;
        Ok(Self {
            root,
            cache,
            store,
            lock,
            ipc_key,
        })
    }
}

pub(super) fn directory(path: &Path) -> DesktopResult<PathBuf> {
    DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(path)
        .map_err(|_| DesktopError::Storage)?;
    let metadata = fs::symlink_metadata(path).map_err(|_| DesktopError::Storage)?;
    if !metadata.is_dir()
        || metadata.uid() != rustix::process::getuid().as_raw()
        || metadata.permissions().mode() & 0o7777 != 0o700
    {
        return Err(DesktopError::Storage);
    }
    fs::canonicalize(path).map_err(|_| DesktopError::Storage)
}

pub(super) fn private_lock(path: &Path) -> DesktopResult<File> {
    let lock = File::from(
        rustix::fs::open(
            path,
            OFlags::CREATE | OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| DesktopError::Storage)?,
    );
    let metadata = lock.metadata().map_err(|_| DesktopError::Storage)?;
    if !metadata.is_file()
        || metadata.nlink() != 1
        || metadata.uid() != rustix::process::getuid().as_raw()
        || metadata.permissions().mode() & 0o7777 != 0o600
    {
        return Err(DesktopError::Storage);
    }
    lock.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => DesktopError::AlreadyOpen,
        std::fs::TryLockError::Error(_) => DesktopError::Storage,
    })?;
    Ok(lock)
}

pub(super) fn installation_key(database_exists: bool) -> DesktopResult<RootKey> {
    let bytes = match get_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT) {
        Ok(bytes) => Zeroizing::new(bytes),
        Err(error) if !database_exists && error.code() == errSecItemNotFound => {
            let random = BearerSecret::generate().map_err(|_| DesktopError::Keychain)?;
            let mut encoded = Zeroizing::new(random.expose().to_owned());
            encoded.push('=');
            set_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT, encoded.as_bytes())
                .map_err(|_| DesktopError::Keychain)?;
            return RootKey::parse(encoded.to_string()).map_err(|_| DesktopError::Keychain);
        }
        Err(_) => return Err(DesktopError::Keychain),
    };
    let encoded = std::str::from_utf8(&bytes).map_err(|_| DesktopError::Keychain)?;
    RootKey::parse(encoded.to_owned()).map_err(|_| DesktopError::Keychain)
}

fn display() -> Result<DisplaySettings, InvalidDisplaySettings> {
    let zone = jiff::tz::TimeZone::system();
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default();
    DisplaySettings::from_locale(&locale, zone.iana_name().unwrap_or("UTC"))
}
