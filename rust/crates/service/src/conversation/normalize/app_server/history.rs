//! Only project display fields. Unknown items retain their type without exposing their payload.
use super::*;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Details {
    command: Option<String>,
    cwd: Option<String>,
    aggregated_output: Option<String>,
    exit_code: Option<i64>,
    duration_ms: Option<i64>,
    started_at_ms: Option<i64>,
    query: Option<String>,
    path: Option<String>,
    summary: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Event {
    item: Details,
}

pub(super) fn fields(
    raw: &str,
    item: &Item<'_>,
    started: bool,
) -> Result<(Kind, Vec<Update>), NativeNormalizationError> {
    let data = serde_json::from_str::<Event>(raw)
        .map(|event| event.item)
        .unwrap_or_default();
    let status = if started {
        "in_progress"
    } else {
        match item.status {
            Some("failed" | "declined" | "interrupted" | "cancelled" | "canceled") => "failed",
            _ => "completed",
        }
    };
    let mut fields = vec![replace(Field::Status, &status)?];
    let kind = match item.kind {
        "commandExecution" => {
            fields.push(replace(Field::Kind, &"execute")?);
            fields.push(replace(Field::Title, &"Command")?);
            if let Some(command) = data.command {
                let mut input = serde_json::json!({"command":command});
                if let Some(cwd) = data.cwd {
                    input["cwd"] = cwd.into();
                }
                fields.push(replace(Field::ToolInput, &input)?);
            }
            if !started {
                fields.push(replace(
                    Field::ToolOutput,
                    &serde_json::json!({
                        "aggregatedOutput":data.aggregated_output,"exitCode":data.exit_code,
                        "durationMs":data.duration_ms,"startedAtMs":data.started_at_ms
                    }),
                )?);
            }
            Kind::Tool
        }
        "reasoning" => {
            // A provider summary is optional. Never use private reasoning content.
            if let Some(summary) = data.summary.filter(|s| !s.is_empty()) {
                fields.push(replace(
                    Field::Content,
                    &schema::ContentBlock::from(summary.join("\n")),
                )?);
            }
            Kind::Thought
        }
        "webSearch" | "imageView" => {
            let (kind, subject) = if item.kind == "webSearch" {
                ("search", data.query)
            } else {
                ("read", data.path)
            };
            fields.push(replace(Field::Kind, &kind)?);
            fields.push(replace(Field::Title, &item.kind)?);
            if let Some(subject) = subject {
                fields.push(replace(
                    Field::ToolInput,
                    &if kind == "search" {
                        serde_json::json!({"query":subject})
                    } else {
                        serde_json::json!({"path":subject})
                    },
                )?);
            }
            Kind::Tool
        }
        "dynamicToolCall" | "collabAgentToolCall" => {
            fields.push(replace(Field::Title, &item.tool.unwrap_or(item.kind))?);
            if let Some(args) = item.arguments {
                fields.push(replace(Field::ToolInput, &args)?);
            }
            if let Some(result) = item.result.or(item.error) {
                fields.push(replace(Field::ToolOutput, &result)?);
            }
            Kind::Tool
        }
        _ => {
            fields.push(replace(Field::Title, &item.kind)?);
            if item.kind == "plan"
                && let Some(text) = &item.text
            {
                fields.push(replace(
                    Field::Content,
                    &schema::ContentBlock::from(text.clone()),
                )?);
            }
            Kind::Notice
        }
    };
    Ok((kind, fields))
}
