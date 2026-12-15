use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

use chapchoo_crypto::{BearerSecret, payload_fingerprint};
use rustix::fs::{Mode, OFlags};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use security_framework_sys::base::errSecItemNotFound;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use super::connections::Error;

const KEYCHAIN_SERVICE: &str = "com.chapchoo.desktop.client-session";
const MAX_REGISTRY_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AccountKey {
    pub(crate) installation_address: String,
    pub(crate) account_id: String,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
pub(super) struct Binding {
    pub(super) client_api_url: String,
    pub(super) generation: u64,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
pub(super) struct RetiredCredential {
    pub(super) account: AccountKey,
    pub(super) binding: Binding,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct SavedAccount {
    pub(super) email: String,
    pub(super) workspace_id: Option<String>,
    pub(super) committed: Option<Binding>,
    pending: Option<Binding>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(super) struct SavedServer {
    pub(super) name: String,
    pub(super) accounts: BTreeMap<String, SavedAccount>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub(super) struct Registry {
    pub(super) servers: BTreeMap<String, SavedServer>,
    pub(super) cleanup: Vec<RetiredCredential>,
    last_generation: u64,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Credential {
    pub(super) binding: Binding,
    pub(super) token: String,
    pub(super) expires_at: i64,
    pub(super) renew_at: i64,
}

impl Drop for Credential {
    fn drop(&mut self) {
        self.token.zeroize();
    }
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Credential").finish_non_exhaustive()
    }
}

pub(super) trait Keychain {
    fn get(&self, key: &AccountKey, binding: &Binding) -> Result<Option<Credential>, Error>;
    fn put(&self, key: &AccountKey, credential: &Credential) -> Result<(), Error>;
    fn delete(&self, key: &AccountKey, binding: &Binding) -> Result<(), Error>;
}

#[derive(Debug)]
pub(super) struct MacKeychain;

fn keychain_account(key: &AccountKey, binding: &Binding) -> Result<String, Error> {
    serde_json::to_string(&(key, binding.generation)).map_err(|_| Error::Storage)
}

impl Keychain for MacKeychain {
    fn get(&self, key: &AccountKey, binding: &Binding) -> Result<Option<Credential>, Error> {
        let bytes = match get_generic_password(KEYCHAIN_SERVICE, &keychain_account(key, binding)?) {
            Ok(bytes) => Zeroizing::new(bytes),
            Err(error) if error.code() == errSecItemNotFound => return Ok(None),
            Err(_) => return Err(Error::Keychain),
        };
        let credential: Credential = serde_json::from_slice(&bytes).map_err(|_| Error::Keychain)?;
        if credential.binding != *binding {
            return Err(Error::Keychain);
        }
        Ok(Some(credential))
    }

    fn put(&self, key: &AccountKey, credential: &Credential) -> Result<(), Error> {
        let bytes = Zeroizing::new(serde_json::to_vec(credential).map_err(|_| Error::Keychain)?);
        set_generic_password(
            KEYCHAIN_SERVICE,
            &keychain_account(key, &credential.binding)?,
            &bytes,
        )
        .map_err(|_| Error::Keychain)
    }

    fn delete(&self, key: &AccountKey, binding: &Binding) -> Result<(), Error> {
        match delete_generic_password(KEYCHAIN_SERVICE, &keychain_account(key, binding)?) {
            Ok(()) => Ok(()),
            Err(error) if error.code() == errSecItemNotFound => Ok(()),
            Err(_) => Err(Error::Keychain),
        }
    }
}

const MAC_KEYCHAIN_SERVICE: &str = "com.chapchoo.desktop.mac-host";

pub(super) struct MacIdentity {
    pub(super) key: AccountKey,
    pub(super) server: Option<[u8; 16]>,
    pub(super) directory: PathBuf,
    pub(super) proof: BearerSecret,
    pub(super) computer_id: Option<String>,
}

impl MacIdentity {
    pub(super) fn publish_binding(&mut self, computer_id: &str) -> Result<(), Error> {
        if !valid_computer_id(computer_id) {
            return Err(Error::UnexpectedResponse);
        }
        if let Some(expected) = &self.computer_id {
            return if expected == computer_id {
                Ok(())
            } else {
                Err(Error::Conflict)
            };
        }
        let mut file =
            tempfile::NamedTempFile::new_in(&self.directory).map_err(|_| Error::Storage)?;
        file.write_all(computer_id.as_bytes())
            .map_err(|_| Error::Storage)?;
        file.as_file().sync_all().map_err(|_| Error::Storage)?;
        file.persist_noclobber(self.directory.join("computer"))
            .map_err(|_| Error::Storage)?;
        File::open(&self.directory)
            .and_then(|directory| directory.sync_all())
            .map_err(|_| Error::Storage)?;
        self.computer_id = Some(computer_id.to_owned());
        Ok(())
    }
}

fn valid_computer_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() < 128
        && id
            .bytes()
            .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'-' | b'_'))
}

#[derive(Debug)]
pub(super) struct Repository {
    directory: PathBuf,
    _lock: File,
    pub(super) registry: Registry,
}

impl Repository {
    pub(super) fn open(directory: PathBuf) -> Result<Self, Error> {
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&directory)
            .map_err(|_| Error::Storage)?;
        let attributes = fs::symlink_metadata(&directory).map_err(|_| Error::Storage)?;
        if !attributes.is_dir() || !is_private(&attributes, 0o700) {
            return Err(Error::Storage);
        }
        let lock =
            open_private(&directory.join("connections.lock"), true).map_err(|_| Error::Storage)?;
        lock.lock().map_err(|_| Error::Storage)?;
        let registry = match open_private(&directory.join("connections.json"), false) {
            Ok(file) => {
                let mut data = Vec::new();
                file.take(MAX_REGISTRY_BYTES + 1)
                    .read_to_end(&mut data)
                    .map_err(|_| Error::Storage)?;
                if u64::try_from(data.len()).map_err(|_| Error::Storage)? > MAX_REGISTRY_BYTES {
                    return Err(Error::Storage);
                }
                serde_json::from_slice(&data).map_err(|_| Error::Storage)?
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Registry::default(),
            Err(_) => return Err(Error::Storage),
        };
        Ok(Self {
            directory,
            _lock: lock,
            registry,
        })
    }

    pub(super) fn mac_identity(
        &self,
        key: &AccountKey,
        create: bool,
    ) -> Result<Option<MacIdentity>, Error> {
        if self
            .registry
            .account(key)
            .and_then(|account| account.committed.as_ref())
            .is_none()
        {
            return Err(Error::SignInRequired);
        }
        let account = serde_json::to_string(key).map_err(|_| Error::Storage)?;
        let digest = payload_fingerprint("desktop-mac-host", &[account.as_bytes()]);
        let label: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        let directory = self.directory.join(format!("mac-{label}"));
        let directory_present = match fs::symlink_metadata(&directory) {
            Ok(info) if info.is_dir() && is_private(&info, 0o700) => true,
            Ok(_) => return Err(Error::Storage),
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(_) => return Err(Error::Storage),
        };
        if !create && !directory_present {
            return Ok(None);
        }
        let proof = match get_generic_password(MAC_KEYCHAIN_SERVICE, &account) {
            Ok(data) => {
                let data = Zeroizing::new(data);
                BearerSecret::parse(
                    std::str::from_utf8(&data)
                        .map_err(|_| Error::Keychain)?
                        .to_owned(),
                )
                .map_err(|_| Error::Keychain)?
            }
            Err(error) if error.code() == errSecItemNotFound && !directory_present => {
                if !create {
                    return Ok(None);
                }
                let proof = BearerSecret::generate().map_err(|_| Error::Keychain)?;
                set_generic_password(MAC_KEYCHAIN_SERVICE, &account, proof.expose().as_bytes())
                    .map_err(|_| Error::Keychain)?;
                proof
            }
            Err(_) => return Err(Error::Keychain),
        };
        if !directory_present {
            if !create {
                return Ok(None);
            }
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&directory)
                .map_err(|_| Error::Storage)?;
            File::open(&self.directory)
                .and_then(|directory| directory.sync_all())
                .map_err(|_| Error::Storage)?;
        }
        let computer_id = match open_private(&directory.join("computer"), false) {
            Ok(file) => {
                let mut id = String::new();
                file.take(128)
                    .read_to_string(&mut id)
                    .map_err(|_| Error::Storage)?;
                if !valid_computer_id(&id) {
                    return Err(Error::Storage);
                }
                Some(id)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(_) => return Err(Error::Storage),
        };
        Ok(Some(MacIdentity {
            key: key.clone(),
            server: None,
            directory: fs::canonicalize(directory).map_err(|_| Error::Storage)?,
            proof,
            computer_id,
        }))
    }

    pub(super) fn save(&self) -> Result<(), Error> {
        let data = serde_json::to_vec(&self.registry).map_err(|_| Error::Storage)?;
        if u64::try_from(data.len()).map_err(|_| Error::Storage)? > MAX_REGISTRY_BYTES {
            return Err(Error::Storage);
        }
        let mut temporary =
            tempfile::NamedTempFile::new_in(&self.directory).map_err(|_| Error::Storage)?;
        temporary.write_all(&data).map_err(|_| Error::Storage)?;
        temporary.as_file().sync_all().map_err(|_| Error::Storage)?;
        temporary
            .persist(self.directory.join("connections.json"))
            .map_err(|_| Error::Storage)?;
        File::open(&self.directory)
            .and_then(|directory| directory.sync_all())
            .map_err(|_| Error::Storage)
    }

    pub(super) fn recover(&mut self, keychain: &impl Keychain) -> Result<(), Error> {
        let pending = self
            .registry
            .servers
            .iter()
            .flat_map(|(installation, server)| {
                server
                    .accounts
                    .iter()
                    .filter(|(_, account)| account.pending.is_some())
                    .map(|(id, _)| AccountKey {
                        installation_address: installation.clone(),
                        account_id: id.clone(),
                    })
            })
            .collect::<Vec<_>>();
        for key in pending {
            match self.reconcile(keychain, &key) {
                Ok(()) | Err(Error::Keychain) => (),
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn reconcile(&mut self, keychain: &impl Keychain, key: &AccountKey) -> Result<(), Error> {
        let account = self
            .registry
            .account_mut(key)
            .ok_or(Error::AccountRemoved)?;
        if let Some(pending) = account.pending.clone() {
            let stored = keychain.get(key, &pending)?;
            account.pending = None;
            if stored.is_some_and(|secret| secret.binding == pending)
                && let Some(previous) = account.committed.replace(pending)
            {
                self.registry.cleanup.push(RetiredCredential {
                    account: key.clone(),
                    binding: previous,
                });
            }
            self.save()?;
        }
        Ok(())
    }

    pub(super) fn credential(
        &mut self,
        keychain: &impl Keychain,
        key: &AccountKey,
    ) -> Result<Credential, Error> {
        self.reconcile(keychain, key)?;
        let committed = self
            .registry
            .account(key)
            .and_then(|account| account.committed.as_ref())
            .ok_or(Error::SignInRequired)?;
        keychain.get(key, committed)?.ok_or(Error::SignInRequired)
    }

    pub(super) fn store_credential(
        &mut self,
        keychain: &impl Keychain,
        key: &AccountKey,
        email: String,
        source: Option<&Binding>,
        mut credential: Credential,
    ) -> Result<(), Error> {
        if self
            .registry
            .account(key)
            .is_some_and(|entry| entry.pending.is_some())
        {
            self.reconcile(keychain, key)?;
        }
        let current = self.registry.account(key);
        if source.is_some() && current.and_then(|entry| entry.committed.as_ref()) != source {
            return Err(if current.is_some() {
                Error::SessionChanged
            } else {
                Error::AccountRemoved
            });
        }
        let mut account = current.cloned().unwrap_or(SavedAccount {
            email: email.clone(),
            workspace_id: None,
            committed: None,
            pending: None,
        });
        self.registry.last_generation = self
            .registry
            .last_generation
            .checked_add(1)
            .ok_or(Error::Storage)?;
        credential.binding.generation = self.registry.last_generation;
        account.email = email;
        account.pending = Some(credential.binding.clone());
        self.registry.insert_account(key, account.clone());
        self.save()?;
        keychain.put(key, &credential)?;
        if let Some(previous) = account.committed.replace(credential.binding.clone()) {
            self.registry.cleanup.push(RetiredCredential {
                account: key.clone(),
                binding: previous,
            });
        }
        account.pending = None;
        self.registry.insert_account(key, account);
        self.save()
    }

    pub(super) fn set_workspace(
        &mut self,
        key: &AccountKey,
        binding: &Binding,
        workspace_id: String,
    ) -> Result<(), Error> {
        let account = self
            .registry
            .account_mut(key)
            .ok_or(Error::AccountRemoved)?;
        if account.pending.is_some() || account.committed.as_ref() != Some(binding) {
            return Err(Error::SessionChanged);
        }
        account.workspace_id = Some(workspace_id);
        self.save()
    }

    pub(super) fn record_cleanup(&mut self, cleaned: &[RetiredCredential]) -> Result<(), Error> {
        let count = self.registry.cleanup.len();
        self.registry.cleanup.retain(|item| !cleaned.contains(item));
        if self.registry.cleanup.len() != count {
            self.save()?;
        }
        Ok(())
    }

    pub(super) fn remove(
        &mut self,
        installation: &str,
        account_id: Option<&str>,
    ) -> Result<Vec<RetiredCredential>, Error> {
        let Some(server) = self.registry.servers.get_mut(installation) else {
            return Ok(Vec::new());
        };
        let removed = match account_id {
            Some(id) => server.accounts.remove_entry(id).into_iter().collect(),
            None => std::mem::take(&mut server.accounts),
        };
        if server.accounts.is_empty() {
            self.registry.servers.remove(installation);
        }
        let mut retired = Vec::new();
        for (account_id, account) in removed {
            let key = AccountKey {
                installation_address: installation.to_owned(),
                account_id,
            };
            retired.extend(
                account
                    .committed
                    .into_iter()
                    .chain(account.pending)
                    .map(|binding| RetiredCredential {
                        account: key.clone(),
                        binding,
                    }),
            );
        }
        self.registry.cleanup.extend(retired.iter().cloned());
        self.save()?;
        Ok(retired)
    }
}

impl Registry {
    pub(super) fn account(&self, key: &AccountKey) -> Option<&SavedAccount> {
        self.servers
            .get(&key.installation_address)?
            .accounts
            .get(&key.account_id)
    }

    pub(super) fn account_mut(&mut self, key: &AccountKey) -> Option<&mut SavedAccount> {
        self.servers
            .get_mut(&key.installation_address)?
            .accounts
            .get_mut(&key.account_id)
    }

    fn insert_account(&mut self, key: &AccountKey, account: SavedAccount) {
        self.servers
            .entry(key.installation_address.clone())
            .or_insert_with(|| SavedServer {
                name: url::Url::parse(&key.installation_address)
                    .ok()
                    .and_then(|address| address.host_str().map(str::to_owned))
                    .unwrap_or_else(|| key.installation_address.clone()),
                accounts: BTreeMap::new(),
            })
            .accounts
            .insert(key.account_id.clone(), account);
    }
}

fn is_private(metadata: &fs::Metadata, mode: u32) -> bool {
    metadata.uid() == rustix::process::getuid().as_raw()
        && metadata.permissions().mode() & 0o7777 == mode
}

fn open_private(path: &Path, create: bool) -> io::Result<File> {
    let access = if create {
        OFlags::RDWR | OFlags::CREATE
    } else {
        OFlags::RDONLY
    };
    let file = File::from(rustix::fs::open(
        path,
        access | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?);
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 || !is_private(&metadata, 0o600) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[derive(Default)]
    struct MemoryKeychain {
        entries: RefCell<BTreeMap<(AccountKey, u64), Vec<u8>>>,
        fail_put: Cell<bool>,
        fail_delete: Cell<bool>,
    }

    impl Keychain for MemoryKeychain {
        fn get(&self, key: &AccountKey, binding: &Binding) -> Result<Option<Credential>, Error> {
            self.entries
                .borrow()
                .get(&(key.clone(), binding.generation))
                .map(|stored| serde_json::from_slice(stored).map_err(|_| Error::Keychain))
                .transpose()
        }

        fn put(&self, key: &AccountKey, credential: &Credential) -> Result<(), Error> {
            if self.fail_put.get() {
                return Err(Error::Keychain);
            }
            let data = serde_json::to_vec(credential).map_err(|_| Error::Keychain)?;
            self.entries
                .borrow_mut()
                .insert((key.clone(), credential.binding.generation), data);
            Ok(())
        }

        fn delete(&self, key: &AccountKey, binding: &Binding) -> Result<(), Error> {
            if self.fail_delete.get() {
                return Err(Error::Keychain);
            }
            self.entries
                .borrow_mut()
                .remove(&(key.clone(), binding.generation));
            Ok(())
        }
    }

    fn key(installation: &str, id: &str) -> AccountKey {
        AccountKey {
            installation_address: format!("https://{installation}.example.invalid"),
            account_id: id.to_owned(),
        }
    }

    fn secret(origin: &str) -> Credential {
        Credential {
            binding: Binding {
                client_api_url: origin.to_owned(),
                generation: 0,
            },
            token: "fixture-token-that-cannot-be-used".into(),
            expires_at: 100,
            renew_at: 50,
        }
    }

    #[test]
    fn recovers_a_pending_first_save_only_after_the_matching_secret_exists() -> Result<(), Error> {
        let directory = tempfile::tempdir().map_err(|_| Error::Storage)?;
        let location = directory.path().join("registry");
        let account = key("first", "same-id");
        let vault = MemoryKeychain::default();
        let mut repository = Repository::open(location.clone())?;
        let mut credential = secret("https://destination.example.invalid");
        vault.fail_put.set(true);
        assert_eq!(
            repository.store_credential(
                &vault,
                &account,
                "test@example.invalid".into(),
                None,
                secret(&credential.binding.client_api_url)
            ),
            Err(Error::Keychain)
        );
        let saved = repository
            .registry
            .account(&account)
            .ok_or(Error::Storage)?;
        assert!(saved.committed.is_none());
        credential.binding = saved.pending.clone().ok_or(Error::Storage)?;
        vault.fail_put.set(false);
        vault.put(&account, &credential)?;
        drop(repository);
        let mut reopened = Repository::open(location)?;
        reopened.recover(&vault)?;
        assert_eq!(
            reopened.credential(&vault, &account)?.binding,
            credential.binding
        );
        Ok(())
    }

    #[test]
    fn removal_fences_renewal_and_retains_cleanup_without_reconnecting() -> Result<(), Error> {
        let directory = tempfile::tempdir().map_err(|_| Error::Storage)?;
        let mut repository = Repository::open(directory.path().join("registry"))?;
        let vault = MemoryKeychain::default();
        let first = key("first", "same-id");
        let second = key("second", "same-id");
        for account in [&first, &second] {
            repository.store_credential(
                &vault,
                account,
                "test@example.invalid".into(),
                None,
                secret(&account.installation_address),
            )?;
        }
        let first_binding = repository.credential(&vault, &first)?.binding.clone();
        vault.fail_delete.set(true);
        let removed = repository.remove(&first.installation_address, Some(&first.account_id))?;
        assert_eq!(removed.len(), 1);
        assert!(matches!(
            repository.credential(&vault, &first),
            Err(Error::AccountRemoved)
        ));
        assert_eq!(
            repository.store_credential(
                &vault,
                &first,
                "test@example.invalid".into(),
                Some(&first_binding),
                secret(&first.installation_address),
            ),
            Err(Error::AccountRemoved),
        );
        assert_eq!(
            repository
                .credential(&vault, &second)?
                .binding
                .client_api_url,
            second.installation_address
        );
        assert!(vault.get(&first, &first_binding)?.is_some());
        assert_eq!(vault.delete(&first, &first_binding), Err(Error::Keychain));
        repository.store_credential(
            &vault,
            &first,
            "test@example.invalid".into(),
            None,
            secret(&first.installation_address),
        )?;
        let replacement = repository.credential(&vault, &first)?.binding.clone();
        vault.fail_delete.set(false);
        vault.delete(&first, &first_binding)?;
        repository.record_cleanup(&removed)?;
        assert!(vault.get(&first, &first_binding)?.is_none());
        assert_eq!(repository.credential(&vault, &first)?.binding, replacement);
        Ok(())
    }

    #[test]
    fn a_rotation_cannot_overwrite_a_reauthenticated_destination() -> Result<(), Error> {
        let directory = tempfile::tempdir().map_err(|_| Error::Storage)?;
        let mut repository = Repository::open(directory.path().join("registry"))?;
        let vault = MemoryKeychain::default();
        let account = key("first", "same-id");
        let old = "https://previous.example.invalid";
        let new = "https://connected.example.invalid";
        repository.store_credential(
            &vault,
            &account,
            "test@example.invalid".into(),
            None,
            secret(old),
        )?;
        let previous = repository.credential(&vault, &account)?.binding.clone();
        repository.store_credential(
            &vault,
            &account,
            "test@example.invalid".into(),
            None,
            secret(new),
        )?;
        assert_eq!(
            repository.store_credential(
                &vault,
                &account,
                "test@example.invalid".into(),
                Some(&previous),
                secret(old),
            ),
            Err(Error::SessionChanged),
        );
        assert_eq!(
            repository
                .credential(&vault, &account)?
                .binding
                .client_api_url,
            new
        );
        Ok(())
    }

    #[test]
    fn a_rotation_cannot_overwrite_a_secret_from_an_interrupted_reauthentication()
    -> Result<(), Error> {
        let directory = tempfile::tempdir().map_err(|_| Error::Storage)?;
        let location = directory.path().join("registry");
        let mut repository = Repository::open(location.clone())?;
        let vault = MemoryKeychain::default();
        let account = key("first", "same-id");
        let old = "https://previous.example.invalid";
        let new = "https://connected.example.invalid";
        repository.store_credential(
            &vault,
            &account,
            "test@example.invalid".into(),
            None,
            secret(old),
        )?;
        let previous = repository.credential(&vault, &account)?.binding.clone();

        let mut replacement = secret(new);
        repository.registry.last_generation += 1;
        replacement.binding.generation = repository.registry.last_generation;
        repository
            .registry
            .account_mut(&account)
            .ok_or(Error::Storage)?
            .pending = Some(replacement.binding.clone());
        repository.save()?;
        vault.put(&account, &replacement)?;
        drop(repository);

        let mut reopened = Repository::open(location)?;
        assert_eq!(
            reopened.set_workspace(&account, &previous, "old-workspace".to_owned()),
            Err(Error::SessionChanged),
        );
        assert_eq!(
            reopened.store_credential(
                &vault,
                &account,
                "test@example.invalid".into(),
                Some(&previous),
                secret(old),
            ),
            Err(Error::SessionChanged),
        );
        assert_eq!(
            reopened.credential(&vault, &account)?.binding,
            replacement.binding
        );
        Ok(())
    }
}
