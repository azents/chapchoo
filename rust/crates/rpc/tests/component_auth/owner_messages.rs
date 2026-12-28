use super::*;
use chapchoo_protocol::conversations::{self as c, conversations_client::ConversationsClient};

pub(super) async fn exercise(
    context: &super::capture::Context<'_>,
    conversation: &str,
    input_id: &str,
    expected_text: &str,
) -> Result<(), TestError> {
    let mut client = ConversationsClient::connect(context.endpoint.to_owned())
        .await?
        .max_encoding_message_size(64 * 1024)
        .max_decoding_message_size(64 * 1024);
    let scope = c::MessageScope {
        agent_id: context.agent.id.clone(),
        conversation_id: conversation.into(),
    };
    let request = c::OwnerMessagesRequest {
        scope: Some(scope.clone()),
        window: None,
        limit: 25,
        ..Default::default()
    };
    let mut stream = client
        .read_message_page(authenticated(request.clone(), context.user_key)?)
        .await?
        .into_inner();
    let region = read_region(&mut stream).await?;
    assert_eq!(region.conversation_id.as_deref(), Some(conversation));
    assert!(!region.reset);
    let matches = region
        .messages
        .iter()
        .filter(|m| m.source_input_id.as_deref() == Some(input_id))
        .collect::<Vec<_>>();
    assert_eq!(
        matches.len(),
        1,
        "Successful report recovery duplicated chat"
    );
    let message = *matches.first().ok_or("Missing accepted message")?;
    assert_eq!(message.role, c::MessageRole::User as i32);
    assert_eq!(
        message.source_input_request_id.as_deref(),
        Some("large-input-wire")
    );
    assert_eq!(message.total_bytes, i64::try_from(expected_text.len())?);
    assert!(message.receipt_order > 0 && message.receipt_order <= region.through);
    let state = c::NotificationStateRequest {
        team_id: Some(context.agent.team_id.clone()),
        agent_id: Some(scope.agent_id.clone()),
        ..Default::default()
    };
    assert_eq!(
        client
            .read_notification_state(authenticated(state.clone(), context.key)?)
            .await
            .err()
            .ok_or("Component read notification state")?
            .code(),
        Code::Unauthenticated
    );
    let summary = client
        .read_notification_state(authenticated(state, context.user_key)?)
        .await?
        .into_inner();
    assert_eq!(summary.unread_total, 0);
    assert_eq!(summary.agents.len(), 1);
    let muted = client
        .set_agent_mute(authenticated(
            c::SetAgentMuteRequest {
                agent_id: scope.agent_id.clone(),
                muted: true,
            },
            context.user_key,
        )?)
        .await?
        .into_inner();
    assert!(muted.muted);
    let advanced = client
        .advance_read_position(authenticated(
            c::AdvanceReadPositionRequest {
                scope: Some(scope.clone()),
                through: Some(c::ReceiptPosition {
                    receipt_id: message.id.clone(),
                    order: message.receipt_order,
                }),
                visible: None,
            },
            context.user_key,
        )?)
        .await?
        .into_inner();
    assert_eq!(advanced.read_through, message.receipt_order);
    assert!(advanced.muted);
    for metadata in &region.messages {
        let mut body = Vec::new();
        while i64::try_from(body.len())? < metadata.total_bytes {
            let Some(c::message_page_frame::Part::Body(chunk)) =
                stream.message().await?.and_then(|frame| frame.part)
            else {
                return Err("Incomplete streamed message".into());
            };
            assert_eq!(chunk.offset, u32::try_from(body.len())?);
            assert_eq!(chunk.total_bytes, metadata.total_bytes);
            assert!(!chunk.content.is_empty() && chunk.content.len() <= 32768);
            body.extend(chunk.content);
        }
        assert_eq!(i64::try_from(body.len())?, metadata.total_bytes);
        if metadata.id == message.id {
            assert_eq!(String::from_utf8(body)?, expected_text);
        }
    }
    assert!(stream.message().await?.is_none());
    let mut checked = client
        .read_message_page(authenticated(
            c::OwnerMessagesRequest {
                cached_head: Some(c::MessageCacheHead {
                    order: message.receipt_order,
                    receipt_id: message.id.clone(),
                }),
                team_id: Some(context.agent.team_id.clone()),
                ..request.clone()
            },
            context.user_key,
        )?)
        .await?
        .into_inner();
    let checked = read_region(&mut checked).await?;
    assert!(checked.cache_verified);
    assert!(!checked.reset);
    let mut replaced = client
        .read_message_page(authenticated(
            c::OwnerMessagesRequest {
                cached_head: Some(c::MessageCacheHead {
                    order: message.receipt_order.saturating_add(1),
                    receipt_id: message.id.clone(),
                }),
                ..request.clone()
            },
            context.user_key,
        )?)
        .await?
        .into_inner();
    let replaced = read_region(&mut replaced).await?;
    assert!(!replaced.cache_verified);
    assert!(replaced.reset);

    let mut older = client
        .read_message_page(authenticated(
            c::OwnerMessagesRequest {
                window: Some(c::owner_messages_request::Window::Before(
                    message.receipt_order,
                )),
                ..request.clone()
            },
            context.user_key,
        )?)
        .await?
        .into_inner();
    let older = read_region(&mut older).await?;
    assert!(
        older
            .messages
            .iter()
            .all(|m| m.receipt_order < message.receipt_order)
    );
    let mut bounded = client
        .read_message_page(authenticated(
            c::OwnerMessagesRequest {
                window: Some(c::owner_messages_request::Window::After(c::MessageAfter {
                    order: 0,
                    through: Some(region.through),
                })),
                ..request.clone()
            },
            context.user_key,
        )?)
        .await?
        .into_inner();
    assert_eq!(read_region(&mut bounded).await?.through, region.through);
    for request in [
        c::OwnerMessagesRequest {
            limit: 26,
            ..request.clone()
        },
        c::OwnerMessagesRequest {
            scope: None,
            ..request.clone()
        },
        c::OwnerMessagesRequest {
            window: Some(c::owner_messages_request::Window::After(c::MessageAfter {
                order: -1,
                through: Some(region.through),
            })),
            ..request.clone()
        },
    ] {
        assert_eq!(
            client
                .read_message_page(authenticated(request, context.user_key)?)
                .await
                .err()
                .ok_or("Invalid message page accepted")?
                .code(),
            Code::InvalidArgument
        );
    }
    assert_eq!(
        client
            .read_message_page(authenticated(request, context.key)?)
            .await
            .err()
            .ok_or("Component gained private chat access")?
            .code(),
        Code::Unauthenticated
    );
    Ok(())
}

pub(super) async fn native_output_is_not_chat(
    context: &super::capture::Context<'_>,
    conversation: &str,
) -> Result<(), TestError> {
    let mut client = ConversationsClient::connect(context.endpoint.to_owned()).await?;
    let mut region = client
        .read_message_page(authenticated(
            c::OwnerMessagesRequest {
                scope: Some(c::MessageScope {
                    agent_id: context.agent.id.clone(),
                    conversation_id: conversation.into(),
                }),
                window: None,
                limit: 25,
                ..Default::default()
            },
            context.user_key,
        )?)
        .await?
        .into_inner();
    assert!(read_region(&mut region).await?.messages.is_empty());
    assert!(region.message().await?.is_none());
    Ok(())
}

async fn read_region(
    stream: &mut tonic::Streaming<c::MessagePageFrame>,
) -> Result<c::MessageRegion, TestError> {
    match stream.message().await?.and_then(|frame| frame.part) {
        Some(c::message_page_frame::Part::Region(region)) => Ok(region),
        _ => Err("Missing streamed receipt region".into()),
    }
}
