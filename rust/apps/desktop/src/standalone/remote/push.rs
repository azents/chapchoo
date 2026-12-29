//! Optional local-owner authorization for a compatible push publisher.
use chapchoo_crypto::{BearerSecret, ExternalSecret};
use chapchoo_persistence::Store;
use chapchoo_service::{Notifications, PushForwarder};
use serde::Deserialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    origin: url::Url,
    application_id: String,
    environment: String,
    sender_seed_file: PathBuf,
    credential_file: PathBuf,
}

impl Options {
    fn configure(
        self,
        notifications: Notifications,
    ) -> Result<Notifications, Box<dyn std::error::Error>> {
        if !self.sender_seed_file.is_absolute() || !self.credential_file.is_absolute() {
            return Err(io::Error::other("Push secret paths must be absolute").into());
        }
        let sender = ExternalSecret::new(fs::read(self.sender_seed_file)?)?;
        let bearer = ExternalSecret::new(fs::read(self.credential_file)?)?;
        let credential =
            BearerSecret::parse(std::str::from_utf8(bearer.expose())?.trim().to_owned())?;
        let route = PushForwarder::new(
            self.origin,
            self.application_id,
            self.environment,
            &sender,
            credential,
        )?;
        Ok(notifications.with_push_providers(vec![Arc::new(route)])?)
    }
}

pub(super) fn configured(root: &Path, store: Store) -> Notifications {
    let notifications = Notifications::new(store);
    let bytes = match fs::read(root.join("push-forwarder.json")) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return notifications,
        Err(_) => {
            tracing::warn!("Could not read the Mac push forwarder configuration");
            return notifications;
        }
    };
    match serde_json::from_slice::<Options>(&bytes)
        .map_err(|error| -> Box<dyn std::error::Error> { error.into() })
        .and_then(|options| options.configure(notifications.clone()))
    {
        Ok(configured) => configured,
        Err(_) => {
            tracing::warn!("Invalid Mac push forwarder configuration");
            notifications
        }
    }
}
