use super::{DesktopError, DesktopResult, Host};
use chapchoo_protocol::relay::Grant;
use chapchoo_relay::{
    inner::Identity,
    pairing::{Devices, Registry},
};
use prost::Message;
use security_framework::passwords::{get_generic_password, set_generic_password};
use security_framework_sys::base::errSecItemNotFound;
use serde::{Deserialize, Serialize};
use std::{io::Write, path::Path, sync::Arc};
use zeroize::Zeroizing;
const SERVICE: &str = "com.chapchoo.desktop.remote";

#[derive(Serialize, Deserialize)]
struct Saved {
    account: String,
    public: Vec<u8>,
    devices: Devices,
}
pub(super) fn read<T: serde::de::DeserializeOwned>(path: &Path) -> DesktopResult<Option<T>> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| DesktopError::Storage),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(DesktopError::Storage),
    }
}
pub(super) fn write<T: Serialize>(path: &Path, value: &T) -> DesktopResult<()> {
    let dir = path.parent().ok_or(DesktopError::Storage)?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| DesktopError::Storage)?;
    let bytes = serde_json::to_vec(value).map_err(|_| DesktopError::Storage)?;
    file.write_all(&bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| DesktopError::Storage)?;
    file.persist(path).map_err(|_| DesktopError::Storage)?;
    Ok(())
}

pub(super) fn open(host: &Host) -> DesktopResult<(Arc<Identity>, Registry)> {
    let path = host.root.join("remote-devices.json");
    let saved = read::<Saved>(&path)?;
    let bytes = match get_generic_password(SERVICE, &host.account) {
        Ok(bytes) => Zeroizing::new(bytes),
        Err(e) if e.code() == errSecItemNotFound && saved.is_none() => {
            let bytes = Identity::generate().map_err(|_| DesktopError::Keychain)?;
            set_generic_password(SERVICE, &host.account, &bytes)
                .map_err(|_| DesktopError::Keychain)?;
            bytes
        }
        Err(_) => return Err(DesktopError::Keychain),
    };
    let identity = Arc::new(Identity::load(&bytes).map_err(|_| DesktopError::Keychain)?);
    let public = identity.public;
    let devices = match saved {
        Some(saved) if saved.public == public && saved.account == host.account => saved.devices,
        Some(_) => return Err(DesktopError::Keychain),
        None => Devices::default(),
    };
    let account = host.account.clone();
    let name = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .filter(|r| r.status.success())
        .and_then(|r| String::from_utf8(r.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|n| !n.is_empty() && n.len() <= 128 && !n.chars().any(char::is_control))
        .unwrap_or_else(|| "Mac".to_owned());
    let registry = Registry::open(
        public,
        name,
        account.clone(),
        host.team.clone(),
        devices,
        Box::new(move |devices| {
            write(
                &path,
                &Saved {
                    account: account.clone(),
                    public: public.to_vec(),
                    devices: devices.clone(),
                },
            )
            .map_err(|_| super::client::unavailable())
        }),
    )
    .map_err(|_| DesktopError::Storage)?;
    Ok((identity, registry))
}
pub(super) fn grant(path: &Path) -> Option<Grant> {
    let bytes = read::<Vec<u8>>(path).ok()??;
    Grant::decode(bytes.as_slice()).ok()
}
