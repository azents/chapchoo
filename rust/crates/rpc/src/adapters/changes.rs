use super::HandlerContext;
use crate::{
    ingress::{actor, now},
    status::status,
};
use chapchoo_changes::{Change, Subscription};
use chapchoo_crypto::SecretDigest;
use chapchoo_protocol::accounts::{
    ChangeScope, ClientChange, client_changes_server::ClientChanges,
};
use futures_util::{StreamExt, stream};
use std::{pin::Pin, time::Duration};
use tokio_stream::Stream;
use tonic::{Request, Response, Status};

#[derive(Debug, Clone)]
pub struct ChangesAdapter {
    pub(super) context: HandlerContext,
}

struct Watch {
    context: HandlerContext,
    actor: SecretDigest,
    changes: Subscription,
}

fn lost() -> Status {
    Status::unavailable("Change stream requires reconciliation")
}

#[tonic::async_trait]
impl ClientChanges for ChangesAdapter {
    type WatchStream = Pin<Box<dyn Stream<Item = Result<ClientChange, Status>> + Send>>;
    async fn watch(&self, request: Request<()>) -> Result<Response<Self::WatchStream>, Status> {
        self.context.admit()?;
        let actor = actor(&request)?;
        let service = &self.context.service;
        let changes = service.changes().subscribe().map_err(|_| lost())?;
        service.identity(&actor, now()?).await.map_err(status)?;
        service.await_change_commits().await.map_err(status)?;
        let watch = Watch {
            context: self.context.clone(),
            actor,
            changes,
        };
        let ready = stream::once(async {
            Ok(ClientChange {
                scope: ChangeScope::Ready.into(),
                agent_ids: vec![],
            })
        });
        let changes = stream::try_unfold(watch, |mut watch| async move {
            let next = watch.next().await?;
            Ok(Some((next, watch)))
        });
        Ok(Response::new(Box::pin(ready.chain(changes))))
    }
}

impl Watch {
    async fn next(&mut self) -> Result<ClientChange, Status> {
        loop {
            self.context.admit()?;
            let service = &self.context.service;
            let expiry = tokio::time::sleep(Duration::from_secs(30));
            tokio::pin!(expiry);
            let next = loop {
                tokio::select! {
                    result = self.changes.next() => break Some(result),
                    () = &mut expiry => break None,
                    () = tokio::time::sleep(Duration::from_secs(1)) => self.context.admit()?,
                }
            };
            self.context.admit()?;
            let Some(result) = next else {
                // Revalidate session expiry even if there is no application traffic.
                service
                    .identity(&self.actor, now()?)
                    .await
                    .map_err(status)?;
                continue;
            };
            let change = result.map_err(|_| lost())?;
            let mut agent_ids = Vec::new();
            let scope = match &change {
                Change::Conversation(_)
                | Change::Agent(_)
                | Change::Computer(_)
                | Change::Connector(_) => {
                    agent_ids = service
                        .visible_agents(&self.actor, &change, now()?)
                        .await
                        .map_err(status)?;
                    if agent_ids.is_empty() {
                        continue;
                    }
                    if matches!(change, Change::Conversation(_)) {
                        ChangeScope::Chat
                    } else {
                        ChangeScope::Agent
                    }
                }
                _ => {
                    let user = service
                        .identity(&self.actor, now()?)
                        .await
                        .map_err(status)?;
                    match change {
                        Change::Account(id) if id != user.id => continue,
                        Change::Access => continue,
                        Change::Team(ref id)
                            if !service
                                .list_teams(&self.actor, now()?)
                                .await
                                .map_err(status)?
                                .iter()
                                .any(|team| team.id == *id) =>
                        {
                            continue;
                        }
                        Change::Catalog => ChangeScope::Catalog,
                        _ => ChangeScope::Account,
                    }
                }
            };
            return Ok(ClientChange {
                scope: scope.into(),
                agent_ids,
            });
        }
    }
}
