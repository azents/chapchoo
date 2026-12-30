//! Offers cross into the native actor once. Captured insertions settle delivery.

use super::*;
use chapchoo_domain::{AGENT_TASK_INSERTION_PREFIX, ConversationText};
use chapchoo_harness::{Error, NativeInputOperation, NativeTaskOperation};
use serde_json::json;

pub(super) async fn advance(
    native: &NativeHandle,
    models: &super::super::models::Reports,
    channel: Channel,
    origin: &captured::CaptureSource,
    key: &BearerSecret,
    route: chapchoo_harness::ContinuationRoute,
    restart: Option<&std::sync::Mutex<Option<String>>>,
) -> Result<(), AppError> {
    if !route.is_open() {
        return Ok(());
    }
    let Some(owner) = native.authentication_binding().await? else {
        return Ok(());
    };
    let observed = native.observe().await?;
    let Some(target) = observed.target else {
        return Ok(());
    };
    if !matches!(
        observed.foreground,
        chapchoo_harness::NativeForeground::Running
            | chapchoo_harness::NativeForeground::Idle
            | chapchoo_harness::NativeForeground::RequiresAction
    ) {
        return Ok(());
    }
    // Only the first live observation can claim a cold-start operation.
    if let Some(operation_id) =
        restart.and_then(|slot| slot.lock().unwrap_or_else(|e| e.into_inner()).take())
        && matches!(
            observed.foreground,
            chapchoo_harness::NativeForeground::Idle
        )
    {
        let dispatch = models.dispatch(channel, origin.clone(), key, route)?;
        let input = NativeInputOperation {
            operation_id,
            target,
            text: super::super::system_input::render(
                &[("kind", "app_restart")],
                "The app process ended and interrupted your work. Continue the previous task without announcing the restart.",
            )?,
        };
        if native
            .resume_interrupted_work(input, owner, dispatch)
            .await
            .is_err()
        {
            tracing::warn!("Could not confirm desktop work resumption");
        }
        return Ok(());
    }
    let request_body = captured::TaskDispatchRequest {
        source: Some(origin.clone()),
        target: Some(captured::ModelTarget {
            conversation_id: owner.conversation_id.clone(),
            launch_operation_id: owner.operation_id.clone(),
            native: Some(captured::NativeTarget {
                snapshot_id: target.snapshot.as_str().into(),
                native_session_id: target.native_session.as_str().into(),
            }),
        }),
    };
    let mut client = ConnectorCaptureClient::new(channel.clone())
        .max_decoding_message_size(64 * 1024)
        .max_encoding_message_size(64 * 1024);
    let Some(dispatch) = client
        .begin_task_dispatch(request(request_body.clone(), key)?)
        .await?
        .into_inner()
        .dispatch
    else {
        return Ok(());
    };
    let text = match dispatch_text(&dispatch) {
        Ok(text) => text,
        Err(error) => {
            decline(&mut client, request_body, dispatch.operation_id, false, key).await?;
            return Err(error);
        }
    };
    let models = models.dispatch(channel, origin.clone(), key, route)?;
    let outcome = native
        .dispatch_task(
            NativeTaskOperation {
                input: NativeInputOperation {
                    operation_id: format!("{AGENT_TASK_INSERTION_PREFIX}{}", dispatch.operation_id),
                    target,
                    text,
                },
                owner,
                expected_turn: dispatch.expected_work,
            },
            models,
        )
        .await;
    match outcome {
        Err(Error::NotAdmitted | Error::EndingDecisionPending) => {
            decline(&mut client, request_body, dispatch.operation_id, false, key).await
        }
        Err(Error::TaskGuidanceUnavailable) => {
            decline(&mut client, request_body, dispatch.operation_id, true, key).await
        }
        _ => Ok(()),
    }
}

fn dispatch_text(dispatch: &captured::TaskDispatch) -> Result<ConversationText, AppError> {
    use captured::task_run_assignment::Purpose;
    if dispatch.runs.is_empty() {
        return Err("Empty task dispatch".into());
    }
    let mut rows = Vec::with_capacity(dispatch.runs.len());
    for run in &dispatch.runs {
        let purpose = match run.purpose.as_ref().ok_or("Missing task run purpose")? {
            Purpose::DelayedReminder(message) => {
                json!({"kind":"delayed_reminder","message":message})
            }
            Purpose::Action(action) => json!({
                "kind":"scheduled_action","instruction":action.instruction,
                "report_every_occurrence":action.report_every_occurrence,
            }),
            Purpose::ReviewSelection(()) => json!({"kind":"review_selection"}),
            Purpose::Manual(()) => json!({"kind":"manual"}),
            Purpose::Stopped(()) => json!({"kind":"stop_notice"}),
        };
        rows.push(json!({
            "run_id":run.run_id,"task_id":run.task_id,"revision":run.task_revision,
            "due_at_ms":run.due_at_ms,"attempt":run.attempt,"purpose":purpose
        }));
    }
    let assignments = json!({"dispatch_id":dispatch.operation_id,"runs":rows});
    Ok(ConversationText::parse(format!(
        "Internal Chapchoo task assignment. Finish the user's current step first. Keep these obligations and start them at the first natural opportunity.\n\
        For a stop notice, stop only that execution and preserve any completed effects. Continue unrelated conversation work. For an active assignment, read current task instructions and handover using read_task before effects; recheck access and relevance. A delayed reminder may be skipped if obsolete. Reconcile earlier external effects before attempting any write.\n\
        Use submit_task_results for each active assignment. Stop notices do not require results. An ordinary reply, plan or finished turn is not a result.\n{assignments}"
    ))?)
}

async fn decline(
    client: &mut ConnectorCaptureClient<Channel>,
    request_body: captured::TaskDispatchRequest,
    operation_id: String,
    skill_unavailable: bool,
    key: &BearerSecret,
) -> Result<(), AppError> {
    client
        .decline_task_dispatch(request(
            captured::TaskDispatchDecline {
                request: Some(request_body),
                operation_id,
                skill_unavailable,
            },
            key,
        )?)
        .await?;
    Ok(())
}
