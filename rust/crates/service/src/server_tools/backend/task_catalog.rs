use chapchoo_domain::AGENT_TASK_MANAGEMENT_TOOLS;
use serde_json::{Value, json};

pub(super) fn definitions() -> [Value; 6] {
    let [list, read, save, change, schedule, results] = AGENT_TASK_MANAGEMENT_TOOLS;
    [
        tool(
            list,
            "List saved responsibilities for this Agent. Use next_cursor as before for another page.",
            json!({"before": {"type": "string"}}),
            &[],
        ),
        tool(
            read,
            "Read current instructions, working notes, handover or schedules. Use the returned revision and next_offset to read another chunk of the same version.",
            json!({
                "task_id": {"type": "string"},
                "section": {"type": "string", "enum": ["instruction", "working_document", "handover", "schedules"]},
                "offset": {"type": "integer", "minimum": 0},
                "revision": {"type": "integer", "minimum": 1}
            }),
            &["task_id", "section", "offset"],
        ),
        tool(
            save,
            "Save a responsibility the user delegated. Replace only after reading the current revision, retaining any intended notes. Reuse request_id to retry identical writes.",
            json!({
                "action": {"type": "string", "enum": ["create", "replace"]},
                "request_id": {"type": "string", "minLength": 1, "maxLength": 128},
                "task_id": {"type": "string", "description": "Required for replace."},
                "revision": {"type": "integer", "minimum": 1, "description": "Required for replace."},
                "content": {
                    "type": "object",
                    "properties": {
                        "title": {"type": "string"},
                        "instruction": {"type": "string"},
                        "summary": {"type": "string", "description": "One short line of current progress for the owner. Omit when unchanged."},
                        "working_document": {"type": ["string", "null"]},
                        "handover": {"type": ["string", "null"]},
                        "change_summary": {"type": ["string", "null"]},
                        "due_at_ms": {"type": ["integer", "null"]},
                        "observation_until_ms": {"type": ["integer", "null"]},
                        "review_enabled": {"type":"boolean","description":"Enable proactive review only when the user entrusted an ongoing check that needs judgment."}
                    },
                    "required": ["title", "instruction", "review_enabled"],
                    "additionalProperties": false
                }
            }),
            &["action", "request_id", "content"],
        ),
        tool(
            change,
            "Use the current task revision. Submit any final run result before completion. Completion cancels open runs and all future occurrences.",
            json!({
                "action": {"type": "string", "enum": ["pause", "resume", "complete", "reopen"]},
                "request_id": {"type": "string", "minLength": 1, "maxLength": 128},
                "task_id": {"type": "string"},
                "revision": {"type": "integer", "minimum": 1},
                "resume_at_ms": {"type": ["integer", "null"], "description": "For pause only."}
            }),
            &["action", "request_id", "task_id", "revision"],
        ),
        tool(
            schedule,
            "Create a schedule or move only one upcoming occurrence. Read schedules to find the exact ID and intended instant. Use Unix milliseconds in the agreed IANA time zone.",
            json!({
                "action": {"type":"string","enum":["create","move_occurrence"]},
                "schedule_id": {"type":"string","description":"Required when moving an occurrence."},
                "original_at_ms": {"type":"integer","description":"Original instant of the occurrence being moved."},
                "moved_at_ms": {"type":"integer","description":"New instant for only that occurrence."},
                "request_id": {"type": "string", "minLength": 1, "maxLength": 128},
                "task_id": {"type": "string"},
                "revision": {"type": "integer", "minimum": 1},
                "schedule": {
                    "type": "object",
                    "properties": {
                        "first_at_ms": {"type": "integer"},
                        "title": {"type": "string", "description": "Short purpose of this schedule."},
                        "before_task_due_ms": {"type": "integer", "minimum": 1,
                            "description": "Optional lead time relative to the task deadline. For a one-time Agent action only. Set first_at_ms to the task deadline minus this lead. Updating the task deadline moves the outstanding checkpoint."},
                        "time_zone": {"type": "string"},
                        "recurrence": {
                            "anyOf": [
                                {"type": "string", "enum": [
                                    "once", "daily", "weekdays", "weekly", "monthly", "last_day_of_month"
                                ]},
                                {"type": "object", "properties": {
                                    "elapsed_seconds": {"type": "integer", "minimum": 1}
                                }, "required": ["elapsed_seconds"], "additionalProperties": false}
                            ]
                        },
                        "resolution": {"type": "string", "enum": ["require_unambiguous", "earlier", "later"]},
                        "end_at_ms": {"type": ["integer", "null"]},
                        "purpose": {
                            "type": "object",
                            "properties": {
                                "kind": {"type": "string", "enum": ["fixed_reminder", "agent_action"]},
                                "message": {"type": "string", "description": "Required for a fixed reminder."},
                                "instruction": {"type": "string", "description": "Required for an Agent action."},
                                "report": {"type": "string", "enum": ["every_occurrence", "on_change"],
                                    "description": "Required for an Agent action."}
                            },
                            "required": ["kind"],
                            "additionalProperties": false
                        }
                    },
                    "required": ["first_at_ms", "time_zone", "recurrence", "resolution", "purpose"],
                    "additionalProperties": false
                }
            }),
            &["action", "request_id", "task_id", "revision"],
        ),
        tool(
            results,
            "Submit the terminal outcome and evidence of each assigned run. Identical retry reuses its receipt. Supply a report when promised and a specific reason for permitted silence.",
            json!({
                "dispatch_id": {"type": "string"},
                "results": {
                    "type": "array", "minItems": 1, "maxItems": 8,
                    "items": {
                        "type": "object",
                        "properties": {
                            "run_id": {"type": "string"},
                            "outcome": {"type": "string", "enum": ["succeeded", "failed", "skipped"]},
                            "evidence": {"type": "string"},
                            "checked": {"type": "boolean", "description":"Set only after you actually inspected the relevant source, including a successful check with no change."},
                            "edit": {
                                "type": "object",
                                "properties": {
                                    "expected_revision": {"type":"integer", "minimum":1},
                                    "summary": {"type": "string", "description": "Updated current progress in one line. Omit when unchanged."},
                                    "working_document": document_change(),
                                    "handover": document_change()
                                },
                                "required": ["expected_revision"],
                                "additionalProperties": false
                            },
                            "report": {
                                "type": "object",
                                "properties": {
                                    "mode": {"type":"string","enum":["prompt","routine","silent"]},
                                    "message": {"type":"string","description":"Required for prompt or routine."},
                                    "reason": {"type":"string","description":"Required for silent."}
                                },
                                "required": ["mode"],
                                "additionalProperties": false
                            }
                        },
                        "required": ["run_id","outcome","evidence","report"],
                        "additionalProperties": false
                    }
                }
            }),
            &["dispatch_id", "results"],
        ),
    ]
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false
        }
    })
}

fn document_change() -> Value {
    json!({
        "type": "object",
        "properties": {
            "operation": {"type":"string","enum":["replace","clear"]},
            "text": {"type":"string", "description":"Required for replace."}
        },
        "required": ["operation"],
        "additionalProperties": false
    })
}
