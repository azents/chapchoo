//! A native handoff embeds live transcript fragments in an otherwise ordinary
//! user item. This is a capture exclusion, not an authorization classifier.
use serde_json::Value;

pub(super) fn is_native_delegation(item: &Value) -> bool {
    item["type"] == "userMessage"
        && item["clientId"].is_null()
        && item["content"].as_array().is_some_and(|parts| {
            parts.iter().any(|part| {
                part["type"] == "text"
                    && part["text"].as_str().is_some_and(|s| {
                        let text = s.trim();
                        text.starts_with("<realtime_delegation>")
                            && text.ends_with("</realtime_delegation>")
                    })
            })
        })
}

/// Use only native attribution to omit private user bodies and coordination tools.
pub(super) fn turn_without_private_items(
    frame: &Value,
    seen_private: &std::collections::BTreeSet<String>,
) -> Option<String> {
    let exclude = |item: &Value| {
        is_native_delegation(item)
            || is_private_work_tool(item)
            || (item["type"] == "userMessage"
                && (item["clientId"].as_str().is_some_and(|marker| {
                    marker.starts_with(chapchoo_domain::WORK_INBOX_INSERTION_PREFIX)
                        || marker.starts_with(chapchoo_domain::WORK_INSTRUCTION_INSERTION_PREFIX)
                }) || item["id"]
                    .as_str()
                    .is_some_and(|item| seen_private.contains(item))))
    };
    let items = frame["params"]["turn"]["items"].as_array()?;
    if !items.iter().any(exclude) {
        return None;
    }
    let mut turn = frame.clone();
    turn["params"]["turn"]["items"]
        .as_array_mut()?
        .retain(|item| !exclude(item));
    Some(turn.to_string())
}

pub(super) fn is_private_work_tool(item: &Value) -> bool {
    item["type"] == "mcpToolCall"
        && match (item["server"].as_str(), item["tool"].as_str()) {
            (Some("chapchoo"), Some(tool)) => chapchoo_domain::DELEGATED_WORK_TOOLS.contains(&tool),
            (Some("chapchoo_work"), Some("report")) => true,
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn containing_turn_preserves_visible_items_and_omits_private_work_bodies() {
        let frame = json!({
            "method": "turn/completed",
            "params": {"turn": {"items": [
                {"id":"notice","type":"userMessage","content":[{"type":"text","text":"private report"}]},
                {"id":"input","type":"userMessage","clientId":"work-input-fixture","content":[]},
                {"type":"mcpToolCall","server":"chapchoo","tool":"delegate_work","arguments":{"goal":"private handover"}},
                {"type":"mcpToolCall","server":"chapchoo_work","tool":"report","arguments":{"body":"private evidence"}},
                {"type":"agentMessage","text":"Visible fixture response."}
            ]}}
        });
        let seen = std::collections::BTreeSet::from(["notice".to_owned()]);
        let output = turn_without_private_items(&frame, &seen).unwrap_or_default();
        assert!(output.contains("Visible fixture response."));
        assert!(!output.contains("private"));
        assert!(!output.contains("work-input-fixture"));
    }
}
