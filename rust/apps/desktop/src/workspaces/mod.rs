//! The Mac owns placement. Product identities and native state stay outside the tree.
mod commands;
mod relocation;
use chapchoo::connector::LocalAttachmentIdentity;
use chapchoo_crypto::BearerSecret;
use chapchoo_domain::Handle;
use chapchoo_harness::NativeStorage;
pub(crate) use commands::*;
use diesel::{connection::SimpleConnection, prelude::*, sql_types::Text};
use rustix::fs::{Mode, OFlags, RenameFlags, mkdirat, open, openat, renameat_with};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Error, Result},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
use unicode_normalization::UnicodeNormalization;

fn blocked() -> Error {
    Error::other("Mac workspace requires attention")
}
fn random() -> Result<String> {
    Ok(BearerSecret::generate()
        .map_err(|_| blocked())?
        .expose()
        .to_owned())
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Pin {
    inode: u64,
    birth: std::time::SystemTime,
}
impl Pin {
    fn read(file: &File) -> Result<Self> {
        let m = file.metadata()?;
        Ok(Self {
            inode: m.ino(),
            birth: m.created()?,
        })
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Tree {
    path: PathBuf,
    volume: [u8; 16],
    pins: BTreeMap<PathBuf, Pin>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Hosted {
    pub server: [u8; 16],
    pub account: String,
    pub address: String,
    pub computer: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Binding {
    reference: [u8; 16],
    originals: Vec<Original>,
    agent: String,
    name: String,
    hosted: Option<Hosted>,
    relative: PathBuf,
    // Moves transfer user files only. Keep private state on its original volume.
    native_origin: Option<Tree>,
    secret: String,
    reservation: Option<Reservation>,
    runtime: Option<RuntimeOwner>,
    suspension: Option<Suspension>,
    ready: bool,
}
#[derive(Serialize, Deserialize)]
struct Staging {
    relative: PathBuf,
    temporary: String,
    pin: Pin,
}
#[derive(Default, Serialize, Deserialize)]
struct Catalog {
    pending: Option<commands::Journal>,
    switching: Option<relocation::Switch>,
    retained: Vec<relocation::Retained>,
    generation: u64,
    tree: Option<Tree>,
    root_stage: Option<Tree>,
    names: BTreeMap<String, PathBuf>,
    bindings: Vec<Binding>,
    staged: Option<Staging>,
}
#[derive(QueryableByName)]
struct Row {
    #[diesel(sql_type=Text)]
    document: String,
}
struct Owner {
    _lock: File,
    db: SqliteConnection,
    state: Catalog,
}
fn private(file: &File) -> Result<()> {
    let m = file.metadata()?;
    if m.uid() != rustix::process::getuid().as_raw() || m.mode() & 0o077 != 0 {
        return Err(blocked());
    }
    Ok(())
}
fn control(data: &Path, name: &str) -> Result<File> {
    let file = File::from(open(
        data.join(name),
        OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::CREATE,
        Mode::RUSR | Mode::WUSR,
    )?);
    private(&file)?;
    if !file.metadata()?.is_file() || file.metadata()?.nlink() != 1 {
        return Err(blocked());
    }
    Ok(file)
}
impl Owner {
    fn load(data: &Path) -> Result<Self> {
        let base = directory(data)?;
        private(&base)?;
        let lock = control(data, "workspace.lock")?;
        lock.lock()?;
        let _file = control(data, "workspaces.sqlite3")?;
        let mut db = SqliteConnection::establish(
            data.join("workspaces.sqlite3")
                .to_str()
                .ok_or_else(blocked)?,
        )
        .map_err(|_| blocked())?;
        db.batch_execute("PRAGMA synchronous=FULL; CREATE TABLE IF NOT EXISTS placements(id INTEGER PRIMARY KEY CHECK(id=1),document TEXT NOT NULL);").map_err(|_|blocked())?;
        let row = diesel::sql_query("SELECT document FROM placements WHERE id=1")
            .get_result::<Row>(&mut db)
            .optional()
            .map_err(|_| blocked())?;
        let state = match row {
            Some(r) => serde_json::from_str(&r.document)?,
            None => Catalog::default(),
        };
        Ok(Self {
            _lock: lock,
            db,
            state,
        })
    }
    fn save(&mut self) -> Result<()> {
        let json = serde_json::to_string(&self.state)?;
        diesel::sql_query("INSERT INTO placements VALUES(1,?) ON CONFLICT(id) DO UPDATE SET document=excluded.document").bind::<Text,_>(json).execute(&mut self.db).map_err(|_|blocked())?;
        Ok(())
    }
    fn tree(&self) -> Result<&Tree> {
        self.state.tree.as_ref().ok_or_else(blocked)
    }
    fn prepare_root(&mut self, data: &Path) -> Result<()> {
        if self.state.tree.is_some() {
            return Ok(());
        }
        let path = default_root(data)?;
        let base = directory(path.parent().ok_or_else(blocked)?)?;
        // Record ownership before publishing a new default. A crash between
        // rename and catalog commit can then resume only our own directory.
        if self.state.root_stage.is_none() {
            if fs::exists(&path)? {
                return Err(blocked());
            }
            let temporary = format!(".chapchoo-prepare-{}", random()?);
            mkdirat(&base, temporary.as_str(), Mode::RWXU)?;
            base.sync_all()?;
            self.state.root_stage = Some(Tree::new(path.with_file_name(temporary))?);
            self.save()?;
        }
        let mut staged = self.state.root_stage.clone().ok_or_else(blocked)?;
        if staged.path.parent() != path.parent() {
            return Err(blocked());
        }
        match directory(&path) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                staged.verified(Path::new(""))?;
                renameat_with(
                    &base,
                    staged.path.file_name().ok_or_else(blocked)?,
                    &base,
                    ".chapchoo",
                    RenameFlags::NOREPLACE,
                )?;
                base.sync_all()?;
            }
            Err(error) => return Err(error),
        }
        staged.path = path;
        staged.verified(Path::new(""))?;
        self.state.root_stage = None;
        self.state.tree = Some(staged);
        self.state.generation = 1;
        self.save()
    }
    fn publish(&mut self) -> Result<()> {
        let Some(staged) = &self.state.staged else {
            return Ok(());
        };
        let tree = self.tree()?;
        let parent = tree.verified(staged.relative.parent().ok_or_else(blocked)?)?;
        let name = staged.relative.file_name().ok_or_else(blocked)?;
        match child(&parent, name) {
            Ok(current) if Pin::read(&current)? == staged.pin => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let tmp = child(&parent, staged.temporary.as_ref())?;
                if Pin::read(&tmp)? != staged.pin {
                    return Err(blocked());
                }
                renameat_with(
                    &parent,
                    staged.temporary.as_str(),
                    &parent,
                    name,
                    RenameFlags::NOREPLACE,
                )?;
                parent.sync_all()?;
                if Pin::read(&child(&parent, name)?)? != staged.pin {
                    return Err(blocked());
                }
            }
            _ => return Err(blocked()),
        }
        let staged = self.state.staged.take().ok_or_else(blocked)?;
        self.state
            .tree
            .as_mut()
            .ok_or_else(blocked)?
            .pins
            .insert(staged.relative, staged.pin);
        self.save()
    }
    fn prepare(&mut self, relative: &Path) -> Result<()> {
        self.publish()?;
        let mut prefix = PathBuf::new();
        for component in relative.iter() {
            let parent = self.tree()?.verified(&prefix)?;
            prefix.push(component);
            if self.tree()?.pins.contains_key(&prefix) {
                continue;
            }
            let temporary = format!(".preparing-{}", random()?);
            mkdirat(&parent, temporary.as_str(), Mode::RWXU)?;
            let pin = Pin::read(&child(&parent, temporary.as_ref())?)?;
            parent.sync_all()?;
            self.state.staged = Some(Staging {
                relative: prefix.clone(),
                temporary,
                pin,
            });
            self.save()?;
            self.publish()?;
        }
        Ok(())
    }
    fn bind(
        &mut self,
        agent: &str,
        profile: Option<&Profile>,
        scope: Option<Hosted>,
    ) -> Result<usize> {
        for (index, b) in self.state.bindings.iter().enumerate() {
            if let (Some(a), Some(s)) = (&b.hosted, &scope)
                && a.account == s.account
                && (a.address == s.address || a.server == s.server)
                && a != s
            {
                return Err(blocked());
            }
            if b.agent == agent && b.hosted == scope {
                if !b.ready && profile.is_none() {
                    return Err(blocked());
                }
                return Ok(index);
            }
        }
        let profile = profile.ok_or_else(blocked)?;
        let root = self.tree()?.path.clone();
        let relative = self
            .state
            .allocate(&root, &profile.handle, scope.as_ref())?;
        let index = self.state.bindings.len();
        self.state.bindings.push(Binding {
            reference: reference()?,
            originals: Vec::new(),
            agent: agent.into(),
            name: profile.name.clone(),
            hosted: scope,
            relative,
            native_origin: None,
            secret: random()?,
            reservation: None,
            runtime: None,
            suspension: None,
            ready: false,
        });
        self.save()?;
        Ok(index)
    }
}
fn directory(path: &Path) -> Result<File> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(blocked());
    }
    Ok(File::from(open(
        path,
        OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW_ANY,
        Mode::empty(),
    )?))
}
fn child(dir: &File, name: &std::ffi::OsStr) -> Result<File> {
    if Path::new(name).file_name() != Some(name) {
        return Err(blocked());
    }
    let file = File::from(openat(
        dir,
        name,
        OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    private(&file)?;
    if file.metadata()?.dev() != dir.metadata()?.dev() {
        return Err(blocked());
    }
    Ok(file)
}
fn volume(path: &Path) -> Result<[u8; 16]> {
    Ok(LocalAttachmentIdentity::packaged(path)?.volume_uuid())
}
impl Tree {
    fn new(path: PathBuf) -> Result<Self> {
        let file = directory(&path)?;
        private(&file)?;
        Ok(Self {
            volume: volume(&path)?,
            path,
            pins: BTreeMap::from([(PathBuf::new(), Pin::read(&file)?)]),
        })
    }
    fn verified(&self, relative: &Path) -> Result<File> {
        let mut file = directory(&self.path)?;
        private(&file)?;
        let mut prefix = PathBuf::new();
        if self.pins.get(&prefix) != Some(&Pin::read(&file)?) || volume(&self.path)? != self.volume
        {
            return Err(blocked());
        }
        for name in relative.iter() {
            file = child(&file, name)?;
            prefix.push(name);
            if self.pins.get(&prefix) != Some(&Pin::read(&file)?) {
                return Err(blocked());
            }
        }
        Ok(file)
    }
}
#[cfg(not(test))]
fn default_root(_: &Path) -> Result<PathBuf> {
    Ok(std::env::home_dir().ok_or_else(blocked)?.join(".chapchoo"))
}
#[cfg(test)]
fn default_root(data: &Path) -> Result<PathBuf> {
    Ok(data.join(".chapchoo"))
}
fn component(name: &str, role: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().trim_matches('.').trim().nfc() {
        if out.len() + ch.len_utf8() > 96 {
            break;
        }
        out.push(if ch.is_control() || matches!(ch, '/' | ':' | '\\') {
            '-'
        } else {
            ch
        });
    }
    if out.is_empty() { role.into() } else { out }
}
fn fold(s: &str) -> String {
    s.nfkc().flat_map(char::to_uppercase).collect()
}
impl Catalog {
    fn reserve(
        &mut self,
        root: &Path,
        parent: &Path,
        key: String,
        label: &str,
        role: &str,
    ) -> Result<PathBuf> {
        if let Some(path) = self.names.get(&key) {
            return Ok(path.clone());
        }
        let base = component(label, role);
        let mut used = std::collections::BTreeSet::new();
        for path in self.names.values().filter(|p| p.parent() == Some(parent)) {
            used.insert(fold(
                path.file_name()
                    .and_then(|n| n.to_str())
                    .ok_or_else(blocked)?,
            ));
        }
        match fs::read_dir(root.join(parent)) {
            Ok(entries) => {
                for entry in entries {
                    used.insert(fold(&entry?.file_name().to_string_lossy()));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        for suffix in 1..=100000 {
            let candidate = if suffix == 1 {
                base.clone()
            } else {
                format!("{base}-{suffix}")
            };
            if !used.contains(&fold(&candidate)) {
                let path = parent.join(candidate);
                self.names.insert(key, path.clone());
                return Ok(path);
            }
        }
        Err(blocked())
    }
    fn allocate(&mut self, root: &Path, handle: &str, scope: Option<&Hosted>) -> Result<PathBuf> {
        let handle = Handle::parse(handle).map_err(|_| blocked())?;
        let mut parent = PathBuf::new();
        if let Some(s) = scope {
            let url = url::Url::parse(&s.address).map_err(|_| blocked())?;
            let server = self.reserve(
                root,
                Path::new("servers"),
                format!("server-{:x?}", s.server),
                url.host_str().unwrap_or("Server"),
                "Server",
            )?;
            let short = s.account.chars().take(10).collect::<String>();
            parent = self.reserve(
                root,
                &server.join("accounts"),
                format!("account-{:x?}-{}", s.server, s.account),
                &short,
                "Account",
            )?;
        }
        let path = self
            .reserve(
                root,
                &parent.join("agents"),
                random()?,
                handle.as_str(),
                "Agent",
            )?
            .join("workspace");
        if root.join(&path).as_os_str().len() > 900 {
            return Err(blocked());
        }
        Ok(path)
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct RuntimeOwner {
    execution: String,
    desktop: chapchoo_harness::MacProcess,
    #[serde(rename = "child")]
    children: Option<RuntimeChildren>,
}

// Keep the historical scalar when there is one child. An older Desktop
// must fail to open the catalog when several live children are recorded.
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum RuntimeChildren {
    One(chapchoo_harness::MacProcess),
    Many(Vec<chapchoo_harness::MacProcess>),
}

impl RuntimeOwner {
    fn children(&self) -> &[chapchoo_harness::MacProcess] {
        match &self.children {
            None => &[],
            Some(RuntimeChildren::One(child)) => std::slice::from_ref(child),
            Some(RuntimeChildren::Many(children)) => children,
        }
    }

    fn children_exited(&self) -> bool {
        self.children().iter().all(|child| child.exited())
    }

    fn exited(&self, expected: &str) -> bool {
        self.execution == expected && self.desktop.exited() && self.children_exited()
    }

    fn record_child(&mut self, child: chapchoo_harness::MacProcess) {
        let mut children = self
            .children()
            .iter()
            .copied()
            .filter(|existing| !existing.exited() && *existing != child)
            .collect::<Vec<_>>();
        children.push(child);
        self.children = Some(match children.as_slice() {
            [only] => RuntimeChildren::One(*only),
            _ => RuntimeChildren::Many(children),
        });
    }
}

#[cfg(test)]
#[test]
fn runtime_catalog_checks_every_child_and_reads_legacy_records() -> Result<()> {
    let live = chapchoo_harness::MacProcess::current().map_err(|_| blocked())?;
    let mut old_process = serde_json::to_value(live)?;
    old_process["started_seconds"] = serde_json::json!(0);
    let exited = serde_json::from_value(old_process.clone())?;
    let original = serde_json::json!({
        "execution": "fixture",
        "desktop": old_process,
        "child": live,
    });
    let mut owner: RuntimeOwner = serde_json::from_value(original.clone())?;
    assert!(!owner.exited("fixture"));
    assert_eq!(serde_json::to_value(&owner)?, original);

    owner.children = Some(RuntimeChildren::Many(vec![exited, live]));
    let mut reloaded: RuntimeOwner = serde_json::from_value(serde_json::to_value(&owner)?)?;
    assert_eq!(reloaded.children(), &[exited, live]);
    assert!(!reloaded.exited("fixture"));
    reloaded.record_child(live);
    assert_eq!(reloaded.children(), &[live]);
    reloaded.children = Some(RuntimeChildren::Many(vec![exited, exited]));
    assert!(reloaded.exited("fixture"));
    assert!(!reloaded.exited("newer-execution"));
    Ok(())
}

impl Binding {
    // Recovery may inspect the original storage, but it cannot grant file
    // access or clear suspension before the exact session is reauthorized.
    fn recovery(&self) -> Result<Option<&str>> {
        let Some(suspension) = self.suspension else {
            return Ok(None);
        };
        let prior = self.runtime.as_ref().ok_or_else(blocked)?;
        if !self.ready
            || (suspension == Suspension::WaitingForExit && !prior.exited(&prior.execution))
        {
            return Err(blocked());
        }
        Ok(Some(&prior.execution))
    }
}

// Bind the execution before the connector can dispatch. Each native start
// publishes its exact process while the harness still has it stopped.
pub(crate) fn track_runtime(
    data: &Path,
    storage: NativeStorage,
    execution: &str,
    recovery: Option<&str>,
) -> Result<NativeStorage> {
    let mut owner = Owner::load(data)?;
    let tree = owner.tree()?;
    let index = owner
        .state
        .bindings
        .iter()
        .position(|b| tree.path.join(&b.relative) == storage.workspace())
        .ok_or_else(blocked)?;
    let binding = &owner.state.bindings[index];
    tree.verified(&binding.relative)?;
    if binding.recovery()? != recovery || recovery.is_some_and(|id| id != execution) {
        return Err(blocked());
    }
    if owner
        .state
        .pending
        .as_ref()
        .is_some_and(|j| j.blocks(&binding.hosted))
        || binding
            .runtime
            .as_ref()
            .is_some_and(|runtime| !runtime.children_exited())
    {
        return Err(blocked());
    }
    let reference = binding.reference;
    let desktop = chapchoo_harness::MacProcess::current().map_err(|_| blocked())?;
    let execution = execution.to_owned();
    owner.state.bindings[index].suspension = None;
    owner.state.bindings[index].runtime = Some(RuntimeOwner {
        execution: execution.clone(),
        desktop,
        children: None,
    });
    owner.save()?;
    let data = data.to_owned();
    Ok(storage.with_process_recorder(move |child| {
        let mut owner = Owner::load(&data).map_err(|_| chapchoo_harness::Error::Storage)?;
        let runtime = owner
            .state
            .bindings
            .iter_mut()
            .find(|b| b.reference == reference)
            .and_then(|b| b.runtime.as_mut())
            .filter(|r| r.execution == execution && r.desktop == desktop)
            .ok_or(chapchoo_harness::Error::Storage)?;
        runtime.record_child(child);
        owner.save().map_err(|_| chapchoo_harness::Error::Storage)
    }))
}

pub(crate) fn local(data: &Path, agent: &str) -> Result<NativeStorage> {
    Ok(resolve(data, agent, None, None)?.0)
}
pub(crate) fn resolve(
    data: &Path,
    agent: &str,
    profile: Option<Profile>,
    scope: Option<Hosted>,
) -> Result<(NativeStorage, [u8; 32])> {
    let placement = open_placement(data, agent, Open::Ordinary(profile), scope)?;
    Ok((placement.storage, placement.witness))
}

pub(crate) struct Placement {
    pub storage: NativeStorage,
    pub witness: [u8; 32],
    pub recovery: Option<String>,
}

pub(crate) struct Profile {
    name: String,
    handle: String,
}

impl Profile {
    pub(crate) fn new(name: &str, handle: &str) -> Self {
        Self {
            name: name.to_owned(),
            handle: handle.to_owned(),
        }
    }
}

pub(crate) enum Open {
    Ordinary(Option<Profile>),
    Execution,
}

pub(crate) fn open_placement(
    data: &Path,
    agent: &str,
    access: Open,
    scope: Option<Hosted>,
) -> Result<Placement> {
    let profile = match &access {
        Open::Ordinary(profile) => profile.as_ref(),
        Open::Execution => None,
    };
    let mut owner = Owner::load(data)?;
    if owner
        .state
        .pending
        .as_ref()
        .is_some_and(|j| j.blocks(&scope))
    {
        return Err(blocked());
    }
    let lease = control(data, "generation.lock")?;
    lease.try_lock_shared().map_err(|_| blocked())?;
    if profile.is_some() {
        owner.prepare_root(data)?;
    }
    let index = owner.bind(agent, profile, scope)?;
    let b = owner.state.bindings[index].clone();
    if b.suspension.is_some() && matches!(access, Open::Ordinary(_)) {
        return Err(blocked());
    }
    let recovery = b.recovery()?.map(str::to_owned);
    if !b.ready {
        owner.prepare(&b.relative)?;
    }
    let tree = owner.tree()?;
    let dir = tree.verified(&b.relative)?;
    let path = tree.path.join(&b.relative);
    let parent = b.relative.parent().ok_or_else(blocked)?;
    let native_tree = b.native_origin.as_ref().unwrap_or(tree);
    let saved = native_tree.path.join(parent);
    let storage = NativeStorage::placed(
        saved,
        native_tree.verified(parent)?,
        path,
        dir,
        lease,
        !b.ready,
    )
    .map_err(|_| blocked())?;
    if !b.ready {
        owner.state.bindings[index].ready = true;
        owner.save()?;
    }
    let key = BearerSecret::parse(b.secret).map_err(|_| blocked())?;
    Ok(Placement {
        storage,
        witness: *key.digest().as_bytes(),
        recovery,
    })
}

#[derive(Clone, Serialize, Deserialize)]
struct Reservation {
    session: u64,
    request: String,
    predecessor: Option<String>,
    accepted: Option<String>,
}

// Persist the compare-and-set input before sending. An interrupted RPC must
// replay that same input even if List already shows the new execution.
pub(crate) fn reservation(
    data: &Path,
    secret: [u8; 32],
    session: u64,
    current: Option<String>,
    ack: Option<(String, String)>,
) -> Result<(String, Option<String>)> {
    let mut owner = Owner::load(data)?;
    let index = owner
        .state
        .bindings
        .iter()
        .position(|b| {
            b.hosted.is_some()
                && BearerSecret::parse(b.secret.clone())
                    .is_ok_and(|key| key.digest().as_bytes() == &secret)
        })
        .ok_or_else(blocked)?;
    owner
        .tree()?
        .verified(&owner.state.bindings[index].relative)?;
    let binding = &owner.state.bindings[index];
    if let Some(execution) = binding.recovery()? {
        let prior = binding
            .reservation
            .as_ref()
            .filter(|p| p.session == session && p.accepted.as_deref() == Some(execution))
            .ok_or_else(blocked)?;
        match &ack {
            None if current.as_deref() == Some(execution) => {}
            Some((request, id)) if *request == prior.request && id == execution => {}
            _ => return Err(blocked()),
        }
        return Ok((prior.request.clone(), prior.predecessor.clone()));
    }
    let slot = &mut owner.state.bindings[index].reservation;
    if let Some((request, id)) = ack {
        let prior = slot
            .as_mut()
            .filter(|p| p.session == session && p.request == request)
            .ok_or_else(blocked)?;
        prior.accepted = Some(id);
    } else if let Some(prior) = slot
        .as_ref()
        .filter(|p| p.session == session && (p.accepted.is_none() || p.accepted == current))
    {
        return Ok((prior.request.clone(), prior.predecessor.clone()));
    } else {
        *slot = Some(Reservation {
            session,
            request: random()?,
            predecessor: current,
            accepted: None,
        });
    }
    let saved = slot.as_ref().ok_or_else(blocked)?;
    let result = (saved.request.clone(), saved.predecessor.clone());
    owner.save()?;
    Ok(result)
}

fn reference() -> Result<[u8; 16]> {
    let key = BearerSecret::generate().map_err(|_| blocked())?;
    key.digest().as_bytes()[..16]
        .try_into()
        .map_err(|_| blocked())
}
#[derive(Clone, Serialize, Deserialize)]
struct Original {
    token: [u8; 16],
    relative: PathBuf,
    physical: Option<Vec<u8>>,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
enum Suspension {
    WaitingForExit,
    Exited,
}
struct References {
    data: PathBuf,
    binding: [u8; 16],
    generation: u64,
}
impl References {
    fn open(&self) -> Result<(Owner, usize)> {
        let owner = Owner::load(&self.data)?;
        if self.generation != owner.state.generation {
            return Err(blocked());
        }
        let index = owner
            .state
            .bindings
            .iter()
            .position(|b| b.reference == self.binding)
            .ok_or_else(blocked)?;
        owner
            .tree()?
            .verified(&owner.state.bindings[index].relative)?;
        Ok((owner, index))
    }
}
impl chapchoo::connector::MacReferences for References {
    fn suspend(&self, exited: bool) -> Result<()> {
        // The failed volume must not be consulted to persist a local fence.
        let mut owner = Owner::load(&self.data)?;
        if self.generation != owner.state.generation {
            return Err(blocked());
        }
        let binding = owner
            .state
            .bindings
            .iter_mut()
            .find(|b| b.reference == self.binding)
            .ok_or_else(blocked)?;
        binding.suspension = Some(if exited {
            Suspension::Exited
        } else {
            Suspension::WaitingForExit
        });
        owner.save()
    }
    fn binding(&self) -> [u8; 16] {
        self.binding
    }
    fn record(&self, relative: &Path, physical: &[u8]) -> Result<Vec<u8>> {
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
            || physical.len() != 20
        {
            return Err(blocked());
        }
        let (mut owner, index) = self.open()?;
        let originals = &mut owner.state.bindings[index].originals;
        if let Some(o) = originals
            .iter()
            .find(|o| o.physical.as_deref() == Some(physical) && o.relative == relative)
        {
            return Ok(o.token.to_vec());
        }
        let token = reference()?;
        originals.push(Original {
            relative: relative.to_owned(),
            physical: Some(physical.to_vec()),
            token,
        });
        owner.save()?;
        Ok(token.to_vec())
    }
    fn lookup(&self, token: &[u8]) -> Result<PathBuf> {
        let (owner, index) = self.open()?;
        let o = owner.state.bindings[index]
            .originals
            .iter()
            .find(|o| o.token == token)
            .ok_or_else(blocked)?;
        if o.physical.is_none() {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(o.relative.clone())
    }
}

pub(crate) fn attachments(data: &Path, storage: &NativeStorage) -> Result<LocalAttachmentIdentity> {
    let owner = Owner::load(data)?;
    let tree = owner.tree()?;
    let binding = owner
        .state
        .bindings
        .iter()
        .find(|b| tree.path.join(&b.relative) == storage.workspace())
        .ok_or_else(blocked)?;
    tree.verified(&binding.relative)?;
    storage.attachment_workspace().map_err(|_| blocked())?;
    Ok(
        LocalAttachmentIdentity::packaged(&storage.workspace())?.bind(std::sync::Arc::new(
            References {
                data: data.to_owned(),
                binding: binding.reference,
                generation: owner.state.generation,
            },
        )),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    #[test]
    fn interrupted_suspension_requires_original_storage_process_exit_and_execution() -> Result<()> {
        use chapchoo::connector::MacReferences;
        let tmp = tempfile::tempdir()?;
        let data = tmp.path().canonicalize()?;
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
        let (storage, _) = resolve(&data, "agent", Some(Profile::new("Daisy", "daisy")), None)?;
        let path = storage.workspace();
        drop(track_runtime(&data, storage, "current", None)?);
        let owner = Owner::load(&data)?;
        let references = References {
            data: data.clone(),
            binding: owner.state.bindings[0].reference,
            generation: owner.state.generation,
        };
        drop(owner);
        references.suspend(false)?;
        let reopen = || open_placement(&data, "agent", Open::Execution, None);
        assert!(reopen().is_err());

        // Simulate a Desktop crash with a surviving child, then PID reuse.
        let mut owner = Owner::load(&data)?;
        let runtime = owner.state.bindings[0]
            .runtime
            .as_mut()
            .ok_or_else(blocked)?;
        runtime.children = Some(RuntimeChildren::One(runtime.desktop));
        let mut former = serde_json::to_value(runtime.desktop)?;
        former["started_seconds"] = serde_json::json!(0);
        runtime.desktop = serde_json::from_value(former)?;
        owner.save()?;
        drop(owner);
        assert!(reopen().is_err());
        let mut owner = Owner::load(&data)?;
        let runtime = owner.state.bindings[0]
            .runtime
            .as_mut()
            .ok_or_else(blocked)?;
        runtime.children = Some(RuntimeChildren::One(runtime.desktop));
        owner.save()?;
        drop(owner);

        let original = path.with_file_name("original");
        fs::rename(&path, &original)?;
        fs::create_dir(&path)?;
        assert!(reopen().is_err());
        fs::remove_dir(&path)?;
        fs::rename(original, &path)?;
        let recovery = reopen()?;
        assert_eq!(recovery.recovery.as_deref(), Some("current"));
        assert!(track_runtime(&data, recovery.storage, "other", Some("current")).is_err());
        assert!(local(&data, "agent").is_err());
        let recovery = reopen()?;
        drop(track_runtime(
            &data,
            recovery.storage,
            "current",
            recovery.recovery.as_deref(),
        )?);
        assert_eq!(local(&data, "agent")?.workspace(), path);
        Ok(())
    }

    #[test]
    fn moves_all_and_retains_sources() -> Result<()> {
        fn at<T>(step: &'static str, result: Result<T>) -> Result<T> {
            result.map_err(|error| relocation::move_context(error, step))
        }

        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let data = &base.join("state");
        fs::create_dir(data)?;
        fs::set_permissions(data, fs::Permissions::from_mode(0o700))?;
        let (storage, key) = at(
            "resolve initial workspace",
            resolve(data, "agent", Some(Profile::new("Corgi", "corgi")), None),
        )?;
        let storage = at(
            "track initial runtime",
            track_runtime(data, storage, "current", None),
        )?;
        let initial = storage.workspace();
        fs::write(initial.join(".hidden"), "first")?;
        let owner = at("load initial catalog", Owner::load(data))?;
        let file_pin = Pin::read(&File::open(initial.join(".hidden"))?)?;
        let binding = owner.state.bindings[0].reference;
        let generation = owner.state.generation;
        drop(owner);
        use chapchoo::connector::MacReferences;
        let references = References {
            data: data.to_owned(),
            binding,
            generation,
        };
        at("suspend while runtime is live", references.suspend(false))?;
        assert!(local(data, "agent").is_err());
        at("mark runtime exited", references.suspend(true))?;
        assert!(local(data, "agent").is_err());
        let resume = at(
            "open suspended workspace for execution",
            open_placement(data, "agent", Open::Execution, None),
        )?;
        drop(at(
            "resume suspended runtime",
            track_runtime(data, resume.storage, "current", resume.recovery.as_deref()),
        )?);
        drop(at("open resumed workspace", local(data, "agent"))?);
        let physical = at("encode original pin", relocation::physical(&file_pin))?;
        let token = at(
            "record original reference",
            references.record(Path::new(".hidden"), &physical),
        )?;
        let mut owner = at("load catalog before first move", Owner::load(data))?;
        let target = base.join("New root");
        fs::create_dir(&target)?;
        let plan = at("review first move", owner.review(data, target.clone()))?;
        assert!(owner.transfer(data, &plan).is_err());
        drop(storage);
        at(
            "transfer after releasing generation lease",
            owner.transfer(data, &plan),
        )?;
        drop(owner);
        let (next, again) = at(
            "resolve moved workspace",
            resolve(data, "agent", None, None),
        )?;
        assert_eq!(key, again);
        assert!(next.workspace().starts_with(&target));
        assert!(!target.join("agents/corgi/.chapchoo-native").exists());
        assert_eq!(
            next.state(),
            initial
                .parent()
                .ok_or_else(blocked)?
                .join(".chapchoo-native/state")
        );
        assert!(references.lookup(&token).is_err());
        let owner = at("load catalog after first move", Owner::load(data))?;
        let current = References {
            generation: owner.state.generation,
            ..references
        };
        let new_pin = Pin::read(&File::open(next.workspace().join(".hidden"))?)?;
        assert_eq!(
            owner.state.bindings[0].originals[0].physical,
            Some(at("encode moved file pin", relocation::physical(&new_pin))?)
        );
        drop(owner);
        assert_eq!(
            at("look up moved original", current.lookup(&token))?,
            Path::new(".hidden")
        );
        assert_eq!(
            fs::read_to_string(next.workspace().join(".hidden"))?,
            "first"
        );
        fs::write(next.workspace().join(".hidden"), "latest")?;
        let state = next.state();
        fs::write(state.join("existing"), "kept")?;
        drop(next);
        assert_eq!(fs::read_to_string(initial.join(".hidden"))?, "first");
        let mut owner = at("load catalog before return move", Owner::load(data))?;
        let plan = at(
            "review return move",
            owner.review(data, default_root(data)?),
        )?;
        at(
            "transfer back to retained root",
            owner.transfer(data, &plan),
        )?;
        drop(owner);
        assert_eq!(local(data, "agent")?.state(), state);
        assert_eq!(fs::read_to_string(state.join("existing"))?, "kept");
        assert_eq!(
            fs::read_to_string(
                at("open returned workspace", local(data, "agent"))?
                    .workspace()
                    .join(".hidden")
            )?,
            "latest"
        );
        Ok(())
    }
    #[test]
    fn same_display_name_is_scoped_and_reservation_survives_response_loss() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let data = tmp.path().canonicalize()?;
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
        let held = resolve(&data, "local", Some(Profile::new("Corgi", "corgi")), None)?.0;
        let mut paths = std::collections::BTreeSet::from([held.workspace()]);
        for (server, account) in [(1, "sameprefix1"), (1, "sameprefix2"), (2, "sameprefix1")] {
            let scope = Hosted {
                server: [server; 16],
                account: account.into(),
                address: format!("https://example.test:{server}"),
                computer: "mac".into(),
            };
            let (storage, secret) = resolve(
                &data,
                "shared",
                Some(Profile::new("Corgi", "corgi")),
                Some(scope),
            )?;
            assert!(storage.workspace().ends_with("agents/corgi/workspace"));
            assert_eq!(storage.workspace().parent(), Some(storage.saved_root()));
            assert!(paths.insert(storage.workspace()));
            let first = reservation(&data, secret, 1, None, None)?;
            let committed = Some("execution".to_owned());
            assert_eq!(
                reservation(&data, secret, 1, committed.clone(), None)?,
                first
            );
            reservation(
                &data,
                secret,
                1,
                None,
                Some((first.0.clone(), "execution".into())),
            )?;
            assert_eq!(reservation(&data, secret, 1, committed, None)?, first);
            assert_ne!(reservation(&data, secret, 1, None, None)?, first);
        }
        Ok(())
    }

    #[test]
    fn locate_checks_the_original_tree_and_all_leases() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().canonicalize()?;
        let data = base.join("state");
        fs::create_dir(&data)?;
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
        let (held, secret) = resolve(&data, "agent", Some(Profile::new("Daisy", "daisy")), None)?;
        let moved = base.join("renamed");
        fs::rename(default_root(&data)?, &moved)?;
        let mut owner = Owner::load(&data)?;
        assert!(owner.locate(&data, moved.clone()).is_err());
        drop(held);
        let other = base.join("other");
        fs::create_dir(&other)?;
        fs::set_permissions(&other, fs::Permissions::from_mode(0o700))?;
        assert!(owner.locate(&data, other).is_err());
        owner.locate(&data, moved.clone())?;
        drop(owner);
        let (storage, again) = resolve(&data, "agent", None, None)?;
        assert_eq!(secret, again);
        assert!(storage.workspace().starts_with(moved));
        Ok(())
    }

    #[test]
    fn placement() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let data = &tmp.path().canonicalize()?;
        fs::set_permissions(data, fs::Permissions::from_mode(0o700))?;
        directory(data).map_err(|e| Error::other(format!("directory: {e}")))?;
        Owner::load(data).map_err(|e| Error::other(format!("owner: {e}")))?;
        let first = resolve(data, "a", Some(Profile::new("Café", "coffee")), None)?.0;
        let root = default_root(data)?;
        assert_eq!(first.workspace(), root.join("agents/coffee/workspace"));
        assert_eq!(
            first.state(),
            root.join("agents/coffee/.chapchoo-native/state")
        );
        assert!(!data.join("agents").exists());
        assert!(!first.root().join("workspace").exists());
        assert_eq!(
            resolve(data, "a", Some(Profile::new("Renamed", "coffee")), None)?
                .0
                .workspace(),
            first.workspace()
        );
        fs::create_dir(root.join("agents/TEA"))?;
        let other = resolve(data, "b", Some(Profile::new("Café", "tea")), None)?.0;
        assert_eq!(other.workspace(), root.join("agents/tea-2/workspace"));
        assert_eq!(
            other.state(),
            root.join("agents/tea-2/.chapchoo-native/state")
        );
        fs::rename(other.root(), other.saved_root().join("offline"))?;
        assert!(local(data, "b").is_err());
        assert!(!other.root().exists());
        let gone = first.workspace().with_extension("saved");
        fs::rename(first.workspace(), &gone)?;
        symlink(&gone, first.workspace())?;
        assert!(local(data, "a").is_err());
        assert!(first.attachment_workspace().is_err());
        Ok(())
    }
}
