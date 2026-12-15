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
// created, held descriptors. Never merge, dereference links or skip entries.
fn walk(
    path: &Path,
    base: &File,
    out: Option<&File>,
    relative: &Path,
    inventory: &mut Inventory,
) -> Result<()> {
    for name in names(&path.join(relative))? {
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
            walk(path, &file, dest.as_ref(), &key, inventory)?;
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
fn inventory(path: &Path) -> Result<Inventory> {
    let mut entries = BTreeMap::new();
    walk(path, &directory(path)?, None, Path::new(""), &mut entries)?;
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
impl Owner {
    pub(super) fn review(&self, data: &Path, destination: PathBuf) -> Result<Review> {
        if self.state.root_stage.is_some() || self.state.staged.is_some() {
            return Err(blocked());
        }
        let mut source = BTreeMap::new();
        let parent = destination.parent().ok_or_else(blocked)?;
        directory(parent)?;
        if (destination.starts_with(data) && destination != default_root(data)?)
            || data.starts_with(&destination)
            || destination.as_os_str().len() > 800
        {
            return Err(blocked());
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
                return Err(blocked());
            }
        }
        if let Some(tree) = &self.state.tree {
            if destination.starts_with(&tree.path) || tree.path.starts_with(&destination) {
                return Err(blocked());
            }
            tree.verified(Path::new(""))?;
            for binding in &self.state.bindings {
                if !binding.ready || binding.suspension == Some(Suspension::WaitingForExit) {
                    return Err(blocked());
                }
                tree.verified(&binding.relative)?;
            }
            source = inventory(&tree.path)?;
        }
        let bytes = source
            .values()
            .try_fold(0_u64, |n, e| n.checked_add(e.bytes).ok_or_else(blocked))?;
        let target = match directory(&destination) {
            Ok(file) => {
                let m = file.metadata()?;
                if m.uid() != rustix::process::getuid().as_raw()
                    || m.mode() & 0o022 != 0
                    || m.dev() != directory(parent)?.metadata()?.dev()
                {
                    return Err(blocked());
                }
                let pin = Pin::read(&file)?;
                if let Some(i) = previous {
                    let r = &self.state.retained[i];
                    if r.pin != pin || inventory(&destination)? != r.files {
                        return Err(blocked());
                    }
                } else if !names(&destination)?.is_empty() {
                    return Err(blocked());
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
            Err(e) => return Err(e),
        };
        let free = rustix::fs::statvfs(parent)?;
        if free.f_bavail.saturating_mul(free.f_frsize) < bytes.saturating_add(1024 * 1024) {
            return Err(blocked());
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
            volume: volume(parent)?,
        })
    }
    pub(super) fn transfer(&mut self, data: &Path, r: &Review) -> Result<()> {
        let _lease = control(data, "generation.lock")?;
        _lease.try_lock().map_err(|_| blocked())?;
        let next = self.review(data, r.destination.clone())?;
        if next.source != r.source
            || next.generation != r.generation
            || next.count != r.count
            || next.target != r.target
            || next.volume != r.volume
        {
            return Err(blocked());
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
            )?;
            if copied != r.source || inventory(&tree.path)? != r.source {
                return Err(blocked());
            }
        }
        output.sync_all()?;
        let files = inventory(&candidate)?;
        if files.len() != r.source.len()
            || files.iter().any(|(k, v)| {
                r.source
                    .get(k)
                    .is_none_or(|s| s.hash != v.hash || s.bytes != v.bytes)
            })
        {
            return Err(blocked());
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
            return Err(blocked());
        }
        let name = dest.file_name().ok_or_else(blocked)?;
        let flags = if let Some(expected) = &r.target {
            if *expected != Pin::read(&directory(dest)?)? {
                return Err(blocked());
            }
            if let Some(i) = r.previous {
                if inventory(dest)? != self.state.retained[i].files {
                    return Err(blocked());
                }
            } else if !names(dest)?.is_empty() {
                return Err(blocked());
            }
            RenameFlags::EXCHANGE
        } else {
            RenameFlags::NOREPLACE
        };
        self.state.switching = Some(Switch {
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
        if inventory(dest)? != files {
            return Err(blocked());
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
                        .ok_or_else(blocked)?;
                    let new_file = to.open_regular(path)?;
                    let new_pin =
                        Pin::read(&File::from(new_file.descriptor().try_clone_to_owned()?))?;
                    if files.get(key).is_none_or(|e| e.pin != new_pin) {
                        return Err(blocked());
                    }
                    original.physical = Some(physical(&new_pin)?);
                }
            }
        }
        if let Some(i) = r.previous {
            self.state.retained[i].path = candidate.clone();
        }
        self.state.switching = None;
        if let Some(old) = self.state.tree.replace(tree) {
            if inventory(&old.path)? != r.source {
                return Err(blocked());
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

// Written before the exclusive rename. The generation commit removes this
// record atomically with installing all of the new original references.
#[derive(Serialize, Deserialize)]
pub(super) struct Switch {
    destination: PathBuf,
    stage: PathBuf,
    volume: [u8; 16],
    previous: Option<Pin>,
    prepared: Pin,
}
impl Switch {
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
