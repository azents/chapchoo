//! Kernel proof for the exact Codex App Server process owned by Standalone.
use crate::{Error, NativeStorage};
use libproc::{bsd_info::BSDInfo, proc_pid::pidinfo};
use nix::{
    errno::Errno,
    sys::{
        event::{EvFlags, EventFilter, FilterFlag, KEvent, Kqueue},
        signal::{Signal, kill},
        time::TimeSpec,
    },
    unistd::{Pid, getpid, getuid},
};
use std::{path::Path, time::Duration};
use tokio::time::{Instant, timeout};

const ZOMBIE: u32 = 5;
const STOPPED: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Identity {
    pid: u32,
    started_seconds: u64,
    started_microseconds: u64,
}

impl Identity {
    pub fn current() -> Result<Self, Error> {
        Self::for_pid(std::process::id())
    }

    pub(super) fn for_pid(pid: u32) -> Result<Self, Error> {
        process(pid)
            .map(|info| Self::of(&info))
            .ok_or(Error::RetirementUnknown)
    }

    pub(super) fn contains(self, pid: u32) -> bool {
        let Some(peer) = process(pid) else {
            return false;
        };
        let peer = Self::of(&peer);
        let mut current = peer;
        for _ in 0..64 {
            let Some(info) = current.live() else {
                return false;
            };
            if current == self {
                return peer.live().is_some();
            }
            let Ok(parent) = Self::for_pid(info.pbi_ppid) else {
                return false;
            };
            if (parent.started_seconds, parent.started_microseconds)
                > (current.started_seconds, current.started_microseconds)
            {
                return false;
            }
            current = parent;
        }
        false
    }

    /// A missing PID or a different birth time proves this particular process
    /// is gone. A permissions or inspection failure proves nothing.
    pub fn exited(self) -> bool {
        let Ok(pid) = i32::try_from(self.pid) else {
            return false;
        };
        if pid <= 0 {
            return false;
        }
        match pidinfo::<BSDInfo>(pid, 0) {
            Ok(info) => info.pbi_status == ZOMBIE || Self::of(&info) != self,
            Err(_) => kill(Pid::from_raw(pid), None) == Err(Errno::ESRCH),
        }
    }

    fn of(info: &BSDInfo) -> Self {
        Self {
            pid: info.pbi_pid,
            started_seconds: info.pbi_start_tvsec,
            started_microseconds: info.pbi_start_tvusec,
        }
    }

    fn live(self) -> Option<BSDInfo> {
        process(self.pid).filter(|info| Self::of(info) == self)
    }
}

fn process(pid: u32) -> Option<BSDInfo> {
    let pid = i32::try_from(pid).ok()?;
    pidinfo::<BSDInfo>(pid, 0)
        .ok()
        .filter(|info| info.pbi_uid == getuid().as_raw() && info.pbi_status != ZOMBIE)
}

/// Start a trusted trampoline that waits until the kernel is watching its exit.
pub(super) fn command(
    storage: &NativeStorage,
    executable: &Path,
) -> Result<tokio::process::Command, Error> {
    let mut command = storage.command(Path::new("/bin/sh"))?;
    command
        .args(["-c", r#"kill -STOP $$; exec "$@""#, "chapchoo-codex"])
        .arg(executable)
        .process_group(0);
    Ok(command)
}

pub(super) struct MacScope {
    child: Option<(Identity, Kqueue)>,
    uncertain: bool,
}

impl MacScope {
    pub(super) fn new() -> Self {
        Self {
            child: None,
            uncertain: false,
        }
    }

    pub(super) async fn track(
        &mut self,
        pid: u32,
        storage: &NativeStorage,
        expires_at: Instant,
    ) -> Result<(), Error> {
        self.uncertain = true;
        let deadline = Instant::now() + Duration::from_secs(2);
        let root = loop {
            let info = process(pid).ok_or(Error::Process)?;
            if i32::try_from(info.pbi_ppid) != Ok(getpid().as_raw()) || info.pbi_pgid != pid {
                return Err(Error::Process);
            }
            if info.pbi_status == STOPPED {
                break Identity::of(&info);
            }
            if Instant::now() >= deadline {
                return Err(Error::Process);
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        let events = Kqueue::new().map_err(|_| Error::RetirementUnknown)?;
        rustix::io::fcntl_setfd(&events, rustix::io::FdFlags::CLOEXEC)
            .map_err(|_| Error::RetirementUnknown)?;
        let registration = KEvent::new(
            usize::try_from(pid).map_err(|_| Error::Process)?,
            EventFilter::EVFILT_PROC,
            EvFlags::EV_ADD | EvFlags::EV_CLEAR,
            FilterFlag::NOTE_EXIT,
            0,
            0,
        );
        events
            .kevent(&[registration], &mut [], None)
            .map_err(|_| Error::RetirementUnknown)?;
        if root.live().is_none_or(|info| info.pbi_status != STOPPED) {
            return Err(Error::Process);
        }
        self.child = Some((root, events));
        // A crash before this durable write leaves only the stopped trampoline.
        // The App Server cannot touch its workspace before registration.
        if let Some(record) = &storage.record_process {
            record(root)?;
        }
        if expires_at <= Instant::now() {
            self.uncertain = false;
            return Err(Error::NotAdmitted);
        }
        signal(root, Signal::SIGCONT)?;
        self.uncertain = false;
        Ok(())
    }

    pub(super) async fn retire(&mut self) -> Result<(), Error> {
        let Some((identity, events)) = &self.child else {
            return if self.uncertain {
                Err(Error::RetirementUnknown)
            } else {
                Ok(())
            };
        };
        // The native protocol has already interrupted the turn and closed its input.
        // Allow the App Server to exit on its own before targeting its exact process.
        if !wait_for_exit(events, Duration::from_secs(1)).await? {
            signal(*identity, Signal::SIGTERM)?;
            if !wait_for_exit(events, Duration::from_secs(1)).await? {
                signal(*identity, Signal::SIGKILL)?;
                if !wait_for_exit(events, Duration::from_secs(3)).await? {
                    return Err(Error::RetirementUnknown);
                }
            }
        }
        self.child = None;
        self.uncertain = false;
        Ok(())
    }
}

async fn wait_for_exit(events: &Kqueue, window: Duration) -> Result<bool, Error> {
    timeout(window, async {
        let mut event = [KEvent::new(
            0,
            EventFilter::EVFILT_PROC,
            EvFlags::empty(),
            FilterFlag::empty(),
            0,
            0,
        )];
        let poll = TimeSpec::from(Duration::ZERO);
        loop {
            let count = events
                .kevent(&[], &mut event, Some(*poll.as_ref()))
                .map_err(|_| Error::RetirementUnknown)?;
            if count != 0 {
                return if event[0].fflags().contains(FilterFlag::NOTE_EXIT)
                    && !event[0].flags().contains(EvFlags::EV_ERROR)
                {
                    Ok(true)
                } else {
                    Err(Error::RetirementUnknown)
                };
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or(Ok(false))
}

fn signal(identity: Identity, signal: Signal) -> Result<(), Error> {
    if identity.live().is_none() {
        return Ok(());
    }
    let pid = i32::try_from(identity.pid).map_err(|_| Error::RetirementUnknown)?;
    match kill(Pid::from_raw(pid), signal) {
        Ok(()) | Err(Errno::ESRCH) => Ok(()),
        Err(_) => Err(Error::RetirementUnknown),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    struct TestProcess(Identity);

    impl Drop for TestProcess {
        fn drop(&mut self) {
            let _ = signal(self.0, Signal::SIGKILL);
        }
    }

    #[tokio::test]
    async fn retires_the_exact_root_and_leaves_its_background_process_running() -> TestResult {
        let root = tempfile::tempdir()?;
        let root = root.path().canonicalize()?;
        let storage = NativeStorage::test_placement(&root, "first", true)?;
        let marker = storage.home().join("background-pid");
        let mut scope = MacScope::new();
        let mut child = command(&storage, Path::new("/bin/sh"))?
            .args([
                "-c",
                r#"/bin/sleep 10 & printf '%s\n' "$!" > "$1"; wait"#,
                "fixture",
            ])
            .arg(&marker)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        scope
            .track(
                child.id().ok_or("Missing process")?,
                &storage,
                Instant::now() + Duration::from_secs(2),
            )
            .await?;
        let process_id = Identity::for_pid(child.id().ok_or("Missing process")?)?;
        assert!(!process_id.exited());
        let background = timeout(Duration::from_secs(3), async {
            loop {
                if let Some(info) = std::fs::read_to_string(&marker)
                    .ok()
                    .and_then(|value| value.trim().parse().ok())
                    .and_then(process)
                {
                    break TestProcess(Identity::of(&info));
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await?;
        scope.retire().await?;
        child.wait().await?;
        assert!(process_id.exited());
        assert!(background.0.live().is_some());
        scope.retire().await?;
        Ok(())
    }
}
