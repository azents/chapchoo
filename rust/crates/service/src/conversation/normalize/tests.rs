use super::*;
use serde_json::json;
type TestError = Box<dyn std::error::Error + Send + Sync>;
fn normalized(raw: &[u8]) -> Result<NormalizedCapture, NativeNormalizationError> {
    normalize_captured_event(
        &SnapshotId::parse("snapshot".into())
            .map_err(|_| NativeNormalizationError::InvalidEvent)?,
        &SourcePosition::new(
            1,
            chapchoo_domain::EventOccurrenceId::parse("occurrence".into())
                .map_err(|_| NativeNormalizationError::InvalidEvent)?,
        )
        .map_err(|_| NativeNormalizationError::InvalidEvent)?,
        &NativeConversationId::parse("native".into())
            .map_err(|_| NativeNormalizationError::InvalidEvent)?,
        raw,
    )
}
fn event(update: serde_json::Value) -> Result<NormalizedCapture, TestError> {
    Ok(normalized(&serde_json::to_vec(
        &json!({"method":"session/update","params":{"sessionId":"native","update":update}}),
    )?)?)
}
fn bytes(change: &Change) -> &[u8] {
    match change {
        Change::Append(b) | Change::Replace(b) => b,
    }
}
#[test]
fn app_server_final_message_replaces_deltas_under_the_same_record_key() -> Result<(), TestError> {
    let delta = serde_json::to_vec(&json!({
        "method": "item/agentMessage/delta",
        "params": {"threadId": "native", "turnId": "turn", "itemId": "item", "delta": "Partial"},
    }))?;
    let message = serde_json::to_vec(&json!({
        "method": "item/completed",
        "params": {"threadId": "native", "turnId": "turn",
            "item": {"type": "agentMessage", "id": "item", "text": "Final"}},
    }))?;
    let delta_capture = normalized(&delta)?;
    let final_capture = normalized(&message)?;
    assert_eq!(delta_capture.pair.raw, delta);
    assert_eq!(final_capture.pair.raw, message);
    let partial = &delta_capture.records[0];
    let final_record = &final_capture.records[0];
    assert_eq!(partial.kind, Kind::Assistant);
    assert_eq!(partial.native_id, final_record.native_id);
    assert!(matches!(partial.fields[0].change, Change::Append(_)));
    assert!(matches!(final_record.fields[0].change, Change::Replace(_)));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(bytes(&final_record.fields[0].change))?,
        json!({"type": "text", "text": "Final"}),
    );
    let foreign = serde_json::to_vec(&json!({
        "method": "item/agentMessage/delta",
        "params": {"threadId": "other", "turnId": "turn", "itemId": "item", "delta": "Partial"},
    }))?;
    assert!(matches!(
        normalized(&foreign),
        Err(NativeNormalizationError::WrongSession)
    ));
    Ok(())
}
#[test]
fn utterances_use_typed_entity_and_role_without_merging_by_text() -> Result<(), TestError> {
    for (native, kind) in [
        ("user_message_chunk", Kind::User),
        ("agent_message_chunk", Kind::Assistant),
        ("agent_thought_chunk", Kind::Thought),
    ] {
        let result = event(
            json!({"sessionUpdate":native,"messageId":"same-id","content":{"type":"text","text":"identical"}}),
        )?;
        assert_eq!(result.records.len(), 1);
        let record = &result.records[0];
        assert_eq!(record.kind, kind);
        assert_eq!(record.native_id, "same-id");
        assert!(matches!(record.fields[0].change, Change::Append(_)));
        let content: schema::ContentBlock =
            serde_json::from_slice(bytes(&record.fields[0].change))?;
        assert_eq!(content, schema::ContentBlock::from("identical"));
    }
    let first = event(
        json!({"sessionUpdate":"agent_message_chunk","messageId":"z-first","content":{"type":"text","text":"same"}}),
    )?;
    let next = event(
        json!({"sessionUpdate":"agent_message_chunk","messageId":"a-second","content":{"type":"text","text":"same"}}),
    )?;
    assert_ne!(first.records[0].native_id, next.records[0].native_id);
    Ok(())
}
#[test]
fn full_content_replace_clear_and_omission_remain_different() -> Result<(), TestError> {
    let omitted = event(
        json!({"sessionUpdate":"agent_message","messageId":"id","_meta":{"origin":"replay"}}),
    )?;
    assert!(omitted.records[0].fields.is_empty());
    for content in [json!(null), json!([])] {
        let cleared =
            event(json!({"sessionUpdate":"agent_message","messageId":"id","content":content}))?;
        assert!(matches!(&cleared.records[0].fields[0].change,Change::Replace(b) if b.is_empty()));
    }
    let full = event(
        json!({"sessionUpdate":"agent_message","messageId":"id","content":[{"type":"text","text":"full"},{"type":"image","data":"aGk=","mimeType":"image/png"}]}),
    )?;
    let field = &full.records[0].fields[0];
    assert!(matches!(field.change, Change::Replace(_)));
    let blocks = bytes(&field.change)
        .split(|b| *b == b'\n')
        .filter(|b| !b.is_empty())
        .map(serde_json::from_slice::<schema::ContentBlock>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(blocks.len(), 2);
    assert!(
        matches!(&blocks[1],schema::ContentBlock::Image(image) if image.data=="aGk=" && image.mime_type.as_ref()=="image/png")
    );
    Ok(())
}
#[test]
fn tool_fields_are_independent_patches_not_assistant_prose() -> Result<(), TestError> {
    let result = event(
        json!({"sessionUpdate":"tool_call_update","toolCallId":"tool","title":"Read file","status":"in_progress","content":[{"type":"content","content":{"type":"text","text":"output"}}]}),
    )?;
    assert_eq!(result.records[0].kind, Kind::Tool);
    let fields = &result.records[0].fields;
    assert_eq!(fields.len(), 3);
    assert!(fields.iter().any(|f| f.field == Field::Title));
    assert!(fields.iter().any(|f| f.field == Field::Status));
    let later = event(
        json!({"sessionUpdate":"tool_call_update","toolCallId":"tool","status":"completed"}),
    )?;
    assert_eq!(later.records[0].fields.len(), 1);
    assert_eq!(later.records[0].fields[0].field, Field::Status);
    Ok(())
}
#[test]
fn tool_raw_input_and_output_are_independent_replacements_and_explicit_clears()
-> Result<(), TestError> {
    let first = event(json!({
        "sessionUpdate":"tool_call_update","toolCallId":"tool",
        "rawInput":{"path":"notes.txt","limit":9223372036854775807_i64},
        "rawOutput":{"lines":["first","second"]}
    }))?;
    let fields = &first.records[0].fields;
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].field, Field::ToolInput);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(bytes(&fields[0].change))?,
        json!({"path":"notes.txt","limit":9223372036854775807_i64})
    );
    assert_eq!(fields[1].field, Field::ToolOutput);
    let clear = event(json!({
        "sessionUpdate":"tool_call_update","toolCallId":"tool","rawInput":null
    }))?;
    assert_eq!(clear.records[0].fields.len(), 1);
    assert_eq!(clear.records[0].fields[0].field, Field::ToolInput);
    assert!(
        matches!(&clear.records[0].fields[0].change, Change::Replace(value) if value.is_empty())
    );
    let status = event(json!({
        "sessionUpdate":"tool_call_update","toolCallId":"tool","status":"completed"
    }))?;
    assert_eq!(status.records[0].fields.len(), 1);
    assert_eq!(status.records[0].fields[0].field, Field::Status);
    Ok(())
}
#[test]
fn original_unknown_event_is_retained_without_fabricated_user_records() -> Result<(), TestError> {
    let raw=br#" {"method":"session/update","params":{"sessionId":"native","update":{"sessionUpdate":"_future","unknown":[1,false]}}} "#;
    let result = normalized(raw)?;
    assert_eq!(result.pair.raw, raw);
    assert!(result.records.is_empty());
    assert_eq!(result.pair.normalized, b"[]");
    assert!(!format!("{result:?}").contains("unknown"));
    Ok(())
}

#[test]
fn app_server_mcp_completion_preserves_input_and_result_in_the_tool_record() -> Result<(), TestError>
{
    let raw = serde_json::to_vec(&json!({"method":"item/completed","params":{
        "threadId":"native","turnId":"turn","item":{
            "id":"tool","type":"mcpToolCall","server":"chapchoo","tool":"send","status":"completed",
            "arguments":{"action":"continue","count":9223372036854775807_i64},
            "result":{"content":[{"type":"text","text":"Message accepted."}]}
        }
    }}))?;
    let projected = normalized(&raw)?;
    assert_eq!(projected.pair.raw, raw);
    let record = &projected.records[0];
    assert_eq!(record.kind, Kind::Tool);
    assert_eq!(record.native_id, "app-server:turn:tool");
    let get = |name| -> Result<serde_json::Value, TestError> {
        let field = record
            .fields
            .iter()
            .find(|field| field.field == name)
            .ok_or("Missing field")?;
        Ok(serde_json::from_slice(bytes(&field.change))?)
    };
    assert_eq!(get(Field::Status)?, "completed");
    let input = get(Field::ToolInput)?;
    assert_eq!(input["server"], "chapchoo");
    assert_eq!(input["tool"], "send");
    assert_eq!(input["arguments"]["count"], 9223372036854775807_i64);
    assert_eq!(
        get(Field::ToolOutput)?["result"]["content"][0]["text"],
        "Message accepted."
    );
    Ok(())
}
#[test]
fn cross_session_and_credential_traffic_do_not_become_normalized_history() -> Result<(), TestError>
{
    assert!(matches!(normalized(br#"{"method":"session/update","params":{"sessionId":"other","update":{"sessionUpdate":"state_update","state":"idle"}}}"#),Err(NativeNormalizationError::WrongSession)));
    for raw in [
        br#"{"method":"auth/login","params":{"token":"secret-marker"}}"#.as_slice(),
        br#"{"id":3,"result":{"accessToken":"secret-marker"}}"#.as_slice(),
    ] {
        assert!(matches!(
            normalized(raw),
            Err(NativeNormalizationError::InvalidEvent)
        ));
    }
    Ok(())
}
#[test]
fn app_server_file_change_activity_preserves_the_paths_and_changes_before_approval()
-> Result<(), TestError> {
    let changes = json!([{
        "path":"/fixture/note","kind":{"type":"add"},"diff":"fixture"
    }]);
    let raw = serde_json::to_vec(&json!({"method":"item/started","params":{
        "threadId":"native","turnId":"turn","item":{
            "type":"fileChange","id":"patch","status":"inProgress","changes":changes
        }
    }}))?;
    let result = normalized(&raw)?;
    assert_eq!(result.pair.raw, raw);
    let record = &result.records[0];
    assert_eq!(record.kind, Kind::Tool);
    assert_eq!(record.native_id, "app-server:turn:patch");
    let input = record
        .fields
        .iter()
        .find(|field| field.field == Field::ToolInput)
        .ok_or("missing changes")?;
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(bytes(&input.change))?,
        changes
    );
    Ok(())
}

#[test]
fn app_server_native_questions_project_choice_and_optional_note_in_the_same_occurrence()
-> Result<(), TestError> {
    let body = json!({"id":"q1","method":"item/tool/requestUserInput","params":{
        "threadId":"native","turnId":"turn","itemId":"question","isBlocking":true,
        "questions":[{"id":"format","header":"Fixture","question":"Which format?",
            "isOther":true,"options":[{"label":"Text","description":"Plain text"}]}]
    }});
    let raw = serde_json::to_vec(&body)?;
    let result = normalized(&raw)?;
    assert_eq!(result.pair.raw, raw);
    assert_eq!(result.records[0].native_id, "occurrence");
    let projected: serde_json::Value =
        serde_json::from_slice(bytes(&result.records[0].fields[0].change))?;
    assert_eq!(projected["requestedSchema"]["required"], json!(["format"]));
    let fields = &projected["requestedSchema"]["properties"];
    assert_eq!(fields["format"]["oneOf"][0]["const"], "Text");
    assert_eq!(fields["format"]["oneOf"][1]["const"], "None of the above");
    assert_eq!(fields["chapchoo-note-0"]["type"], "string");
    let mut secret = body;
    secret["params"]["questions"][0]["isSecret"] = json!(true);
    assert!(matches!(
        normalized(&serde_json::to_vec(&secret)?),
        Err(NativeNormalizationError::UnsupportedRequest)
    ));
    Ok(())
}

#[test]
fn app_server_sandbox_grant_shows_the_actual_profile_and_scope_options() -> Result<(), TestError> {
    let body = json!({"id":46,"method":"item/permissions/requestApproval","params":{
        "threadId":"native","turnId":"turn","itemId":"permission","startedAtMs":14,"cwd":"/fixture/**literal**",
        "permissions":{"network":{"enabled":false},"fileSystem":{"read":["/fixture/in"]}},
        "reason":"Read the fixture input.\n```\n**literal reason**"
    }});
    let raw = serde_json::to_vec(&body)?;
    let result = normalized(&raw)?;
    assert_eq!(result.pair.raw, raw);
    assert_eq!(result.records[0].native_id, "occurrence");
    let request: schema::RequestPermissionRequest =
        serde_json::from_slice(bytes(&result.records[0].fields[0].change))?;
    assert_eq!(request.title, "Grant sandbox permissions?");
    let details = request.description.ok_or("permission details missing")?;
    assert!(details.contains("```\n/fixture/**literal**\n```"));
    assert!(details.contains("````\nRead the fixture input.\n```\n**literal reason**\n````"));
    assert!(details.contains("/fixture/in"));
    assert!(details.contains(r#""enabled": false"#));
    assert_eq!(
        request
            .options
            .iter()
            .map(|option| option.option_id.0.as_ref())
            .collect::<Vec<_>>(),
        [
            "grant-turn",
            "grant-turn-strict",
            "grant-session",
            "deny-permissions"
        ]
    );
    Ok(())
}

#[test]
fn app_server_item_approvals_keep_the_original_frame_and_preserve_native_decisions()
-> Result<(), TestError> {
    for (method, params, title, description, ids) in [
        (
            "item/commandExecution/requestApproval",
            json!({"threadId":"native","turnId":"turn","itemId":"exec","startedAtMs":1,
                "cwd":"/fixture","command":"printf fixture",
                "availableDecisions":["acceptForSession","cancel"]}),
            "Allow command execution?",
            "Directory: /fixture\nCommand: printf fixture",
            &["approve-for-session", "cancel"][..],
        ),
        (
            "item/fileChange/requestApproval",
            json!({"threadId":"native","turnId":"turn","itemId":"patch","startedAtMs":2,
                "reason":"Write fixture data"}),
            "Allow file changes?",
            "Review the affected files in the file-change activity.\nWrite fixture data",
            &["approve-once", "approve-for-session", "cancel"][..],
        ),
    ] {
        let raw = serde_json::to_vec(&json!({"id":"712","method":method,"params":params}))?;
        let result = normalized(&raw)?;
        assert_eq!(result.pair.raw, raw);
        assert_eq!(result.records[0].kind, Kind::Request);
        assert_eq!(result.records[0].native_id, "occurrence");
        let projected: schema::RequestPermissionRequest =
            serde_json::from_slice(bytes(&result.records[0].fields[0].change))?;
        assert_eq!(projected.title, title);
        assert_eq!(projected.description.as_deref(), Some(description));
        assert_eq!(
            projected
                .options
                .iter()
                .map(|option| option.option_id.0.as_ref())
                .collect::<Vec<_>>(),
            ids
        );
    }
    Ok(())
}

#[test]
fn app_server_approval_projects_only_occurrence_scoped_one_time_choices() -> Result<(), TestError> {
    let original = json!({"id":"712","method":"mcpServer/elicitation/request","params":{
        "threadId":"native","turnId":"turn","serverName":"chapchoo","mode":"form","message":"Look up the fixture value.",
        "requestedSchema":{"type":"object","properties":{}},
        "_meta":{"codex_approval_kind":"mcp_tool_call","tool_name":"lookup","persist":"always"}
    }});
    let raw = serde_json::to_vec(&original)?;
    let result = normalized(&raw)?;
    assert_eq!(result.pair.raw, raw);
    let record = &result.records[0];
    assert_eq!(record.kind, Kind::Request);
    assert_eq!(record.native_id, "occurrence");
    let projected: schema::RequestPermissionRequest =
        serde_json::from_slice(bytes(&record.fields[0].change))?;
    assert_eq!(projected.session_id.to_string(), "native");
    assert_eq!(projected.title, "Allow lookup?");
    assert_eq!(
        projected.description.as_deref(),
        Some("Look up the fixture value.")
    );
    assert_eq!(
        projected
            .options
            .iter()
            .map(|choice| choice.option_id.0.as_ref())
            .collect::<Vec<_>>(),
        ["approve-once", "decline"]
    );
    assert!(projected.meta.is_none());

    for (server, projected) in [
        ("cx7", true),
        ("cx10", true),
        ("cx0", false),
        ("cx07", false),
        ("cx10000000000", false),
        ("chapchoo_ext_fixture-id_12", false),
        ("external-unmanaged", false),
    ] {
        let mut external = original.clone();
        external["params"]["serverName"] = json!(server);
        let result = normalized(&serde_json::to_vec(&external)?)?;
        let field = result.records[0]
            .fields
            .iter()
            .find(|field| field.field == Field::Request);
        assert_eq!(field.is_some(), projected, "{server}");
        if let Some(field) = field {
            let request: schema::RequestPermissionRequest =
                serde_json::from_slice(bytes(&field.change))?;
            assert_eq!(request.title, "Allow lookup?");
            assert_eq!(request.options.len(), 2);
            assert!(request.meta.is_none());
        }
    }

    let mut ordinary = original.clone();
    ordinary["params"]["_meta"] = serde_json::Value::Null;
    let result = normalized(&serde_json::to_vec(&ordinary)?)?;
    assert!(
        result.records[0]
            .fields
            .iter()
            .all(|field| field.field != Field::Request)
    );
    let mut foreign = original.clone();
    foreign["params"]["threadId"] = json!("other");
    assert!(matches!(
        normalized(&serde_json::to_vec(&foreign)?),
        Err(NativeNormalizationError::WrongSession)
    ));
    Ok(())
}

#[test]
fn app_server_form_projects_typed_fields_without_extension_metadata() -> Result<(), TestError> {
    let raw = serde_json::to_vec(
        &json!({"id":17,"method":"mcpServer/elicitation/request","params":{
            "threadId":"native","turnId":"turn","serverName":"chapchoo","mode":"form","message":"Enable fixture?",
            "requestedSchema":{"type":"object","properties":{"enabled":{"type":"boolean"}},"required":["enabled"]},
            "_meta":{"fixture":"not part of the question"}
        }}),
    )?;
    let result = normalized(&raw)?;
    assert_eq!(result.pair.raw, raw);
    let request: schema::CreateElicitationRequest =
        serde_json::from_slice(bytes(&result.records[0].fields[0].change))?;
    assert_eq!(request.message, "Enable fixture?");
    assert!(request.meta.is_none());
    let schema::ElicitationMode::Form(form) = request.mode else {
        return Err("Expected a form".into());
    };
    assert!(
        matches!(form.scope, schema::ElicitationScope::Session(scope) if scope.session_id.to_string() == "native")
    );
    assert!(matches!(
        form.requested_schema.properties.get("enabled"),
        Some(schema::ElicitationPropertySchema::Boolean(_))
    ));
    Ok(())
}

#[test]
fn app_server_turn_capture_preserves_raw_identity_and_projects_foreground() -> Result<(), TestError>
{
    for (method, status, expected) in [
        (
            "turn/started",
            "inProgress",
            json!({"state":"running","workId":"turn"}),
        ),
        ("turn/completed", "completed", json!({"state":"idle"})),
        ("turn/completed", "failed", json!({"state":"idle"})),
        ("turn/completed", "interrupted", json!({"state":"idle"})),
    ] {
        let raw = serde_json::to_vec(&json!({
            "method":method,"params":{"threadId":"native","turn":{"id":"turn","status":status}}
        }))?;
        let captured = normalized(&raw)?;
        assert_eq!(captured.pair.raw, raw);
        let record = &captured.records[0];
        assert_eq!(record.kind, Kind::State);
        assert_eq!(record.native_id, "native");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(bytes(&record.fields[0].change))?,
            expected,
        );
    }
    let synthetic_reply = br#"{"id":1,"method":"turn/completed","params":{"threadId":"native","turn":{"id":"turn","status":"completed"}}}"#;
    assert!(matches!(
        normalized(synthetic_reply),
        Err(NativeNormalizationError::InvalidEvent)
    ));
    Ok(())
}

#[test]
fn original_permissions_use_occurrence_identity_not_reusable_rpc_id() -> Result<(), TestError> {
    let request = json!({"id":1,"method":"session/request_permission","params":{"sessionId":"native","title":"Choose","options":[{"optionId":"allow","name":"Allow once","kind":"allow_once"},{"optionId":"reject","name":"Reject once","kind":"reject_once"}]}});
    let result = normalized(&serde_json::to_vec(&request)?)?;
    assert_eq!(result.records[0].kind, Kind::Request);
    assert_eq!(result.records[0].native_id, "occurrence");
    let saved: schema::RequestPermissionRequest =
        serde_json::from_slice(bytes(&result.records[0].fields[0].change))?;
    assert_eq!(saved.options.len(), 2);
    assert_eq!(saved.options[1].option_id.to_string(), "reject");
    Ok(())
}
#[test]
fn flat_forms_preserve_false_empty_and_optional_omission_contracts() -> Result<(), TestError> {
    let request = json!({"method":"elicitation/create","params":{"sessionId":"native","mode":"form","message":"Provide values","requestedSchema":{"type":"object","properties":{"enabled":{"type":"boolean","default":false},"text":{"type":"string","default":""},"optional":{"type":"number"}},"required":["enabled","text"]}}});
    let result = normalized(&serde_json::to_vec(&request)?)?;
    assert_eq!(result.records[0].native_id, "occurrence");
    let saved: schema::CreateElicitationRequest =
        serde_json::from_slice(bytes(&result.records[0].fields[0].change))?;
    let schema::ElicitationMode::Form(form) = saved.mode else {
        return Err("Expected form".into());
    };
    assert!(
        matches!(form.requested_schema.properties.get("enabled"),Some(schema::ElicitationPropertySchema::Boolean(field)) if field.default==Some(false))
    );
    assert!(
        matches!(form.requested_schema.properties.get("text"),Some(schema::ElicitationPropertySchema::String(field)) if field.default.as_deref()==Some(""))
    );
    assert_eq!(
        form.requested_schema
            .required
            .as_ref()
            .ok_or("Required")?
            .len(),
        2
    );
    Ok(())
}
#[test]
fn unsupported_required_field_and_url_modes_are_errors_not_user_refusal() -> Result<(), TestError> {
    for params in [
        json!({"sessionId":"native","mode":"form","message":"Unsupported","requestedSchema":{"type":"object","properties":{"nested":{"type":"object"}},"required":["nested"]}}),
        json!({"sessionId":"native","mode":"url","message":"URL","url":"https://example.invalid","elicitationId":"id"}),
    ] {
        let result = normalized(&serde_json::to_vec(
            &json!({"method":"elicitation/create","params":params}),
        )?)?;
        assert_eq!(result.records.len(), 1);
        assert_eq!(result.records[0].kind, Kind::Request);
        assert!(result.records[0].fields.iter().any(|f| {
            f.field == Field::Status
                && serde_json::from_slice::<String>(bytes(&f.change))
                    .is_ok_and(|s| s == "unsupported")
        }));
        assert!(
            !result.records[0]
                .fields
                .iter()
                .any(|f| f.field == Field::Request)
        );
    }
    assert!(normalized(&serde_json::to_vec(&json!({"method":"elicitation/create","params":{"requestId":1,"mode":"form","message":"Credential scope","requestedSchema":{"type":"object","properties":{}}}}))?).is_err());
    Ok(())
}

#[test]
fn github_comment_candidate_keeps_the_full_body_and_requires_exact_arguments()
-> Result<(), TestError> {
    let mut frame = json!({"id":"712","method":"mcpServer/elicitation/request","params":{
        "threadId":"native","turnId":"turn","serverName":"cx1","mode":"form",
        "requestedSchema":{"type":"object","properties":{}},
        "_meta":{
            "codex_approval_kind":"mcp_tool_call","tool_name":"add_issue_comment",
            "tool_params":{"owner":"owner","repo":"repo","issue_number":42,"body":"First\nsecond"}
        }
    }});
    let bytes = serde_json::to_vec(&frame)?;
    let result = normalized(&bytes)?;
    let candidate = result
        .github_comment
        .ok_or("Expected exact GitHub comment candidate")?;
    assert_eq!(candidate.body, "First\nsecond");
    assert_eq!(candidate.number, 42);
    assert_eq!(candidate.turn, "turn");
    assert!(!std::str::from_utf8(&result.pair.normalized)?.contains("githubComment"));
    frame["params"]["_meta"]["tool_params"]["reaction"] = json!("+1");
    assert!(
        normalized(&serde_json::to_vec(&frame)?)?
            .github_comment
            .is_none()
    );
    frame["params"]["_meta"]["tool_params"] = json!(
        r#"{"owner":"owner","repo":"repo","issue_number":42,"body":"First","body":"second"}"#
    );
    assert!(
        normalized(&serde_json::to_vec(&frame)?)?
            .github_comment
            .is_none()
    );
    Ok(())
}

#[test]
fn github_completed_call_without_a_receipt_remains_a_verification_failure() -> Result<(), TestError>
{
    use github::CommentOccurrence;

    let capture = json!({"method":"item/completed","params":{
        "threadId":"native","turnId":"turn","item":{
            "type":"mcpToolCall","id":"comment","server":"cx1","tool":"add_issue_comment",
            "status":"completed","arguments":{"owner":"owner","repo":"repo","issue_number":42,"body":"Comment"},
            "result":{"structuredContent":null,"_meta":null,"content":[{"type":"text","text":"Result omitted"}]}
        }
    }});
    let raw = serde_json::to_vec(&capture)?;
    let mut result = normalized(&raw)?;
    let candidate = result
        .github_comment
        .take()
        .ok_or("Expected retained verification failure")?;
    assert!(matches!(
        candidate.outcome,
        CommentOccurrence::VerificationFailed
    ));
    assert_eq!(candidate.body, "Comment");
    github::attach(
        &mut result,
        &github::GitHubCommentPreview {
            login: None,
            target: None,
            body: candidate.body,
            result: Some(github::CommentResult::VerificationFailed),
        },
    )?;
    let read_field = |kind| {
        let field = result.records[0]
            .fields
            .iter()
            .find(|field| field.field == kind)
            .ok_or("Missing GitHub comment field")?;
        Ok::<serde_json::Value, TestError>(serde_json::from_slice(bytes(&field.change))?)
    };
    assert_eq!(read_field(Field::Description)?, json!("GitHub comment"));
    assert_eq!(
        read_field(Field::ToolOutput)?["githubCommentResult"]["result"],
        json!("verificationFailed")
    );

    let mut capture = capture;
    capture["params"]["item"]["status"] = json!("failed");
    capture["params"]["item"]["result"] = json!({
        "content": [],
        "_meta": null,
        "structuredContent": {
            (crate::EXTERNAL_CALL_REJECTION_FIELD):
                crate::ExternalCallRejection::GitHubAuthentication
        }
    });
    let result = normalized(&serde_json::to_vec(&capture)?)?;
    assert!(matches!(
        result.github_comment.map(|candidate| candidate.outcome),
        Some(CommentOccurrence::NotExecuted(
            crate::ExternalCallRejection::GitHubAuthentication
        ))
    ));

    capture["params"]["item"]["result"]["structuredContent"] = serde_json::Value::Null;
    let result = normalized(&serde_json::to_vec(&capture)?)?;
    assert!(matches!(
        result.github_comment.map(|candidate| candidate.outcome),
        Some(CommentOccurrence::ProviderError)
    ));
    Ok(())
}

#[test]
fn history_tracks_items_and_keeps_only_public_summaries() -> Result<(), TestError> {
    let native = NativeConversationId::parse("native".into())?;
    for (item, kind) in [
        (
            json!({"type":"reasoning","summary":[],"content":["private"]}),
            Kind::Thought,
        ),
        (
            json!({"type":"reasoning","summary":["Summary"],"content":["private"]}),
            Kind::Thought,
        ),
        (
            json!({"type":"commandExecution","command":"ls","aggregatedOutput":"files","exitCode":0,"durationMs":15}),
            Kind::Tool,
        ),
        (json!({"type":"webSearch","query":"news"}), Kind::Tool),
        (json!({"type":"imageView","path":"image.png"}), Kind::Tool),
        (json!({"type":"contextCompaction"}), Kind::Notice),
        (
            json!({"type":"futureItem","content":"private"}),
            Kind::Notice,
        ),
    ] {
        let mut item = item;
        item["id"] = json!("item");
        for method in ["item/started", "item/completed"] {
            let raw = serde_json::to_vec(
                &json!({"method":method,"params":{"threadId":"native","turnId":"t","item":item}}),
            )?;
            let result = normalized(&raw)?;
            let record = &result.records[0];
            assert_eq!(record.kind, kind);
            assert_eq!(record.native_id, "app-server:t:item");
            let field = |name| {
                record
                    .fields
                    .iter()
                    .find(|f| f.field == name)
                    .map(|f| bytes(&f.change))
            };
            assert_eq!(
                serde_json::from_slice::<String>(field(Field::Status).ok_or("status")?)?,
                if method == "item/started" {
                    "in_progress"
                } else {
                    "completed"
                }
            );
            for f in &record.fields {
                assert!(!std::str::from_utf8(bytes(&f.change))?.contains("private"));
            }
            if kind == Kind::Thought {
                assert_eq!(
                    field(Field::Content).is_some(),
                    item["summary"] == json!(["Summary"])
                );
            }
            if item["type"] == "commandExecution" && method == "item/completed" {
                let output: serde_json::Value =
                    serde_json::from_slice(field(Field::ToolOutput).ok_or("output")?)?;
                assert_eq!(output["aggregatedOutput"], "files");
                assert_eq!(output["exitCode"], 0);
            }
            assert_eq!(
                recover_history(&native, &raw).is_some(),
                method == "item/completed"
            );
        }
    }
    Ok(())
}
