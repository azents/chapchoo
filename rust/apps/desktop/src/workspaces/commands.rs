use super::relocation::Review;
use super::*;
use crate::{client::mac_host, standalone::DesktopState};
use chapchoo_persistence::{MacMove, MacMoveAction, MacMoveState};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};

type Reply<T> = std::result::Result<T, &'static str>;
const OFFLINE: &str = "Workspace unavailable. Reconnect the drive and retry.";
const BUSY: &str = "Finish active work and approvals, reconnect all hosting accounts, then retry.";
const INVALID: &str =
    "Choose an empty, writable folder on a local APFS disk, outside the current workspace.";
#[derive(Default)]
pub(crate) struct Controls {
    review: tokio::sync::Mutex<Option<(Instant, Review)>>,
    busy: tokio::sync::Mutex<()>,
}
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Journal {
    id: String,
    groups: Vec<Group>,
    retiring: bool,
    exits: Vec<Exit>,
}
#[derive(Serialize, Deserialize, Clone)]
struct Exit {
    scope: Option<Hosted>,
    agent: String,
    execution: String,
}

// Persist native exit before asking the server to forget the execution.
// While gating, the server may still have a pending or uncertain delivery.
pub(crate) fn allow_retirement(
    data: &Path,
    workspace: &Path,
    agent: &str,
    execution: &str,
    exited: bool,
) -> Result<bool> {
    let mut owner = Owner::load(data)?;
    let tree = owner.tree()?;
    let binding = owner
        .state
        .bindings
        .iter()
        .find(|b| b.agent == agent && tree.path.join(&b.relative) == workspace)
        .ok_or_else(blocked)?;
    tree.verified(&binding.relative)?;
    let scope = binding.hosted.clone();
    let Some(journal) = owner.state.pending.as_mut() else {
        return Ok(true);
    };
    let Some(group) = journal.groups.iter().find(|g| g.scope == scope) else {
        return Ok(true);
    };
    if !journal.retiring
        || !exited
        || group.members.get(agent).and_then(|id| id.as_deref()) != Some(execution)
    {
        return Ok(false);
    }
    journal.exits.push(Exit {
        scope,
        agent: agent.into(),
        execution: execution.into(),
    });
    owner.save()?;
    Ok(true)
}
impl Journal {
    // Reservation and local process registration span two stores. If a
    // reservation is still unaccounted for, roll back Begin without stopping
    // any owner, so ordinary reservation recovery can finish first.
    fn begin_retirement(&mut self, bindings: &[Binding]) -> Reply<()> {
        for group in &self.groups {
            for (agent, expected) in &group.members {
                let Some(expected) = expected else { continue };
                let recorded = bindings
                    .iter()
                    .find(|b| b.hosted == group.scope && &b.agent == agent)
                    .and_then(|b| b.runtime.as_ref());
                if recorded.is_none_or(|r| &r.execution != expected) {
                    return Err(BUSY);
                }
            }
        }
        self.retiring = true;
        Ok(())
    }

    pub(super) fn blocks(&self, scope: &Option<Hosted>) -> bool {
        self.groups.iter().any(|group| &group.scope == scope)
    }
}
#[derive(Serialize, Deserialize, Clone)]
struct Group {
    scope: Option<Hosted>,
    members: BTreeMap<String, Option<String>>,
}
#[derive(Serialize)]
pub(crate) struct Item {
    id: String,
    name: String,
    owner: String,
    path: PathBuf,
}
#[derive(Serialize)]
pub(crate) struct Listing {
    root: PathBuf,
    at_default: bool,
    initialized: bool,
    available: bool,
    items: Vec<Item>,
    retained: Vec<(PathBuf, u64)>,
    interrupted: bool,
    busy: bool,
}
#[derive(Serialize)]
pub(crate) struct Proposal {
    id: String,
    destination: PathBuf,
    bytes: u64,
    count: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Account {
    account_id: String,
    installation_address: String,
}
fn data(app: &AppHandle) -> Reply<PathBuf> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| OFFLINE)?
        .canonicalize()
        .map_err(|_| OFFLINE)
}
async fn blocking<T: Send + 'static>(job: impl FnOnce() -> Result<T> + Send + 'static) -> Reply<T> {
    tokio::task::spawn_blocking(job)
        .await
        .map_err(|_| OFFLINE)?
        .map_err(|_| OFFLINE)
}
impl Owner {
    fn root(&self, data: &Path) -> Result<PathBuf> {
        self.state
            .tree
            .as_ref()
            .map(|t| Ok(t.path.clone()))
            .unwrap_or_else(|| default_root(data))
    }
}
#[tauri::command]
pub(crate) async fn workspace_list(
    app: AppHandle,
    controls: State<'_, Controls>,
) -> Reply<Listing> {
    let data = data(&app)?;
    let busy = controls.busy.try_lock().is_err();
    blocking(move || {
        let owner = Owner::load(&data)?;
        let root = owner.root(&data)?;
        let available = owner
            .state
            .tree
            .as_ref()
            .is_some_and(|t| t.verified(Path::new("")).is_ok());
        let items = owner
            .state
            .bindings
            .iter()
            .map(|b| Item {
                id: hex(&b.reference),
                name: b.name.clone(),
                owner: b.hosted.as_ref().map_or_else(
                    || "This Mac".into(),
                    |s| format!("{} · {}", s.address, s.account),
                ),
                path: root.join(&b.relative),
            })
            .collect();
        let retained = owner
            .state
            .retained
            .iter()
            .map(|r| (r.path.clone(), r.bytes))
            .collect();
        Ok(Listing {
            at_default: root == default_root(&data)?,
            initialized: owner.state.tree.is_some(),
            root,
            items,
            retained,
            available,
            interrupted: owner.state.pending.is_some(),
            busy,
        })
    })
    .await
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|v| format!("{v:02x}")).collect()
}

#[tauri::command]
pub(crate) async fn workspace_preview(
    app: AppHandle,
    agent: Option<String>,
    handle: String,
    account: Option<Account>,
) -> Reply<Option<Item>> {
    let data = data(&app)?;
    blocking(move || {
        let mut owner = Owner::load(&data)?;
        let root = owner.root(&data)?;
        let matches = |b: &Binding| match (&b.hosted, &account) {
            (None, None) => true,
            (Some(h), Some(a)) => h.address == a.installation_address && h.account == a.account_id,
            _ => false,
        };
        if let Some(id) = agent {
            return Ok(owner
                .state
                .bindings
                .iter()
                .find(|b| matches(b) && b.agent == id && b.ready)
                .map(|b| Item {
                    id: hex(&b.reference),
                    name: b.name.clone(),
                    owner: String::new(),
                    path: root.join(&b.relative),
                }));
        }
        let scope = match account.as_ref() {
            Some(a) => owner
                .state
                .bindings
                .iter()
                .find(|b| matches(b))
                .and_then(|b| b.hosted.clone())
                .or_else(|| {
                    Some(Hosted {
                        account: a.account_id.clone(),
                        address: a.installation_address.clone(),
                        server: [0; 16],
                        computer: String::new(),
                    })
                }),
            None => None,
        };
        let path = root.join(owner.state.allocate(&root, &handle, scope.as_ref())?);
        Ok(Some(Item {
            id: String::new(),
            name: handle,
            owner: String::new(),
            path,
        }))
    })
    .await
}
#[tauri::command]
pub(crate) async fn workspace_reveal(app: AppHandle, id: Option<String>) -> Reply<()> {
    let data = data(&app)?;
    blocking(move || {
        let owner = Owner::load(&data)?;
        if owner.state.pending.is_some() {
            return Err(blocked());
        }
        let relative = match id {
            Some(id) => owner
                .state
                .bindings
                .iter()
                .find(|b| b.ready && hex(&b.reference) == id)
                .ok_or_else(blocked)?
                .relative
                .clone(),
            None => PathBuf::new(),
        };
        let tree = owner.tree()?;
        let _held = tree.verified(&relative)?;
        if !std::process::Command::new("/usr/bin/open")
            .arg("-a")
            .arg("Finder")
            .arg(tree.path.join(relative))
            .status()?
            .success()
        {
            return Err(blocked());
        }
        Ok(())
    })
    .await
}
async fn pick(app: &AppHandle) -> Reply<Option<PathBuf>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let selected = objc2::MainThreadMarker::new().and_then(|marker| {
            let panel = objc2_app_kit::NSOpenPanel::openPanel(marker);
            panel.setCanChooseDirectories(true);
            panel.setCanChooseFiles(false);
            panel.setAllowsMultipleSelection(false);
            panel.setCanCreateDirectories(true);
            if panel.runModal() != objc2_app_kit::NSModalResponseOK {
                return None;
            }
            Some(PathBuf::from(panel.URL()?.path()?.to_string()))
        });
        let _ = tx.send(selected);
    })
    .map_err(|_| INVALID)?;
    rx.await.map_err(|_| INVALID)
}
#[tauri::command]
pub(crate) async fn workspace_review(
    app: AppHandle,
    controls: State<'_, Controls>,
    restore: bool,
) -> Reply<Option<Proposal>> {
    let data = data(&app)?;
    let dest = if restore {
        default_root(&data).map_err(|_| OFFLINE)?
    } else if let Some(d) = pick(&app).await? {
        d
    } else {
        return Ok(None);
    };
    let review = blocking(move || Owner::load(&data)?.review(&data, dest))
        .await
        .map_err(|_| INVALID)?;
    let proposal = Proposal {
        id: review.id.clone(),
        destination: review.destination.clone(),
        count: review.count,
        bytes: review.bytes,
    };
    *controls.review.lock().await = Some((Instant::now(), review));
    Ok(Some(proposal))
}
async fn freeze(app: &AppHandle, data: &Path, review: &Review) -> Reply<Journal> {
    let bindings = Owner::load(data).map_err(|_| OFFLINE)?.state.bindings;
    let mut groups = vec![Group {
        scope: None,
        members: BTreeMap::new(),
    }];
    for b in bindings {
        if !groups.iter().any(|g| g.scope == b.hosted) {
            groups.push(Group {
                scope: b.hosted.clone(),
                members: BTreeMap::new(),
            })
        }
        groups
            .iter_mut()
            .find(|g| g.scope == b.hosted)
            .ok_or(OFFLINE)?
            .members
            .insert(b.agent, None);
    }
    let host = app
        .state::<DesktopState>()
        .host()
        .await
        .map_err(|_| OFFLINE)?;
    for group in &mut groups {
        if let Some(s) = &group.scope {
            let remote = mac_host::workspace_members(app, s)
                .await
                .map_err(|_| BUSY)?;
            // Begin compares the full live set under the Computer lock. A
            // withdrawn assignment stays in the copied catalog, never in
            // the active set. An unknown live assignment blocks the move.
            if !remote.keys().all(|id| group.members.contains_key(id)) {
                return Err(BUSY);
            }
            group.members = remote;
        } else {
            for (agent, id) in &mut group.members {
                *id = host
                    .store
                    .local_execution_id(&host.owner, agent)
                    .await
                    .map_err(|_| BUSY)?;
            }
        }
    }
    let journal = Journal {
        id: review.id.clone(),
        groups,
        retiring: false,
        exits: Vec::new(),
    };
    let mut owner = Owner::load(data).map_err(|_| OFFLINE)?;
    if owner.state.pending.is_some()
        || owner.state.generation != review.generation
        || owner.state.bindings.len() != review.count
    {
        return Err(BUSY);
    }
    owner.state.pending = Some(journal.clone());
    owner.save().map_err(|_| OFFLINE)?;
    Ok(journal)
}
async fn transition(
    app: &AppHandle,
    j: &Journal,
    g: &Group,
    action: MacMoveAction,
) -> Reply<MacMoveState> {
    let request = MacMove {
        id: j.id.clone(),
        action,
        participants: g.members.clone(),
    };
    if let Some(scope) = &g.scope {
        return mac_host::maintenance(app, scope, &request)
            .await
            .map_err(|_| BUSY);
    }
    let host = app
        .state::<DesktopState>()
        .host()
        .await
        .map_err(|_| OFFLINE)?;
    let now = chapchoo_service::AcceptanceTime::System
        .now()
        .map_err(|_| BUSY)?;
    host.store
        .local_maintenance(&host.owner, &request, now)
        .await
        .map_err(|_| BUSY)
}
async fn quiesce(app: &AppHandle, j: &Journal) -> Reply<()> {
    for g in &j.groups {
        let state = transition(app, j, g, MacMoveAction::Begin).await?;
        if state.ended || !state.drained {
            return Err(BUSY);
        }
    }
    {
        let mut owner = Owner::load(&data(app)?).map_err(|_| OFFLINE)?;
        owner
            .state
            .pending
            .as_mut()
            .filter(|p| p.id == j.id)
            .ok_or(BUSY)?
            .begin_retirement(&owner.state.bindings)?;
        owner.save().map_err(|_| OFFLINE)?;
    }
    for g in &j.groups {
        if let Some(scope) = &g.scope {
            mac_host::retire(app, scope).await.map_err(|_| BUSY)?;
        } else {
            let host = app
                .state::<DesktopState>()
                .host()
                .await
                .map_err(|_| OFFLINE)?;
            for (agent, id) in &g.members {
                if let Some(id) = id {
                    host.retire_placement(agent, id).await.map_err(|_| BUSY)?;
                }
            }
        }
    }
    let until = Instant::now() + Duration::from_secs(35);
    loop {
        let mut released = true;
        for group in &j.groups {
            let state = transition(app, j, group, MacMoveAction::Inspect).await?;
            if state.ended || !state.drained {
                return Err(BUSY);
            }
            released &= state.released;
        }
        if released {
            return Ok(());
        }
        if Instant::now() >= until {
            return Err(BUSY);
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}
fn confirmed_exits(data: &Path, id: &str, group: &Group) -> Reply<Vec<Exit>> {
    let mut owner = Owner::load(data).map_err(|_| OFFLINE)?;
    let state = &mut owner.state;
    let pending = state
        .pending
        .as_mut()
        .filter(|p| p.id == id && p.retiring)
        .ok_or(BUSY)?;
    let mut changed = false;
    for (agent, execution) in &group.members {
        let Some(execution) = execution else { continue };
        if pending
            .exits
            .iter()
            .any(|e| e.scope == group.scope && &e.agent == agent && &e.execution == execution)
        {
            continue;
        }
        let Some(binding) = state
            .bindings
            .iter()
            .find(|b| b.hosted == group.scope && &b.agent == agent)
        else {
            return Err(BUSY);
        };
        // After a crash, both the launching Desktop and its last native
        // child must be gone. Absence of an in-memory task is insufficient.
        if binding
            .runtime
            .as_ref()
            .is_some_and(|r| r.exited(execution))
        {
            state
                .tree
                .as_ref()
                .ok_or(OFFLINE)?
                .verified(&binding.relative)
                .map_err(|_| OFFLINE)?;
            pending.exits.push(Exit {
                scope: group.scope.clone(),
                agent: agent.clone(),
                execution: execution.clone(),
            });
            changed = true;
        }
    }
    let exits = pending
        .exits
        .iter()
        .filter(|e| e.scope == group.scope)
        .cloned()
        .collect();
    if changed {
        owner.save().map_err(|_| OFFLINE)?;
    }
    Ok(exits)
}

async fn safe_to_end(app: &AppHandle, j: &Journal, group: &Group) -> Reply<bool> {
    if !j.retiring {
        // No owner was stopped. End only rolls back the admission barrier.
        return Ok(true);
    }
    let state = transition(app, j, group, MacMoveAction::Inspect).await?;
    if state.ended {
        return Ok(true);
    }
    if !state.drained {
        return Ok(false);
    }
    if state.released {
        return Ok(true);
    }
    // Resume an interrupted stop in the live Desktop. The local slot
    // compares the original execution before taking ownership of the task.
    if let Some(scope) = &group.scope {
        mac_host::retire(app, scope).await.map_err(|_| BUSY)?;
    } else {
        let host = app
            .state::<DesktopState>()
            .host()
            .await
            .map_err(|_| OFFLINE)?;
        for (agent, execution) in &group.members {
            if let Some(id) = execution
                && host.has_execution(agent).await
            {
                host.retire_placement(agent, id).await.map_err(|_| BUSY)?;
            }
        }
    }
    // Replay only recorded exits. An unconfirmed process or an unresolved
    // receipt cannot be made safe by allocating a replacement execution.
    for exit in confirmed_exits(&data(app)?, &j.id, group)? {
        if group.members.get(&exit.agent).and_then(|id| id.as_deref()) != Some(&exit.execution) {
            return Err(BUSY);
        }
        if let Some(scope) = &group.scope {
            mac_host::replay_exit(app, scope, &exit.agent, &exit.execution)
                .await
                .map_err(|_| BUSY)?;
        } else {
            let host = app
                .state::<DesktopState>()
                .host()
                .await
                .map_err(|_| OFFLINE)?;
            let now = chapchoo_service::AcceptanceTime::System
                .now()
                .map_err(|_| BUSY)?;
            host.store
                .release_local_execution(&host.owner, &exit.agent, &exit.execution, now)
                .await
                .map_err(|_| BUSY)?;
        }
    }
    let after = transition(app, j, group, MacMoveAction::Inspect).await?;
    Ok(after.ended || (after.drained && after.released))
}

async fn finish(app: &AppHandle, data: &Path, j: &Journal) -> Reply<()> {
    let root = data.to_owned();
    blocking(move || Owner::load(&root)?.reconcile()).await?;
    let saved = Owner::load(data)
        .map_err(|_| OFFLINE)?
        .state
        .pending
        .filter(|p| p.id == j.id)
        .ok_or(BUSY)?;
    let j = &saved;
    let mut ok = true;
    let mut resume = Vec::new();
    for group in &j.groups {
        if !matches!(safe_to_end(app, j, group).await, Ok(true))
            || !transition(app, j, group, MacMoveAction::End)
                .await
                .is_ok_and(|s| s.ended)
        {
            ok = false;
            continue;
        }
        // Commit each acknowledgement separately. A disconnected server
        // cannot keep already released accounts fenced on the Mac.
        let mut owner = Owner::load(data).map_err(|_| OFFLINE)?;
        let pending = owner
            .state
            .pending
            .as_mut()
            .filter(|p| p.id == j.id)
            .ok_or(BUSY)?;
        pending.groups.retain(|other| other.scope != group.scope);
        if pending.groups.is_empty() {
            owner.state.pending = None;
        }
        owner.save().map_err(|_| OFFLINE)?;
        if group.scope.is_none() {
            resume.extend(
                group
                    .members
                    .iter()
                    .filter(|(_, id)| id.is_some())
                    .map(|(agent, _)| agent.clone()),
            );
        }
    }
    if !resume.is_empty() {
        let host = app
            .state::<DesktopState>()
            .host()
            .await
            .map_err(|_| OFFLINE)?;
        for agent in resume {
            ok &= host.ensure_execution(&agent).await.is_ok();
        }
    }
    if ok { Ok(()) } else { Err(BUSY) }
}
#[tauri::command]
pub(crate) async fn workspace_confirm(
    app: AppHandle,
    controls: State<'_, Controls>,
    id: String,
) -> Reply<()> {
    let _moving = controls.busy.try_lock().map_err(|_| BUSY)?;
    let (when, r) = controls.review.lock().await.take().ok_or(INVALID)?;
    if r.id != id || when.elapsed() > Duration::from_secs(300) {
        return Err(INVALID);
    }
    let root = data(&app)?;
    let j = freeze(&app, &root, &r).await?;
    let result = match quiesce(&app, &j).await {
        Ok(()) => {
            let root = root.clone();
            blocking(move || Owner::load(&root)?.transfer(&root, &r)).await
        }
        Err(e) => Err(e),
    };
    finish(&app, &root, &j).await?;
    result
}
impl Owner {
    // A moved mount point changes only the path. Never adopt an unrecognized
    // tree, even if its structure or display names match the saved inventory.
    pub(super) fn locate(&mut self, data: &Path, selected: PathBuf) -> Result<()> {
        let lease = control(data, "generation.lock")?;
        lease.try_lock().map_err(|_| blocked())?;
        if let Some(change) = &mut self.state.switching
            && change.locate_destination(&selected)?
        {
            return self.save();
        }
        if selected.starts_with(data)
            || data.starts_with(&selected)
            || self
                .state
                .retained
                .iter()
                .any(|old| selected.starts_with(&old.path) || old.path.starts_with(&selected))
        {
            return Err(blocked());
        }
        let mut candidate = self.tree()?.clone();
        candidate.path = selected;
        candidate.verified(Path::new(""))?;
        for binding in &self.state.bindings {
            candidate.verified(&binding.relative)?;
        }
        self.state.generation = self.state.generation.checked_add(1).ok_or_else(blocked)?;
        self.state.tree = Some(candidate);
        self.save()
    }
}

#[tauri::command]
pub(crate) async fn workspace_locate(app: AppHandle, controls: State<'_, Controls>) -> Reply<()> {
    let _moving = controls.busy.try_lock().map_err(|_| BUSY)?;
    let root = data(&app)?;
    let Some(selected) = pick(&app).await? else {
        return Ok(());
    };
    blocking(move || Owner::load(&root)?.locate(&root, selected))
        .await
        .map_err(|_| "Choose the original workspace root on the same drive. Copies cannot be used.")
}

#[tauri::command]
pub(crate) async fn workspace_recover(app: AppHandle, controls: State<'_, Controls>) -> Reply<()> {
    let _moving = controls.busy.try_lock().map_err(|_| BUSY)?;
    let root = data(&app)?;
    let j = Owner::load(&root).map_err(|_| OFFLINE)?.state.pending;
    if let Some(j) = j {
        finish(&app, &root, &j).await?;
    }
    // Hosted accounts retry in their assignment loop. Standalone starts
    // on demand, so an explicit Retry must also reopen suspended owners.
    let bindings = Owner::load(&root).map_err(|_| OFFLINE)?.state.bindings;
    let mut blocked = false;
    for binding in bindings {
        if binding.hosted.is_none() && binding.suspension.is_some() {
            let host = app
                .state::<DesktopState>()
                .host()
                .await
                .map_err(|_| OFFLINE)?;
            blocked |= host.ensure_execution(&binding.agent).await.is_err();
        }
    }
    if blocked { Err(OFFLINE) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn interrupted_move_retains_only_the_confirmed_current_exit() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let data = tmp.path().canonicalize()?;
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
        let held = resolve(
            &data,
            &data,
            "agent",
            Some(Profile::new("Daisy", "daisy")),
            None,
        )?
        .0;
        let workspace = held.workspace();
        let _tracked = track_runtime(&data, held, "current", None)?;
        let mut owner = Owner::load(&data)?;
        let mut journal = Journal {
            id: "move".into(),
            groups: vec![Group {
                scope: None,
                members: BTreeMap::from([("agent".into(), Some("current".into()))]),
            }],
            retiring: false,
            exits: Vec::new(),
        };
        owner.state.pending = Some(journal.clone());
        owner.save()?;
        drop(owner);
        assert!(!allow_retirement(
            &data, &workspace, "agent", "current", true
        )?);
        let mut owner = Owner::load(&data)?;
        assert_eq!(journal.begin_retirement(&[]), Err(BUSY));
        let mut stale = owner.state.bindings.clone();
        stale[0].runtime.as_mut().ok_or_else(blocked)?.execution = "predecessor".into();
        assert_eq!(journal.begin_retirement(&stale), Err(BUSY));
        assert!(!journal.retiring);
        journal
            .begin_retirement(&owner.state.bindings)
            .map_err(Error::other)?;
        owner.state.pending = Some(journal);
        owner.save()?;
        drop(owner);
        let pending = Owner::load(&data)?.state.pending.ok_or_else(blocked)?;
        assert!(
            confirmed_exits(&data, "move", &pending.groups[0]).is_ok_and(|exits| exits.is_empty())
        );
        assert!(!allow_retirement(
            &data, &workspace, "agent", "current", false
        )?);
        assert!(!allow_retirement(
            &data, &workspace, "agent", "stale", true
        )?);
        assert!(allow_retirement(
            &data, &workspace, "agent", "current", true
        )?);
        let recovered = Owner::load(&data)?.state.pending.ok_or_else(blocked)?;
        assert_eq!(recovered.exits.len(), 1);
        assert_eq!(recovered.exits[0].execution, "current");
        assert!(local(&data, "agent").is_err());

        // Simulate a crash before journaling exit, followed by PID reuse.
        let mut owner = Owner::load(&data)?;
        owner
            .state
            .pending
            .as_mut()
            .ok_or_else(blocked)?
            .exits
            .clear();
        let runtime = owner.state.bindings[0]
            .runtime
            .as_mut()
            .ok_or_else(blocked)?;
        let live = runtime.desktop;
        let mut former = serde_json::to_value(live)?;
        former["started_seconds"] = serde_json::json!(0);
        runtime.desktop = serde_json::from_value(former)?;
        runtime.child = Some(live);
        owner.save()?;
        drop(owner);
        let group = &pending.groups[0];
        assert!(confirmed_exits(&data, "move", group).is_ok_and(|exits| exits.is_empty()));
        let mut owner = Owner::load(&data)?;
        let runtime = owner.state.bindings[0]
            .runtime
            .as_mut()
            .ok_or_else(blocked)?;
        runtime.child = Some(runtime.desktop);
        owner.save()?;
        drop(owner);
        for _ in 0..2 {
            assert!(
                confirmed_exits(&data, "move", group)
                    .is_ok_and(|exits| exits.len() == 1 && exits[0].execution == "current")
            );
        }
        Ok(())
    }
}
