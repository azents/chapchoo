use super::*;
use chapchoo_domain::{ConversationTarget, ConversationText};
use chapchoo_service::{
    AcceptConversationInput, ConversationInputAcceptance, ConversationInputDelivery,
    ConversationInputOutcome, ConversationInputOwnership,
};
use chapchoo_service::{
    ConversationAdmissionStatus, ConversationAttemptDisposition, ConversationAttemptFailure,
    IndependentInputKey, IndependentInputParent, OwnerInputEpoch,
};

#[derive(PartialEq)]
pub(super) struct Identity {
    conversation: Option<String>,
    target: ConversationTarget,
    upload_ids: Vec<String>,
    retry_parent: Option<IndependentInputParent>,
}

enum Submission {
    Legacy,
    Independent(Option<IndependentInputParent>),
}
pub(super) fn target(value: Option<wire::InputTarget>) -> Result<ConversationTarget, Status> {
    match value.and_then(|target| target.target) {
        Some(wire::input_target::Target::NotStarted(())) => Ok(ConversationTarget::NotStarted),
        Some(wire::input_target::Target::SnapshotId(value)) => Ok(ConversationTarget::Snapshot(
            SnapshotId::parse(value)
                .map_err(|_| Status::invalid_argument("Input snapshot is invalid"))?,
        )),
        None => Err(Status::invalid_argument("Input target is required")),
    }
}
fn wire_target(target: ConversationTarget) -> wire::InputTarget {
    wire::InputTarget {
        target: Some(match target {
            ConversationTarget::NotStarted => wire::input_target::Target::NotStarted(()),
            ConversationTarget::Snapshot(value) => {
                wire::input_target::Target::SnapshotId(value.as_str().into())
            }
        }),
    }
}
fn acceptance(value: ConversationInputAcceptance) -> wire::InputAcceptance {
    wire::InputAcceptance {
        id: value.id,
        conversation_id: value.conversation_id,
        request_id: value.request_id,
        target: Some(wire_target(value.target)),
        accepted_at: value.accepted_at,
        expires_at: value.expires_at,
        lineage_id: value.lineage_id,
    }
}
pub(super) async fn submit(
    service: &ConversationServices,
    request: Request<wire::OwnerInputPiece>,
) -> Result<Response<wire::OwnerInputProgress>, Status> {
    service.admit()?;
    let actor = service.caller(&request)?;
    if service.independent_inputs_required {
        return Err(Status::failed_precondition(
            "This Chat client must be updated",
        ));
    }
    submit_piece(
        service,
        actor,
        request.into_inner(),
        Vec::new(),
        Submission::Legacy,
    )
    .await
}

pub(super) async fn submit_attached(
    service: &ConversationServices,
    request: Request<wire::OwnerAttachedInputPiece>,
) -> Result<Response<wire::OwnerInputProgress>, Status> {
    service.admit()?;
    let actor = service.caller(&request)?;
    if service.independent_inputs_required {
        return Err(Status::failed_precondition(
            "This Chat client must be updated",
        ));
    }
    let value = request.into_inner();
    let piece = value
        .piece
        .ok_or_else(|| Status::invalid_argument("Input piece is required"))?;
    if value.upload_ids.is_empty() {
        return Err(Status::invalid_argument(
            "Attachment Send requires a conversation and uploads",
        ));
    }
    validate_uploads(service, &actor, &piece, &value.upload_ids)?;
    submit_piece(service, actor, piece, value.upload_ids, Submission::Legacy).await
}

fn validate_uploads(
    service: &ConversationServices,
    actor: &Caller,
    piece: &wire::OwnerInputPiece,
    upload_ids: &[String],
) -> Result<(), Status> {
    if upload_ids.is_empty() {
        return Ok(());
    }
    let enabled = match actor {
        Caller::Local(_, _) => service.local.as_ref().is_some_and(|local| local.uploads),
        Caller::Session(_) => service.attachment_uploads().is_some(),
    };
    if !enabled {
        return Err(Status::unimplemented("Attachment Send is unavailable"));
    }
    if piece.conversation_id.is_none() {
        return Err(Status::invalid_argument(
            "Attachment Send requires a conversation",
        ));
    }
    // Bound the retained list by the minimum native cost per attachment, not by
    // the mutable installation policy (exact recovery precedes that policy).
    chapchoo_domain::check_attachment_input_budget("", std::iter::repeat_n("", upload_ids.len()))
        .map_err(|_| Status::invalid_argument("Attachment set exceeds the input envelope"))?;
    let mut seen = std::collections::BTreeSet::new();
    for id in upload_ids {
        crate::ingress::id(id)?;
        if !seen.insert(id) {
            return Err(Status::invalid_argument(
                "Attachment upload IDs must be distinct",
            ));
        }
    }
    Ok(())
}

pub(super) async fn submit_independent(
    service: &ConversationServices,
    request: Request<wire::OwnerIndependentInputPiece>,
) -> Result<Response<wire::OwnerInputProgress>, Status> {
    service.admit()?;
    let actor = service.caller(&request)?;
    let value = request.into_inner();
    let piece = value
        .piece
        .ok_or_else(|| Status::invalid_argument("Input piece is required"))?;
    validate_uploads(service, &actor, &piece, &value.upload_ids)?;
    let retry_parent = match value.retry_parent {
        Some(parent) => {
            if parent.agent_id != piece.agent_id {
                return Err(Status::invalid_argument(
                    "Retry parent belongs to another Agent",
                ));
            }
            Some(IndependentInputParent {
                conversation_id: parent.conversation_id,
                request_id: parent.request_id,
                operation_id: value.retry_parent_operation_id,
                target: target(value.retry_parent_target)?,
            })
        }
        None if value.retry_parent_operation_id.is_some()
            || value.retry_parent_target.is_some() =>
        {
            return Err(Status::invalid_argument("Retry parent key is required"));
        }
        None => None,
    };
    submit_piece(
        service,
        actor,
        piece,
        value.upload_ids,
        Submission::Independent(retry_parent),
    )
    .await
}

async fn submit_piece(
    service: &ConversationServices,
    actor: Caller,
    value: wire::OwnerInputPiece,
    upload_ids: Vec<String>,
    submission: Submission,
) -> Result<Response<wire::OwnerInputProgress>, Status> {
    crate::ingress::id(&value.request_id)?;
    let target = target(value.target)?;
    let (epoch, parent) = match submission {
        Submission::Legacy => (OwnerInputEpoch::Legacy, None),
        Submission::Independent(parent) => (OwnerInputEpoch::Independent, parent),
    };
    // Recheck private ownership and Team admission before reserving upload bytes.
    // Acceptance revalidates all exact conversation/source authority atomically.
    service
        .conversation
        .owner_conversation(actor.admission(), &value.agent_id, now()?)
        .await
        .map_err(status)?;
    // The legacy assembler detects attempts to change conversation as a
    // conflict within its original Agent/request namespace.
    let conversation_key = match epoch {
        OwnerInputEpoch::Legacy => None,
        OwnerInputEpoch::Independent => value.conversation_id.clone(),
    };
    let progress = service.uploads.append(
        transfer::Piece {
            key: (
                actor.transfer_key(),
                value.agent_id.clone(),
                conversation_key,
                value.request_id.clone(),
                u8::from(epoch == OwnerInputEpoch::Independent),
            ),
            identity: Identity {
                conversation: value.conversation_id.clone(),
                target: target.clone(),
                upload_ids: upload_ids.clone(),
                retry_parent: parent.clone(),
            },
            total: value.total_bytes,
            offset: value.offset,
            bytes: &value.content,
        },
        std::time::Instant::now(),
    )?;
    let outcome = match progress {
        transfer::Progress::Uploading(next_offset) => {
            wire::owner_input_progress::Outcome::Uploading(wire::PieceAccepted { next_offset })
        }
        transfer::Progress::Complete(mut complete) => {
            let text = String::from_utf8(std::mem::take(&mut complete.bytes))
                .map_err(|_| Status::invalid_argument("Input must be complete UTF-8 text"))?;
            let draft = AcceptConversationInput {
                agent_id: value.agent_id,
                conversation_id: value.conversation_id,
                request_id: value.request_id,
                target,
                text: ConversationText::parse(text)
                    .map_err(|_| Status::invalid_argument("Input text is invalid"))?,
            };
            let accepted = match actor {
                actor if epoch == OwnerInputEpoch::Independent => {
                    let actor = match actor {
                        Caller::Session(token) => chapchoo_service::InputSubmitter::Session(token),
                        Caller::Local(owner, _) => chapchoo_service::InputSubmitter::Local(owner),
                    };
                    service
                        .inputs
                        .accept_independent(
                            actor,
                            draft,
                            upload_ids,
                            parent,
                            AcceptanceTime::System,
                        )
                        .await
                }
                Caller::Local(owner, _) => {
                    service
                        .inputs
                        .accept_local_with_uploads(owner, draft, upload_ids, AcceptanceTime::System)
                        .await
                }
                Caller::Session(token) if upload_ids.is_empty() => {
                    service
                        .inputs
                        .accept(token, draft, AcceptanceTime::System)
                        .await
                }
                Caller::Session(token) => {
                    service
                        .inputs
                        .accept_attached(token, draft, upload_ids, AcceptanceTime::System)
                        .await
                }
            }
            .map_err(status)?;
            // `complete` retains upload capacity through the owned handoff.
            drop(complete);
            wire::owner_input_progress::Outcome::Accepted(acceptance(accepted))
        }
    };
    Ok(Response::new(wire::OwnerInputProgress {
        outcome: Some(outcome),
    }))
}

fn attempt_key(value: &wire::OwnerInputAttemptKey) -> IndependentInputKey<'_> {
    IndependentInputKey {
        agent_id: &value.agent_id,
        conversation_id: value.conversation_id.as_deref(),
        request_id: &value.request_id,
    }
}

fn attempt_failure(cause: ConversationAttemptFailure) -> wire::InputAttemptFailure {
    use wire::InputAttemptFailure as F;
    match cause {
        ConversationAttemptFailure::MissingDeliveryEvidence => F::MissingDeliveryEvidence,
        ConversationAttemptFailure::AuthorizationLost => F::AuthorizationLost,
        ConversationAttemptFailure::PreparationFailed => F::PreparationFailed,
        ConversationAttemptFailure::TransportUnavailable => F::TransportUnavailable,
        ConversationAttemptFailure::AttachmentUnavailable => F::AttachmentUnavailable,
    }
}

fn attempt(value: Option<ConversationAdmissionStatus>) -> wire::OwnerInputAttempt {
    use wire::{InputAttemptDisposition as D, InputAttemptFailure as F};
    let Some(value) = value else {
        return wire::OwnerInputAttempt::default();
    };
    let (disposition, failure) = match value.disposition {
        ConversationAttemptDisposition::Sending => (D::Sending, F::Unspecified),
        ConversationAttemptDisposition::Closed => (D::Closed, F::Unspecified),
        ConversationAttemptDisposition::Delivered => (D::Delivered, F::Unspecified),
        ConversationAttemptDisposition::Failed(cause) => (D::Failed, attempt_failure(cause)),
    };
    wire::OwnerInputAttempt {
        acceptance: value.acceptance.map(|reference| {
            let mut accepted = ConversationInputAcceptance::from(reference);
            accepted.expires_at = value.expires_at;
            accepted.lineage_id = value.lineage_id;
            acceptance(accepted)
        }),
        disposition: disposition as i32,
        failure: failure as i32,
        results: value
            .results
            .into_iter()
            .map(|reference| wire::InputResultReference {
                message_id: reference.message_id,
                receipt_order: reference.receipt_order,
            })
            .collect(),
        result_after: value.result_after,
        replacement: value
            .replacement
            .map(|reference| acceptance(reference.into())),
    }
}

pub(super) async fn read_attempt(
    service: &ConversationServices,
    request: Request<wire::OwnerInputAttemptRead>,
) -> Result<Response<wire::OwnerInputAttempt>, Status> {
    service.admit()?;
    let actor = service.caller(&request)?;
    let value = request.into_inner();
    let key = value
        .key
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Input key is required"))?;
    let result = service
        .inputs
        .independent_status(
            actor.admission(),
            &attempt_key(key),
            value.result_after,
            now()?,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(attempt(result)))
}

pub(super) async fn close_attempt(
    service: &ConversationServices,
    request: Request<wire::OwnerInputAttemptClose>,
) -> Result<Response<wire::OwnerInputAttempt>, Status> {
    service.admit()?;
    let actor = service.caller(&request)?;
    let value = request.into_inner();
    let key = value
        .key
        .as_ref()
        .map(attempt_key)
        .ok_or_else(|| Status::invalid_argument("Input key is required"))?;
    service
        .inputs
        .close_independent(
            actor.admission(),
            &key,
            value.operation_id.as_deref(),
            &target(value.target)?,
            now()?,
        )
        .await
        .map_err(status)?;
    let result = service
        .inputs
        .independent_status(actor.admission(), &key, None, now()?)
        .await
        .map_err(status)?;
    Ok(Response::new(attempt(result)))
}
pub(super) async fn result(
    service: &ConversationServices,
    request: Request<wire::OwnerInputResultRequest>,
) -> Result<Response<wire::OwnerInputStatus>, Status> {
    service.admit()?;
    let actor = service.caller(&request)?;
    let query = request.into_inner();
    let Some(value) = service
        .inputs
        .input(
            actor.admission(),
            &query.agent_id,
            &query.conversation_id,
            &query.request_id,
            AcceptanceTime::System,
        )
        .await
        .map_err(status)?
    else {
        return Ok(Response::new(wire::OwnerInputStatus::default()));
    };
    let preparation = match service
        .conversation
        .setup_facts(
            actor.admission(),
            &chapchoo_service::ConversationInputPreparation {
                agent_id: &query.agent_id,
                conversation_id: &value.acceptance.conversation_id,
                operation_id: &value.acceptance.id,
            },
            now()?,
        )
        .await
    {
        Ok(facts) => facts,
        Err(error) if error.reason() == chapchoo_service::DomainReason::NotFound => {
            // Native pickup may remove the input after its status was read.
            // Preserve other NotFound causes unless this exact operation ended.
            let current = service
                .inputs
                .input(
                    actor.admission(),
                    &query.agent_id,
                    &query.conversation_id,
                    &query.request_id,
                    AcceptanceTime::System,
                )
                .await
                .map_err(status)?;
            if current
                .as_ref()
                .is_none_or(|current| current.acceptance.id != value.acceptance.id)
            {
                return Ok(Response::new(wire::OwnerInputStatus::default()));
            }
            return Err(status(error));
        }
        Err(error) => return Err(status(error)),
    };
    let preparation = preparation.map(|facts| {
        use chapchoo_service::{
            ConversationPreparationFailure as Failure, ConversationPreparationOutcome as Outcome,
            ConversationPreparationState as State,
        };
        wire::InputPreparation {
            requested_supply: Some(wire_supply(facts.requested_supply)),
            startup_generation: None,
            startup_expires_at: None,
            observation: Some(match facts.state {
                State::PossibleForwarding => {
                    wire::input_preparation::Observation::PossibleForwarding(())
                }
                State::Known(Outcome::SessionReady(target)) => {
                    wire::input_preparation::Observation::SessionReady(native(&target))
                }
                State::Known(Outcome::Failed(failure)) => {
                    wire::input_preparation::Observation::Failed(match failure {
                        Failure::NotAdmitted => wire::SetupFailure::NotAdmitted,
                        Failure::BeforeNativeLaunch
                        | Failure::CodexSpawnFailed
                        | Failure::CodexExecutableMissing => wire::SetupFailure::BeforeNativeLaunch,
                        Failure::NativeRejected => wire::SetupFailure::NativeRejected,
                        Failure::SourceUnavailable => wire::SetupFailure::SourceUnavailable,
                        Failure::RetirementUnknown => wire::SetupFailure::RetirementUnknown,
                    } as i32)
                }
            }),
        }
    });
    let delivery = value.delivery.map(|delivery| wire::InputDelivery {
        observation: Some(match delivery {
            ConversationInputDelivery::PossibleForwarding => {
                wire::input_delivery::Observation::PossibleForwarding(())
            }
            ConversationInputDelivery::Known(ConversationInputOutcome::Inserted {
                native_message_id,
            }) => wire::input_delivery::Observation::InsertedNativeMessageId(native_message_id),
            ConversationInputDelivery::Known(ConversationInputOutcome::Steered) => {
                wire::input_delivery::Observation::Steered(())
            }
            ConversationInputDelivery::Known(ConversationInputOutcome::Failed) => {
                wire::input_delivery::Observation::Failed(())
            }
        }),
    });
    Ok(Response::new(wire::OwnerInputStatus {
        failed: value.failed,
        acceptance: Some(acceptance(value.acceptance)),
        ownership: match value.ownership {
            ConversationInputOwnership::ProcessingHere => wire::InputOwnership::ProcessingHere,
            ConversationInputOwnership::NotObservedHere => wire::InputOwnership::NotObservedHere,
        } as i32,
        delivery,
        preparation,
    }))
}

pub(super) async fn list(
    service: &ConversationServices,
    request: Request<wire::OwnerInputsRequest>,
) -> Result<Response<wire::RetainedInputs>, Status> {
    service.admit()?;
    let actor = service.caller(&request)?;
    let value = request.into_inner();
    let scope = value
        .scope
        .ok_or_else(|| Status::invalid_argument("Input scope is required"))?;
    let target = target(scope.target)?;
    let before = value
        .before
        .map(|value| chapchoo_service::ConversationInputAnchor {
            accepted_at: value.accepted_at,
            request_id: value.request_id,
        });
    let values = service
        .conversation
        .inputs(
            actor.admission(),
            &chapchoo_service::ConversationInputScope {
                agent_id: &scope.agent_id,
                conversation_id: &scope.conversation_id,
                target: &target,
            },
            before.as_ref(),
            i64::from(value.limit),
            now()?,
        )
        .await
        .map_err(status)?;
    let latest = service
        .conversation
        .latest_input(
            actor.admission(),
            &chapchoo_service::ConversationInputScope {
                agent_id: &scope.agent_id,
                conversation_id: &scope.conversation_id,
                target: &target,
            },
            now()?,
        )
        .await
        .map_err(status)?
        .map(|value| {
            acceptance(ConversationInputAcceptance {
                id: value.reference.id,
                conversation_id: value.reference.conversation_id,
                request_id: value.reference.request_id,
                target: value.reference.target,
                accepted_at: value.reference.accepted_at,
                expires_at: value.expires_at,
                lineage_id: value.lineage_id,
            })
        });
    Ok(Response::new(wire::RetainedInputs {
        closed_ids: service
            .conversation
            .closed_inputs(
                actor.admission(),
                &chapchoo_service::ConversationInputScope {
                    agent_id: &scope.agent_id,
                    conversation_id: &scope.conversation_id,
                    target: &target,
                },
                &value.known_ids,
                now()?,
            )
            .await
            .map_err(status)?,
        latest,
        inputs: values
            .into_iter()
            .map(|value| wire::RetainedInput {
                acceptance: Some(acceptance(ConversationInputAcceptance {
                    id: value.reference.id,
                    conversation_id: value.reference.conversation_id,
                    request_id: value.reference.request_id,
                    target: value.reference.target,
                    accepted_at: value.reference.accepted_at,
                    expires_at: value.expires_at,
                    lineage_id: value.lineage_id,
                })),
                total_bytes: value.bytes,
                failure: value
                    .failure
                    .map_or(wire::InputAttemptFailure::Unspecified, attempt_failure)
                    as i32,
                attachments: value
                    .attachments
                    .into_iter()
                    .map(|attachment| wire::MessageAttachment {
                        id: attachment.id,
                        display_name: attachment.display_name,
                        has_saved_preview: attachment.has_saved_preview,
                    })
                    .collect(),
            })
            .collect(),
    }))
}
pub(super) async fn delete(
    service: &ConversationServices,
    request: Request<wire::OwnerDeleteInput>,
) -> Result<Response<()>, Status> {
    service.admit()?;
    let actor = service.caller(&request)?;
    if service.independent_inputs_required {
        return Err(Status::failed_precondition(
            "This Chat client must be updated",
        ));
    }
    let value = request.into_inner();
    let scope = value
        .scope
        .ok_or_else(|| Status::invalid_argument("Input scope is required"))?;
    let target = target(scope.target)?;
    let read = chapchoo_service::ConversationInputScope {
        agent_id: &scope.agent_id,
        conversation_id: &scope.conversation_id,
        target: &target,
    };
    match actor {
        Caller::Session(token) => {
            service
                .conversation
                .delete_input(&token, &read, &value.request_id, now()?)
                .await
        }
        Caller::Local(owner, _) => {
            let id = service
                .conversation
                .local_input_id(
                    &owner,
                    read.agent_id,
                    read.conversation_id,
                    &value.request_id,
                    now()?,
                )
                .await
                .map_err(status)?
                .ok_or_else(|| Status::not_found("Input not found"))?;
            service
                .conversation
                .delete_local_input(&owner, &read, &value.request_id, &id, now()?)
                .await
        }
    }
    .map_err(status)?;
    Ok(Response::new(()))
}
pub(super) async fn retry(
    service: &ConversationServices,
    request: Request<wire::OwnerRetryInput>,
) -> Result<Response<wire::InputAcceptance>, Status> {
    service.admit()?;
    let actor = service.caller(&request)?;
    if service.independent_inputs_required {
        return Err(Status::failed_precondition(
            "This Chat client must be updated",
        ));
    }
    let value = request.into_inner();
    let scope = value
        .scope
        .ok_or_else(|| Status::invalid_argument("Input scope is required"))?;
    let receipt = {
        let draft = chapchoo_service::RetryConversationInput {
            agent_id: scope.agent_id,
            conversation_id: scope.conversation_id,
            target: target(scope.target)?,
            original_input_id: value.original_input_id,
            original_request_id: value.original_request_id,
            request_id: value.request_id,
        };
        match actor {
            Caller::Session(token) => {
                service
                    .inputs
                    .retry(token, draft, AcceptanceTime::System)
                    .await
            }
            Caller::Local(owner, _) => {
                service
                    .inputs
                    .retry_local(owner, draft, AcceptanceTime::System)
                    .await
            }
        }
    }
    .map_err(status)?;
    Ok(Response::new(acceptance(receipt)))
}
pub(super) async fn read(
    service: &ConversationServices,
    request: Request<wire::OwnerInputRead>,
) -> Result<Response<wire::FieldChunk>, Status> {
    service.admit()?;
    let actor = service.caller(&request)?;
    let value = request.into_inner();
    let scope = value
        .scope
        .ok_or_else(|| Status::invalid_argument("Input scope is required"))?;
    let target = target(scope.target)?;
    let chunk = service
        .conversation
        .input_text(
            actor.admission(),
            &chapchoo_service::ConversationInputScope {
                agent_id: &scope.agent_id,
                conversation_id: &scope.conversation_id,
                target: &target,
            },
            &value.request_id,
            value.offset,
            value.length,
            now()?,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::FieldChunk {
        content: chunk.bytes,
        offset: chunk.offset,
        total_bytes: chunk.total_bytes,
    }))
}
