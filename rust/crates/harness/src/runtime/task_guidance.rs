//! Local materialization of the server's versioned task skill.

use crate::Error;
use sha2::{Digest, Sha256};
use std::{
    fmt, fs,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub(super) const NAME: &str = "chapchoo-agent-tasks";
const FILE: &str = "SKILL.md";
const LIMIT: usize = 16 * 1024;
const SETUP_BUDGET: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
pub(super) struct TaskInput<'a> {
    pub operation: &'a str,
    pub skill: &'a Path,
}

#[derive(Clone, PartialEq, Eq)]
pub struct TaskGuidance {
    revision: u32,
    content: String,
    hash: [u8; 32],
}

impl fmt::Debug for TaskGuidance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("TaskGuidance([REDACTED])")
    }
}

impl TaskGuidance {
    pub fn new(revision: u32, content: String, hash: [u8; 32]) -> Result<Self, Error> {
        if revision == 0
            || content.len() > LIMIT
            || content.contains('\0')
            || !content.starts_with("---\nname: chapchoo-agent-tasks\n")
            || <[u8; 32]>::from(Sha256::digest(content.as_bytes())) != hash
        {
            return Err(Error::Integrity);
        }
        Ok(Self {
            revision,
            content,
            hash,
        })
    }
}

pub(super) struct ManagedSkill {
    directory: PathBuf,
    launch: Arc<tempfile::TempDir>,
    material: TaskGuidance,
    identity: (u64, u64),
}

impl ManagedSkill {
    /// Stage the complete version in this launch's private runtime area.
    fn stage(launch: Arc<tempfile::TempDir>, material: TaskGuidance) -> Result<Self, Error> {
        fn write(path: &Path, content: &str) -> std::io::Result<(u64, u64)> {
            let mut file = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(path)?;
            file.write_all(content.as_bytes())?;
            file.sync_all()?;
            let metadata = file.metadata()?;
            Ok((metadata.dev(), metadata.ino()))
        }
        let staged = tempfile::Builder::new()
            .prefix(&format!("task-guidance-v{}-", material.revision))
            .tempdir_in(launch.path())
            .map_err(|_| crate::Error::Storage)?;
        let directory = staged.path().join(NAME);
        fs::DirBuilder::new()
            .recursive(false)
            .create(&directory)
            .map_err(|_| crate::Error::Storage)?;
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
            .map_err(|_| crate::Error::Storage)?;
        let identity =
            write(&directory.join(FILE), &material.content).map_err(|_| crate::Error::Storage)?;
        let skill = Self {
            directory: staged.keep(),
            launch,
            material,
            identity,
        };
        skill.verify()?;
        Ok(skill)
    }

    fn matches(&self, bundle: &TaskGuidance) -> bool {
        &self.material == bundle
    }

    pub(super) fn root(&self) -> &Path {
        &self.directory
    }

    pub(super) fn path(&self) -> PathBuf {
        self.root().join(NAME).join(FILE)
    }

    pub(super) async fn verify_on_disk(self: &Arc<Self>) -> Result<(), Error> {
        let skill = self.clone();
        tokio::task::spawn_blocking(move || skill.verify())
            .await
            .map_err(|_| Error::Storage)?
    }

    fn verify(&self) -> Result<(), Error> {
        use rustix::fs::{Mode, OFlags, open, openat};
        let directory_flags =
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let root = open(self.root(), directory_flags, Mode::empty()).map_err(|_| Error::Storage)?;
        let directory =
            openat(&root, NAME, directory_flags, Mode::empty()).map_err(|_| Error::Storage)?;
        let file = fs::File::from(
            openat(
                &directory,
                FILE,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| Error::Storage)?,
        );
        let metadata = file.metadata().map_err(|_| Error::Storage)?;
        if !metadata.is_file()
            || metadata.uid() != nix::unistd::geteuid().as_raw()
            || metadata.mode() & 0o077 != 0
            || metadata.nlink() != 1
            || (metadata.dev(), metadata.ino()) != self.identity
        {
            return Err(Error::Integrity);
        }
        let mut bytes = Vec::new();
        file.take(LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Storage)?;
        if bytes.len() != self.material.content.len()
            || <[u8; 32]>::from(Sha256::digest(&bytes)) != self.material.hash
        {
            return Err(Error::Integrity);
        }
        Ok(())
    }
}

impl Drop for ManagedSkill {
    fn drop(&mut self) {
        let directory = std::mem::take(&mut self.directory);
        let launch = self.launch.clone();
        let cleanup = move || {
            let _ = fs::remove_dir_all(directory);
            drop(launch);
        };
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn_blocking(cleanup);
        } else {
            cleanup();
        }
    }
}

pub(super) async fn apply_during_setup(live: &mut super::Live, deadline: tokio::time::Instant) {
    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
    // Leave at least one budget for the required setup and its confirmation.
    if remaining < SETUP_BUDGET * 2 {
        return;
    }
    let _ = tokio::time::timeout(SETUP_BUDGET, apply(live)).await;
}

pub(super) async fn apply(live: &mut super::Live) -> Result<(), Error> {
    use super::session::Session;

    let Some(material) = &live.task_guidance else {
        return Ok(());
    };
    let Some(Session::AppServer(thread)) = &live.session else {
        return Err(Error::NotAdmitted);
    };
    if let Some(skill) = &live.task_skill
        && skill.matches(material)
        && skill.verify_on_disk().await.is_ok()
    {
        return Ok(());
    }
    if live.observations.current()?.work.is_some() {
        return Err(Error::NotAdmitted);
    }
    // The filesystem operation may finish after its bounded caller exits.
    let launch = live.launch.clone();
    let material = material.clone();
    let skill = Arc::new(
        tokio::task::spawn_blocking(move || ManagedSkill::stage(launch, material))
            .await
            .map_err(|_| Error::Storage)??,
    );
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        thread.verify_task_skill(&skill),
    )
    .await
    .map_err(|_| Error::Protocol)??;
    live.task_skill = Some(skill);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tampered_guidance_is_rejected_and_a_fresh_version_can_be_staged()
    -> Result<(), Box<dyn std::error::Error>> {
        let launch = Arc::new(tempfile::tempdir()?);
        let content = "---\nname: chapchoo-agent-tasks\ndescription: Fixture\n---\nTest guidance.";
        let hash = Sha256::digest(content.as_bytes()).into();
        let material = TaskGuidance::new(1, content.to_owned(), hash)?;
        let first = ManagedSkill::stage(launch.clone(), material.clone())?;
        first.verify()?;
        fs::write(first.path(), "Modified.")?;
        assert!(matches!(first.verify(), Err(Error::Integrity)));

        let repaired = ManagedSkill::stage(launch.clone(), material)?;
        repaired.verify()?;
        assert_ne!(first.path(), repaired.path());
        assert_eq!(fs::read_to_string(first.path())?, "Modified.");

        let target = launch.path().join("user-skill");
        fs::write(&target, content)?;
        fs::remove_file(repaired.path())?;
        std::os::unix::fs::symlink(&target, repaired.path())?;
        assert!(repaired.verify().is_err());
        assert_eq!(fs::read_to_string(target)?, content);
        Ok(())
    }
}
