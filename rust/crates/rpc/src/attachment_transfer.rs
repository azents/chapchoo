//! Authenticated Connector-only attachment reads. No method grants dispatch.

use crate::{ingress::actor, status::status};
use chapchoo_crypto::SecretDigest;
use chapchoo_domain::{NativeConversationId, SnapshotId};
use chapchoo_protocol::conversations::{
    self as wire,
    connector_attachment_transfer_server::{
        ConnectorAttachmentTransfer, ConnectorAttachmentTransferServer,
    },
};
use chapchoo_service::{
    AttachmentPickup, AttachmentPullError, ConnectorAttachmentData, ConnectorSource,
    ConversationDeliveryTarget, ConversationOperationForwarding, StagedAttachment,
};
use prost::Message;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::{sync::mpsc, time::timeout_at};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status};

pub(crate) const MAX_ATTACHMENT_RPC_BYTES: usize = 64 * 1024;
// Admission charges at least seven times the generated path byte bound per
// member. Even the resulting maximum member count with all 1024-byte names
// fits this response envelope. Chunk and proof budgets do not use this bound.
pub(crate) const MAX_ATTACHMENT_MANIFEST_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ConnectorAttachmentServices {
    data: ConnectorAttachmentData,
    admission: Arc<AtomicBool>,
}

impl ConnectorAttachmentServices {
    pub fn new(data: ConnectorAttachmentData, admission: Arc<AtomicBool>) -> Self {
        Self { data, admission }
    }

    pub fn server(&self) -> ConnectorAttachmentTransferServer<Self> {
        ConnectorAttachmentTransferServer::new(self.clone())
            .max_decoding_message_size(MAX_ATTACHMENT_RPC_BYTES)
            .max_encoding_message_size(MAX_ATTACHMENT_MANIFEST_BYTES)
    }

    fn admit(&self) -> Result<(), Status> {
        if self.admission.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(Status::unavailable("Control is draining"))
        }
    }
}

struct Pickup {
    source: wire::CaptureSource,
    command: wire::InputCommand,
    target: ConversationDeliveryTarget,
    claim_id: String,
}

impl Pickup {
    fn parse(value: wire::AttachmentPickupRequest) -> Result<Self, Status> {
        let source = value
            .source
            .ok_or_else(|| Status::invalid_argument("Connector source required"))?;
        let command = value
            .operation
            .ok_or_else(|| Status::invalid_argument("Input operation required"))?;
        let target = command
            .target
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Native target required"))?;
        let target = ConversationDeliveryTarget {
            snapshot: SnapshotId::parse(target.snapshot_id.clone())
                .map_err(|_| Status::invalid_argument("Invalid snapshot"))?,
            native_session: NativeConversationId::parse(target.native_session_id.clone())
                .map_err(|_| Status::invalid_argument("Invalid native session"))?,
        };
        Ok(Self {
            source,
            command,
            target,
            claim_id: value.claim_id,
        })
    }

    fn source<'a>(&'a self, credential: &'a SecretDigest) -> ConnectorSource<'a> {
        ConnectorSource {
            session_id: &self.source.session_id,
            control_id: &self.source.control_id,
            connection_id: &self.source.connection_id,
            credential,
        }
    }

    fn operation(&self) -> ConversationOperationForwarding<'_> {
        ConversationOperationForwarding {
            agent_id: &self.command.agent_id,
            conversation_id: &self.command.conversation_id,
            operation_id: &self.command.operation_id,
            target: &self.target,
        }
    }

    fn request<'a>(
        &'a self,
        operation: &'a ConversationOperationForwarding<'a>,
    ) -> AttachmentPickup<'a> {
        AttachmentPickup {
            operation,
            claim_id: &self.claim_id,
        }
    }
}

fn read_status(error: AttachmentPullError) -> Status {
    match error {
        AttachmentPullError::Metadata(error) => status(error.into()),
        AttachmentPullError::NotInManifest => {
            Status::not_found("Attachment not in active manifest")
        }
        AttachmentPullError::Busy => Status::resource_exhausted("Attachment transfers are busy"),
        AttachmentPullError::Deadline => {
            Status::deadline_exceeded("Attachment transfer exceeded its deadline")
        }
        AttachmentPullError::LengthMismatch => {
            Status::data_loss("Attachment length did not match its manifest")
        }
        AttachmentPullError::ConfirmedMissing => {
            Status::data_loss("Exact pending attachment unavailable; input was not sent")
        }
        AttachmentPullError::Io(_) | AttachmentPullError::Hosted(_) => {
            Status::unavailable("Attachment storage read not confirmed")
        }
    }
}

#[tonic::async_trait]
impl ConnectorAttachmentTransfer for ConnectorAttachmentServices {
    async fn manifest(
        &self,
        request: Request<wire::AttachmentPickupRequest>,
    ) -> Result<Response<wire::InputAttachmentManifest>, Status> {
        self.admit()?;
        let credential = actor(&request)?;
        let pickup = Pickup::parse(request.into_inner())?;
        let operation = pickup.operation();
        let source = pickup.source(&credential);
        let manifest = wire::InputAttachmentManifest {
            members: self
                .data
                .manifest(&source, &pickup.request(&operation))
                .await
                .map_err(read_status)?
                .into_iter()
                .map(|member| wire::InputAttachmentMember {
                    attachment_id: member.attachment_id,
                    display_name: member.display_name,
                    size_bytes: member.size_bytes,
                    sha256: member.sha256.to_vec(),
                })
                .collect(),
        };
        if manifest.encoded_len() > MAX_ATTACHMENT_MANIFEST_BYTES {
            return Err(Status::resource_exhausted(
                "Attachment manifest exceeds the transfer budget",
            ));
        }
        Ok(Response::new(manifest))
    }

    type PullStream = ReceiverStream<Result<wire::InputAttachmentFrame, Status>>;

    async fn verify_staging(
        &self,
        request: Request<wire::VerifyInputAttachmentStaging>,
    ) -> Result<Response<()>, Status> {
        self.admit()?;
        let credential = actor(&request)?;
        let value = request.into_inner();
        let pickup = Pickup::parse(
            value
                .pickup
                .ok_or_else(|| Status::invalid_argument("Attachment pickup required"))?,
        )?;
        let members = value
            .members
            .into_iter()
            .map(|member| {
                Ok::<_, Status>(StagedAttachment {
                    attachment_id: member.attachment_id,
                    size_bytes: member.size_bytes,
                    sha256: member
                        .sha256
                        .try_into()
                        .map_err(|_| Status::invalid_argument("Invalid attachment digest"))?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.data
            .verify_staging(
                &pickup.source(&credential),
                &pickup.request(&pickup.operation()),
                &members,
            )
            .await
            .map_err(read_status)?;
        Ok(Response::new(()))
    }

    async fn pull(
        &self,
        request: Request<wire::PullInputAttachmentRequest>,
    ) -> Result<Response<Self::PullStream>, Status> {
        self.admit()?;
        let credential = actor(&request)?;
        let value = request.into_inner();
        let attachment = value.attachment_id;
        let pickup = Pickup::parse(
            value
                .pickup
                .ok_or_else(|| Status::invalid_argument("Attachment pickup required"))?,
        )?;
        let mut pull = self
            .data
            .open(
                &pickup.source(&credential),
                &pickup.request(&pickup.operation()),
                &attachment,
            )
            .await
            .map_err(read_status)?;
        let deadline = pull.deadline();
        let service = self.clone();
        let (sender, receiver) = mpsc::channel(1);
        tokio::spawn(async move {
            let source = pickup.source(&credential);
            let operation = pickup.operation();
            let scope = pickup.request(&operation);
            loop {
                // Do not read ahead of the receiver. Overall timeout also
                // bounds an idle or stalled receiver and drops the byte lease.
                let Ok(Ok(slot)) = timeout_at(deadline, sender.reserve()).await else {
                    return;
                };
                let frame = tokio::select! {
                    () = sender.closed() => return,
                    result = timeout_at(deadline, async {
                        let bytes = pull.next_frame().await.map_err(read_status)?;
                        service.admit()?;
                        service.data.require_member(&source, &scope, &attachment).await.map_err(read_status)?;
                        Ok::<_, Status>(bytes)
                    }) => result.unwrap_or_else(|_| Err(Status::deadline_exceeded("Attachment transfer exceeded its deadline"))),
                };
                match frame {
                    Ok(Some(content)) => slot.send(Ok(wire::InputAttachmentFrame {
                        content,
                        complete: false,
                    })),
                    Ok(None) => {
                        slot.send(Ok(wire::InputAttachmentFrame {
                            content: Vec::new(),
                            complete: true,
                        }));
                        return;
                    }
                    Err(error) => {
                        slot.send(Err(error));
                        return;
                    }
                }
            }
        });
        Ok(Response::new(ReceiverStream::new(receiver)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chapchoo_domain::{MAX_STAGED_ATTACHMENT_PATH_BYTES, check_attachment_input_budget};
    use chapchoo_protocol::control;

    #[test]
    fn admitted_attachment_sets_fit_their_wire_envelopes() -> Result<(), &'static str> {
        let count = (1..=1024)
            .find(|&count| {
                check_attachment_input_budget("x", std::iter::repeat_n("x", count)).is_err()
            })
            .ok_or("Native admission did not bound member count")?
            - 1;
        let pickup = wire::AttachmentPickupRequest {
            source: Some(wire::CaptureSource {
                session_id: "s".repeat(128),
                control_id: "c".repeat(128),
                connection_id: "r".repeat(128),
            }),
            operation: Some(wire::InputCommand {
                publication: None,
                agent_id: "a".repeat(128),
                conversation_id: "c".repeat(128),
                operation_id: "o".repeat(128),
                target: Some(wire::NativeTarget {
                    snapshot_id: "s".repeat(512),
                    native_session_id: "n".repeat(512),
                }),
            }),
            claim_id: "a".repeat(128),
        };
        let member_id = |ordinal| format!("CA{ordinal:022}");
        // Maximal field lengths independently of member-count admission;
        // exercising these together deliberately overestimates valid sizes.
        let proof = wire::VerifyInputAttachmentStaging {
            pickup: Some(pickup.clone()),
            members: (0..count)
                .map(|ordinal| wire::StagedInputAttachment {
                    attachment_id: member_id(ordinal),
                    size_bytes: u64::MAX,
                    sha256: vec![0; 32],
                })
                .collect(),
        };
        let result = control::ConnectorResult {
            identity: Some(control::CallIdentity {
                request_id: "r".repeat(128),
                call_id: "c".repeat(128),
                connection_id: "v".repeat(128),
            }),
            execution_id: "e".repeat(128),
            ready: true,
            admitted: Some(true),
            shared_original: None,
            voice_answer_sdp: None,
            voice_adapter_unsupported: false,
            call_captions: None,
            staged_attachments: Some(control::StagedAttachmentSet {
                originals_qualified: true,
                stage_call_id: "s".repeat(128),
                members: proof.members.clone(),
            }),
        };
        let stream = control::ConnectorFrame {
            payload: Some(control::connector_frame::Payload::Result(result.clone())),
        };
        let peer = control::ConnectorInvocationResult {
            outcome: control::ForwardingOutcome::Completed as i32,
            result: Some(result),
        };
        let manifest = wire::InputAttachmentManifest {
            members: proof
                .members
                .iter()
                .map(|member| wire::InputAttachmentMember {
                    attachment_id: member.attachment_id.clone(),
                    display_name: "n".repeat(1024),
                    size_bytes: member.size_bytes,
                    sha256: member.sha256.clone(),
                })
                .collect(),
        };
        let receipt = wire::AttachmentPickupReport {
            pickup: Some(pickup),
            stage_call_id: "s".repeat(128),
            inserted_native_message_id: "m".repeat(512),
            originals: (0..count)
                .map(|ordinal| wire::PickedUpOriginal {
                    mac_reference: None,
                    attachment_id: member_id(ordinal),
                    path: format!(
                        "/{:0width$}",
                        ordinal,
                        width = MAX_STAGED_ATTACHMENT_PATH_BYTES - 1
                    ),
                    identity_kind: "k".repeat(64),
                    volume_identity: vec![0; 1024],
                    file_identity: vec![0; 1024],
                })
                .collect(),
        };
        for (kind, encoded, limit) in [
            (
                "staging proof",
                proof.encoded_len(),
                MAX_ATTACHMENT_RPC_BYTES,
            ),
            ("Connector result", stream.encoded_len(), 64 * 1024),
            ("Peer result", peer.encoded_len(), 64 * 1024),
            (
                "manifest",
                manifest.encoded_len(),
                MAX_ATTACHMENT_MANIFEST_BYTES,
            ),
            (
                "receipt",
                receipt.encoded_len(),
                crate::ATTACHMENT_PICKUP_REPORT_BYTES,
            ),
        ] {
            assert!(
                (0..=limit).contains(&encoded),
                "{kind}, {count} members: {encoded} exceeds {limit}"
            );
        }
        Ok(())
    }
}
