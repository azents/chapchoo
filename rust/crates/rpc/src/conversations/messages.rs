use super::*;
use chapchoo_service::{
    ConversationMessageRead, ConversationMessageRegion, ConversationMessageRole,
    ConversationMessageScope, ConversationMessageWindow, CurrentMessagePageRequest,
};
use std::pin::Pin;
use tokio_stream::{Stream, StreamExt};

const BODY_CHUNK_BYTES: u32 = 32 * 1024;
pub(crate) type MessagePageStream =
    Pin<Box<dyn Stream<Item = Result<wire::MessagePageFrame, Status>> + Send>>;

fn request_window(query: &wire::OwnerMessagesRequest) -> ConversationMessageWindow {
    match &query.window {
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
    }
}

fn wire_region_headers(region: &ConversationMessageRegion) -> wire::MessageRegion {
    let messages = region
        .messages
        .iter()
        .map(|message| wire::MessageMetadata {
            id: message.receipt.id.clone(),
            role: match message.receipt.role {
                ConversationMessageRole::User => wire::MessageRole::User,
                ConversationMessageRole::Agent => wire::MessageRole::Agent,
            } as i32,
            receipt_order: message.receipt.receipt_order,
            received_at: message.receipt.received_at,
            total_bytes: message.bytes,
            source_input_id: message.receipt.source_input_id.clone(),
            source_input_request_id: message.receipt.source_input_request_id.clone(),
            original_accepted_at: message.receipt.original_accepted_at,
            voice_caption: message.caption_body.is_some(),
            attachments: message
                .attachments
                .iter()
                .map(|attachment| wire::MessageAttachment {
                    id: attachment.id.clone(),
                    display_name: attachment.display_name.clone(),
                    has_saved_preview: attachment.has_saved_preview,
                })
                .collect(),
        })
        .collect();
    wire::MessageRegion {
        messages,
        through: region.through,
        ..Default::default()
    }
}

pub(super) async fn page(
    service: &ConversationServices,
    request: Request<wire::OwnerMessagesRequest>,
) -> Result<Response<MessagePageStream>, Status> {
    use wire::message_page_frame::Part;

    service.admit()?;
    let actor = service.caller(&request)?;
    let request = request.into_inner();
    let input = request
        .scope
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Message scope is required"))?;
    let page = service
        .conversation
        .current_message_page(
            actor.admission(),
            CurrentMessagePageRequest {
                agent_id: &input.agent_id,
                team_id: request.team_id.as_deref(),
                exact_conversation_id: (!input.conversation_id.is_empty())
                    .then_some(input.conversation_id.as_str()),
                expected_conversation_id: request.expected_conversation_id.as_deref().or_else(
                    || {
                        (!input.conversation_id.is_empty())
                            .then_some(input.conversation_id.as_str())
                    },
                ),
                cached_head: request
                    .cached_head
                    .as_ref()
                    .map(|head| (head.order, head.receipt_id.as_str())),
                window: request_window(&request),
                limit: i64::from(request.limit),
            },
            now()?,
        )
        .await
        .map_err(status)?;
    let service = service.clone();
    let header = wire::MessageRegion {
        conversation_id: page.conversation_id.clone(),
        reset: page.reset,
        cache_verified: page.cache_verified,
        ..wire_region_headers(&page.region)
    };
    let first = Ok(wire::MessagePageFrame {
        part: Some(Part::Region(header)),
    });
    let Some(conversation_id) = page.conversation_id else {
        return Ok(Response::new(Box::pin(tokio_stream::once(first))));
    };
    let scope = Arc::new(wire::MessageScope {
        agent_id: input.agent_id.clone(),
        conversation_id,
    });
    let (sender, receiver) = tokio::sync::mpsc::channel(2);
    let body = tokio_stream::wrappers::ReceiverStream::new(receiver);
    std::mem::drop(tokio::spawn(async move {
        let mut stream = match tokio::select! {
            () = sender.closed() => return,
            result = body_stream(service, actor, scope, &page.region) => result,
        } {
            Ok(stream) => stream,
            Err(error) => {
                let _ = sender.send(Err(error)).await;
                return;
            }
        };
        loop {
            let frame = tokio::select! {
                () = sender.closed() => return,
                frame = stream.next() => frame,
            };
            let Some(frame) = frame else { return };
            if sender.send(frame).await.is_err() {
                return;
            }
        }
    }));
    Ok(Response::new(Box::pin(
        tokio_stream::once(first).chain(body),
    )))
}

async fn body_stream(
    service: ConversationServices,
    actor: Caller,
    scope: Arc<wire::MessageScope>,
    page: &ConversationMessageRegion,
) -> Result<MessagePageStream, Status> {
    use wire::message_page_frame::Part;
    let buffered = service
        .conversation
        .message_page_bodies(
            actor.admission(),
            &ConversationMessageScope {
                agent_id: &scope.agent_id,
                conversation_id: &scope.conversation_id,
            },
            page,
            now()?,
        )
        .await
        .map_err(status)?;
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
        return Ok(Box::pin(tokio_stream::iter(bodies)));
    }
    let offsets = page
        .messages
        .iter()
        .map(|message| {
            let length = u32::try_from(message.bytes)
                .map_err(|_| Status::out_of_range("Message body exceeds the read range"))?;
            Ok((
                Arc::<str>::from(message.receipt.id.as_str()),
                length,
                message.caption_body.clone().map(Arc::<str>::from),
            ))
        })
        .collect::<Result<Vec<_>, Status>>()?
        .into_iter()
        .flat_map(|(id, length, caption)| {
            (0..length)
                .step_by(BODY_CHUNK_BYTES as usize)
                .map(move |offset| (id.clone(), length, offset, caption.clone()))
        });
    let service = service.clone();
    let bodies = tokio_stream::iter(offsets).then(move |(id, length, offset, caption)| {
        let service = service.clone();
        let actor = actor.clone();
        let scope = scope.clone();
        async move {
            service.admit()?;
            if let Some(text) = caption {
                // Captions fit one frame and came from the authorized selection
                // together with their metadata, even when typed bodies are large.
                return Ok(wire::MessagePageFrame {
                    part: Some(Part::Body(wire::FieldChunk {
                        content: text.as_bytes().to_vec(),
                        offset: 0,
                        total_bytes: i64::from(length),
                    })),
                });
            }
            let chunk = service
                .conversation
                .message_chunk(
                    actor.admission(),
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
    Ok(Box::pin(bodies))
}
