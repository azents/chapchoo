//! Owner-only byte stream on the initially resolved Connector.
use crate::{PeerDelivery, delivery::new_call_id, status::status};
use chapchoo_protocol::{control as peer, conversations as wire};
use chapchoo_service::{
    ChatOriginalScope, ComputersService, ConversationMessageScope, OwnedChatOriginal, SecretDigest,
};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{Semaphore, mpsc},
    time::{Instant, timeout_at},
};
use tokio_stream::wrappers::ReceiverStream;
use tonic::Status;

pub(crate) type OriginalStream = ReceiverStream<Result<wire::ChatOriginalChunk, Status>>;

pub(crate) fn scope(request: &wire::ChatOriginalRequest) -> Result<ChatOriginalScope<'_>, Status> {
    let scope = request
        .scope
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Message scope is required"))?;
    Ok(ChatOriginalScope {
        conversation: ConversationMessageScope {
            agent_id: &scope.agent_id,
            conversation_id: &scope.conversation_id,
        },
        message_id: &request.message_id,
        attachment_id: &request.attachment_id,
    })
}

#[derive(Debug, Clone)]
pub(crate) struct OriginalReader {
    computers: Arc<ComputersService>,
    delivery: PeerDelivery,
    capacity: Arc<Semaphore>,
}
impl OriginalReader {
    pub fn new(computers: Arc<ComputersService>, delivery: PeerDelivery) -> Self {
        Self {
            computers,
            delivery,
            capacity: Arc::new(Semaphore::new(8)),
        }
    }

    pub async fn start(
        &self,
        actor: SecretDigest,
        request: wire::ChatOriginalRequest,
    ) -> Result<OriginalStream, Status> {
        let capacity = self
            .capacity
            .clone()
            .try_acquire_owned()
            .map_err(|_| Status::resource_exhausted("Original reader is busy"))?;
        let deadline = Instant::now() + Duration::from_secs(120);
        let (original, route) = timeout_at(deadline, async {
            let original = self
                .computers
                .chat_original(&actor, &scope(&request)?)
                .await
                .map_err(status)?;
            if original.execution_id.is_none() {
                return Err(Status::failed_precondition(
                    "Original Computer is not running",
                ));
            }
            let route = self.current_route(&original).await?;
            Ok::<_, Status>((original, route))
        })
        .await
        .map_err(|_| Status::deadline_exceeded("Original read timed out"))??;
        let transfer = Transfer {
            reader: self.clone(),
            actor,
            request,
            original,
            route,
            read_id: new_call_id()?,
            deadline,
        };
        let first = transfer.read(0).await?;
        let (tx, rx) = mpsc::channel(1);
        tokio::spawn(async move {
            let _capacity = capacity;
            let finished = timeout_at(deadline, async {
                let size = first.size_bytes;
                let mut offset = first.content.len() as u64;
                let missing = first.confirmed_missing == Some(true);
                if tx.send(Ok(first)).await.is_err() || transfer.request.probe || missing {
                    return Ok(());
                }
                while offset < size {
                    let next = tokio::select! {
                        _ = tx.closed() => return Ok(()),
                        next = transfer.read(offset) => next,
                    }?;
                    if next.size_bytes != size {
                        return Err(incomplete());
                    }
                    offset += next.content.len() as u64;
                    if tx.send(Ok(next)).await.is_err() {
                        return Ok(());
                    }
                }
                Ok(())
            })
            .await;
            match finished {
                Ok(Err(error)) => {
                    let _ = tx.try_send(Err(error));
                }
                Err(_) => {
                    let _ = tx.try_send(Err(Status::deadline_exceeded("Original read timed out")));
                }
                Ok(Ok(())) => {}
            }
        });
        Ok(ReceiverStream::new(rx))
    }

    async fn current_route(
        &self,
        original: &OwnedChatOriginal,
    ) -> Result<peer::ExpectedOwner, Status> {
        let route = match &original.local_agent_id {
            Some(agent) => self.computers.resolve_local_connector_route(agent).await,
            None => {
                self.computers
                    .resolve_connector_route(&original.computer_id)
                    .await
            }
        }
        .map_err(status)?
        .ok_or_else(incomplete)?;
        Ok(peer::ExpectedOwner {
            instance_id: route.component.control_id,
            connection_id: route.component.connection_id,
        })
    }
}

struct Transfer {
    reader: OriginalReader,
    actor: SecretDigest,
    request: wire::ChatOriginalRequest,
    original: OwnedChatOriginal,
    route: peer::ExpectedOwner,
    read_id: String,
    deadline: Instant,
}
impl Transfer {
    async fn read(&self, offset: u64) -> Result<wire::ChatOriginalChunk, Status> {
        timeout_at(self.deadline, self.read_current(offset))
            .await
            .map_err(|_| Status::deadline_exceeded("Original read timed out"))?
    }

    async fn read_current(&self, offset: u64) -> Result<wire::ChatOriginalChunk, Status> {
        let computer_id = &self.original.computer_id;
        let execution_id = self
            .original
            .execution_id
            .as_deref()
            .ok_or_else(incomplete)?;
        let operation = peer::ReadSharedOriginal {
            scope: Some(self.request.clone()),
            read_id: self.read_id.clone(),
            offset,
            location: None,
        };
        let result = self
            .reader
            .delivery
            .connector(
                peer::ConnectorInvocation {
                    computer_id: computer_id.clone(),
                    local_agent_id: self.original.local_agent_id.clone(),
                    owner: Some(self.route.clone()),
                    authority: Some(peer::PeerAuthority {
                        context: Some(peer::peer_authority::Context::User(peer::UserAuthority {
                            session_credential_digest: self.actor.as_bytes().to_vec(),
                        })),
                    }),
                    command: Some(peer::ConnectorCommand {
                        computer: Some(peer::ComputerContext {
                            computer_id: computer_id.clone(),
                            request_id: self.original.request_id.clone(),
                            execution_id: execution_id.into(),
                        }),
                        identity: Some(peer::CallIdentity {
                            request_id: self.original.request_id.clone(),
                            call_id: new_call_id()?,
                            connection_id: self.route.connection_id.clone(),
                        }),
                        remaining_ms: 0,
                        operation: Some(peer::connector_command::Operation::ReadSharedOriginal(
                            operation,
                        )),
                    }),
                },
                self.deadline,
            )
            .await?;
        if result.outcome != peer::ForwardingOutcome::Completed as i32
            || self.reader.current_route(&self.original).await? != self.route
            || self
                .reader
                .computers
                .chat_original(&self.actor, &scope(&self.request)?)
                .await
                .map_err(status)?
                != self.original
        {
            return Err(incomplete());
        }
        let result = result
            .result
            .and_then(|result| result.shared_original)
            .ok_or_else(incomplete)?;
        if result.missing && result.chunk.is_none() && offset == 0 {
            return Ok(wire::ChatOriginalChunk {
                confirmed_missing: Some(true),
                ..Default::default()
            });
        }
        let mut chunk = result
            .chunk
            .filter(|_| !result.missing)
            .ok_or_else(incomplete)?;
        chunk.confirmed_missing = None;
        let expected = if self.request.probe {
            0
        } else {
            chunk.size_bytes.saturating_sub(offset).min(32 * 1024)
        };
        if chunk.offset != offset
            || chunk.size_bytes < offset
            || chunk.content.len() as u64 != expected
        {
            return Err(incomplete());
        }
        if offset == 0 {
            chunk.display_name = self.original.display_name.clone();
        }
        Ok(chunk)
    }
}

fn incomplete() -> Status {
    Status::unavailable("Shared original is not available on the current Connector")
}
