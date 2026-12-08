use super::*;
use chapchoo_domain::ExistingCodexPath;
use std::os::unix::fs::PermissionsExt;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn cache() -> TestResult<(tempfile::TempDir, PathBuf)> {
    let directory = tempfile::tempdir()?;
    let root = fs::canonicalize(directory.path())?;
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
    Ok((directory, root))
}

fn source_archive() -> TestResult<Vec<u8>> {
    let compress = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(compress);
    for (name, payload) in [
        (
            BIN,
            b"#!/bin/sh\nprintf 'codex-cli 0.171.0\\n'\n".as_slice(),
        ),
        ("bin/codex-exec-server", b"exec helper".as_slice()),
        ("bin/codex-code-mode-host", b"code mode helper".as_slice()),
        ("codex-path/rg", b"search helper".as_slice()),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o755);
        header.set_size(payload.len().try_into()?);
        header.set_cksum();
        tar.append_data(&mut header, name, payload)?;
    }
    Ok(tar.into_inner()?.finish()?)
}

#[test]
fn wrong_archive_digest_leaves_cache_empty() -> TestResult {
    let (_directory, root) = cache()?;
    assert!(matches!(
        stage_installation(&root, &source_archive()?, "wrong"),
        Err(Error::Integrity)
    ));
    assert_eq!(root.read_dir()?.count(), 0);
    Ok(())
}

#[test]
fn cache_recovers_a_completed_publication_and_rejects_tampering() -> TestResult {
    let (_directory, root) = cache()?;
    let archive = source_archive()?;
    let digest = sha256(&archive);
    let release = root.join("release");
    let first = stage_installation(&root, &archive, &digest)?;
    let concurrent = stage_installation(&root, &archive, &digest)?;
    assert!(cached_installation(&release, &digest)?.is_none());
    assert_eq!(
        publish(&first, &release, "release", &digest)?,
        release.join(BIN)
    );
    assert_eq!(
        publish(&concurrent, &release, "release", &digest)?,
        release.join(BIN)
    );
    assert_eq!(
        cached_installation(&release, &digest)?,
        Some(release.join(BIN))
    );
    fs::write(release.join("bin/codex-exec-server"), b"changed helper")?;
    assert!(matches!(
        cached_installation(&release, &digest),
        Err(Error::Integrity)
    ));
    Ok(())
}

#[tokio::test]
async fn explicit_local_supply_rejects_missing_versions_and_unrecognized_launchers() -> TestResult {
    let (_directory, root) = cache()?;
    let saved = root.join("saved");
    fs::create_dir(&saved)?;
    let storage = NativeStorage::open(&saved)?;
    let launchers = root.join("bin");
    fs::create_dir(&launchers)?;
    let selected = launchers.join("codex");
    let executable = root.join("installed-codex");
    let supply = HarnessSupply::Existing(ExistingCodexPath::parse(
        selected
            .to_str()
            .ok_or("Non-UTF-8 fixture path")?
            .to_owned(),
    )?);
    let preparer = MacCodexPreparer::new(&root)?;
    assert!(matches!(
        preparer.prepare(&storage, &supply).await,
        Err(Error::CodexExecutableMissing)
    ));
    fs::write(&executable, b"#!/bin/sh\nprintf 'codex-cli 0.171.0\\n'\n")?;
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
    std::os::unix::fs::symlink(&executable, &selected)?;
    assert!(matches!(
        preparer.prepare(&storage, &supply).await,
        Err(Error::Incompatible)
    ));
    fs::copy("/usr/bin/true", &executable)?;
    assert_eq!(local_executable(&selected)?, executable);
    assert!(matches!(
        preparer.prepare(&storage, &supply).await,
        Err(Error::Incompatible)
    ));
    Ok(())
}

#[test]
fn npm_supply_resolves_its_platform_executable_and_never_runs_the_launcher() -> TestResult {
    let (_directory, root) = cache()?;
    let modules = root.join("lib/node_modules/@openai");
    let launcher = modules.join("codex/bin/codex.js");
    fs::create_dir_all(launcher.parent().ok_or("Missing launcher parent")?)?;
    fs::write(&launcher, b"#!/usr/bin/env node\n")?;
    let selected = root.join("codex");
    std::os::unix::fs::symlink(&launcher, &selected)?;
    assert!(matches!(
        local_executable(&selected),
        Err(Error::Incompatible)
    ));

    let (name, target) = if cfg!(target_arch = "aarch64") {
        ("codex-darwin-arm64", "aarch64-apple-darwin")
    } else {
        ("codex-darwin-x64", "x86_64-apple-darwin")
    };
    let platform = modules.join(name);
    let executable = platform.join("vendor").join(target).join(BIN);
    fs::create_dir_all(executable.parent().ok_or("Missing executable parent")?)?;
    fs::write(platform.join("package.json"), b"{}")?;
    fs::write(&executable, b"#!/bin/sh\n")?;
    assert!(matches!(
        local_executable(&selected),
        Err(Error::Incompatible)
    ));
    fs::copy("/usr/bin/true", &executable)?;
    assert_eq!(local_executable(&selected)?, executable);
    Ok(())
}

#[tokio::test]
#[ignore = "requires the pinned Apple Silicon Codex release archive"]
async fn published_release_archive_is_qualified_without_network_or_model_credentials() -> TestResult
{
    let (_directory, root) = cache()?;
    let archive =
        fs::read(std::env::var_os("CHAPCHOO_TEST_MAC_CODEX_ARCHIVE").ok_or("Missing archive")?)?;
    let saved = root.join("saved");
    fs::create_dir(&saved)?;
    let storage = NativeStorage::open(&saved)?;
    let staged = stage_installation(&root, &archive, RELEASE_SHA256)?;
    let staged_executable = staged.path().join("release").join(BIN);
    let installation = MacCodexInstallation::new(staged_executable.clone(), &staged_executable)?;
    qualify(&storage, &installation).await?;
    let name = format!("codex-{CODEX_VERSION}-{RELEASE_SHA256}");
    let executable = publish(&staged, &root.join(&name), &name, RELEASE_SHA256)?;
    let preparer = MacCodexPreparer::new(&root)?;
    assert_eq!(
        preparer
            .prepare(&storage, &HarnessSupply::Managed)
            .await?
            .executable(),
        executable
    );
    Ok(())
}
