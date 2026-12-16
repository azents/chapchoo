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

/// Preserve the ordinary turn and other items; never capture the same body
/// through a containing turn after excluding its standalone item notification.
pub(super) fn turn_without_delegation(frame: &Value) -> Option<String> {
    let items = frame["params"]["turn"]["items"].as_array()?;
    if !items.iter().any(is_native_delegation) {
        return None;
    }
    let mut turn = frame.clone();
    turn["params"]["turn"]["items"]
        .as_array_mut()?
        .retain(|i| !is_native_delegation(i));
    Some(turn.to_string())
}
