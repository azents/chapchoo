//! One prepared attachment set, one native effect, and its exact receipt.
use super::*;
use chapchoo_harness::{
    AttachmentPublication, ContinuationRoute, InputPublication, NativeInputOperation,
    NativePromptAcceptance, NativeReportedOperation, PublicationOriginal,
};
use chapchoo_rpc::{PreparedStagedOriginals, StagedNativePrompt};
use tokio::time::{Instant, timeout_at};

const REPORT_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_REPORT_ATTEMPTS: usize = 2;

pub(in crate::connector) struct AttachmentRoute {
    pub(in crate::connector) channel: Channel,
    pub(in crate::connector) credential: BearerSecret,
    pub(in crate::connector) dispatch: ContinuationRoute,
    pub(in crate::connector) original: ContinuationRoute,
    pub(in crate::connector) dispatch_deadline: Instant,
}

pub(in crate::connector) struct AttachmentDispatch {
    native: NativeHandle,
    ordering: super::super::server_tools::Ordering,
    models: super::super::models::Reports,
    voice_retirement: super::voice::RetirementFence,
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
                voice_retirement: self.voice_retirement.clone(),
                _permit: permit,
            }))
    }
}

impl AttachmentDispatch {
    pub(in crate::connector) async fn deliver(
        self,
        mut report: c::AttachmentPickupReport,
        prompt: StagedNativePrompt,
        originals: PreparedStagedOriginals,
        transport: AttachmentRoute,
    ) -> Result<(), AppError> {
        let AttachmentRoute {
            channel,
            credential,
            dispatch,
            original,
            dispatch_deadline,
        } = transport;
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
        let binding = timeout_at(dispatch_deadline, self.native.authentication_binding())
            .await??
            .filter(|owner| {
                owner.agent_id == command.agent_id
                    && owner.conversation_id == command.conversation_id
            })
            .ok_or("Attachment input owner conflicts")?;
        if !dispatch.is_open() {
            return Ok(());
        }
        let (text, budget) = prompt.into_text_and_budget();
        let operation = NativeInputOperation {
            operation_id: command.operation_id.clone(),
            target: NativeTextTarget {
                snapshot: SnapshotId::parse(target.snapshot_id.clone())?,
                native_session: NativeConversationId::parse(target.native_session_id.clone())?,
            },
            text: chapchoo_domain::ConversationText::parse(text)?,
        };
        let mut capture = ConnectorCaptureClient::new(channel.clone());
        timeout_at(
            dispatch_deadline,
            self.voice_retirement.before_delivery(
                &operation.target,
                &origin,
                &credential,
                &mut capture,
            ),
        )
        .await??;
        let models =
            self.models
                .dispatch(channel.clone(), origin, &credential, dispatch.clone())?;
        let mut ticket = self.ordering.begin(&binding, &operation.operation_id)?;
        if !dispatch.is_open() {
            return Ok(());
        }
        report.originals = originals.preserve();
        ticket.attempting(true);
        if let Some(publication) = &command.publication {
            let deadline = operation_deadline(Some(publication.expires_at))?.min(dispatch_deadline);
            let attachment = AttachmentPublication {
                stage_call_id: report.stage_call_id.clone(),
                originals: report
                    .originals
                    .into_iter()
                    .map(|original| {
                        let original = original
                            .decode_location()
                            .ok_or("Invalid retained original")?;
                        Ok::<_, AppError>(PublicationOriginal {
                            attachment_id: original.attachment_id,
                            path: original.path,
                            identity_kind: original.identity_kind,
                            volume_identity: original.volume_identity,
                            file_identity: original.file_identity,
                        })
                    })
                    .collect::<Result<_, _>>()?,
            };
            let native_publication = InputPublication {
                agent_id: binding.agent_id.clone(),
                conversation_id: binding.conversation_id.clone(),
                execution_id: binding.execution_id.clone(),
                operation_id: operation.operation_id.clone(),
                marker: publication.id.clone(),
                admission_order: publication.admission_order,
                attachment: Some(attachment.clone()),
            };
            let result = self
                .native
                .prompt_independently(operation, native_publication, binding, models, deadline)
                .await;
            drop(budget);
            drop(self._permit);
            if let Ok(NativePromptAcceptance::Inserted { native_message_id }) = result {
                let insertion = c::InputInsertionReport {
                    source: pickup.source.clone(),
                    command: Some(command.clone()),
                    publication_id: publication.id.clone(),
                    event: Some(c::input_insertion_report::Event::NativeItemId(
                        native_message_id,
                    )),
                };
                let expires = Instant::now() + REPORT_ATTEMPT_TIMEOUT;
                let report =
                    publish_attachment_insertion(channel, &credential, insertion, &attachment);
                if matches!(timeout_at(expires, report).await, Ok(Ok(()))) {
                    ticket.recorded();
                }
            }
            return Ok(());
        }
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
        drop(budget);
        if report_exact(channel, &credential, &original, &report).await? {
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

pub(in crate::connector) async fn publish_attachment_insertion(
    channel: Channel,
    key: &BearerSecret,
    insertion: c::InputInsertionReport,
    attachment: &AttachmentPublication,
) -> Result<(), AppError> {
    use c::connector_attachment_pickup_client::ConnectorAttachmentPickupClient;
    let mut client = ConnectorAttachmentPickupClient::new(channel)
        .max_encoding_message_size(chapchoo_rpc::ATTACHMENT_PICKUP_REPORT_BYTES)
        .max_decoding_message_size(64 * 1024);
    let originals = attachment
        .originals
        .iter()
        .map(|original| {
            c::PickedUpOriginal {
                attachment_id: original.attachment_id.clone(),
                path: original.path.clone(),
                identity_kind: original.identity_kind.clone(),
                volume_identity: original.volume_identity.clone(),
                file_identity: original.file_identity.clone(),
                mac_reference: None,
            }
            .encode_location()
        })
        .collect();
    let receipt = client
        .report_attachment_insertion(request(
            c::AttachmentInsertionReport {
                insertion: Some(insertion),
                stage_call_id: attachment.stage_call_id.clone(),
                originals,
            },
            key,
        )?)
        .await?
        .into_inner();
    if receipt.message_id.is_empty() {
        return Err("Attachment insertion acknowledgement is missing its message".into());
    }
    Ok(())
}

async fn report_exact(
    channel: Channel,
    key: &BearerSecret,
    route: &ContinuationRoute,
    report: &c::AttachmentPickupReport,
) -> Result<bool, AppError> {
    use c::connector_attachment_pickup_client::ConnectorAttachmentPickupClient;
    let mut client = ConnectorAttachmentPickupClient::new(channel)
        .max_encoding_message_size(chapchoo_rpc::ATTACHMENT_PICKUP_REPORT_BYTES)
        .max_decoding_message_size(64 * 1024);
    for _ in 0..MAX_REPORT_ATTEMPTS {
        if !route.is_open() {
            return Ok(false);
        }
        let mut request = request(report.clone(), key)?;
        request.set_timeout(REPORT_ATTEMPT_TIMEOUT);
        let deadline = Instant::now() + REPORT_ATTEMPT_TIMEOUT;
        // The native effect is already known. Recover only the exact
        // idempotent report, not native execution and not a different route.
        match timeout_at(deadline, client.report_attachment_pickup(request)).await {
            Ok(Ok(reply)) => return Ok(reply.get_ref().user_receipt_recorded),
            Err(_) => {}
            Ok(Err(status))
                if matches!(
                    status.code(),
                    tonic::Code::Cancelled
                        | tonic::Code::DeadlineExceeded
                        | tonic::Code::Unavailable
                ) => {}
            Ok(Err(_)) => return Ok(false),
        }
    }
    Ok(false)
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
        async fn report_attachment_insertion(
            &self,
            _: Request<c::AttachmentInsertionReport>,
        ) -> Result<Response<c::InputInsertionReceipt>, Status> {
            Err(Status::unimplemented("Legacy pickup fixture"))
        }
        async fn report_attachment_pickup(
            &self,
            request: Request<c::AttachmentPickupReport>,
        ) -> Result<Response<c::InputReportAcknowledgement>, Status> {
            if request.get_ref() != &self.expected {
                return Err(Status::invalid_argument("Attachment report was retargeted"));
            }
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            match call {
                0 => Ok(Response::new(c::InputReportAcknowledgement {
                    user_receipt_recorded: false,
                })),
                1 => Err(Status::unavailable("Fixture lost the receipt response")),
                2 => Ok(Response::new(c::InputReportAcknowledgement {
                    user_receipt_recorded: true,
                })),
                _ => Err(Status::permission_denied(
                    "Fixture revoked receipt authority",
                )),
            }
        }
    }

    #[tokio::test]
    async fn exact_receipt_recovers_on_original_route_after_dispatch_expires()
    -> Result<(), AppError> {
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
        let expired_dispatch = route.for_attachment(Instant::now(), CancellationToken::new());
        assert!(!expired_dispatch.is_open());
        let negatives = report_exact(channel.clone(), &key, &route, &report).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let recovered = report_exact(channel.clone(), &key, &route, &report).await;
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        let rejected = report_exact(channel.clone(), &key, &route, &report).await;
        drop(scope);
        let withdrawn = report_exact(channel, &key, &route, &report).await;
        let _ = close.send(());
        server.await??;
        assert!(!negatives?);
        assert!(recovered?);
        assert!(!rejected?);
        assert!(!withdrawn?);
        assert_eq!(calls.load(Ordering::SeqCst), 4);
        Ok(())
    }
}
