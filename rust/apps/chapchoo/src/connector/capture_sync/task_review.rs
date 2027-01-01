//! Independent Judge selection. It has no authority over working turns.

use super::*;
use serde_json::json;

pub(super) async fn advance(
    native: NativeHandle,
    channel: Channel,
    origin: captured::CaptureSource,
    key: BearerSecret,
    stop: CancellationToken,
    route: chapchoo_harness::ContinuationRoute,
) -> Result<(), AppError> {
    if stop.is_cancelled() || !route.is_open() {
        return Ok(());
    }
    let Some(owner) = native.authentication_binding().await? else {
        return Ok(());
    };
    let observed = native.observe().await?;
    let Some(target) = observed.target else {
        return Ok(());
    };
    let task_request = captured::TaskDispatchRequest {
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
    let Some(review) = client
        .begin_task_review(request(task_request.clone(), &key)?)
        .await?
        .into_inner()
        .review
    else {
        return Ok(());
    };
    use captured::task_review_report::Result as ReviewResult;
    let selection = async {
        if stop.is_cancelled() || !route.is_open() {
            return Err::<_, AppError>("Task review route is retired".into());
        }
        let judge = native.task_judge(owner.clone()).await?;
        let credentials = super::super::authentication::Authentication::for_applied(
            channel, origin, &key, &owner,
        )?
        .current(&owner)
        .await?
        .ok_or("Applied task review authentication is unavailable")?;
        if stop.is_cancelled() || !route.is_open() {
            return Err("Task review route is retired".into());
        }
        let scoped=review.tasks.iter().map(|task|json!({
            "task_id":task.task_id,"revision":task.revision,"due_at_ms":task.due_at_ms,
            "observation_until_ms":task.observation_until_ms,"instruction":task.instruction,
            "handover":task.handover,"recent_changes":task.recent_changes,
            "work_sessions": task.work_sessions.iter().map(|work| json!({
                "id":work.id,"title":work.title,"state":work.state,"handover":work.handover,
                "awaiting_approval":work.awaiting_approval,"missing_result":work.missing_result,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>();
        Ok(judge
            .review(
                credentials,
                json!({"now_ms":review.now_ms,"tasks":scoped}).to_string(),
            )
            .await?)
    }
    .await;
    let result = match selection {
        Ok(items) => ReviewResult::Decisions(captured::TaskReviewDecisions {
            items: items
                .into_iter()
                .map(|item| captured::TaskReviewDecision {
                    task_id: item.task_id,
                    select: item.select,
                    reason: item.reason,
                    revisit_at_ms: item.revisit_at_ms,
                })
                .collect(),
        }),
        Err(_) => ReviewResult::Failed(()),
    };
    let report = captured::TaskReviewReport {
        request: Some(task_request),
        review_id: review.review_id,
        result: Some(result),
    };
    match client
        .settle_task_review(request(report.clone(), &key)?)
        .await
    {
        Ok(_) => Ok(()),
        Err(error) if matches!(error.code(), tonic::Code::InvalidArgument) => {
            // A malformed model answer is a failed review, with no selection.
            client
                .settle_task_review(request(
                    captured::TaskReviewReport {
                        result: Some(ReviewResult::Failed(())),
                        ..report
                    },
                    &key,
                )?)
                .await?;
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}
