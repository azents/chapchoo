//! Send an ephemeral offer to the one execution authorized by the owner lease.
use super::*;
use crate::{PeerDelivery, delivery::new_call_id};
use chapchoo_protocol::control as peer;
use chapchoo_service::{AcceptanceTime, ComputersService, RetainedCaption, VoiceCallScope};
use tokio::time::{Duration, Instant, timeout_at};

#[derive(Debug, Clone)]
pub(super) struct Signaling {
    computers: Arc<ComputersService>,
    delivery: PeerDelivery,
}
impl ConversationServices {
    pub fn with_voice_signaling(
        mut self,
        computers: Arc<ComputersService>,
        delivery: PeerDelivery,
    ) -> Self {
        self.voice = Some(Signaling {
            computers,
            delivery,
        });
        self
    }
}
impl Signaling {
    pub(super) async fn retain_before_end(&self, actor: &Caller, scope: wire::CallCaptionRead) {
        // Use the original owner's caption read and commit fence. Retirement
        // still proceeds if that peer or the bounded read is unavailable.
        let _ = tokio::time::timeout(Duration::from_secs(2), self.captions(actor, scope)).await;
    }

    pub(super) async fn exchange(
        &self,
        actor: &Caller,
        req: wire::OwnerCallOffer,
    ) -> Result<wire::OwnerCallAnswer, Status> {
        if req.sdp.is_empty() || req.sdp.len() > 48 * 1024 {
            return Err(Status::invalid_argument("Invalid call offer"));
        }
        let scope = wire::CallCaptionRead {
            agent_id: req.agent_id,
            conversation_id: req.conversation_id,
            tab_id: req.tab_id,
            call_id: req.call_id,
        };
        let result = self
            .deliver(
                actor,
                &scope,
                peer::connector_command::Operation::VoiceOffer(peer::VoiceOffer {
                    agent_id: scope.agent_id.clone(),
                    conversation_id: scope.conversation_id.clone(),
                    tab_id: scope.tab_id.clone(),
                    call_id: scope.call_id.clone(),
                    sdp: req.sdp,
                    voice_context_version: 1,
                }),
            )
            .await?;
        match (
            result.admitted,
            result.voice_answer_sdp,
            result.voice_adapter_unsupported,
        ) {
            (Some(true), Some(sdp), false) if !sdp.is_empty() && sdp.len() <= 48 * 1024 => {
                Ok(wire::OwnerCallAnswer {
                    sdp,
                    adapter_unsupported: false,
                })
            }
            (Some(false), None, true) => Ok(wire::OwnerCallAnswer {
                sdp: String::new(),
                adapter_unsupported: true,
            }),
            _ => Err(Status::unavailable("Audio connection was not established")),
        }
    }
    pub(super) async fn captions(
        &self,
        actor: &Caller,
        req: wire::CallCaptionRead,
    ) -> Result<wire::CallCaptionBatch, Status> {
        let retired = || async {
            self.computers
                .voice_call_retired(
                    actor.admission(),
                    VoiceCallScope {
                        agent_id: &req.agent_id,
                        conversation_id: &req.conversation_id,
                        tab_id: &req.tab_id,
                    },
                    &req.call_id,
                )
                .await
                .map_err(status)
        };
        let ended = || wire::CallCaptionBatch {
            ended: true,
            call_retired: true,
            segments: Vec::new(),
        };
        if retired().await? {
            return Ok(ended());
        }
        let result = match self
            .deliver(
                actor,
                &req,
                peer::connector_command::Operation::CallCaptions(req.clone()),
            )
            .await
        {
            Ok(result) => result,
            Err(error) => {
                return if retired().await? {
                    Ok(ended())
                } else {
                    Err(error)
                };
            }
        };
        result
            .call_captions
            .ok_or_else(|| Status::unavailable("Call captions are unavailable"))
    }
    async fn deliver(
        &self,
        actor: &Caller,
        req: &wire::CallCaptionRead,
        operation: peer::connector_command::Operation,
    ) -> Result<peer::ConnectorResult, Status> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let captions = matches!(
            &operation,
            peer::connector_command::Operation::CallCaptions(_)
        );
        timeout_at(deadline, async {
            let agent = match actor {
                Caller::Session(token) => {
                    self.computers
                        .agent(token, &req.agent_id, AcceptanceTime::System)
                        .await
                }
                Caller::Local(owner, _) => {
                    self.computers
                        .local_agent(owner, &req.agent_id, AcceptanceTime::System)
                        .await
                }
            }
            .map_err(status)?;
            let local = match agent.computer.kind {
                chapchoo_domain::ComputerKind::Cloud => None,
                chapchoo_domain::ComputerKind::Local => Some(agent.id.clone()),
            };
            let route = match &local {
                Some(a) => self.computers.resolve_local_connector_route(a).await,
                None => {
                    self.computers
                        .resolve_connector_route(&agent.computer.id)
                        .await
                }
            }
            .map_err(status)?
            .ok_or_else(|| Status::unavailable("Call host is not connected"))?;
            let scope = || VoiceCallScope {
                agent_id: &req.agent_id,
                conversation_id: &req.conversation_id,
                tab_id: &req.tab_id,
            };
            let execution = self
                .computers
                .check_voice_offer(actor.admission(), scope(), &req.call_id, &route)
                .await
                .map_err(status)?;
            let identity = peer::CallIdentity {
                request_id: agent.computer.current_request_id.clone(),
                call_id: new_call_id()?,
                connection_id: route.component.connection_id.clone(),
            };
            let command = peer::ConnectorCommand {
                computer: Some(peer::ComputerContext {
                    computer_id: agent.computer.id.clone(),
                    request_id: identity.request_id.clone(),
                    execution_id: execution.clone(),
                }),
                identity: Some(identity.clone()),
                remaining_ms: 0,
                operation: Some(operation),
            };
            let response = match actor {
                Caller::Session(token) => {
                    self.delivery
                        .connector(
                            peer::ConnectorInvocation {
                                computer_id: agent.computer.id,
                                local_agent_id: local,
                                owner: Some(peer::ExpectedOwner {
                                    instance_id: route.component.control_id.clone(),
                                    connection_id: route.component.connection_id.clone(),
                                }),
                                authority: Some(peer::PeerAuthority {
                                    context: Some(peer::peer_authority::Context::User(
                                        peer::UserAuthority {
                                            session_credential_digest: token.as_bytes().to_vec(),
                                        },
                                    )),
                                }),
                                command: Some(command),
                            },
                            deadline,
                        )
                        .await?
                }
                Caller::Local(..) => {
                    let agent = local.as_deref().ok_or_else(|| {
                        Status::permission_denied("Local call requires a local Agent")
                    })?;
                    self.delivery
                        .local_connector(agent, &route, command, deadline)
                        .await?
                }
            };
            let failed = || Status::unavailable("Audio connection was not established");
            if response.outcome != peer::ForwardingOutcome::Completed as i32 {
                return Err(failed());
            }
            let mut result = response
                .result
                .filter(|r| {
                    r.identity.as_ref() == Some(&identity) && r.execution_id == execution && r.ready
                })
                .ok_or_else(failed)?;
            if captions {
                let batch = result
                    .call_captions
                    .as_mut()
                    .filter(|batch| {
                        result.admitted == Some(true)
                            && !batch.call_retired
                            && batch.segments.len() <= 12
                    })
                    .ok_or_else(|| Status::unavailable("Call captions are unavailable"))?;
                let retained = batch
                    .segments
                    .iter()
                    .map(|segment| RetainedCaption {
                        segment: segment.segment,
                        assistant: segment.assistant,
                        text: &segment.text,
                    })
                    .collect::<Vec<_>>();
                self.computers
                    .retain_call_captions(
                        actor.admission(),
                        scope(),
                        &req.call_id,
                        &route,
                        &retained,
                    )
                    .await
                    .map_err(status)?;
                // The only display source is now the committed Chat history.
                batch.segments.clear();
            } else if self
                .computers
                .check_voice_offer(actor.admission(), scope(), &req.call_id, &route)
                .await
                .map_err(status)?
                != execution
            {
                return Err(failed());
            }
            Ok(result)
        })
        .await
        .map_err(|_| Status::deadline_exceeded("Call connection timed out"))?
    }
}
