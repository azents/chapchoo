//! One prepared attachment set, one native effect, and its exact receipt.
use super::*;
use chapchoo_harness::{
    ContinuationRoute, NativeInputOperation, NativePromptAcceptance, NativeReportedOperation,
};
use chapchoo_rpc::StagedNativePrompt;
use tokio::time::{Instant, timeout_at};

pub(in crate::connector) struct AttachmentDispatch {
    native: NativeHandle,
    ordering: super::super::server_tools::Ordering,
    models: super::super::models::Reports,
    _permit: leases::OperationPermit,
}

impl Operations {
    pub(in crate::connector) fn attachment_dispatch(
        &self,
        operation: &str,
    ) -> Result<Option<AttachmentDispatch>, AppError> {
        Ok(self
            .admit(leases::Kind::Input, operation)?
            .map(|permit| AttachmentDispatch {
                native: self.native.clone(),
                ordering: self.ordering.clone(),
                models: self.models.clone(),
                _permit: permit,
            }))
    }
}

impl AttachmentDispatch {
    pub(in crate::connector) async fn deliver(
        self,
        mut report: c::AttachmentPickupReport,
        prompt: StagedNativePrompt,
        transport: (Channel, BearerSecret, ContinuationRoute, Instant),
    ) -> Result<(), AppError> {
        let (channel, key, route, deadline) = transport;
        let pickup = report
            .pickup
            .as_ref()
            .ok_or("Attachment pickup is absent")?;
        let command = pickup
            .operation
            .as_ref()
            .ok_or("Attachment input is absent")?;
        let origin = pickup.source.clone().ok_or("Attachment source is absent")?;
        let target = command
            .target
            .as_ref()
            .ok_or("Attachment target is absent")?;
        let binding = timeout_at(deadline, self.native.authentication_binding())
            .await??
            .filter(|owner| {
                owner.agent_id == command.agent_id
                    && owner.conversation_id == command.conversation_id
            })
            .ok_or("Attachment input owner conflicts")?;
        if !route.is_open() {
            return Ok(());
        }
        let (text, _budget) = prompt.into_text_and_budget();
        let operation = NativeInputOperation {
            operation_id: command.operation_id.clone(),
            target: NativeTextTarget {
                snapshot: SnapshotId::parse(target.snapshot_id.clone())?,
                native_session: NativeConversationId::parse(target.native_session_id.clone())?,
            },
            text: chapchoo_domain::ConversationText::parse(text)?,
        };
        let models = self
            .models
            .dispatch(channel.clone(), origin, &key, route.clone())?;
        let mut ticket = self.ordering.begin(&binding, &operation.operation_id)?;
        ticket.attempting(true);
        // Do not cancel the native waiter once submitted, fall back to text,
        // retry after an uncertain outcome, or promote a native RPC ACK.
        let id = operation.operation_id.clone();
        let result = self
            .native
            .prompt_attachment_for_owner(operation, binding, models)
            .await;
        let Ok(NativePromptAcceptance::Inserted { native_message_id }) = result else {
            return Ok(());
        };
        if native_message_id.is_empty() {
            return Ok(());
        }
        report.inserted_native_message_id = native_message_id.clone();
        if report_exact(channel, &key, &route, report, deadline).await? {
            ticket.recorded();
            self.native
                .admit_reported(NativeReportedOperation::Input {
                    id,
                    result: NativePromptAcceptance::Inserted { native_message_id },
                })?
                .await??;
        }
        Ok(())
    }
}

async fn report_exact(
    channel: Channel,
    key: &BearerSecret,
    route: &ContinuationRoute,
    report: c::AttachmentPickupReport,
    deadline: Instant,
) -> Result<bool, AppError> {
    use c::connector_attachment_pickup_client::ConnectorAttachmentPickupClient;
    let mut client = ConnectorAttachmentPickupClient::new(channel)
        .max_encoding_message_size(chapchoo_rpc::ATTACHMENT_PICKUP_REPORT_BYTES)
        .max_decoding_message_size(64 * 1024);
    if !route.is_open() {
        return Ok(false);
    }
    let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
        return Ok(false);
    };
    let mut request = request(report, key)?;
    request.set_timeout(remaining);
    // The report keeps its original source, claim, and stage. A replacement
    // route cannot publish it or gain permission for a second native effect.
    Ok(matches!(
        timeout_at(deadline, client.report_attachment_pickup(request)).await,
        Ok(Ok(reply)) if reply.get_ref().user_receipt_recorded
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use c::connector_attachment_pickup_server::{
        ConnectorAttachmentPickup, ConnectorAttachmentPickupServer,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;
    use tokio_stream::wrappers::TcpListenerStream;
    use tonic::{Request, Response, Status, transport::Server};

    struct Capture {
        expected: c::AttachmentPickupReport,
        calls: Arc<AtomicUsize>,
    }

    #[tonic::async_trait]
    impl ConnectorAttachmentPickup for Capture {
        async fn report_attachment_pickup(
            &self,
            request: Request<c::AttachmentPickupReport>,
        ) -> Result<Response<c::InputReportAcknowledgement>, Status> {
            if request.get_ref() != &self.expected {
                return Err(Status::invalid_argument("Attachment report was retargeted"));
            }
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(Response::new(c::InputReportAcknowledgement {
                user_receipt_recorded: call != 0,
            }))
        }
    }

    #[tokio::test]
    async fn only_positive_ack_settles_exact_original_route() -> Result<(), AppError> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let channel =
            tonic::transport::Endpoint::from_shared(format!("http://{}", listener.local_addr()?))?
                .connect_lazy();
        let key = BearerSecret::generate()?;
        let calls = Arc::new(AtomicUsize::new(0));
        let report = c::AttachmentPickupReport {
            pickup: Some(c::AttachmentPickupRequest {
                source: Some(c::CaptureSource {
                    connection_id: "original-route".into(),
                    ..Default::default()
                }),
                claim_id: "original-claim".into(),
                ..Default::default()
            }),
            stage_call_id: "original-stage".into(),
            inserted_native_message_id: "known-item".into(),
            ..Default::default()
        };
        let (close, closed) = tokio::sync::oneshot::channel();
        let fixture = ConnectorAttachmentPickupServer::new(Capture {
            expected: report.clone(),
            calls: calls.clone(),
        });
        let server = tokio::spawn(
            Server::builder()
                .add_service(fixture)
                .serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
                    let _ = closed.await;
                }),
        );
        let scope = chapchoo_harness::ContinuationRouteLease::open();
        let route = scope.route();
        let deadline = Instant::now() + Duration::from_secs(5);
        let negatives = report_exact(channel.clone(), &key, &route, report.clone(), deadline).await;
        let positive = report_exact(channel.clone(), &key, &route, report.clone(), deadline).await;
        drop(scope);
        let withdrawn = report_exact(channel, &key, &route, report, deadline).await;
        let _ = close.send(());
        server.await??;
        assert!(!negatives?);
        assert!(positive?);
        assert!(!withdrawn?);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        Ok(())
    }
}
