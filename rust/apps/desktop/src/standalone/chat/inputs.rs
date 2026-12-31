//! Retained input observation is separate from acceptance and explicit resume.
use super::{
    Attachment, Chunk, Decimal, DesktopError, DesktopResult, Host, MessageScope, SetupPreparation,
    now,
};
use crate::standalone::commands::{MessageDraft, RetryDraft, retry_input, submit_text};
use chapchoo_domain::{ConversationTarget, SnapshotId};
use chapchoo_persistence::{
    ConversationInputAnchor, ConversationInputDelivery, ConversationInputOutcome,
    ConversationInputPreparation, ConversationInputReference, ConversationInputScope,
};
use chapchoo_service::{AcceptanceTime, ConversationInputAcceptance, ConversationInputOwnership};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct AttemptKey {
    agent_id: String,
    conversation_id: Option<String>,
    request_id: String,
    snapshot_id: Option<String>,
    operation_id: Option<String>,
}

impl AttemptKey {
    fn key(&self) -> chapchoo_persistence::IndependentInputKey<'_> {
        chapchoo_persistence::IndependentInputKey {
            agent_id: &self.agent_id,
            conversation_id: self.conversation_id.as_deref(),
            request_id: &self.request_id,
        }
    }

    fn target(&self) -> DesktopResult<ConversationTarget> {
        self.snapshot_id
            .as_ref()
            .map_or(Ok(ConversationTarget::NotStarted), |snapshot| {
                SnapshotId::parse(snapshot.clone())
                    .map(ConversationTarget::Snapshot)
                    .map_err(|_| DesktopError::InvalidInput)
            })
    }

    pub(in crate::standalone) fn retry_parent(
        self,
        agent_id: &str,
    ) -> DesktopResult<chapchoo_persistence::IndependentInputParent> {
        if self.agent_id != agent_id {
            return Err(DesktopError::InvalidInput);
        }
        let target = self.target()?;
        Ok(chapchoo_persistence::IndependentInputParent {
            conversation_id: self.conversation_id,
            request_id: self.request_id,
            operation_id: self.operation_id,
            target,
        })
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct AttemptStatus {
    acceptance: Option<InputReceipt>,
    disposition: i32,
    replacement: Option<InputReceipt>,
}

pub(in crate::standalone) async fn chat_read_attempt(
    host: &Host,
    key: AttemptKey,
) -> DesktopResult<AttemptStatus> {
    use chapchoo_persistence::ConversationAttemptDisposition as State;
    use chapchoo_protocol::conversations::InputAttemptDisposition as Wire;
    let value = host
        .input
        .independent_status((&host.owner).into(), &key.key(), None, now()?)
        .await?;
    Ok(
        value.map_or_else(AttemptStatus::default, |status| AttemptStatus {
            acceptance: status.acceptance.map(|value| {
                InputReceipt::from(ConversationInputAcceptance {
                    id: value.id,
                    conversation_id: value.conversation_id,
                    request_id: value.request_id,
                    target: value.target,
                    accepted_at: value.accepted_at,
                    expires_at: status.expires_at,
                    lineage_id: status.lineage_id,
                })
            }),
            disposition: match status.disposition {
                State::Sending => Wire::Sending,
                State::Failed(_) => Wire::Failed,
                State::Closed => Wire::Closed,
                State::Delivered => Wire::Delivered,
            } as i32,
            replacement: status
                .replacement
                .map(|value| InputReference::from(value).receipt),
        }),
    )
}

pub(in crate::standalone) async fn chat_close_attempt(
    host: &Host,
    key: AttemptKey,
) -> DesktopResult<AttemptStatus> {
    host.input
        .close_independent(
            (&host.owner).into(),
            &key.key(),
            key.operation_id.as_deref(),
            &key.target()?,
            now()?,
        )
        .await?;
    chat_read_attempt(host, key).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct InputScope {
    agent_id: String,
    conversation_id: String,
    snapshot_id: Option<String>,
}

impl InputScope {
    fn target(&self) -> DesktopResult<ConversationTarget> {
        self.snapshot_id
            .as_ref()
            .map_or(Ok(ConversationTarget::NotStarted), |value| {
                SnapshotId::parse(value.clone())
                    .map(ConversationTarget::Snapshot)
                    .map_err(|_| DesktopError::InvalidInput)
            })
    }

    fn read<'a>(&'a self, target: &'a ConversationTarget) -> ConversationInputScope<'a> {
        ConversationInputScope {
            agent_id: &self.agent_id,
            conversation_id: &self.conversation_id,
            target,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct InputAnchor {
    accepted_at: Decimal,
    request_id: String,
}

impl From<InputAnchor> for ConversationInputAnchor {
    fn from(value: InputAnchor) -> Self {
        Self {
            accepted_at: value.accepted_at.0,
            request_id: value.request_id,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct InputReceipt {
    id: String,
    conversation_id: String,
    request_id: String,
    accepted_at: Option<Decimal>,
    expires_at: Option<Decimal>,
    lineage_id: Option<String>,
}

impl From<ConversationInputAcceptance> for InputReceipt {
    fn from(value: ConversationInputAcceptance) -> Self {
        Self {
            id: value.id,
            conversation_id: value.conversation_id,
            request_id: value.request_id,
            accepted_at: Some(Decimal(value.accepted_at)),
            expires_at: value.expires_at.map(Decimal),
            lineage_id: value.lineage_id,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InputReference {
    receipt: InputReceipt,
    accepted_at: Decimal,
    target: RetainedInputTarget,
}

impl From<ConversationInputReference> for InputReference {
    fn from(value: ConversationInputReference) -> Self {
        Self {
            receipt: InputReceipt {
                id: value.id,
                conversation_id: value.conversation_id,
                request_id: value.request_id,
                accepted_at: Some(Decimal(value.accepted_at)),
                expires_at: None,
                lineage_id: None,
            },
            accepted_at: Decimal(value.accepted_at),
            target: RetainedInputTarget {
                snapshot_id: value
                    .target
                    .snapshot()
                    .map(|snapshot| snapshot.as_str().to_owned()),
            },
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RetainedInputTarget {
    snapshot_id: Option<String>,
}

impl InputReference {
    fn retained(value: chapchoo_persistence::RetainedConversationInput) -> RetainedInput {
        let mut reference = Self::from(value.reference);
        reference.receipt.expires_at = value.expires_at.map(Decimal);
        reference.receipt.lineage_id = value.lineage_id;
        RetainedInput {
            reference,
            total_bytes: Decimal(value.bytes),
            attachments: value
                .attachments
                .into_iter()
                .map(Attachment::from)
                .collect(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RetainedInput {
    reference: InputReference,
    total_bytes: Decimal,
    attachments: Vec<Attachment>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct InputPage {
    inputs: Vec<RetainedInput>,
    latest: Option<InputReference>,
    closed_inputs: Vec<String>,
}

pub(in crate::standalone) async fn chat_inputs(
    host: &Host,
    scope: InputScope,
    before: Option<InputAnchor>,
    known: Vec<String>,
) -> DesktopResult<InputPage> {
    let target = scope.target()?;
    let scope = scope.read(&target);
    let before = before.map(ConversationInputAnchor::from);
    let time = now()?;
    let inputs = host
        .conversation
        .inputs(&host.owner, &scope, before.as_ref(), 24, time)
        .await?;
    let latest = host
        .conversation
        .latest_input(&host.owner, &scope, time)
        .await?;
    let closed_inputs = host
        .conversation
        .closed_inputs(&host.owner, &scope, &known, time)
        .await?;
    Ok(InputPage {
        inputs: inputs.into_iter().map(InputReference::retained).collect(),
        latest: latest.map(|value| InputReference::retained(value).reference),
        closed_inputs,
    })
}

pub(in crate::standalone) async fn chat_read_input(
    host: &Host,
    scope: InputScope,
    request_id: String,
    offset: u32,
) -> DesktopResult<Chunk> {
    let target = scope.target()?;
    Ok(host
        .conversation
        .input_text(
            &host.owner,
            &scope.read(&target),
            &request_id,
            offset,
            32 * 1024,
            now()?,
        )
        .await?
        .into())
}

pub(in crate::standalone) async fn chat_delete_input(
    host: &Host,
    scope: InputScope,
    request_id: String,
    input_id: String,
) -> DesktopResult<()> {
    let target = scope.target()?;
    Ok(host
        .conversation
        .delete_local_input(
            &host.owner,
            &scope.read(&target),
            &request_id,
            &input_id,
            now()?,
        )
        .await?)
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(in crate::standalone) enum SendResult {
    Accepted { receipt: InputReceipt },
    Rejected { error: DesktopError },
}

pub(in crate::standalone) async fn chat_send(
    host: &Host,
    draft: MessageDraft,
) -> DesktopResult<SendResult> {
    match submit_text(host, draft).await {
        Ok(receipt) => Ok(SendResult::Accepted {
            receipt: receipt.into(),
        }),
        Err(DesktopError::Unavailable) => Err(DesktopError::Unavailable),
        Err(error) => Ok(SendResult::Rejected { error }),
    }
}

pub(in crate::standalone) async fn chat_retry_input(
    host: &Host,
    draft: RetryDraft,
) -> DesktopResult<InputReceipt> {
    Ok(retry_input(host, draft).await?.into())
}

pub(in crate::standalone) async fn chat_input_acceptance(
    host: &Host,
    agent_id: String,
    conversation_id: Option<String>,
    request_id: String,
) -> DesktopResult<Option<InputReceipt>> {
    let time = now()?;
    let conversation_id = match conversation_id {
        Some(id) => id,
        None => match host
            .conversation
            .owner_conversation(&host.owner, &agent_id, time)
            .await?
        {
            Some(value) => value.id,
            None => return Ok(None),
        },
    };
    Ok(host
        .store
        .local_conversation_input_id(&host.owner, &agent_id, &conversation_id, &request_id, time)
        .await?
        .map(|id| InputReceipt {
            id,
            conversation_id,
            request_id,
            accepted_at: None,
            expires_at: None,
            lineage_id: None,
        }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct InputState {
    receipt: InputReceipt,
    observation: &'static str,
    preparation: Option<SetupPreparation>,
    inserted_native_message_id: Option<String>,
    needs_execution: bool,
    may_have_been_delivered: bool,
}

impl InputState {
    pub(in crate::standalone) fn needs_execution(&self, input: &str) -> bool {
        self.receipt.id == input && self.needs_execution
    }
}

pub(in crate::standalone) async fn chat_input_status(
    host: &Host,
    scope: MessageScope,
    request_id: String,
) -> DesktopResult<Option<InputState>> {
    let Some(status) = host
        .input
        .input(
            &host.owner,
            &scope.agent_id,
            &scope.conversation_id,
            &request_id,
            AcceptanceTime::System,
        )
        .await?
    else {
        return Ok(None);
    };
    let preparation = if matches!(
        status.delivery,
        Some(ConversationInputDelivery::Known(
            ConversationInputOutcome::Inserted { .. } | ConversationInputOutcome::Steered
        ))
    ) {
        None
    } else {
        host.conversation
            .setup_facts(
                &host.owner,
                &ConversationInputPreparation {
                    agent_id: &scope.agent_id,
                    conversation_id: &scope.conversation_id,
                    operation_id: &status.acceptance.id,
                },
                now()?,
            )
            .await?
            .map(|value| SetupPreparation::from(value.state))
    };
    let needs_execution = !status.failed
        && status.delivery.is_none()
        && !matches!(preparation, Some(SetupPreparation::Failed { .. }))
        && !host.has_execution(&scope.agent_id).await
        && host
            .input
            .independent_status(
                (&host.owner).into(),
                &chapchoo_persistence::IndependentInputKey {
                    agent_id: &scope.agent_id,
                    conversation_id: Some(&scope.conversation_id),
                    request_id: &request_id,
                },
                None,
                now()?,
            )
            .await?
            .is_none();
    use ConversationInputDelivery::{Known, PossibleForwarding};
    use ConversationInputOutcome::{Failed, Inserted, Steered};
    let may_have_been_delivered =
        status.failed && matches!(status.delivery, Some(PossibleForwarding));
    let (observation, inserted_native_message_id) = match status.delivery {
        _ if status.failed || matches!(preparation, Some(SetupPreparation::Failed { .. })) => {
            ("failed", None)
        }
        Some(Known(Failed)) => ("failed", None),
        Some(Known(Inserted { native_message_id })) => ("inserted", Some(native_message_id)),
        Some(Known(Steered)) => ("steered", None),
        Some(PossibleForwarding) => ("accepted", None),
        None if status.ownership == ConversationInputOwnership::ProcessingHere
            && matches!(preparation, Some(SetupPreparation::Preparing)) =>
        {
            ("preparing", None)
        }
        None => ("accepted", None),
    };
    Ok(Some(InputState {
        receipt: status.acceptance.into(),
        observation,
        preparation,
        inserted_native_message_id,
        needs_execution,
        may_have_been_delivered,
    }))
}

pub(in crate::standalone) async fn chat_resume_input(
    host: &Host,
    scope: MessageScope,
    request_id: String,
    input_id: String,
) -> DesktopResult<()> {
    let agent_id = scope.agent_id.clone();
    let state = chat_input_status(host, scope, request_id)
        .await?
        .filter(|state| state.receipt.id == input_id)
        .ok_or(DesktopError::NotFound)?;
    if !state.needs_execution {
        return Err(DesktopError::Conflict);
    }
    host.ensure_execution(&agent_id).await
}
