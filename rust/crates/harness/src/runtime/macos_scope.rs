//! Kernel-observed Darwin root and process identities held by the live Rust owner.
use crate::{Error, NativeStorage};
use libproc::{
    bsd_info::BSDInfo,
    proc_pid::pidinfo,
    processes::{ProcFilter, pids_by_type},
};
use nix::{
    errno::Errno,
    sys::{
        event::{EvFlags, EventFilter, FilterFlag, KEvent, Kqueue},
        signal::{Signal, kill},
        time::TimeSpec,
    },
    unistd::{Pid, getpid, getuid},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{task::JoinHandle, time::Instant};
use tokio_util::sync::CancellationToken;

const MAX_OWNED: usize = 1024;
const ZOMBIE: u32 = 5;
const STOPPED: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    pid: u32,
    started_seconds: u64,
    started_microseconds: u64,
}

impl Identity {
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

struct Witness {
    root: Identity,
    members: BTreeMap<u32, Identity>,
}

impl Witness {
    fn discover(&mut self) -> Result<Vec<Identity>, Error> {
        let pids = pids_by_type(ProcFilter::ByUID {
            uid: getuid().as_raw(),
        })
        .map_err(|_| Error::RetirementUnknown)?;
        let mut snapshot: BTreeMap<_, _> = pids
            .into_iter()
            .filter_map(|pid| process(pid).map(|info| (pid, info)))
            .collect();
        for member in self.members.values() {
            if let std::collections::btree_map::Entry::Vacant(entry) = snapshot.entry(member.pid)
                && let Some(info) = member.live()
            {
                entry.insert(info);
            }
        }
        let mut active: BTreeSet<_> = self
            .members
            .values()
            .filter_map(|member| {
                snapshot
                    .get(&member.pid)
                    .filter(|info| Identity::of(info) == *member)
                    .map(|_| member.pid)
            })
            .collect();
        let in_original_group = |pid: &u32| {
            snapshot
                .get(pid)
                .is_some_and(|info| info.pbi_pgid == self.root.pid)
        };
        loop {
            let original_group_is_owned = active.iter().any(in_original_group);
            let old_len = active.len();
            for (pid, info) in &snapshot {
                if active.contains(&info.pbi_ppid)
                    || (original_group_is_owned && in_original_group(pid))
                {
                    active.insert(*pid);
                }
            }
            if active.len() == old_len {
                break;
            }
        }
        let live = active
            .iter()
            .filter_map(|pid| snapshot.get(pid).map(Identity::of))
            .collect::<Vec<_>>();
        // Without a retained live group member, a reused group number alone
        // provides no authority to signal its processes.
        if !active.iter().any(in_original_group) && snapshot.keys().any(in_original_group) {
            return Err(Error::RetirementUnknown);
        }
        let added = live
            .iter()
            .filter(|member| !self.members.contains_key(&member.pid))
            .count();
        if self.members.len() + added > MAX_OWNED {
            return Err(Error::RetirementUnknown);
        }
        for member in &live {
            self.members.insert(member.pid, *member);
        }
        Ok(live)
    }
}

/// Start a trusted trampoline in a fresh process group. It waits before
/// executing any Codex code, so the kernel watch is already attached.
pub(super) fn command(storage: &NativeStorage, executable: &Path) -> tokio::process::Command {
    let mut command = storage.command(Path::new("/bin/sh"));
    command
        .args(["-c", r#"kill -STOP $$; exec "$@""#, "chapchoo-codex"])
        .arg(executable)
        .process_group(0);
    command
}

pub(super) struct MacScope {
    current: Option<Arc<Mutex<Witness>>>,
    events: Option<Kqueue>,
    stop: CancellationToken,
    observer: Option<JoinHandle<()>>,
    uncertain: bool,
}

impl MacScope {
    pub(super) fn new() -> Self {
        Self {
            current: None,
            events: None,
            stop: CancellationToken::new(),
            observer: None,
            uncertain: false,
        }
    }

    pub(super) async fn track(&mut self, pid: u32) -> Result<(), Error> {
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
            FilterFlag::NOTE_FORK | FilterFlag::NOTE_EXIT,
            0,
            0,
        );
        events
            .kevent(&[registration], &mut [], None)
            .map_err(|_| Error::RetirementUnknown)?;
        if root.live().is_none_or(|info| info.pbi_status != STOPPED) {
            return Err(Error::Process);
        }
        let witness = Arc::new(Mutex::new(Witness {
            root,
            members: BTreeMap::from([(pid, root)]),
        }));
        self.events = Some(events);
        self.current = Some(witness.clone());
        let stop = self.stop.clone();
        self.observer = Some(tokio::spawn(async move {
            let mut cadence = tokio::time::interval(Duration::from_millis(150));
            cadence.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    () = stop.cancelled() => return,
                    _ = cadence.tick() => {
                        let witness = witness.clone();
                        if tokio::task::spawn_blocking(move || {
                            if let Ok(mut witness) = witness.lock() {
                                let _ = witness.discover();
                            }
                        }).await.is_err() {
                            return;
                        }
                    }
                }
            }
        }));
        signal(root, Signal::SIGCONT)?;
        self.uncertain = false;
        Ok(())
    }

    pub(super) async fn retire(&mut self) -> Result<(), Error> {
        self.stop.cancel();
        if let Some(task) = self.observer.take() {
            task.await.map_err(|_| Error::RetirementUnknown)?;
        }
        if let Some(current) = &self.current {
            retire_observed(current).await?;
        }
        if let Some(events) = self.events.take() {
            // Darwin reports that the root forked without identifying every
            // child. Once a fork happened, a scan cannot rule out a detached
            // descendant. Terminate observed processes and preserve uncertainty.
            self.uncertain = self.uncertain || !root_exited_without_fork(&events);
        }
        if self.uncertain {
            return Err(Error::RetirementUnknown);
        }
        Ok(())
    }
}

fn root_exited_without_fork(queue: &Kqueue) -> bool {
    let mut events = [KEvent::new(
        0,
        EventFilter::EVFILT_PROC,
        EvFlags::empty(),
        FilterFlag::empty(),
        0,
        0,
    ); 2];
    let wait = TimeSpec::from(Duration::ZERO);
    match queue.kevent(&[], &mut events, Some(*wait.as_ref())) {
        Ok(count) => {
            let events = &events[..count];
            events
                .iter()
                .any(|value| value.fflags().contains(FilterFlag::NOTE_EXIT))
                && events.iter().all(|value| {
                    !value.fflags().contains(FilterFlag::NOTE_FORK)
                        && !value.flags().contains(EvFlags::EV_ERROR)
                })
        }
        Err(_) => false,
    }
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

async fn retire_observed(witness: &Mutex<Witness>) -> Result<(), Error> {
    let started = Instant::now();
    let mut empty_once = false;
    while started.elapsed() < Duration::from_secs(5) {
        let live = witness
            .lock()
            .map_err(|_| Error::RetirementUnknown)?
            .discover();
        match live {
            Ok(live) if live.is_empty() => {
                if empty_once {
                    return Ok(());
                }
                empty_once = true;
            }
            Ok(live) => {
                empty_once = false;
                let how = if started.elapsed() < Duration::from_secs(1) {
                    Signal::SIGTERM
                } else {
                    Signal::SIGKILL
                };
                for identity in live.into_iter().rev() {
                    signal(identity, how)?;
                }
            }
            Err(Error::RetirementUnknown) => empty_once = false,
            Err(error) => return Err(error),
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(Error::RetirementUnknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;
    use tokio::process::Child;

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    async fn start(
        scope: &mut MacScope,
        storage: &NativeStorage,
        forks: bool,
    ) -> TestResult<Child> {
        let mut command = command(
            storage,
            Path::new(if forks { "/bin/sh" } else { "/bin/sleep" }),
        );
        if forks {
            command.args(["-c", "/bin/sleep 60 & wait"]);
        } else {
            command.arg("60");
        }
        let child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        scope.track(child.id().ok_or("Missing process")?).await?;
        Ok(child)
    }

    #[tokio::test]
    async fn retires_only_observed_processes_and_preserves_an_uncertain_scope() -> TestResult {
        let root = tempfile::tempdir()?;
        let root = root.path().canonicalize()?;
        let first = NativeStorage::open_local_agent(&root, "first")?;
        let second = NativeStorage::open_local_agent(&root, "second")?;
        let mut first_scope = MacScope::new();
        let mut second_scope = MacScope::new();
        let mut first_child = start(&mut first_scope, &first, false).await?;
        let mut second_child = start(&mut second_scope, &second, true).await?;
        first_scope.retire().await?;
        first_child.wait().await?;
        assert!(second_child.try_wait()?.is_none());
        let witness = second_scope
            .current
            .clone()
            .ok_or("Missing process scope")?;
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if witness.lock().is_ok_and(|live| live.members.len() >= 2) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await?;
        assert!(matches!(
            second_scope.retire().await,
            Err(Error::RetirementUnknown)
        ));
        second_child.wait().await?;
        assert!(
            witness
                .lock()
                .map_err(|_| "Scope failed")?
                .members
                .values()
                .all(|process| process.live().is_none())
        );
        assert!(matches!(
            second_scope.retire().await,
            Err(Error::RetirementUnknown)
        ));
        Ok(())
    }
}
