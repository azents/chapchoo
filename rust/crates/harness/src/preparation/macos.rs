//! Apple Silicon Codex supply for the local App Server.
use super::{
    CODEX_VERSION, MAX_ARCHIVE, acquisition_client, check_existing_codex, download, file_digests,
    read_version, sha256,
};
use crate::{Error, NativeStorage};
use chapchoo_domain::HarnessSupply;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fmt, fs, io,
    io::Read,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Component, Path, PathBuf},
    sync::Arc,
};
use tokio::sync::Mutex;

#[cfg(test)]
mod tests;

const RELEASE_SHA256: &str = "58c88032ec446e72922d911d8f03773102da20c16a6059cf21f6744bce57f210";
const BIN: &str = "bin/codex";
const RECEIPT: &str = "complete.json";
const MAX_EXTRACTED_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ENTRIES: usize = 256;

/// Resolved native executable qualified for the pinned App Server protocol.
pub struct MacCodexInstallation {
    executable: PathBuf,
    search_path: OsString,
}

impl MacCodexInstallation {
    fn new(executable: PathBuf, selected: &Path) -> Result<Self, Error> {
        Ok(Self {
            executable,
            search_path: crate::runtime::explicit_path(selected)?,
        })
    }

    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Use the same controlled PATH when starting the qualified executable.
    pub fn search_path(&self) -> &OsStr {
        &self.search_path
    }

    pub fn version(&self) -> &'static str {
        CODEX_VERSION
    }
}

impl fmt::Debug for MacCodexInstallation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MacCodexInstallation")
            .field("version", &self.version())
            .finish_non_exhaustive()
    }
}

/// Share one preparer across the Agents of an application installation.
pub struct MacCodexPreparer {
    cache: PathBuf,
    client: reqwest::Client,
    acquisition: Arc<Mutex<()>>,
}

impl fmt::Debug for MacCodexPreparer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MacCodexPreparer([REDACTED])")
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    archive_sha256: String,
    files: BTreeMap<PathBuf, String>,
}

impl MacCodexPreparer {
    /// The composition supplies an owned private cache directory.
    pub fn new(cache: &Path) -> Result<Self, Error> {
        let canonical = fs::canonicalize(cache).map_err(|_| Error::Storage)?;
        let metadata = fs::symlink_metadata(cache).map_err(|_| Error::Storage)?;
        if canonical != cache
            || !metadata.is_dir()
            || metadata.uid() != nix::unistd::getuid().as_raw()
            || metadata.permissions().mode() & 0o7777 != 0o700
        {
            return Err(Error::Storage);
        }
        let redirect = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() == 1
                && attempt.url().scheme() == "https"
                && attempt.url().host_str() == Some("release-assets.githubusercontent.com")
                && attempt.url().port_or_known_default() == Some(443)
                && attempt.url().username().is_empty()
                && attempt.url().password().is_none()
            {
                attempt.follow()
            } else {
                attempt.error("Unexpected Codex release redirect")
            }
        });
        Ok(Self {
            cache: canonical,
            client: acquisition_client(redirect)?,
            acquisition: Arc::new(Mutex::new(())),
        })
    }

    pub async fn prepare(
        &self,
        storage: &NativeStorage,
        supply: &HarnessSupply,
    ) -> Result<MacCodexInstallation, Error> {
        match supply {
            HarnessSupply::Existing(path) => {
                let path = Path::new(path.as_str());
                let executable = local_executable(path)?;
                let installation = MacCodexInstallation::new(executable, path)?;
                qualify(storage, &installation).await?;
                Ok(installation)
            }
            HarnessSupply::Managed => self.prepare_managed(storage).await,
        }
    }

    async fn prepare_managed(
        &self,
        storage: &NativeStorage,
    ) -> Result<MacCodexInstallation, Error> {
        let permit = self.acquisition.clone().lock_owned().await;
        let name = format!("codex-{CODEX_VERSION}-{RELEASE_SHA256}");
        let destination = self.cache.join(&name);
        let selected = destination.clone();
        let (permit, cached) = tokio::task::spawn_blocking(move || {
            cached_installation(&selected, RELEASE_SHA256).map(|result| (permit, result))
        })
        .await
        .map_err(|_| Error::Process)??;
        if let Some(executable) = cached {
            let installation = MacCodexInstallation::new(executable.clone(), &executable)?;
            qualify(storage, &installation).await?;
            return Ok(installation);
        }

        let archive = download(
            &self.client,
            &format!("https://github.com/openai/codex/releases/download/rust-v{CODEX_VERSION}/codex-package-aarch64-apple-darwin.tar.gz"),
            MAX_ARCHIVE,
        )
        .await?;
        let cache = self.cache.clone();
        let (permit, stage) = tokio::task::spawn_blocking(move || {
            stage_installation(&cache, &archive, RELEASE_SHA256).map(|stage| (permit, stage))
        })
        .await
        .map_err(|_| Error::Process)??;
        let staged = stage.path().join("release").join(BIN);
        let installation = MacCodexInstallation::new(staged.clone(), &staged)?;
        qualify(storage, &installation).await?;
        let executable = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            publish(&stage, &destination, &name, RELEASE_SHA256)
        })
        .await
        .map_err(|_| Error::Process)??;
        MacCodexInstallation::new(executable.clone(), &executable)
    }
}

fn local_executable(selected: &Path) -> Result<PathBuf, Error> {
    check_existing_codex(selected)?;
    let entrypoint = fs::canonicalize(selected).map_err(|_| Error::Incompatible)?;
    if is_mach_o(&entrypoint) {
        return Ok(entrypoint);
    }

    // The npm entry point can run Codex as a child. Own the platform binary directly.
    let package = entrypoint
        .parent()
        .and_then(Path::parent)
        .filter(|root| root.ends_with("@openai/codex") && entrypoint.ends_with("bin/codex.js"))
        .ok_or(Error::Incompatible)?;
    let (platform, target) = match std::env::consts::ARCH {
        "aarch64" => ("@openai/codex-darwin-arm64", "aarch64-apple-darwin"),
        "x86_64" => ("@openai/codex-darwin-x64", "x86_64-apple-darwin"),
        _ => return Err(Error::Incompatible),
    };
    let vendor = package
        .ancestors()
        .map(|directory| {
            if directory.ends_with("node_modules") {
                directory.join(platform)
            } else {
                directory.join("node_modules").join(platform)
            }
        })
        .find(|platform_package| platform_package.join("package.json").is_file())
        .map_or_else(|| package.join("vendor"), |root| root.join("vendor"));
    let executable =
        fs::canonicalize(vendor.join(target).join(BIN)).map_err(|_| Error::Incompatible)?;
    if is_mach_o(&executable) {
        Ok(executable)
    } else {
        Err(Error::Incompatible)
    }
}

fn is_mach_o(path: &Path) -> bool {
    let mut magic = [0; 4];
    if !path.is_file()
        || fs::File::open(path)
            .and_then(|mut file| file.read_exact(&mut magic))
            .is_err()
    {
        return false;
    }
    matches!(
        u32::from_be_bytes(magic),
        0xfeed_facf | 0xcffa_edfe | 0xcafe_babe | 0xbeba_feca | 0xcafe_babf | 0xbfba_feca
    )
}

async fn qualify(
    storage: &NativeStorage,
    installation: &MacCodexInstallation,
) -> Result<(), Error> {
    let version = read_version(
        storage,
        storage.command(installation.executable())?,
        installation.search_path().to_owned(),
    )
    .await?;
    if super::compatible_codex(&version) {
        Ok(())
    } else {
        Err(Error::Incompatible)
    }
}

fn cached_installation(root: &Path, digest: &str) -> Result<Option<PathBuf>, Error> {
    match fs::symlink_metadata(root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(metadata) if metadata.is_dir() => {}
        _ => return Err(Error::Integrity),
    }
    let receipt_path = root.join(RECEIPT);
    let info = fs::symlink_metadata(&receipt_path).map_err(|_| Error::Integrity)?;
    if !info.is_file() || info.len() > 64 * 1024 {
        return Err(Error::Integrity);
    }
    let receipt: Receipt =
        serde_json::from_slice(&fs::read(receipt_path).map_err(|_| Error::Integrity)?)
            .map_err(|_| Error::Integrity)?;
    if receipt.archive_sha256 != digest || receipt.files != verified_files(root)? {
        return Err(Error::Integrity);
    }
    Ok(Some(root.join(BIN)))
}

fn verified_files(root: &Path) -> Result<BTreeMap<PathBuf, String>, Error> {
    let files = file_digests(root)?;
    for executable in [
        BIN,
        "bin/codex-exec-server",
        "bin/codex-code-mode-host",
        "codex-path/rg",
    ] {
        let meta = fs::symlink_metadata(root.join(executable)).map_err(|_| Error::Integrity)?;
        if !meta.is_file()
            || meta.permissions().mode() & 0o100 == 0
            || !files.contains_key(Path::new(executable))
        {
            return Err(Error::Integrity);
        }
    }
    if files.values().any(|digest| digest.starts_with("link:")) {
        return Err(Error::Integrity);
    }
    Ok(files)
}

fn stage_installation(
    cache: &Path,
    bytes: &[u8],
    digest: &str,
) -> Result<tempfile::TempDir, Error> {
    if sha256(bytes) != digest {
        return Err(Error::Integrity);
    }
    let stage = tempfile::Builder::new()
        .prefix("preparing-")
        .tempdir_in(cache)
        .map_err(|_| Error::Storage)?;
    let root = stage.path().join("release");
    fs::create_dir(&root).map_err(|_| Error::Storage)?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    let mut size = 0u64;
    for (index, entry) in archive.entries().map_err(|_| Error::Integrity)?.enumerate() {
        let mut entry = entry.map_err(|_| Error::Integrity)?;
        let path = entry.path().map_err(|_| Error::Integrity)?;
        let kind = entry.header().entry_type();
        if index >= MAX_ENTRIES
            || path.as_os_str().is_empty()
            || path.as_ref() == Path::new(RECEIPT)
            || path
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
            || !(kind.is_file() || kind.is_dir())
            || entry.header().mode().map_err(|_| Error::Integrity)? & 0o7000 != 0
        {
            return Err(Error::Integrity);
        }
        size = size
            .checked_add(entry.size())
            .filter(|total| *total <= MAX_EXTRACTED_BYTES)
            .ok_or(Error::Integrity)?;
        if !entry.unpack_in(&root).map_err(|_| Error::Integrity)? {
            return Err(Error::Integrity);
        }
    }
    let files = verified_files(&root)?;
    let receipt = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(root.join(RECEIPT))
        .map_err(|_| Error::Storage)?;
    serde_json::to_writer(
        receipt,
        &Receipt {
            archive_sha256: digest.to_owned(),
            files,
        },
    )
    .map_err(|_| Error::Storage)?;
    sync_tree(&root).map_err(|_| Error::Storage)?;
    Ok(stage)
}

fn sync_tree(path: &Path) -> io::Result<()> {
    let file = fs::File::open(path)?;
    if file.metadata()?.is_dir() {
        for entry in fs::read_dir(path)? {
            sync_tree(&entry?.path())?;
        }
    }
    file.sync_all()
}

fn publish(
    stage: &tempfile::TempDir,
    destination: &Path,
    name: &str,
    digest: &str,
) -> Result<PathBuf, Error> {
    let parent = destination.parent().ok_or(Error::Storage)?;
    let from = fs::File::open(stage.path()).map_err(|_| Error::Storage)?;
    let cache = fs::File::open(parent).map_err(|_| Error::Storage)?;
    match rustix::fs::renameat_with(
        &from,
        "release",
        &cache,
        name,
        rustix::fs::RenameFlags::NOREPLACE,
    ) {
        Ok(()) => cache.sync_all().map_err(|_| Error::Storage)?,
        Err(rustix::io::Errno::EXIST) => {
            return cached_installation(destination, digest)?.ok_or(Error::Integrity);
        }
        Err(_) => return Err(Error::Storage),
    }
    Ok(destination.join(BIN))
}
