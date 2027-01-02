//! Independent owner RPCs for sessions under a private Task.

use super::*;
use chapchoo_domain::ConversationText;
use chapchoo_service::{
    TaskOwnerScope, WorkInstructionDraft, WorkRequestOwnerScope, WorkSessionOverview,
    WorkTimelineRead,
};

const WORK_LIST_PAGE: u16 = 24;

fn scope(value: &wire::AgentTaskRequest) -> TaskOwnerScope<'_> {
    TaskOwnerScope {
        agent_id: &value.agent_id,
        task_id: &value.task_id,
    }
}

fn task(value: &wire::WorkSessionOwnerScope) -> Result<TaskOwnerScope<'_>, Status> {
    value
        .task
        .as_ref()
        .map(scope)
        .ok_or_else(|| Status::invalid_argument("Task is required"))
}

fn row(value: WorkSessionOverview) -> wire::WorkSessionRow {
    wire::WorkSessionRow {
        session_id: value.id,
        title: value.title,
        state: value.state,
        generation: value.generation,
        replaces: value.replaces,
        awaiting_approval: value.awaiting_approval,
        can_stop: value.can_stop,
        can_instruct: value.can_instruct,
        queue_reason: value.queue_reason,
    }
}

impl TaskClient<'_> {
    pub async fn list_work_sessions(
        &self,
        request: Request<wire::WorkSessionListRequest>,
    ) -> Result<Response<wire::WorkSessionList>, Status> {
        let value = request.into_inner();
        let task = TaskOwnerScope {
            agent_id: &value.agent_id,
            task_id: &value.task_id,
        };
        let fetch_limit = i64::from(WORK_LIST_PAGE) + 1;
        let page_size = usize::from(WORK_LIST_PAGE);
        let (mut sessions, session_count) = self
            .service
            .list_owner_work_sessions(
                self.actor,
                &task,
                value.sessions_before.as_deref(),
                fetch_limit,
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        let (limit, is_default_limit) = self
            .service
            .owner_work_limit(self.actor, task.agent_id, AcceptanceTime::System)
            .await
            .map_err(status)?;
        let mut coordination = self
            .service
            .owner_work_coordination(
                self.actor,
                &task,
                value.coordination_before.as_deref(),
                fetch_limit,
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        let next_sessions_before =
            (sessions.len() > page_size).then(|| sessions[page_size - 1].id.clone());
        sessions.truncate(page_size);
        let next_coordination_before =
            (coordination.len() > page_size).then(|| coordination[page_size - 1].event_id());
        coordination.truncate(page_size);
        Ok(Response::new(wire::WorkSessionList {
            sessions: sessions.into_iter().map(row).collect(),
            limit,
            is_default_limit,
            next_sessions_before,
            next_coordination_before,
            session_count,
            coordination: coordination
                .into_iter()
                .map(|event| wire::WorkSessionCoordinationEvent {
                    event_id: event.event_id(),
                    session_title: event.session_title,
                    kind: event.kind,
                    occurred_at_ms: event.occurred_at_ms,
                })
                .collect(),
        }))
    }

    pub async fn work_session_history(
        &self,
        request: Request<wire::WorkSessionTimelineRequest>,
    ) -> Result<Response<wire::WorkSessionTimeline>, Status> {
        let value = request.into_inner();
        let target = value
            .scope
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Work session is required"))?;
        let limit = if value.limit == 0 {
            24
        } else {
            i64::from(value.limit)
        };
        let read = WorkTimelineRead {
            task: task(target)?,
            session: &target.session_id,
            before: value.before,
            limit,
        };
        let page = self
            .service
            .owner_work_session_timeline(self.actor, &read, AcceptanceTime::System)
            .await
            .map_err(status)?;
        let current = self
            .service
            .owner_work_session(self.actor, &read.task, read.session, AcceptanceTime::System)
            .await
            .map_err(status)?;
        Ok(Response::new(wire::WorkSessionTimeline {
            session: Some(row(current)),
            items: page
                .items
                .into_iter()
                .map(|item| wire::WorkSessionTimelineItem {
                    ordinal: item.ordinal,
                    kind: item.kind,
                    instruction_state: item.instruction_state,
                    instruction_text: item.instruction_text,
                    resend_instruction_id: item.resend_instruction_id,
                    fields: item
                        .fields
                        .into_iter()
                        .map(|field| wire::WorkSessionTimelineField {
                            name: field.name,
                            body: field.body,
                            total_bytes: field.total_bytes,
                        })
                        .collect(),
                })
                .collect(),
            next_before: page.next_before,
        }))
    }

    pub async fn read_work_session_field(
        &self,
        request: Request<wire::WorkSessionTimelineMore>,
    ) -> Result<Response<wire::WorkSessionTimelineField>, Status> {
        let value = request.into_inner();
        let scope = value
            .scope
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("Work session is required"))?;
        let read = WorkTimelineRead {
            task: task(scope)?,
            session: &scope.session_id,
            before: None,
            limit: 1,
        };
        let field = self
            .service
            .owner_work_session_field(
                self.actor,
                &read,
                value.ordinal,
                &value.field,
                value.offset,
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(wire::WorkSessionTimelineField {
            name: field.name,
            body: field.body,
            total_bytes: field.total_bytes,
        }))
    }

    pub async fn instruct_work_session(
        &self,
        request: Request<wire::WorkSessionOwnerInstruction>,
    ) -> Result<Response<wire::WorkSessionInstructionReceipt>, Status> {
        let value = request.into_inner();
        let scope = value
            .scope
            .ok_or_else(|| Status::invalid_argument("Work session is required"))?;
        let text = ConversationText::parse(value.text)
            .map_err(|_| Status::invalid_argument("Work instruction text is invalid"))?;
        let instruction_id = self
            .service
            .owner_work_instruction(
                self.actor,
                &WorkInstructionDraft {
                    task: task(&scope)?,
                    session: &scope.session_id,
                    request_id: &value.request_id,
                    text: &text,
                    replaces: value.replaces_instruction_id.as_deref(),
                },
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(wire::WorkSessionInstructionReceipt {
            instruction_id,
        }))
    }

    pub async fn stop_work_session(
        &self,
        request: Request<wire::WorkSessionOwnerStop>,
    ) -> Result<Response<()>, Status> {
        let value = request.into_inner();
        let scope = value
            .scope
            .ok_or_else(|| Status::invalid_argument("Work session is required"))?;
        self.service
            .stop_owner_work_session(
                self.actor,
                task(&scope)?,
                &scope.session_id,
                value.generation.as_deref(),
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(()))
    }

    pub async fn get_work_session_limit(
        &self,
        request: Request<wire::AgentRequest>,
    ) -> Result<Response<wire::WorkSessionLimitStatus>, Status> {
        let value = request.into_inner();
        let (limit, is_default_limit) = self
            .service
            .owner_work_limit(self.actor, &value.agent_id, AcceptanceTime::System)
            .await
            .map_err(status)?;
        Ok(Response::new(wire::WorkSessionLimitStatus {
            limit,
            is_default_limit,
        }))
    }

    pub async fn set_work_session_limit(
        &self,
        request: Request<wire::WorkSessionOwnerLimit>,
    ) -> Result<Response<wire::WorkSessionLimitStatus>, Status> {
        let value = request.into_inner();
        let (limit, is_default_limit) = self
            .service
            .set_owner_work_limit(
                self.actor,
                &value.agent_id,
                value.limit,
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(wire::WorkSessionLimitStatus {
            limit,
            is_default_limit,
        }))
    }

    pub async fn work_session_approvals(
        &self,
        request: Request<wire::WorkSessionApprovalQuery>,
    ) -> Result<Response<wire::WorkSessionLiveApprovals>, Status> {
        use chapchoo_protocol::conversations::RequestKind;
        use chapchoo_service::ConversationRequestKind as Kind;
        let query = request.into_inner();
        let filter = chapchoo_service::WorkApprovalQuery {
            session_id: query.session_id.as_deref(),
            notification_id: query.notification_id.as_deref(),
            after: query
                .after
                .as_ref()
                .map(|cursor| (cursor.generation.as_str(), cursor.responder.as_str())),
        };
        let page = self
            .service
            .owner_work_requests(self.actor, &query.agent_id, filter, AcceptanceTime::System)
            .await
            .map_err(status)?;
        let next_after = if page.has_more {
            page.requests
                .last()
                .map(|item| wire::WorkSessionApprovalCursor {
                    generation: item.generation.clone(),
                    responder: item.responder.clone(),
                })
        } else {
            None
        };
        Ok(Response::new(wire::WorkSessionLiveApprovals {
            next_after,
            requests: page
                .requests
                .into_iter()
                .map(|item| wire::WorkSessionLiveApproval {
                    scope: Some(wire::WorkSessionOwnerScope {
                        task: Some(wire::AgentTaskRequest {
                            agent_id: query.agent_id.clone(),
                            task_id: item.task_id,
                        }),
                        session_id: item.session_id,
                    }),
                    generation: item.generation,
                    responder: item.responder,
                    title: item.title,
                    question: item.question,
                    kind: match item.kind {
                        Kind::Permission => RequestKind::Permission,
                        Kind::Form => RequestKind::Form,
                    } as i32,
                    deadline_at_ms: item.deadline_at,
                    notification_id: item.notification_id,
                })
                .collect(),
        }))
    }

    pub async fn answer_work_session(
        &self,
        request: Request<wire::WorkSessionOwnerAnswer>,
    ) -> Result<Response<()>, Status> {
        let value = request.into_inner();
        let scope = value
            .scope
            .ok_or_else(|| Status::invalid_argument("Work session is required"))?;
        let answer = crate::conversations::decode_typed_answer(
            value
                .answer
                .ok_or_else(|| Status::invalid_argument("An answer is required"))?,
        )?;
        self.service
            .answer_owner_work_request(
                self.actor,
                &WorkRequestOwnerScope {
                    task: task(&scope)?,
                    session: &scope.session_id,
                    generation: &value.generation,
                    responder: &value.responder,
                },
                answer,
                AcceptanceTime::System,
            )
            .await
            .map_err(status)?;
        Ok(Response::new(()))
    }
}
