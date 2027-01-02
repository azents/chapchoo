//! Work session tools use the main runtime's authenticated Task scope.

use super::*;
use chapchoo_domain::{
    ConversationText, DELEGATE_WORK_TOOL, INSPECT_WORK_TOOL, INSTRUCT_WORK_TOOL, RECOVER_WORK_TOOL,
};
use chapchoo_persistence::{
    TaskOwnerScope, WorkInstructionDraft, WorkRecoveryDraft, WorkSessionAssignment,
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Delegation {
    task_id: String,
    request_id: String,
    title: String,
    goal: String,
    handover: Option<String>,
    directory: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspection {
    task_id: String,
    before: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Instruction {
    task_id: String,
    session_id: String,
    request_id: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Recovery {
    task_id: String,
    failed_session_id: String,
    request_id: String,
    safe_repeat_reason: String,
}

pub(super) enum Tool {
    Delegate(Delegation),
    Inspect(Inspection),
    Instruct(Instruction),
    Recover(Recovery),
}

impl Tool {
    pub(super) fn decode(name: &str, arguments: &[u8]) -> Result<Self, ServerToolValidation> {
        match name {
            DELEGATE_WORK_TOOL => serde_json::from_slice(arguments).map(Self::Delegate),
            INSPECT_WORK_TOOL => serde_json::from_slice(arguments).map(Self::Inspect),
            INSTRUCT_WORK_TOOL => serde_json::from_slice(arguments).map(Self::Instruct),
            RECOVER_WORK_TOOL => serde_json::from_slice(arguments).map(Self::Recover),
            _ => return Err(ServerToolValidation::UnknownTool),
        }
        .map_err(|_| ServerToolValidation::InvalidArguments)
    }

    pub(super) async fn execute(
        self,
        conversation: &ConversationService,
        scope: &ServerToolScope,
    ) -> Result<Vec<u8>, ServiceError> {
        let source = scope.source();
        let route = WorkSessionRoute {
            source: &source,
            agent_id: &scope.agent_id,
            main_conversation_id: &scope.conversation_id,
        };
        let task_scope = |task| TaskOwnerScope {
            agent_id: &scope.agent_id,
            task_id: task,
        };
        let (text, data) = match &self {
            Self::Delegate(v) => {
                let session = conversation
                    .accept_work_assignment(
                        &source,
                        &scope.conversation_id,
                        task_scope(&v.task_id),
                        &v.request_id,
                        WorkSessionAssignment {
                            title: &v.title,
                            goal: &v.goal,
                            handover: v.handover.as_deref(),
                            requested_directory: v.directory.as_deref(),
                        },
                    )
                    .await?;
                (
                    "Work assigned. The session will start when capacity permits.",
                    json!({"session_id":session.id,"task_id":v.task_id}),
                )
            }
            Self::Inspect(v) => {
                const PAGE_SIZE: u16 = 24;
                let mut sessions = conversation
                    .inspect_work_sessions(
                        route,
                        &v.task_id,
                        v.before.as_deref(),
                        i64::from(PAGE_SIZE) + 1,
                    )
                    .await?;
                let page_size = usize::from(PAGE_SIZE);
                let next_before =
                    (sessions.len() > page_size).then(|| sessions[page_size - 1].id.clone());
                sessions.truncate(page_size);
                (
                    "Work sessions retrieved.",
                    json!({"sessions":sessions,"next_before":next_before}),
                )
            }
            Self::Instruct(v) => {
                let text = ConversationText::parse(v.text.clone())
                    .map_err(|_| ServiceError::domain(DomainReason::InvalidInput))?;
                let instruction = conversation
                    .accept_agent_work_instruction(
                        route,
                        &WorkInstructionDraft {
                            task: task_scope(&v.task_id),
                            session: &v.session_id,
                            request_id: &v.request_id,
                            text: &text,
                            replaces: None,
                        },
                    )
                    .await?;
                (
                    "Instruction saved for the selected work session.",
                    json!({"instruction_id":instruction}),
                )
            }
            Self::Recover(v) => {
                let replacement = conversation
                    .queue_work_session_recovery(
                        route,
                        &WorkRecoveryDraft {
                            task: task_scope(&v.task_id),
                            failed_session: &v.failed_session_id,
                            request_id: &v.request_id,
                            safe_repeat_reason: &v.safe_repeat_reason,
                        },
                    )
                    .await?;
                (
                    "Recovery queued as a separate work session.",
                    json!({"session_id":replacement}),
                )
            }
        };
        serde_json::to_vec(&json!({
            "content": [{"type":"text","text":text}],
            "structuredContent":data, "isError":false,
        }))
        .map_err(ServiceError::infrastructure)
    }
}

pub(super) fn definitions() -> [Value; 4] {
    let define = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({
            "name":name,
            "description":description,
            "inputSchema": {
                "type":"object", "properties":properties, "required":required,
                "additionalProperties":false
            }
        })
    };
    let text = || json!({"type":"string"});
    [
        define(
            DELEGATE_WORK_TOOL,
            "Assign focused work to its own Codex session under an active Task. Give it the relevant goal and handover. Keep ownership of the Task and communicate with the owner in main Chat. Coordinate overlapping edits. Reuse the request ID when retrying the same assignment.",
            json!({"task_id":text(),"request_id":text(),"title":text(),"goal":text(),"handover":text(),"directory":text()}),
            &["task_id", "request_id", "title", "goal"],
        ),
        define(
            INSPECT_WORK_TOOL,
            "Read existing work sessions and execution state for a Task. Pass the returned next_before value as before to read older sessions.",
            json!({"task_id":text(),"before":text()}),
            &["task_id"],
        ),
        define(
            INSTRUCT_WORK_TOOL,
            "Give a specific work session another instruction. A finished worker reopens its original Codex thread when possible. Reuse the request ID when retrying the same instruction.",
            json!({"task_id":text(),"session_id":text(),"request_id":text(),"text":text()}),
            &["task_id", "session_id", "request_id", "text"],
        ),
        define(
            RECOVER_WORK_TOOL,
            "Queue one replacement for a confirmed failure after checking that repeating the work is safe. Explain the positive evidence for safe repetition. Reuse the request ID when retrying this recovery.",
            json!({"task_id":text(),"failed_session_id":text(),"request_id":text(),"safe_repeat_reason":text()}),
            &[
                "task_id",
                "failed_session_id",
                "request_id",
                "safe_repeat_reason",
            ],
        ),
    ]
}
