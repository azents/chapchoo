//! Stable owner-facing rows merge native changes without replaying private tool traffic.

use super::*;

macro_rules! append_timeline_entry {
    ($connection:expr,$dialect:expr,$session:expr,$kind:expr,$id:expr,$instruction:expr) => {{
        diesel::sql_query($dialect.query(
            "INSERT INTO work_session_timeline(session_id,ordinal,item_kind,item_id,instruction_id)
             SELECT ?,COALESCE(MAX(ordinal),0)+1,?,?,? FROM work_session_timeline WHERE session_id=?
             ON CONFLICT(session_id,item_kind,item_id) DO NOTHING",
        ))
        .bind::<IdentitySql, _>($session)
        .bind::<Text, _>($kind)
        .bind::<Text, _>($id)
        .bind::<Nullable<IdentitySql>, _>($instruction)
        .bind::<IdentitySql, _>($session)
        .execute($connection)
        .await?
    }};
}

macro_rules! project_work_session_records {
    ($connection:expr,$dialect:expr,$session:expr,$updates:expr) => {{
        for record in $updates {
            $crate::conversations::work_sessions::executions::timeline::append_timeline_entry!(
                $connection,
                $dialect,
                $session,
                record.kind.database(),
                &record.native_id,
                Option::<EntityId>::None
            );
            for update in &record.fields {
                let (body, append) = match &update.change {
                    ConversationFieldChange::Replace(bytes) => (bytes, false),
                    ConversationFieldChange::Append(bytes) => (bytes, true),
                };
                let merge = if append {
                    match $dialect {
                        Dialect::Postgres => {
                            "work_session_timeline_fields.content || excluded.content"
                        }
                        Dialect::Sqlite => {
                            "CAST(work_session_timeline_fields.content || excluded.content AS BLOB)"
                        }
                    }
                } else {
                    "excluded.content"
                };
                let upsert = format!(
                    "INSERT INTO work_session_timeline_fields(session_id,ordinal,field,content)
                     SELECT session_id,ordinal,?,? FROM work_session_timeline
                     WHERE session_id=? AND item_kind=? AND item_id=?
                     ON CONFLICT(session_id,ordinal,field) DO UPDATE SET content={merge}"
                );
                diesel::sql_query($dialect.query(&upsert))
                    .bind::<Text, _>(update.field.database())
                    .bind::<Binary, _>(body)
                    .bind::<IdentitySql, _>($session)
                    .bind::<Text, _>(record.kind.database())
                    .bind::<Text, _>(&record.native_id)
                    .execute($connection)
                    .await?;
            }
        }
    }};
}

macro_rules! project_assignment {
    ($connection:expr,$dialect:expr,$session:expr) => {{
        diesel::sql_query($dialect.query(
            "INSERT INTO work_session_timeline(session_id,ordinal,item_kind,item_id,instruction_id)
             VALUES (?,1,'ASSIGNMENT','assignment',NULL)",
        ))
        .bind::<IdentitySql, _>($session)
        .execute($connection)
        .await?;
    }};
}

pub(super) use append_timeline_entry;
pub(in crate::conversations::work_sessions) use project_assignment;
pub(super) use project_work_session_records;

pub struct WorkTimelineRead<'a> {
    pub task: TaskOwnerScope<'a>,
    pub session: &'a str,
    pub before: Option<i64>,
    pub limit: i64,
}

pub struct WorkTimelinePage {
    pub items: Vec<WorkTimelineItem>,
    pub next_before: Option<i64>,
}

pub struct WorkTimelineItem {
    pub ordinal: i64,
    pub kind: String,
    pub instruction_state: Option<String>,
    pub instruction_text: Option<String>,
    pub resend_instruction_id: Option<String>,
    pub fields: Vec<WorkTimelineField>,
}

pub struct WorkTimelineField {
    pub name: String,
    pub body: Vec<u8>,
    pub total_bytes: i64,
}

macro_rules! redacted {
    ($($kind:ty),+ $(,)?) => { $(impl fmt::Debug for $kind {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str(concat!(stringify!($kind), "([REDACTED])"))
        }
    })+ };
}
redacted!(
    WorkTimelineRead<'_>,
    WorkTimelinePage,
    WorkTimelineItem,
    WorkTimelineField
);

#[derive(diesel::QueryableByName)]
struct Item {
    #[diesel(sql_type = BigInt)]
    ordinal: i64,
    #[diesel(sql_type = Text)]
    item_kind: String,
    #[diesel(sql_type = Nullable<Text>)]
    instruction_state: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    instruction_text: Option<String>,
    #[diesel(sql_type = Nullable<IdentitySql>)]
    resend_instruction_id: Option<EntityId>,
}

#[derive(diesel::QueryableByName)]
struct Field {
    #[diesel(sql_type = Text)]
    field: String,
    #[diesel(sql_type = Binary)]
    body: Vec<u8>,
    #[diesel(sql_type = BigInt)]
    total_bytes: i64,
}

const INLINE_WIRE_BYTES: usize = 32 * 1024;
const FIELD_CHUNK_BYTES: usize = 32 * 1024;
const INSTRUCTION_FIELD: &str = "INSTRUCTION";

impl Store {
    pub async fn work_session_timeline<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        read: &WorkTimelineRead<'_>,
        now: i64,
    ) -> Result<WorkTimelinePage, StoreError> {
        if !(1..=40).contains(&read.limit) || read.before.is_some_and(|before| before <= 0) {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, read.task.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, read.task.task_id)?;
        let session = EntityId::from_dto(EntityKind::WorkSession, read.session)?;
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            diesel::sql_query(dialect.query(
                "SELECT s.id FROM work_sessions s JOIN work_session_assignments a ON a.id=s.assignment_id
                 WHERE s.id=? AND a.agent_id=? AND a.task_id=?",
            ))
            .bind::<IdentitySql, _>(session)
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .get_result::<LockedTeam>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            let items = diesel::sql_query(dialect.query(
                "SELECT t.ordinal,t.item_kind,i.state AS instruction_state,
                        CASE WHEN t.item_kind='ASSIGNMENT'
                             THEN s.goal || COALESCE(char_separator.content || s.handover,'')
                             ELSE i.text END AS instruction_text,
                        CASE WHEN i.author='OWNER' AND i.state='UNCERTAIN'
                               AND NOT EXISTS (SELECT 1 FROM work_session_instructions replacement
                                               WHERE replacement.replacement_for=i.id)
                             THEN i.id ELSE NULL END AS resend_instruction_id
                 FROM work_session_timeline t JOIN work_sessions s ON s.id=t.session_id
                 CROSS JOIN (SELECT ? AS content) AS char_separator
                 LEFT JOIN work_session_instructions i ON i.id=t.instruction_id
                 WHERE t.session_id=? AND t.ordinal<? ORDER BY t.ordinal DESC LIMIT ?",
            ))
            .bind::<Text, _>("\n\n")
            .bind::<IdentitySql, _>(session)
            .bind::<BigInt, _>(read.before.unwrap_or(i64::MAX))
            .bind::<BigInt, _>(read.limit + 1)
            .load::<Item>(connection)
            .await?;
            let mut result = Vec::new();
            let mut inline_bytes = INLINE_WIRE_BYTES;
            let mut next_before = None;
            for item in items {
                if i64::try_from(result.len()).map_err(|_| StoreError::Integrity)? == read.limit {
                    next_before = result.last().map(|row: &WorkTimelineItem| row.ordinal);
                    break;
                }
                // All selected rows stay on the page. A field that cannot fit entirely in
                // the unary response is carried separately before the client displays it.
                let mut fields = Vec::new();
                let instruction_text = match item.instruction_text {
                    Some(text) if text.len() > inline_bytes => {
                        fields.push(WorkTimelineField {
                            name: INSTRUCTION_FIELD.to_owned(),
                            body: Vec::new(),
                            total_bytes: i64::try_from(text.len())
                                .map_err(|_| StoreError::Integrity)?,
                        });
                        None
                    }
                    Some(text) => {
                        inline_bytes -= text.len();
                        Some(text)
                    }
                    None => None,
                };
                let native_fields = diesel::sql_query(dialect.query(
                    "SELECT field,
                            CASE WHEN length(content)<=? THEN content ELSE substr(content,1,0) END AS body,
                            CAST(length(content) AS BIGINT) AS total_bytes
                     FROM work_session_timeline_fields WHERE session_id=? AND ordinal=? ORDER BY field",
                ))
                .bind::<BigInt, _>(i64::try_from(inline_bytes).map_err(|_| StoreError::Integrity)?)
                .bind::<IdentitySql, _>(session)
                .bind::<BigInt, _>(item.ordinal)
                .load::<Field>(connection)
                .await?;
                for mut field in native_fields {
                    if field.body.len() > inline_bytes {
                        field.body.clear();
                    }
                    inline_bytes -= field.body.len();
                    fields.push(WorkTimelineField {
                        name: field.field,
                        body: field.body,
                        total_bytes: field.total_bytes,
                    });
                }
                result.push(WorkTimelineItem {
                    ordinal: item.ordinal,
                    kind: item.item_kind,
                    instruction_state: item.instruction_state,
                    instruction_text,
                    resend_instruction_id: item
                        .resend_instruction_id
                        .map(|id| id.to_dto(EntityKind::WorkSessionInstruction)),
                    fields,
                });
            }
            result.reverse();
            Ok(WorkTimelinePage {
                items: result,
                next_before,
            })
        })
    }
}

impl Store {
    pub async fn work_session_timeline_field<'a>(
        &self,
        actor: impl Into<OwnerAdmission<'a>>,
        read: &WorkTimelineRead<'_>,
        ordinal: i64,
        field: &str,
        offset: u32,
        now: i64,
    ) -> Result<WorkTimelineField, StoreError> {
        if ordinal <= 0 || field.len() > 32 || offset >= i32::MAX.unsigned_abs() {
            return Err(StoreError::InvalidInput);
        }
        let agent = EntityId::from_dto(EntityKind::Agent, read.task.agent_id)?;
        let task = EntityId::from_dto(EntityKind::AgentTask, read.task.task_id)?;
        let session = EntityId::from_dto(EntityKind::WorkSession, read.session)?;
        let authority = AgentTaskAuthority::Owner {
            actor: actor.into(),
            now,
        };
        operation!(self, |connection, dialect| {
            admit_agent_task!(self, connection, dialect, authority, agent);
            if field == INSTRUCTION_FIELD {
                #[derive(diesel::QueryableByName)]
                struct Instruction {
                    #[diesel(sql_type = Nullable<Text>)]
                    text: Option<String>,
                }
                let payload = diesel::sql_query(dialect.query(
                    "SELECT CASE WHEN t.item_kind='ASSIGNMENT'
                                 THEN s.goal || COALESCE(separator.content || s.handover,'')
                                 ELSE i.text END AS text
                     FROM work_session_timeline t JOIN work_sessions s ON s.id=t.session_id
                     JOIN work_session_assignments a ON a.id=s.assignment_id
                     CROSS JOIN (SELECT ? AS content) AS separator
                     LEFT JOIN work_session_instructions i ON i.id=t.instruction_id
                     WHERE t.session_id=? AND t.ordinal=? AND a.agent_id=? AND a.task_id=?",
                ))
                .bind::<Text, _>("\n\n")
                .bind::<IdentitySql, _>(session)
                .bind::<BigInt, _>(ordinal)
                .bind::<IdentitySql, _>(agent)
                .bind::<IdentitySql, _>(task)
                .get_result::<Instruction>(connection)
                .await
                .optional()?
                .and_then(|row| row.text)
                .ok_or(StoreError::NotFound)?;
                let bytes = payload.as_bytes();
                let start = usize::try_from(offset).map_err(|_| StoreError::InvalidInput)?;
                let tail = bytes.get(start..).ok_or(StoreError::InvalidInput)?;
                return Ok(WorkTimelineField {
                    name: field.to_owned(),
                    body: tail[..tail.len().min(FIELD_CHUNK_BYTES)].to_vec(),
                    total_bytes: i64::try_from(bytes.len()).map_err(|_| StoreError::Integrity)?,
                });
            }
            let row = diesel::sql_query(dialect.query(
                "SELECT f.field,substr(f.content,?,32768) AS body,
                        CAST(length(f.content) AS BIGINT) AS total_bytes
                 FROM work_session_timeline_fields f JOIN work_sessions s ON s.id=f.session_id
                 JOIN work_session_assignments a ON a.id=s.assignment_id
                 WHERE f.session_id=? AND f.ordinal=? AND f.field=? AND a.agent_id=? AND a.task_id=?",
            ))
            .bind::<diesel::sql_types::Integer, _>(i32::try_from(offset).map_err(|_| StoreError::InvalidInput)? + 1)
            .bind::<IdentitySql, _>(session)
            .bind::<BigInt, _>(ordinal)
            .bind::<Text, _>(field)
            .bind::<IdentitySql, _>(agent)
            .bind::<IdentitySql, _>(task)
            .get_result::<Field>(connection)
            .await
            .optional()?
            .ok_or(StoreError::NotFound)?;
            if i64::from(offset) > row.total_bytes {
                return Err(StoreError::InvalidInput);
            }
            Ok(WorkTimelineField {
                name: row.field,
                body: row.body,
                total_bytes: row.total_bytes,
            })
        })
    }
}
