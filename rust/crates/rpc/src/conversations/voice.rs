//! Send an ephemeral offer to the one execution authorized by the owner lease.
use super::*;
use crate::{PeerDelivery, delivery::new_call_id};
use chapchoo_protocol::control as peer;
use chapchoo_service::{AcceptanceTime, ComputersService, SecretDigest, VoiceCallScope};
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
    pub(super) async fn exchange(
        &self,
        actor: &SecretDigest,
        req: wire::OwnerCallOffer,
    ) -> Result<wire::OwnerCallAnswer, Status> {
        if req.sdp.is_empty() || req.sdp.len() > 48 * 1024 {
            return Err(Status::invalid_argument("Invalid call offer"));
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        timeout_at(deadline, async {
            let agent = self
                .computers
                .agent(actor, &req.agent_id, AcceptanceTime::System)
                .await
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
                .check_voice_offer(actor, scope(), &req.call_id, &route)
                .await
                .map_err(status)?;
            let identity = peer::CallIdentity {
                request_id: agent.computer.current_request_id.clone(),
                call_id: new_call_id()?,
                connection_id: route.component.connection_id.clone(),
            };
            let response = self
                .delivery
                .connector(
                    peer::ConnectorInvocation {
                        computer_id: agent.computer.id.clone(),
                        local_agent_id: local,
                        owner: Some(peer::ExpectedOwner {
                            instance_id: route.component.control_id.clone(),
                            connection_id: route.component.connection_id.clone(),
                        }),
                        authority: Some(peer::PeerAuthority {
                            context: Some(peer::peer_authority::Context::User(
                                peer::UserAuthority {
                                    session_credential_digest: actor.as_bytes().to_vec(),
                                },
                            )),
                        }),
                        command: Some(peer::ConnectorCommand {
                            computer: Some(peer::ComputerContext {
                                computer_id: agent.computer.id,
                                request_id: identity.request_id.clone(),
                                execution_id: execution.clone(),
                            }),
                            identity: Some(identity.clone()),
                            remaining_ms: 0,
                            operation: Some(peer::connector_command::Operation::VoiceOffer(
                                peer::VoiceOffer {
                                    agent_id: req.agent_id.clone(),
                                    conversation_id: req.conversation_id.clone(),
                                    tab_id: req.tab_id.clone(),
                                    call_id: req.call_id.clone(),
                                    sdp: req.sdp,
                                },
                            )),
                        }),
                    },
                    deadline,
                )
                .await?;
            let failed = || Status::unavailable("Audio connection was not established");
            if response.outcome != peer::ForwardingOutcome::Completed as i32 {
                return Err(failed());
            }
            let result = response
                .result
                .filter(|r| {
                    r.identity.as_ref() == Some(&identity) && r.execution_id == execution && r.ready
                })
                .ok_or_else(failed)?;
            if self
                .computers
                .check_voice_offer(actor, scope(), &req.call_id, &route)
                .await
                .map_err(status)?
                != execution
            {
                return Err(failed());
            }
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
                _ => Err(failed()),
            }
        })
        .await
        .map_err(|_| Status::deadline_exceeded("Call connection timed out"))?
    }
}
