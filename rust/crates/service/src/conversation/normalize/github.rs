//! Only exact structured Codex requests are candidates for GitHub presentation.
use super::*;
use crate::ExternalCallRejection;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    thread_id: String,
    turn_id: String,
    server_name: String,
    mode: String,
    #[serde(rename = "_meta")]
    metadata: Metadata,
}

#[derive(Deserialize)]
struct Metadata {
    codex_approval_kind: String,
    tool_name: String,
    tool_params: Box<serde_json::value::RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Comment {
    owner: String,
    repo: String,
    issue_number: u64,
    body: String,
}

pub(crate) enum CommentOccurrence {
    Approval,
    NotExecuted(ExternalCallRejection),
    ProviderError,
    VerificationFailed,
    Published { id: u64, url: String },
}

pub(crate) struct GitHubCommentCandidate {
    pub outcome: CommentOccurrence,
    pub turn: String,
    pub server: String,
    pub tool: String,
    pub owner: String,
    pub repository: String,
    pub number: u64,
    pub body: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GitHubCommentPreview {
    pub login: Option<String>,
    #[serde(flatten)]
    pub target: Option<GitHubCommentTarget>,
    pub body: String,
    pub result: Option<CommentResult>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GitHubCommentTarget {
    pub repository: String,
    pub number: u64,
    pub repository_id: String,
    pub issue_id: String,
    pub pull_request: bool,
    pub url: String,
    pub comment_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CommentResult {
    Posted,
    AuthenticationRequired,
    Cancelled,
    ProviderError,
    VerificationFailed,
}

impl From<ExternalCallRejection> for CommentResult {
    fn from(rejection: ExternalCallRejection) -> Self {
        match rejection {
            ExternalCallRejection::GitHubAuthentication => Self::AuthenticationRequired,
            ExternalCallRejection::Cancelled => Self::Cancelled,
        }
    }
}

impl CommentResult {
    fn failed(&self) -> bool {
        !matches!(self, Self::Posted)
    }
}

pub(super) fn candidate(
    envelope: &Envelope,
    native: &NativeConversationId,
    records: &[Record],
) -> Option<GitHubCommentCandidate> {
    if envelope.method == "item/completed" && envelope.id.is_none() {
        return completed_candidate(envelope.params.get(), native, records);
    }
    if envelope.method != "mcpServer/elicitation/request"
        || envelope.id.is_none()
        || !matches!(
            records,
            [record] if record.fields.len() == 1 && record.fields[0].field == Field::Request
        )
    {
        return None;
    }
    let request: Request = serde_json::from_str(envelope.params.get()).ok()?;
    if request.thread_id != native.as_str()
        || request.turn_id.is_empty()
        || request.mode != "form"
        || !chapchoo_domain::local_mcp::is_external_name(&request.server_name)
        || request.metadata.codex_approval_kind != "mcp_tool_call"
        || request.metadata.tool_name != "add_issue_comment"
    {
        return None;
    }
    comment_candidate(
        request.metadata.tool_params.get(),
        request.turn_id,
        request.server_name,
        request.metadata.tool_name,
        CommentOccurrence::Approval,
    )
}

fn completed_candidate(
    raw: &str,
    native: &NativeConversationId,
    records: &[Record],
) -> Option<GitHubCommentCandidate> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Frame {
        thread_id: String,
        turn_id: String,
        item: Item,
    }
    #[derive(Deserialize)]
    struct Item {
        #[serde(rename = "type")]
        kind: String,
        server: String,
        tool: String,
        status: String,
        arguments: Box<serde_json::value::RawValue>,
        result: Option<serde_json::Value>,
    }
    if !matches!(records, [record] if record.kind == Kind::Tool
        && record.fields.iter().any(|field| field.field == Field::ToolOutput))
    {
        return None;
    }
    let frame: Frame = serde_json::from_str(raw).ok()?;
    let item = frame.item;
    if frame.thread_id != native.as_str()
        || item.kind != "mcpToolCall"
        || item.tool != "add_issue_comment"
        || !chapchoo_domain::local_mcp::is_external_name(&item.server)
    {
        return None;
    }
    // Codex app-server retains an MCP error result as a failed item with a
    // result, but drops isError when projecting the result onto the wire.
    let outcome = match (item.status.as_str(), item.result.as_ref()) {
        ("failed", Some(result)) => failed_result(result),
        ("completed", Some(result)) => completed_result(result),
        ("failed" | "completed", None) => CommentOccurrence::VerificationFailed,
        _ => return None,
    };
    comment_candidate(
        item.arguments.get(),
        frame.turn_id,
        item.server,
        item.tool,
        outcome,
    )
}

fn failed_result(result: &serde_json::Value) -> CommentOccurrence {
    result
        .get("structuredContent")
        .and_then(|value| value.get(crate::EXTERNAL_CALL_REJECTION_FIELD))
        .and_then(|value| ExternalCallRejection::deserialize(value).ok())
        .map_or(
            CommentOccurrence::ProviderError,
            CommentOccurrence::NotExecuted,
        )
}

fn completed_result(result: &serde_json::Value) -> CommentOccurrence {
    let published = || {
        let payload = result
            .get("structuredContent")
            .filter(|value| value.is_object())
            .cloned()
            .or_else(|| {
                let [part] = result.get("content")?.as_array()?.as_slice() else {
                    return None;
                };
                if part.get("type")?.as_str()? != "text" {
                    return None;
                }
                serde_json::from_str(part.get("text")?.as_str()?).ok()
            })?;
        let id = payload.get("id")?.as_str()?.parse::<u64>().ok()?;
        let url = payload
            .get("html_url")
            .or_else(|| payload.get("url"))?
            .as_str()?
            .to_owned();
        (id > 0).then_some(CommentOccurrence::Published { id, url })
    };
    published().unwrap_or(CommentOccurrence::VerificationFailed)
}

fn comment_candidate(
    raw: &str,
    turn: String,
    server: String,
    tool: String,
    outcome: CommentOccurrence,
) -> Option<GitHubCommentCandidate> {
    let comment: Comment = if raw.starts_with('"') {
        serde_json::from_str(&serde_json::from_str::<String>(raw).ok()?).ok()?
    } else {
        serde_json::from_str(raw).ok()?
    };
    if !valid_component(&comment.owner, 39, false)
        || !valid_component(&comment.repo, 100, true)
        || comment.issue_number == 0
        || comment.issue_number > i32::MAX as u64
        || comment.body.trim().is_empty()
        || comment.body.len() > 8192
        || comment
            .body
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        return None;
    }
    Some(GitHubCommentCandidate {
        outcome,
        turn,
        server,
        tool,
        owner: comment.owner,
        repository: comment.repo,
        number: comment.issue_number,
        body: comment.body,
    })
}

fn valid_component(value: &str, max: usize, repo: bool) -> bool {
    !value.is_empty()
        && value.len() <= max
        && !matches!(value, "." | "..")
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || byte == b'-' || repo && matches!(byte, b'.' | b'_')
        })
}

pub(crate) fn attach(
    normalized: &mut NormalizedCapture,
    preview: &GitHubCommentPreview,
) -> Result<(), NativeNormalizationError> {
    let [record] = normalized.records.as_mut_slice() else {
        return Err(NativeNormalizationError::InvalidEvent);
    };
    let (field_kind, key) = if record.kind == Kind::Request {
        (Field::Request, "githubComment")
    } else {
        (Field::ToolOutput, "githubCommentResult")
    };
    let field = record
        .fields
        .iter_mut()
        .find(|field| field.field == field_kind)
        .ok_or(NativeNormalizationError::InvalidEvent)?;
    let Change::Replace(bytes) = &field.change else {
        return Err(NativeNormalizationError::InvalidEvent);
    };
    let mut question: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(bytes).map_err(|_| NativeNormalizationError::InvalidEvent)?;
    question.insert(
        key.into(),
        serde_json::to_value(preview).map_err(|_| NativeNormalizationError::InvalidEvent)?,
    );
    field.change = Change::Replace(encoded(&question)?);
    if let Some(result) = &preview.result {
        for field in &mut record.fields {
            match field.field {
                Field::Description => field.change = Change::Replace(encoded(&"GitHub comment")?),
                Field::Status if result.failed() => {
                    field.change = Change::Replace(encoded(&schema::ToolCallStatus::Failed)?);
                }
                _ => {}
            }
        }
    }
    normalized.pair.normalized = serde_json::to_vec(&normalized.records)
        .map_err(|_| NativeNormalizationError::InvalidEvent)?;
    Ok(())
}

pub(crate) fn compatible_schema(
    candidate: &GitHubCommentCandidate,
    tool: &rmcp::model::Tool,
) -> bool {
    let arguments = serde_json::json!({
        "owner": candidate.owner,
        "repo": candidate.repository,
        "issue_number": candidate.number,
        "body": candidate.body,
    });
    let schema = serde_json::Value::Object(tool.input_schema.as_ref().clone());
    let Some(required) = schema.get("required").and_then(serde_json::Value::as_array) else {
        return false;
    };
    if !["owner", "repo", "issue_number"]
        .iter()
        .all(|key| required.iter().any(|item| item.as_str() == Some(*key)))
    {
        return false;
    }
    schema
        .get("properties")
        .and_then(|properties| properties.get("body"))
        .and_then(|body| body.get("type"))
        .is_some_and(|kind| kind == "string")
        && serde_json::to_vec(&schema).is_ok_and(|bytes| bytes.len() <= 16 * 1024)
        && jsonschema::validator_for(&schema).is_ok_and(|validator| validator.is_valid(&arguments))
}
