//! Scoped access to activity records and their bounded field bodies.
use super::{Chunk, Decimal, DesktopError, DesktopResult, Host, NativeTarget, now};
use chapchoo_domain::{EventOccurrenceId, SnapshotId};
use chapchoo_persistence::{
    ConversationFieldChunkRead, ConversationFieldRead, ConversationRecordAnchor,
    ConversationRecordField, ConversationRecordKind, ConversationRecordMetadata,
    ConversationRegionRead,
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct SourceScope {
    pub(super) agent_id: String,
    pub(super) conversation_id: String,
    snapshot_id: String,
}

impl SourceScope {
    pub(super) fn snapshot(&self) -> DesktopResult<SnapshotId> {
        SnapshotId::parse(self.snapshot_id.clone()).map_err(|_| DesktopError::InvalidInput)
    }
}

macro_rules! chat_enum {
    ($name:ident, $domain:ident, $($variant:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Deserialize, Serialize)]
        #[serde(rename_all = "camelCase")]
        enum $name { $($variant),+ }

        impl From<$domain> for $name {
            fn from(value: $domain) -> Self {
                match value { $($domain::$variant => Self::$variant),+ }
            }
        }

        impl From<$name> for $domain {
            fn from(value: $name) -> Self {
                match value { $($name::$variant => Self::$variant),+ }
            }
        }
    };
}

chat_enum!(
    RecordKind,
    ConversationRecordKind,
    User,
    Assistant,
    Thought,
    Tool,
    Plan,
    Terminal,
    Request,
    State,
    Notice
);
chat_enum!(
    RecordField,
    ConversationRecordField,
    Content,
    Title,
    Status,
    Kind,
    Locations,
    Description,
    Request,
    Foreground,
    ToolInput,
    ToolOutput
);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::standalone) struct RecordAnchor {
    ordinal: Decimal,
    index: Decimal,
}

impl From<RecordAnchor> for ConversationRecordAnchor {
    fn from(value: RecordAnchor) -> Self {
        Self {
            ordinal: value.ordinal.0,
            index: value.index.0,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct Record {
    kind: RecordKind,
    native_id: String,
    anchor: RecordAnchor,
    updated_ordinal: Decimal,
}

impl From<ConversationRecordMetadata> for Record {
    fn from(value: ConversationRecordMetadata) -> Self {
        Self {
            kind: value.kind.into(),
            native_id: value.native_id,
            anchor: RecordAnchor {
                ordinal: Decimal(value.anchor.ordinal),
                index: Decimal(value.anchor.index),
            },
            updated_ordinal: Decimal(value.updated_ordinal),
        }
    }
}

pub(in crate::standalone) async fn chat_records(
    host: &Host,
    scope: SourceScope,
    before: Option<RecordAnchor>,
) -> DesktopResult<Vec<Record>> {
    let records = host
        .conversation
        .records(
            &host.owner,
            &ConversationRegionRead {
                agent_id: &scope.agent_id,
                conversation_id: &scope.conversation_id,
                snapshot: &scope.snapshot()?,
                before: before.map(ConversationRecordAnchor::from),
                limit: 24,
            },
            now()?,
        )
        .await?;
    Ok(records.into_iter().map(Record::from).collect())
}

pub(in crate::standalone) async fn chat_latest_plan(
    host: &Host,
    scope: SourceScope,
) -> DesktopResult<Option<Record>> {
    let records = host
        .conversation
        .latest_plan(
            &host.owner,
            &ConversationRegionRead {
                agent_id: &scope.agent_id,
                conversation_id: &scope.conversation_id,
                snapshot: &scope.snapshot()?,
                before: None,
                limit: 1,
            },
            now()?,
        )
        .await?;
    Ok(records.into_iter().next().map(Record::from))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct FieldScope {
    source: SourceScope,
    kind: RecordKind,
    native_id: String,
}

impl FieldScope {
    fn read<'a>(&'a self, snapshot: &'a SnapshotId) -> ConversationFieldRead<'a> {
        ConversationFieldRead {
            agent_id: &self.source.agent_id,
            conversation_id: &self.source.conversation_id,
            snapshot,
            kind: self.kind.into(),
            native_id: &self.native_id,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct Field {
    field: RecordField,
    total_bytes: Decimal,
    updated_ordinal: Decimal,
}

pub(in crate::standalone) async fn chat_fields(
    host: &Host,
    scope: FieldScope,
) -> DesktopResult<Vec<Field>> {
    let fields = host
        .conversation
        .fields(&host.owner, &scope.read(&scope.source.snapshot()?), now()?)
        .await?;
    Ok(fields
        .into_iter()
        .map(|value| Field {
            field: value.field.into(),
            updated_ordinal: Decimal(value.updated_ordinal),
            total_bytes: Decimal(value.bytes),
        })
        .collect())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::standalone) struct ReadField {
    scope: FieldScope,
    field: RecordField,
    updated_ordinal: Decimal,
    offset: u32,
}

pub(in crate::standalone) async fn chat_read_field(
    host: &Host,
    read: ReadField,
) -> DesktopResult<Chunk> {
    let value = host
        .conversation
        .field_chunk(
            &host.owner,
            &ConversationFieldChunkRead {
                record: read.scope.read(&read.scope.source.snapshot()?),
                field: read.field.into(),
                updated_ordinal: read.updated_ordinal.0,
                offset: read.offset,
                length: 32 * 1024,
            },
            now()?,
        )
        .await?;
    Ok(value.into())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct LiveRequest {
    native_id: String,
    ordinal: Decimal,
    responder_token: String,
    answer_request_id: Option<String>,
}

pub(in crate::standalone) async fn chat_live_requests(
    host: &Host,
    agent_id: String,
    conversation_id: String,
    target: NativeTarget,
) -> DesktopResult<Vec<LiveRequest>> {
    let requests = host
        .conversation
        .live_requests(
            &host.owner,
            &agent_id,
            &conversation_id,
            &target.try_into()?,
            now()?,
        )
        .await?;
    Ok(requests
        .into_iter()
        .map(|request| LiveRequest {
            native_id: request.occurrence.occurrence().as_str().to_owned(),
            ordinal: Decimal(request.occurrence.ordinal()),
            responder_token: request.responder_token,
            answer_request_id: request.answer_request_id,
        })
        .collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::standalone) struct RetainedAnswer {
    operation_id: String,
    delivery: &'static str,
}

pub(in crate::standalone) async fn chat_historical_answer(
    host: &Host,
    scope: SourceScope,
    occurrence_id: String,
) -> DesktopResult<Option<RetainedAnswer>> {
    let occurrence =
        EventOccurrenceId::parse(occurrence_id).map_err(|_| DesktopError::InvalidInput)?;
    let answer = host
        .conversation
        .request_answer(
            &host.owner,
            &scope.agent_id,
            &scope.conversation_id,
            &scope.snapshot()?,
            &occurrence,
            now()?,
        )
        .await?;
    Ok(answer.map(|value| RetainedAnswer {
        operation_id: value.id,
        delivery: super::actions::answer_delivery(value.delivery),
    }))
}
