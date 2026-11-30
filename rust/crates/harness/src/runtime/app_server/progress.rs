//! Provider-specific proof for display groups. Tool contents never leave here.
use chapchoo_domain::{NativeChatActivity as Activity, SendAction};
use serde_json::Value;
use std::collections::BTreeMap;

pub(in crate::runtime) struct ToolSources(BTreeMap<String, Option<String>>);

impl ToolSources {
    pub(super) fn new(declarations: &[&crate::NativeMcpDeclaration]) -> Self {
        Self(
            declarations
                .iter()
                .map(|d| (d.name().to_owned(), d.integration_id().map(str::to_owned)))
                .collect(),
        )
    }

    pub(in crate::runtime) fn classify(&self, item: &Value) -> Option<Activity> {
        if item["status"].as_str() != Some("inProgress") {
            return None;
        }
        match item["type"].as_str()? {
            "commandExecution" => Some(Activity::Computer),
            "mcpToolCall" => match self.0.get(item["server"].as_str()?)? {
                Some(id) => Some(Activity::External(Some(id.clone()))),
                None if item["tool"].as_str() == Some("send") => {
                    let arguments = serde_json::to_vec(&item["arguments"]).ok()?;
                    SendAction::from_json(&arguments)?
                        .message()
                        .map(|_| Activity::Writing)
                }
                None => None,
            },
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn discriminates_applied_provenance_and_message_bearing_send() {
        let sources = ToolSources(BTreeMap::from([
            ("chapchoo".into(), None),
            ("cx1".into(), Some("id".into())),
        ]));
        let item = |server, arguments| {
            json!({
                "type":"mcpToolCall","status":"inProgress","server":server,
                "tool":"send","arguments":arguments
            })
        };
        assert_eq!(
            sources.classify(&item(
                "chapchoo",
                json!({"action":"request_input","message":"Question?"})
            )),
            Some(Activity::Writing)
        );
        assert_eq!(
            sources.classify(&item("chapchoo", json!({"action":"continue","tasks":[]}))),
            None
        );
        assert_eq!(
            sources.classify(&item(
                "chapchoo",
                json!({"action":"ignore","message":"invalid"})
            )),
            None
        );
        assert_eq!(
            sources.classify(&item("cx1", json!(null))),
            Some(Activity::External(Some("id".into())))
        );
        assert_eq!(sources.classify(&item("cx9", json!(null))), None);
        assert_eq!(
            sources.classify(
                &json!({"type":"commandExecution","status":"inProgress","command":"search"})
            ),
            Some(Activity::Computer)
        );
        for kind in [
            "fileChange",
            "webSearch",
            "reasoning",
            "dynamicToolCall",
            "agentMessage",
        ] {
            assert_eq!(
                sources.classify(&json!({"type":kind,"status":"inProgress"})),
                None
            );
        }
    }
}
