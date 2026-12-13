//! The desktop has one active account. Replacing it drops the old tonic stream.
use super::{
    connections::{ClientState, Error, authorized, grpc, rpc_error},
    operations::Scope,
};
use chapchoo_protocol::accounts::{ChangeScope, client_changes_client::ClientChangesClient};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{State, ipc::Channel};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub(crate) struct Watch(Mutex<Option<(String, CancellationToken)>>);

impl Watch {
    fn replace(&self, id: String) -> Result<CancellationToken, Error> {
        let stop = CancellationToken::new();
        if let Some((_, previous)) = self
            .0
            .lock()
            .map_err(|_| Error::Storage)?
            .replace((id, stop.clone()))
        {
            previous.cancel();
        }
        Ok(stop)
    }
    fn close(&self, id: &str) -> Result<(), Error> {
        let mut active = self.0.lock().map_err(|_| Error::Storage)?;
        if let Some((_, stop)) = active.take_if(|(current, _)| current == id) {
            stop.cancel();
        }
        Ok(())
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Hint {
    scope: &'static str,
    agent_ids: Vec<String>,
}

#[tauri::command]
pub(crate) fn desktop_client_unwatch(
    state: State<'_, ClientState>,
    id: String,
) -> Result<(), Error> {
    state.watch.close(&id)
}

#[tauri::command]
pub(crate) async fn desktop_client_watch(
    state: State<'_, ClientState>,
    scope: Scope,
    id: String,
    events: Channel<Hint>,
) -> Result<(), Error> {
    if id.is_empty() || id.len() > 64 {
        return Err(Error::InvalidInput);
    }
    let stop = state.watch.replace(id.clone())?;
    let listen = async {
        let (channel, credential) = state
            .channel_for(&scope.account, &scope.client_api_url)
            .await?;
        let mut client = ClientChangesClient::new(channel).max_decoding_message_size(65536);
        let mut stream = grpc(client.watch(authorized(&credential, ())?))
            .await?
            .into_inner();
        loop {
            let hint = match stream.message().await {
                Ok(Some(hint)) => hint,
                Ok(None) => return Err(Error::Transport),
                Err(status) => {
                    let error = rpc_error(status);
                    if matches!(error, Error::SignInRequired) {
                        let (_, latest) = state
                            .channel_for(&scope.account, &scope.client_api_url)
                            .await?;
                        if latest.token != credential.token {
                            return Err(Error::SessionChanged);
                        }
                    }
                    return Err(error);
                }
            };
            let scope = match hint.scope() {
                ChangeScope::Ready => "ready",
                ChangeScope::Chat => "chat",
                ChangeScope::Agent => "agent",
                ChangeScope::Catalog => "catalog",
                ChangeScope::Account => "account",
                ChangeScope::Unspecified => return Err(Error::UnexpectedResponse),
            };
            let targeted = matches!(hint.scope(), ChangeScope::Agent | ChangeScope::Chat);
            if hint.agent_ids.len() > 256
                || targeted == hint.agent_ids.is_empty()
                || hint
                    .agent_ids
                    .iter()
                    .any(|id| id.is_empty() || id.len() > 128)
            {
                return Err(Error::UnexpectedResponse);
            }
            events
                .send(Hint {
                    scope,
                    agent_ids: hint.agent_ids,
                })
                .map_err(|_| Error::Transport)?;
        }
    };
    let result = tokio::select! {
        biased;
        ()=stop.cancelled()=>Ok(()),
        result=listen=>result,
    };
    state.watch.close(&id)?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_close_cannot_retire_replacement() -> Result<(), Error> {
        let watch = Watch::default();
        let old = watch.replace("old".into())?;
        let current = watch.replace("current".into())?;
        assert!(old.is_cancelled());
        watch.close("old")?;
        assert!(!current.is_cancelled());
        watch.close("current")?;
        assert!(current.is_cancelled());
        Ok(())
    }
}
