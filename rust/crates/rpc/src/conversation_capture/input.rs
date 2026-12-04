use super::*;
use chapchoo_service::{
    AttachmentPickup, AttachmentPickupCompletion, ConversationDeliveryTarget,
    ConversationInputOutcome, ConversationOperationForwarding, PickedUpOriginal,
};
fn target(command: &wire::InputCommand) -> Result<ConversationDeliveryTarget, Status> {
    let value = command
        .target
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Input target is required"))?;
    Ok(ConversationDeliveryTarget {
        snapshot: snapshot(value.snapshot_id.clone())?,
        native_session: NativeConversationId::parse(value.native_session_id.clone())
            .map_err(|_| Status::invalid_argument("Native target is invalid"))?,
    })
}
pub(super) async fn pull(
    service: &ConversationCaptureServices,
    request: Request<wire::InputChunkRequest>,
) -> Result<Response<wire::InputChunk>, Status> {
    service.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    let origin = value
        .source
        .ok_or_else(|| Status::invalid_argument("Input source is required"))?;
    let command = value
        .command
        .ok_or_else(|| Status::invalid_argument("Input operation is required"))?;
    let target = target(&command)?;
    let chunk = service
        .service
        .input_chunk(
            &source(&origin, &credential),
            &ConversationOperationForwarding {
                agent_id: &command.agent_id,
                conversation_id: &command.conversation_id,
                operation_id: &command.operation_id,
                target: &target,
            },
            value.offset,
            value.guards_model_start,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::InputChunk {
        content: chunk.bytes,
        total_bytes: chunk.total_bytes,
        offset: chunk.offset,
    }))
}
pub(super) async fn pull_staged(
    service: &ConversationCaptureServices,
    request: Request<wire::StagedInputChunkRequest>,
) -> Result<Response<wire::InputChunk>, Status> {
    service.admit()?;
    let credential = actor(&request)?;
    let request = request.into_inner();
    let pickup = request
        .pickup
        .ok_or_else(|| Status::invalid_argument("Attachment pickup is required"))?;
    let origin = pickup
        .source
        .ok_or_else(|| Status::invalid_argument("Input source is required"))?;
    let command = pickup
        .operation
        .ok_or_else(|| Status::invalid_argument("Input operation is required"))?;
    let target = target(&command)?;
    let operation = ConversationOperationForwarding {
        agent_id: &command.agent_id,
        conversation_id: &command.conversation_id,
        operation_id: &command.operation_id,
        target: &target,
    };
    let chunk = service
        .service
        .staged_input_chunk(
            &source(&origin, &credential),
            &AttachmentPickup {
                operation: &operation,
                claim_id: &pickup.claim_id,
            },
            &request.stage_call_id,
            request.offset,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::InputChunk {
        content: chunk.bytes,
        total_bytes: chunk.total_bytes,
        offset: chunk.offset,
    }))
}

pub(super) async fn report_attachment_pickup(
    service: &ConversationCaptureServices,
    request: Request<wire::AttachmentPickupReport>,
) -> Result<Response<wire::InputReportAcknowledgement>, Status> {
    service.admit()?;
    let credential = actor(&request)?;
    let report = request.into_inner();
    let pickup = report
        .pickup
        .ok_or_else(|| Status::invalid_argument("Attachment pickup is required"))?;
    let origin = pickup
        .source
        .ok_or_else(|| Status::invalid_argument("Input source is required"))?;
    let command = pickup
        .operation
        .ok_or_else(|| Status::invalid_argument("Input operation is required"))?;
    let target = target(&command)?;
    let inserted_native_message_id = match report.result.as_ref() {
        Some(wire::attachment_pickup_report::Result::InsertedNativeMessageId(id)) => {
            Some(id.as_str())
        }
        Some(wire::attachment_pickup_report::Result::Steered(())) => None,
        None => {
            return Err(Status::invalid_argument(
                "Positive native pickup is required",
            ));
        }
    };
    let originals = report
        .originals
        .iter()
        .map(|original| PickedUpOriginal {
            attachment_id: &original.attachment_id,
            path: &original.path,
            identity_kind: &original.identity_kind,
            volume_identity: &original.volume_identity,
            file_identity: &original.file_identity,
        })
        .collect::<Vec<_>>();
    let acknowledgement = service
        .service
        .report_attachment_pickup(
            &source(&origin, &credential),
            &ConversationOperationForwarding {
                agent_id: &command.agent_id,
                conversation_id: &command.conversation_id,
                operation_id: &command.operation_id,
                target: &target,
            },
            &AttachmentPickupCompletion {
                claim_id: &pickup.claim_id,
                stage_call_id: &report.stage_call_id,
                inserted_native_message_id,
                originals: &originals,
            },
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::InputReportAcknowledgement {
        user_receipt_recorded: acknowledgement
            == chapchoo_service::ConversationInputReportAcknowledgement::Recorded,
    }))
}

pub(super) async fn report(
    service: &ConversationCaptureServices,
    request: Request<wire::InputReport>,
) -> Result<Response<wire::InputReportAcknowledgement>, Status> {
    service.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    let origin = value
        .source
        .ok_or_else(|| Status::invalid_argument("Input source is required"))?;
    let command = value
        .command
        .ok_or_else(|| Status::invalid_argument("Input operation is required"))?;
    let target = target(&command)?;
    let outcome = match value.result {
        Some(wire::input_report::Result::InsertedNativeMessageId(native_message_id)) => {
            ConversationInputOutcome::Inserted { native_message_id }
        }
        Some(wire::input_report::Result::Steered(())) => ConversationInputOutcome::Steered,
        Some(wire::input_report::Result::Failed(())) => ConversationInputOutcome::Failed,
        Some(wire::input_report::Result::AttemptError(())) => {
            service
                .service
                .report_input_attempt_error(
                    &source(&origin, &credential),
                    &ConversationOperationForwarding {
                        agent_id: &command.agent_id,
                        conversation_id: &command.conversation_id,
                        operation_id: &command.operation_id,
                        target: &target,
                    },
                )
                .await
                .map_err(status)?;
            return Ok(Response::new(wire::InputReportAcknowledgement {
                user_receipt_recorded: false,
            }));
        }
        None => {
            return Err(Status::invalid_argument(
                "Known native input outcome is required",
            ));
        }
    };
    let acknowledgement = service
        .service
        .report_input(
            &source(&origin, &credential),
            &ConversationOperationForwarding {
                agent_id: &command.agent_id,
                conversation_id: &command.conversation_id,
                operation_id: &command.operation_id,
                target: &target,
            },
            &outcome,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::InputReportAcknowledgement {
        user_receipt_recorded: acknowledgement
            == chapchoo_service::ConversationInputReportAcknowledgement::Recorded,
    }))
}
