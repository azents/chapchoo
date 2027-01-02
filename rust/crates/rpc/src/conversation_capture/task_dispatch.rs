use super::*;
use chapchoo_service::{
    AssignedTaskPurpose, ConversationDeliveryTarget, TaskDispatchScope, TaskReportPolicy,
};

fn native(value: &wire::TaskDispatchRequest) -> Result<ConversationDeliveryTarget, Status> {
    let target = value
        .target
        .as_ref()
        .and_then(|value| value.native.as_ref())
        .ok_or_else(|| Status::invalid_argument("Native task dispatch target is required"))?;
    Ok(ConversationDeliveryTarget {
        snapshot: snapshot(target.snapshot_id.clone())?,
        native_session: NativeConversationId::parse(target.native_session_id.clone())
            .map_err(|_| Status::invalid_argument("Native task dispatch session is invalid"))?,
    })
}

pub(super) async fn begin(
    control: &ConversationCaptureServices,
    request: Request<wire::TaskDispatchRequest>,
) -> Result<Response<wire::OptionalTaskDispatch>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    let origin = value
        .source
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task dispatch source is required"))?;
    let target = native(&value)?;
    let work = value
        .target
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task dispatch target is required"))?;
    let grant = control
        .service
        .begin_task_dispatch(
            &source(origin, &credential),
            &TaskDispatchScope {
                conversation_id: &work.conversation_id,
                launch_operation_id: &work.launch_operation_id,
                target: &target,
            },
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::OptionalTaskDispatch {
        dispatch: grant.map(|grant| wire::TaskDispatch {
            operation_id: grant.operation_id,
            expected_work: grant.expected_work,
            runs: grant
                .runs
                .into_iter()
                .map(|run| {
                    use wire::task_run_assignment::Purpose;
                    let purpose = match run.purpose {
                        AssignedTaskPurpose::ReviewDelayedReminder { message } => {
                            Purpose::DelayedReminder(message)
                        }
                        AssignedTaskPurpose::Action {
                            instruction,
                            report,
                        } => Purpose::Action(wire::ScheduledTaskAction {
                            instruction,
                            report_every_occurrence: report == TaskReportPolicy::EveryOccurrence,
                        }),
                        AssignedTaskPurpose::ReviewSelection => Purpose::ReviewSelection(()),
                        AssignedTaskPurpose::Manual => Purpose::Manual(()),
                        AssignedTaskPurpose::Stopped => Purpose::Stopped(()),
                    };
                    wire::TaskRunAssignment {
                        run_id: run.run_id,
                        task_id: run.task_id,
                        task_revision: run.task_revision,
                        due_at_ms: run.due_at_ms,
                        attempt: run.attempt,
                        purpose: Some(purpose),
                    }
                })
                .collect(),
        }),
    }))
}

pub(super) async fn decline(
    control: &ConversationCaptureServices,
    request: Request<wire::TaskDispatchDecline>,
) -> Result<Response<()>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let decline = request.into_inner();
    let value = decline
        .request
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task dispatch request is required"))?;
    let origin = value
        .source
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task dispatch source is required"))?;
    let target = native(value)?;
    let work = value
        .target
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task dispatch target is required"))?;
    control
        .service
        .decline_task_dispatch(
            &source(origin, &credential),
            &TaskDispatchScope {
                conversation_id: &work.conversation_id,
                launch_operation_id: &work.launch_operation_id,
                target: &target,
            },
            &decline.operation_id,
            decline.skill_unavailable,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(()))
}

pub(super) async fn begin_review(
    control: &ConversationCaptureServices,
    request: Request<wire::TaskDispatchRequest>,
) -> Result<Response<wire::OptionalTaskReview>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let value = request.into_inner();
    let origin = value
        .source
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task review source is required"))?;
    let target = native(&value)?;
    let work = value
        .target
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task review target is required"))?;
    let review = control
        .service
        .begin_task_review(
            &source(origin, &credential),
            &TaskDispatchScope {
                conversation_id: &work.conversation_id,
                launch_operation_id: &work.launch_operation_id,
                target: &target,
            },
        )
        .await
        .map_err(status)?;
    Ok(Response::new(wire::OptionalTaskReview {
        review: review.map(|review| wire::TaskReview {
            review_id: review.id,
            now_ms: review.now_ms,
            tasks: review
                .tasks
                .into_iter()
                .map(|task| wire::TaskReviewCandidate {
                    task_id: task.task_id,
                    revision: task.revision,
                    due_at_ms: task.due_at_ms,
                    observation_until_ms: task.observation_until_ms,
                    instruction: task.instruction,
                    handover: task.handover,
                    recent_changes: task.recent_changes,
                    work_sessions: task
                        .work_sessions
                        .into_iter()
                        .map(|work| wire::TaskReviewWorkSession {
                            id: work.id,
                            title: work.title,
                            state: work.state,
                            handover: work.handover,
                            awaiting_approval: work.awaiting_approval,
                            missing_result: work.missing_result,
                        })
                        .collect(),
                })
                .collect(),
        }),
    }))
}

pub(super) async fn settle_review(
    control: &ConversationCaptureServices,
    request: Request<wire::TaskReviewReport>,
) -> Result<Response<()>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let report = request.into_inner();
    let value = report
        .request
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task review request is required"))?;
    let origin = value
        .source
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task review source is required"))?;
    let target = native(value)?;
    let work = value
        .target
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task review target is required"))?;
    let decisions = match report
        .result
        .ok_or_else(|| Status::invalid_argument("Task review result is required"))?
    {
        wire::task_review_report::Result::Failed(()) => None,
        wire::task_review_report::Result::Decisions(decisions) => Some(
            decisions
                .items
                .into_iter()
                .map(|decision| chapchoo_service::TaskReviewDecision {
                    task_id: decision.task_id,
                    select: decision.select,
                    reason: decision.reason,
                    revisit_at_ms: decision.revisit_at_ms,
                })
                .collect::<Vec<_>>(),
        ),
    };
    control
        .service
        .settle_task_review(
            &source(origin, &credential),
            &TaskDispatchScope {
                conversation_id: &work.conversation_id,
                launch_operation_id: &work.launch_operation_id,
                target: &target,
            },
            &report.review_id,
            decisions.as_deref(),
        )
        .await
        .map_err(status)?;
    Ok(Response::new(()))
}

pub(super) async fn check(
    control: &ConversationCaptureServices,
    request: Request<wire::TaskDispatchCheck>,
) -> Result<Response<()>, Status> {
    control.admit()?;
    let credential = actor(&request)?;
    let check = request.into_inner();
    let value = check
        .request
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task dispatch request is required"))?;
    let origin = value
        .source
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task dispatch source is required"))?;
    let target = native(value)?;
    let work = value
        .target
        .as_ref()
        .ok_or_else(|| Status::invalid_argument("Task dispatch target is required"))?;
    control
        .service
        .check_task_dispatch(
            &source(origin, &credential),
            &TaskDispatchScope {
                conversation_id: &work.conversation_id,
                launch_operation_id: &work.launch_operation_id,
                target: &target,
            },
            &check.operation_id,
        )
        .await
        .map_err(status)?;
    Ok(Response::new(()))
}
