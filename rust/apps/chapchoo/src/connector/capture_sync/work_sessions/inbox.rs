//! Delivery is separate from both worker execution and owner chat input.

use super::*;
use chapchoo_domain::WORK_INBOX_INSERTION_PREFIX;
use chapchoo_harness::{NativeForeground, NativePrivateNotice};

pub(super) async fn deliver(
    native: NativeHandle,
    channel: Channel,
    source: captured::CaptureSource,
    key: &BearerSecret,
    route: chapchoo_harness::ContinuationRoute,
) -> Result<(), AppError> {
    let Some(owner) = native.authentication_binding().await? else {
        return Ok(());
    };
    let observation = native.observe().await?;
    if observation.foreground != NativeForeground::Idle || !route.is_open() {
        return Ok(());
    }
    let Some(target) = observation.target else {
        return Ok(());
    };
    let receiver = captured::WorkInboxReceiver {
        route: Some(captured::WorkSessionRoute {
            source: Some(source),
            agent_id: owner.agent_id.clone(),
            main_conversation_id: owner.conversation_id.clone(),
        }),
        target: Some(captured::NativeTarget {
            snapshot_id: target.snapshot.as_str().into(),
            native_session_id: target.native_session.as_str().into(),
        }),
    };
    let mut client = ConnectorCaptureClient::new(channel)
        .max_decoding_message_size(64 * 1024)
        .max_encoding_message_size(64 * 1024);
    let Some(notice) = client
        .reserve_work_inbox(request(receiver.clone(), key)?)
        .await?
        .into_inner()
        .notice
    else {
        return Ok(());
    };
    let delivery = captured::WorkInboxDelivery {
        receiver: Some(receiver),
        id: notice.id,
        attempt: notice.attempt,
    };
    let mut outcome = captured::WorkInboxOutcome::HeldBeforeInsertion;
    if route.is_open()
        && client
            .check_work_inbox(request(delivery.clone(), key)?)
            .await
            .is_ok_and(|answer| answer.into_inner().allowed)
    {
        let text = ConversationText::parse(format!(
            "Private work session coordination update\nTask: {}\nSession: {} ({})\nReport: {}\n\n{}\n\nReview this report as the main Agent. Keep internal coordination in the activity record. Send the owner a normal chat update only when the owner needs to know.",
            notice.task_id, notice.title, notice.session_id, notice.kind, notice.body,
        ))?;
        let marker = format!(
            "{WORK_INBOX_INSERTION_PREFIX}{}.{}",
            delivery.id, delivery.attempt
        );
        outcome = match native
            .present_private_notice(
                NativePrivateNotice {
                    owner,
                    target,
                    marker,
                    text,
                },
                route,
            )
            .await
        {
            Ok(()) => captured::WorkInboxOutcome::Inserted,
            Err(chapchoo_harness::Error::NotAdmitted) => {
                captured::WorkInboxOutcome::HeldBeforeInsertion
            }
            Err(_) => captured::WorkInboxOutcome::Uncertain,
        };
    }
    client
        .settle_work_inbox(request(
            captured::WorkInboxSettlement {
                delivery: Some(delivery),
                outcome: outcome as i32,
            },
            key,
        )?)
        .await?;
    Ok(())
}
