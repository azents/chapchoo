//! Typed local answers and exact-work Stop use the existing operation owners.
use super::{
    Chunk, Decimal, DesktopError, DesktopResult, Host, MessageScope, NativeTarget, now,
    records::SourceScope,
};
use chapchoo_persistence::{
    ConversationAnswer, ConversationAnswerDelivery, ConversationAnswerResult,
    ConversationAnswerValue, ConversationFormAnswer, ConversationStopReceipt,
    ConversationStopState, ConversationWorkTarget,
};
use chapchoo_service::{AcceptanceTime, ConversationAnswerAcceptance, ConversationAnswerDraft};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "camelCase",
    deny_unknown_fields
)]
enum AnswerValue {
    Text(String),
    Integer(Decimal),
    Number(f64),
    Boolean(bool),
    Strings(Vec<String>),
}

impl From<AnswerValue> for ConversationAnswerValue {
    fn from(value: AnswerValue) -> Self {
        match value {
            AnswerValue::Text(value) => Self::Text(value),
            AnswerValue::Integer(value) => Self::Integer(value.0),
            AnswerValue::Number(value) => Self::Number(value),
            AnswerValue::Boolean(value) => Self::Boolean(value),
            AnswerValue::Strings(value) => Self::Strings(value),
        }
    }
}

impl From<ConversationAnswerValue> for AnswerValue {
    fn from(value: ConversationAnswerValue) -> Self {
        match value {
            ConversationAnswerValue::Text(value) => Self::Text(value),
            ConversationAnswerValue::Integer(value) => Self::Integer(Decimal(value)),
            ConversationAnswerValue::Number(value) => Self::Number(value),
            ConversationAnswerValue::Boolean(value) => Self::Boolean(value),
            ConversationAnswerValue::Strings(value) => Self::Strings(value),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Answer {
    Permission {
        option_id: String,
    },
    PermissionCancel,
    FormAccept {
        #[serde(skip_serializing_if = "Option::is_none")]
        content: Option<BTreeMap<String, AnswerValue>>,
    },
    FormDecline,
    FormCancel,
}

impl From<Answer> for ConversationAnswer {
    fn from(value: Answer) -> Self {
        match value {
            Answer::Permission { option_id } => Self::PermissionSelected { option_id },
            Answer::PermissionCancel => Self::PermissionCancelled,
            Answer::FormAccept { content } => Self::Form(ConversationFormAnswer::Accept {
                content: content.map(|fields| {
                    fields
                        .into_iter()
                        .map(|(key, value)| (key, value.into()))
                        .collect()
                }),
            }),
            Answer::FormDecline => Self::Form(ConversationFormAnswer::Decline),
            Answer::FormCancel => Self::Form(ConversationFormAnswer::Cancel),
        }
    }
}

impl From<ConversationAnswer> for Answer {
    fn from(value: ConversationAnswer) -> Self {
        match value {
            ConversationAnswer::PermissionSelected { option_id } => Self::Permission { option_id },
            ConversationAnswer::PermissionCancelled => Self::PermissionCancel,
            ConversationAnswer::Form(ConversationFormAnswer::Accept { content }) => {
                Self::FormAccept {
                    content: content.map(|fields| {
                        fields
                            .into_iter()
                            .map(|(key, value)| (key, value.into()))
                            .collect()
                    }),
                }
            }
            ConversationAnswer::Form(ConversationFormAnswer::Decline) => Self::FormDecline,
            ConversationAnswer::Form(ConversationFormAnswer::Cancel) => Self::FormCancel,
        }
    }
}

pub(super) fn answer_delivery(delivery: ConversationAnswerDelivery) -> &'static str {
    match delivery {
        ConversationAnswerDelivery::Accepted => "accepted",
        ConversationAnswerDelivery::PossibleForwarding => "possible",
        ConversationAnswerDelivery::Known(ConversationAnswerResult::ResponderAccepted) => {
            "delivered"
        }
        ConversationAnswerDelivery::Known(ConversationAnswerResult::Rejected) => "rejected",
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct AnswerDraft {
    scope: MessageScope,
    target: NativeTarget,
    request_id: String,
    responder_token: String,
    answer: Answer,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct AnswerReceipt {
    id: String,
    conversation_id: String,
    request_id: String,
    responder_token: String,
    delivery: &'static str,
}

impl From<ConversationAnswerAcceptance> for AnswerReceipt {
    fn from(value: ConversationAnswerAcceptance) -> Self {
        Self {
            id: value.id,
            conversation_id: value.conversation_id,
            request_id: value.request_id,
            responder_token: value.responder_token,
            delivery: answer_delivery(value.delivery),
        }
    }
}

pub(in crate::standalone) async fn chat_answer(
    host: &Host,
    draft: AnswerDraft,
) -> DesktopResult<AnswerReceipt> {
    Ok(host
        .answers
        .accept_local(
            host.owner.clone(),
            ConversationAnswerDraft {
                agent_id: draft.scope.agent_id,
                conversation_id: draft.scope.conversation_id,
                request_id: draft.request_id,
                target: draft.target.try_into()?,
                responder_token: draft.responder_token,
                answer: draft.answer.into(),
            },
            AcceptanceTime::System,
        )
        .await?
        .into())
}

pub(in crate::standalone) async fn chat_answer_result(
    host: &Host,
    scope: MessageScope,
    request_id: String,
) -> DesktopResult<Option<AnswerReceipt>> {
    Ok(host
        .answers
        .current(
            &host.owner,
            &scope.agent_id,
            &scope.conversation_id,
            &request_id,
            AcceptanceTime::System,
        )
        .await?
        .map(AnswerReceipt::from))
}

pub(in crate::standalone) async fn chat_read_answer(
    host: &Host,
    scope: SourceScope,
    operation_id: String,
    offset: u32,
) -> DesktopResult<Chunk> {
    let _permit = host
        .answer_readers
        .try_acquire()
        .map_err(|_| DesktopError::Unavailable)?;
    let answer = host
        .conversation
        .retained_answer(
            &host.owner,
            &scope.agent_id,
            &scope.conversation_id,
            &scope.snapshot()?,
            &operation_id,
            now()?,
        )
        .await?;
    let encoded =
        serde_json::to_vec(&Answer::from(answer)).map_err(|_| DesktopError::Unavailable)?;
    let start = usize::try_from(offset).map_err(|_| DesktopError::InvalidInput)?;
    if start > encoded.len() {
        return Err(DesktopError::InvalidInput);
    }
    let end = start.saturating_add(32 * 1024).min(encoded.len());
    Ok(Chunk {
        offset,
        total_bytes: Decimal(i64::try_from(encoded.len()).map_err(|_| DesktopError::Unavailable)?),
        content: encoded[start..end].to_vec(),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct StopDraft {
    scope: MessageScope,
    target: NativeTarget,
    work_id: String,
    request_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct StopReceipt {
    conversation_id: String,
    request_id: String,
    target: NativeTarget,
    work_id: String,
    observation: &'static str,
}

impl From<ConversationStopReceipt> for StopReceipt {
    fn from(value: ConversationStopReceipt) -> Self {
        Self {
            conversation_id: value.conversation_id,
            request_id: value.request_id,
            target: value.target.source.into(),
            work_id: value.target.work_id,
            observation: match value.state {
                ConversationStopState::PossibleForwarding => "pending",
                ConversationStopState::CancelPublished => "published",
                ConversationStopState::Rejected => "rejected",
            },
        }
    }
}

pub(in crate::standalone) async fn chat_stop(
    host: &Host,
    draft: StopDraft,
) -> DesktopResult<StopReceipt> {
    Ok(host
        .stops
        .accept_local(
            host.owner.clone(),
            draft.scope.agent_id,
            draft.scope.conversation_id,
            draft.request_id,
            ConversationWorkTarget {
                source: draft.target.try_into()?,
                work_id: draft.work_id,
            },
            AcceptanceTime::System,
        )
        .await?
        .into())
}

pub(in crate::standalone) async fn chat_stop_result(
    host: &Host,
    scope: MessageScope,
    request_id: String,
) -> DesktopResult<Option<StopReceipt>> {
    Ok(host
        .stops
        .current(
            &host.owner,
            &scope.agent_id,
            &scope.conversation_id,
            &request_id,
            AcceptanceTime::System,
        )
        .await?
        .map(StopReceipt::from))
}
