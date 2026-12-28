use super::*;
use sha2::{Digest, Sha256};

use xattr::FileExt;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Entry {
    pin: Pin,
    hash: [u8; 32],
    bytes: u64,
}
type Inventory = BTreeMap<PathBuf, Entry>;
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Retained {
    pub path: PathBuf,
    pub bytes: u64,
    pin: Pin,
    files: Inventory,
}

fn names(path: &Path) -> Result<Vec<std::ffi::OsString>> {
    let mut entries = fs::read_dir(path)?
        .map(|e| e.map(|v| v.file_name()))
        .collect::<Result<Vec<_>>>()?;
    entries.sort();
    Ok(entries)
}

// A full walk is repeated after copying. All writes are relative to newly
// created, held descriptors. Never merge, dereference links or skip user entries. Private runtime siblings are outside the workspace.
fn walk(
    path: &Path,
    base: &File,
    out: Option<&File>,
    relative: &Path,
    inventory: &mut Inventory,
    bindings: &[Binding],
) -> Result<()> {
    for name in names(&path.join(relative))? {
        if name == ".chapchoo-native"
            && bindings
                .iter()
                .any(|b| b.relative.parent() == Some(relative))
        {
            continue;
        }
        let key = relative.join(&name);
        if key.to_str().is_none() || key.as_os_str().len() + path.as_os_str().len() > 975 {
            return Err(blocked());
        }
        let mut file = File::from(openat(
            base,
            &name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        let m = file.metadata()?;
        if m.dev() != base.metadata()?.dev()
            || m.uid() != rustix::process::getuid().as_raw()
            || (!m.is_dir() && (!m.is_file() || m.nlink() != 1))
            || m.mode() & 0o7000 != 0
        {
            return Err(blocked());
        }
        let mut dest = match out {
            Some(parent) if m.is_dir() => {
                mkdirat(parent, &name, Mode::RWXU)?;
                Some(child(parent, &name)?)
            }
            Some(parent) => Some(File::from(openat(
                parent,
                &name,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )?)),
            None => None,
        };
        let mut hasher = Sha256::new();
        hasher.update(m.mode().to_be_bytes());
        hasher.update(m.mtime().to_be_bytes());
        hasher.update(m.mtime_nsec().to_be_bytes());
        if m.is_dir() {
            walk(path, &file, dest.as_ref(), &key, inventory, bindings)?;
        } else {
            use std::io::{Read, Write};
            let mut buf = vec![0; 128 * 1024];
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                if let Some(d) = dest.as_mut() {
                    d.write_all(&buf[..n])?;
                }
            }
        }
        let mut attrs = file.list_xattr()?.collect::<Vec<_>>();
        attrs.sort();
        for attr in attrs {
            let value = file.get_xattr(&attr)?.ok_or_else(blocked)?;
            hasher.update(attr.len().to_be_bytes());
            hasher.update(attr.as_encoded_bytes());
            hasher.update(value.len().to_be_bytes());
            hasher.update(&value);
            if let Some(d) = &dest {
                d.set_xattr(attr, &value)?;
            }
        }
        if let Some(d) = dest {
            d.set_permissions(m.permissions())?;
            d.set_times(
                fs::FileTimes::new()
                    .set_modified(m.modified()?)
                    .set_accessed(m.accessed()?),
            )?;
            d.sync_all()?;
        }
        inventory.insert(
            key,
            Entry {
                pin: Pin::read(&file)?,
                hash: hasher.finalize().into(),
                bytes: if m.is_dir() { 0 } else { m.len() },
            },
        );
    }
    Ok(())
}
fn inventory(path: &Path, bindings: &[Binding]) -> Result<Inventory> {
    let mut entries = BTreeMap::new();
    walk(
        path,
        &directory(path)?,
        None,
        Path::new(""),
        &mut entries,
        bindings,
    )?;
    Ok(entries)
}
pub(super) fn physical(pin: &Pin) -> Result<Vec<u8>> {
    let t = pin
        .birth
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| blocked())?;
    let mut id = pin.inode.to_be_bytes().to_vec();
    id.extend(t.as_secs().to_be_bytes());
    id.extend(t.subsec_nanos().to_be_bytes());
    Ok(id)
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Review {
    pub id: String,
    pub destination: PathBuf,
    pub generation: u64,
    pub count: usize,
    pub bytes: u64,
    source: Inventory,
    target: Option<Pin>,
    volume: [u8; 16],
    previous: Option<usize>,
}

fn move_blocked(check: &'static str) -> Error {
    move_context(blocked(), check)
}

#[cfg(test)]
#[derive(Debug)]
struct MoveTestContext(String);

#[cfg(test)]
impl std::fmt::Display for MoveTestContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
impl std::error::Error for MoveTestContext {}

pub(super) fn move_context(error: Error, _check: &'static str) -> Error {
    #[cfg(test)]
    {
        let kind = error.kind();
        let detail = match error
            .get_ref()
            .and_then(|cause| cause.downcast_ref::<MoveTestContext>())
        {
            Some(inner) => inner.0.clone(),
            None => format!("{kind:?} (OS code {:?})", error.raw_os_error()),
        };
        Error::new(kind, MoveTestContext(format!("{_check}: {detail}")))
    }
    #[cfg(not(test))]
    error
}

impl Owner {
    pub(super) fn review(&self, data: &Path, destination: PathBuf) -> Result<Review> {
        if self.state.root_stage.is_some() || self.state.staged.is_some() {
            return Err(move_blocked("workspace preparation is pending"));
        }
        let mut source = BTreeMap::new();
        let parent = destination
            .parent()
            .ok_or_else(|| move_blocked("destination has no parent"))?;
        directory(parent).map_err(|e| move_context(e, "open destination parent"))?;
        if (destination.starts_with(data) && destination != default_root(data)?)
            || data.starts_with(&destination)
            || destination.as_os_str().len() > 800
        {
            return Err(move_blocked(
                "destination conflicts with state or path limit",
            ));
        }
        let previous = self
            .state
            .retained
            .iter()
            .position(|r| r.path == destination);
        for r in &self.state.retained {
            if destination != r.path
                && (destination.starts_with(&r.path) || r.path.starts_with(&destination))
            {
                return Err(move_blocked("destination overlaps a retained root"));
            }
        }
        if let Some(tree) = &self.state.tree {
            if destination.starts_with(&tree.path) || tree.path.starts_with(&destination) {
                return Err(move_blocked("destination overlaps active root"));
            }
            tree.verified(Path::new(""))
                .map_err(|e| move_context(e, "verify active root identity"))?;
            for binding in &self.state.bindings {
                if !binding.ready || binding.suspension.is_some() {
                    return Err(move_blocked("source binding is not ready or is suspended"));
                }
                tree.verified(&binding.relative)
                    .map_err(|e| move_context(e, "verify source binding identity"))?;
            }
            source = inventory(&tree.path, &self.state.bindings)
                .map_err(|e| move_context(e, "read source inventory"))?;
        }
        let bytes = source.values().try_fold(0_u64, |n, e| {
            n.checked_add(e.bytes)
                .ok_or_else(|| move_blocked("source inventory size overflow"))
        })?;
        let target = match directory(&destination) {
            Ok(file) => {
                let m = file
                    .metadata()
                    .map_err(|e| move_context(e, "read destination metadata"))?;
                if m.uid() != rustix::process::getuid().as_raw()
                    || m.mode() & 0o022 != 0
                    || m.dev()
                        != directory(parent)
                            .and_then(|dir| dir.metadata())
                            .map_err(|e| move_context(e, "read destination parent metadata"))?
                            .dev()
                {
                    return Err(move_blocked(
                        "destination ownership, mode or volume differs",
                    ));
                }
                let pin = Pin::read(&file).map_err(|e| move_context(e, "read destination pin"))?;
                if let Some(i) = previous {
                    let r = &self.state.retained[i];
                    if r.pin != pin {
                        return Err(move_blocked("retained root identity differs"));
                    }
                    if inventory(&destination, &self.state.bindings)
                        .map_err(|e| move_context(e, "read retained inventory"))?
                        != r.files
                    {
                        return Err(move_blocked("retained root inventory differs"));
                    }
                } else if !names(&destination)
                    .map_err(|e| move_context(e, "list new destination"))?
                    .is_empty()
                {
                    return Err(move_blocked("destination is not empty"));
                }
                Some(pin)
            }
            Err(e)
                if e.kind() == io::ErrorKind::NotFound
                    && previous.is_none()
                    && destination == default_root(data)? =>
            {
                None
            }
            Err(e) => return Err(move_context(e, "open destination root")),
        };
        let free = rustix::fs::statvfs(parent)
            .map_err(|e| move_context(e.into(), "read destination capacity"))?;
        if free.f_bavail.saturating_mul(free.f_frsize) < bytes.saturating_add(1024 * 1024) {
            return Err(move_blocked("destination has insufficient capacity"));
        }
        Ok(Review {
            id: random()?,
            destination: destination.clone(),
            target,
            source,
            bytes,
            previous,
            generation: self.state.generation,
            count: self.state.bindings.len(),
            volume: volume(parent)
                .map_err(|e| move_context(e, "read destination volume identity"))?,
        })
    }
    pub(super) fn transfer(&mut self, data: &Path, r: &Review) -> Result<()> {
        let _lease = control(data, "generation.lock")
            .map_err(|e| move_context(e, "open generation lease"))?;
        _lease.try_lock().map_err(|error| {
            move_blocked(if matches!(error, fs::TryLockError::WouldBlock) {
                "generation lease still held"
            } else {
                "generation lease acquisition failed"
            })
        })?;
        let next = self
            .review(data, r.destination.clone())
            .map_err(|e| move_context(e, "re-review under generation lease"))?;
        if next.source != r.source {
            return Err(move_blocked("re-reviewed source inventory differs"));
        }
        if next.generation != r.generation {
            return Err(move_blocked("re-reviewed generation differs"));
        }
        if next.count != r.count {
            return Err(move_blocked("re-reviewed binding count differs"));
        }
        if next.target != r.target {
            return Err(move_blocked("re-reviewed destination pin differs"));
        }
        if next.volume != r.volume {
            return Err(move_blocked("re-reviewed destination volume differs"));
        }
        let dest = &r.destination;
        let parent = dest.parent().ok_or_else(blocked)?;
        let base = directory(parent)?;
        let stage = format!(".chapchoo-move-{}", r.id);
        let candidate = parent.join(&stage);
        mkdirat(&base, stage.as_str(), Mode::RWXU)?;
        let output = child(&base, stage.as_ref())?;
        let mut copied = BTreeMap::new();
        if let Some(tree) = &self.state.tree {
            walk(
                &tree.path,
                &tree.verified(Path::new(""))?,
                Some(&output),
                Path::new(""),
                &mut copied,
                &self.state.bindings,
            )?;
            if copied != r.source || inventory(&tree.path, &self.state.bindings)? != r.source {
                return Err(move_blocked("source inventory changed during copy"));
            }
        }
        output.sync_all()?;
        let files = inventory(&candidate, &self.state.bindings)?;
        if files.len() != r.source.len()
            || files.iter().any(|(k, v)| {
                r.source
                    .get(k)
                    .is_none_or(|s| s.hash != v.hash || s.bytes != v.bytes)
            })
        {
            return Err(move_blocked("staged copy differs from reviewed source"));
        }
        let mut tree = Tree::new(candidate.clone())?;
        if let Some(old) = &self.state.tree {
            for path in old.pins.keys().filter(|p| !p.as_os_str().is_empty()) {
                tree.pins.insert(
                    path.clone(),
                    files.get(path).ok_or_else(blocked)?.pin.clone(),
                );
            }
        }
        if Pin::read(&directory(&candidate)?)? != Pin::read(&output)? {
            return Err(move_blocked("staging directory identity changed"));
        }
        let name = dest.file_name().ok_or_else(blocked)?;
        let flags = if let Some(expected) = &r.target {
            if *expected != Pin::read(&directory(dest)?)? {
                return Err(move_blocked("destination identity changed"));
            }
            if let Some(i) = r.previous {
                if inventory(dest, &self.state.bindings)? != self.state.retained[i].files {
                    return Err(move_blocked("retained destination inventory changed"));
                }
            } else if !names(dest)?.is_empty() {
                return Err(move_blocked("destination is no longer empty"));
            }
            RenameFlags::EXCHANGE
        } else {
            RenameFlags::NOREPLACE
        };
        let mut returning = Vec::new();
        for binding in &self.state.bindings {
            if let Some(origin) = &binding.native_origin
                && origin.path == *dest
            {
                let relative = binding.relative.parent().ok_or_else(blocked)?;
                let from = origin.verified(relative)?;
                let to = tree.verified(relative)?;
                returning.push(Returning {
                    relative: relative.to_owned(),
                    original: Pin::read(&from)?,
                    prepared: Pin::read(&to)?,
                    native: Pin::read(&child(&from, NATIVE.as_ref())?)?,
                    modified: from.metadata()?.modified()?,
                });
            }
        }
        self.state.switching = Some(Switch {
            returning,
            destination: dest.clone(),
            stage: candidate.clone(),
            volume: r.volume,
            previous: r.target.clone(),
            prepared: Pin::read(&output)?,
        });
        self.save()?;
        renameat_with(&base, stage.as_str(), &base, name, flags)?;
        base.sync_all()?;
        tree.path = dest.clone();
        tree.verified(Path::new(""))?;
        if inventory(dest, &self.state.bindings)? != files {
            return Err(move_blocked(
                "published destination differs from staged copy",
            ));
        }
        if let Some(source) = &self.state.tree {
            for binding in &mut self.state.bindings {
                let from = chapchoo_harness::AttachmentDirectory::from_authorized_directory(
                    source.verified(&binding.relative)?,
                )?;
                let to = chapchoo_harness::AttachmentDirectory::from_authorized_directory(
                    tree.verified(&binding.relative)?,
                )?;
                for original in &mut binding.originals {
                    let Some(expected) = original.physical.take() else {
                        continue;
                    };
                    let path = original.relative.to_str().ok_or_else(blocked)?;
                    let file = match from.open_regular(path) {
                        Ok(file) => file,
                        Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                        Err(error) => return Err(error),
                    };
                    let pin = Pin::read(&File::from(file.descriptor().try_clone_to_owned()?))?;
                    if physical(&pin)? != expected {
                        continue;
                    }
                    let (key, _) = r
                        .source
                        .iter()
                        .find(|(key, item)| key.starts_with(&binding.relative) && item.pin == pin)
                        .ok_or_else(|| move_blocked("original missing from reviewed inventory"))?;
                    let new_file = to.open_regular(path)?;
                    let new_pin =
                        Pin::read(&File::from(new_file.descriptor().try_clone_to_owned()?))?;
                    if files.get(key).is_none_or(|e| e.pin != new_pin) {
                        return Err(move_blocked(
                            "moved original identity differs from staged copy",
                        ));
                    }
                    original.physical = Some(physical(&new_pin)?);
                }
            }
        }
        if let Some(i) = r.previous {
            self.state
                .switching
                .as_ref()
                .ok_or_else(blocked)?
                .restore_native(false)?;
            self.state.retained[i].path = candidate.clone();
        }
        self.state.switching = None;
        if let Some(old) = self.state.tree.replace(tree) {
            if inventory(&old.path, &self.state.bindings)? != r.source {
                return Err(move_blocked("retained source inventory changed"));
            }
            for binding in &mut self.state.bindings {
                if binding
                    .native_origin
                    .as_ref()
                    .is_some_and(|origin| origin.path == *dest)
                {
                    binding.native_origin = None;
                } else if binding.native_origin.is_none() {
                    let parent = binding.relative.parent().ok_or_else(blocked)?;
                    old.verified(parent)?;
                    binding.native_origin = Some(Tree {
                        path: old.path.clone(),
                        volume: old.volume,
                        pins: old
                            .pins
                            .iter()
                            .filter(|(p, _)| parent.starts_with(p))
                            .map(|(p, pin)| (p.clone(), pin.clone()))
                            .collect(),
                    });
                }
            }
            self.state.retained.push(Retained {
                pin: Pin::read(&old.verified(Path::new(""))?)?,
                path: old.path,
                files: r.source.clone(),
                bytes: r.bytes,
            });
        }
        self.state.generation += 1;
        self.save()?;
        if r.previous.is_none()
            && r.target.is_some()
            && Some(Pin::read(&directory(&candidate)?)?) == r.target
            && names(&candidate)?.is_empty()
        {
            let _removed =
                rustix::fs::unlinkat(&base, stage.as_str(), rustix::fs::AtFlags::REMOVEDIR);
        }
        Ok(())
    }
}

const NATIVE: &str = ".chapchoo-native";

// On a return move the exchanged root holds live state. Rename it back
// within the same volume so absolute session paths remain valid.
#[derive(Serialize, Deserialize)]
struct Returning {
    relative: PathBuf,
    original: Pin,
    prepared: Pin,
    native: Pin,
    modified: std::time::SystemTime,
}

// Written before the exclusive rename. The generation commit removes this
// record atomically with installing all of the new original references.
#[derive(Serialize, Deserialize)]
pub(super) struct Switch {
    #[serde(default)]
    returning: Vec<Returning>,
    destination: PathBuf,
    stage: PathBuf,
    volume: [u8; 16],
    previous: Option<Pin>,
    prepared: Pin,
}
impl Switch {
    fn restore_native(&self, rollback: bool) -> Result<()> {
        for entry in &self.returning {
            let original = directory(&self.stage.join(&entry.relative))?;
            let prepared = directory(&self.destination.join(&entry.relative))?;
            if Pin::read(&original)? != entry.original || Pin::read(&prepared)? != entry.prepared {
                return Err(blocked());
            }
            let (from, to) = if rollback {
                (&prepared, &original)
            } else {
                (&original, &prepared)
            };
            match child(from, NATIVE.as_ref()) {
                Ok(native) if Pin::read(&native)? == entry.native => {
                    renameat_with(from, NATIVE, to, NATIVE, RenameFlags::NOREPLACE)?;
                }
                Err(error) if rollback && error.kind() == io::ErrorKind::NotFound => {}
                _ => return Err(blocked()),
            }
            if Pin::read(&child(to, NATIVE.as_ref())?)? != entry.native {
                return Err(blocked());
            }
            original.set_modified(entry.modified)?;
            original.sync_all()?;
            prepared.sync_all()?;
        }
        Ok(())
    }

    pub(super) fn locate_destination(&mut self, path: &Path) -> Result<bool> {
        if path.file_name() != self.destination.file_name() {
            return Ok(false);
        }
        let parent = path.parent().ok_or_else(blocked)?;
        if volume(parent)? != self.volume {
            return Ok(false);
        }
        let stage = parent.join(self.stage.file_name().ok_or_else(blocked)?);
        let a = probe(path)?;
        let b = probe(&stage)?;
        if (a == self.previous && b.as_ref() == Some(&self.prepared))
            || (a.as_ref() == Some(&self.prepared) && b == self.previous)
        {
            self.stage = stage;
            self.destination = path.to_owned();
            return Ok(true);
        }
        Ok(false)
    }
}

fn probe(path: &Path) -> Result<Option<Pin>> {
    match directory(path) {
        Ok(f) => Ok(Some(Pin::read(&f)?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
impl Owner {
    pub(super) fn reconcile(&mut self) -> Result<()> {
        if let Some(tree) = &self.state.tree {
            tree.verified(Path::new(""))?;
            for b in &self.state.bindings {
                tree.verified(&b.relative)?;
            }
        }
        let Some(change) = self.state.switching.as_ref() else {
            return Ok(());
        };
        let parent = change.destination.parent().ok_or_else(blocked)?;
        let base = directory(parent)?;
        if volume(parent)? != change.volume || change.stage.parent() != Some(parent) {
            return Err(blocked());
        }
        let dest = change.destination.file_name().ok_or_else(blocked)?;
        let stage = change.stage.file_name().ok_or_else(blocked)?;
        if probe(&change.destination)?.as_ref() == Some(&change.prepared)
            && probe(&change.stage)? == change.previous
        {
            change.restore_native(true)?;
            let flags = if change.previous.is_some() {
                RenameFlags::EXCHANGE
            } else {
                RenameFlags::NOREPLACE
            };
            renameat_with(&base, dest, &base, stage, flags)?;
            base.sync_all()?;
        }
        if probe(&change.destination)? != change.previous
            || probe(&change.stage)?.as_ref() != Some(&change.prepared)
        {
            return Err(blocked());
        }
        self.state.switching = None;
        self.save()
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn interrupted_exchange_recovers_after_parent_is_relocated() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let data = base.join("state");
        fs::create_dir(&data)?;
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
        let parent = base.join("old-mount");
        let dest = parent.join("target");
        let stage = parent.join("stage");
        fs::create_dir(&parent)?;
        fs::create_dir(&dest)?;
        fs::write(dest.join("original"), "preserve")?;
        fs::create_dir(&stage)?;
        let mut owner = Owner::load(&data)?;
        owner.state.switching = Some(Switch {
            returning: Vec::new(),
            destination: dest.clone(),
            stage: stage.clone(),
            volume: volume(&parent)?,
            previous: probe(&dest)?,
            prepared: probe(&stage)?.ok_or_else(blocked)?,
        });
        owner.save()?;
        drop(owner);
        let dir = directory(&parent)?;
        renameat_with(&dir, "target", &dir, "stage", RenameFlags::EXCHANGE)?;
        let new = base.join("new-mount");
        fs::rename(parent, &new)?;
        let mut reopened = Owner::load(&data)?;
        assert!(reopened.reconcile().is_err());
        reopened.locate(&data, new.join("target"))?;
        reopened.reconcile()?;
        reopened.reconcile()?;
        assert_eq!(fs::read_to_string(new.join("target/original"))?, "preserve");
        Ok(())
    }
}
