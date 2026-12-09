use super::*;
use chapchoo_service::{
    ConversationMessageRead, ConversationMessageRegion, ConversationMessageRole,
    ConversationMessageScope, ConversationMessageWindow,
};
use std::pin::Pin;
use tokio_stream::{Stream, StreamExt};

const BODY_CHUNK_BYTES: u32 = 32 * 1024;
pub(crate) type MessagePageStream =
    Pin<Box<dyn Stream<Item = Result<wire::MessagePageFrame, Status>> + Send>>;

fn scope(value: Option<&wire::MessageScope>) -> Result<ConversationMessageScope<'_>, Status> {
    let scope = value.ok_or_else(|| Status::invalid_argument("Message scope is required"))?;
    Ok(ConversationMessageScope {
        agent_id: &scope.agent_id,
        conversation_id: &scope.conversation_id,
    })
}

pub(super) async fn list(
    service: &ConversationServices,
    request: Request<wire::OwnerMessagesRequest>,
) -> Result<Response<wire::MessageRegion>, Status> {
    service.admit()?;
    let actor = actor(&request)?;
    Ok(Response::new(wire_region(
        region(service, &actor, &request.into_inner()).await?,
    )))
}

async fn region(
    service: &ConversationServices,
    actor: &chapchoo_service::SecretDigest,
    query: &wire::OwnerMessagesRequest,
) -> Result<ConversationMessageRegion, Status> {
    let window = match &query.window {
        None => ConversationMessageWindow::Latest,
        Some(wire::owner_messages_request::Window::Before(order)) => {
            ConversationMessageWindow::Before(*order)
        }
        Some(wire::owner_messages_request::Window::After(after)) => {
            ConversationMessageWindow::After {
                order: after.order,
                through: after.through,
            }
        }
    };
    service
        .conversation
        .messages(
            actor,
            &scope(query.scope.as_ref())?,
            window,
            i64::from(query.limit),
            now()?,
        )
        .await
        .map_err(status)
}

fn wire_region(region: ConversationMessageRegion) -> wire::MessageRegion {
    let messages = region
        .messages
        .into_iter()
        .map(|message| wire::MessageMetadata {
            id: message.receipt.id,
            role: match message.receipt.role {
                ConversationMessageRole::User => wire::MessageRole::User,
                ConversationMessageRole::Agent => wire::MessageRole::Agent,
            } as i32,
            receipt_order: message.receipt.receipt_order,
            received_at: message.receipt.received_at,
            total_bytes: message.bytes,
            source_input_id: message.receipt.source_input_id,
            source_input_request_id: message.receipt.source_input_request_id,
            original_accepted_at: message.receipt.original_accepted_at,
            attachments: message
                .attachments
                .into_iter()
                .map(|attachment| wire::MessageAttachment {
                    id: attachment.id,
                    display_name: attachment.display_name,
                    has_saved_preview: attachment.has_saved_preview,
                })
                .collect(),
        })
        .collect();
    wire::MessageRegion {
        messages,
        through: region.through,
    }
}

pub(super) async fn page(
    service: &ConversationServices,
    request: Request<wire::OwnerMessagesRequest>,
) -> Result<Response<MessagePageStream>, Status> {
    use wire::message_page_frame::Part;

    service.admit()?;
    let actor = actor(&request)?;
    let mut request = request.into_inner();
    let region = region(service, &actor, &request).await?;
    let buffered = service
        .conversation
        .message_page_bodies(&actor, &scope(request.scope.as_ref())?, &region, now()?)
        .await
        .map_err(status)?;
    let region = wire_region(region);
    let first = Ok(wire::MessagePageFrame {
        part: Some(Part::Region(region.clone())),
    });
    if let Some(bodies) = buffered {
        let lengths = bodies
            .iter()
            .map(|body| {
                u32::try_from(body.len())
                    .map_err(|_| Status::out_of_range("Message body exceeds the read range"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let bodies = bodies.into_iter().zip(lengths).flat_map(|(body, length)| {
            body.as_bytes()
                .chunks(BODY_CHUNK_BYTES as usize)
                .zip((0..length).step_by(BODY_CHUNK_BYTES as usize))
                .map(|(bytes, offset)| {
                    Ok(wire::MessagePageFrame {
                        part: Some(Part::Body(wire::FieldChunk {
                            content: bytes.to_vec(),
                            offset,
                            total_bytes: i64::from(length),
                        })),
                    })
                })
                .collect::<Vec<_>>()
        });
        return Ok(Response::new(Box::pin(
            tokio_stream::once(first).chain(tokio_stream::iter(bodies)),
        )));
    }
    let scope = Arc::new(
        request
            .scope
            .take()
            .ok_or_else(|| Status::invalid_argument("Message scope is required"))?,
    );
    let offsets = region
        .messages
        .iter()
        .map(|message| {
            let length = u32::try_from(message.total_bytes)
                .map_err(|_| Status::out_of_range("Message body exceeds the read range"))?;
            Ok((Arc::<str>::from(message.id.as_str()), length))
        })
        .collect::<Result<Vec<_>, Status>>()?
        .into_iter()
        .flat_map(|(id, length)| {
            (0..length)
                .step_by(BODY_CHUNK_BYTES as usize)
                .map(move |offset| (id.clone(), length, offset))
        });
    let service = service.clone();
    let bodies = tokio_stream::iter(offsets).then(move |(id, length, offset)| {
        let service = service.clone();
        let actor = actor.clone();
        let scope = scope.clone();
        async move {
            service.admit()?;
            let chunk = service
                .conversation
                .message_chunk(
                    &actor,
                    &ConversationMessageRead {
                        scope: ConversationMessageScope {
                            agent_id: &scope.agent_id,
                            conversation_id: &scope.conversation_id,
                        },
                        message_id: &id,
                        offset,
                        length: BODY_CHUNK_BYTES,
                    },
                    now()?,
                )
                .await
                .map_err(status)?;
            if chunk.total_bytes != i64::from(length)
                || chunk.bytes.len() != (length - offset).min(BODY_CHUNK_BYTES) as usize
            {
                return Err(Status::failed_precondition(
                    "Message body changed during the read",
                ));
            }
            Ok(wire::MessagePageFrame {
                part: Some(Part::Body(wire::FieldChunk {
                    content: chunk.bytes,
                    offset: chunk.offset,
                    total_bytes: chunk.total_bytes,
                })),
            })
        }
    });
    Ok(Response::new(Box::pin(
        tokio_stream::once(first).chain(bodies),
    )))
}

pub(super) async fn read(
    service: &ConversationServices,
    request: Request<wire::OwnerMessageRead>,
) -> Result<Response<wire::FieldChunk>, Status> {
    service.admit()?;
    let actor = actor(&request)?;
    let query = request.into_inner();
    let chunk = service
        .conversation
        .message_chunk(
            &actor,
            &ConversationMessageRead {
                scope: scope(query.scope.as_ref())?,
                message_id: &query.message_id,
                offset: query.offset,
                length: query.length,
            },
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
