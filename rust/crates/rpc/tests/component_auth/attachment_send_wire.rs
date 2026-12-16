//! Owner Upload → Send → dispatcher claim → Connector transfer and pickup.
use super::*;
use chapchoo_persistence::ConversationInputScope;
use chapchoo_protocol::conversations::{
    InputAcceptance, InputTarget, OwnerAttachedInputPiece, OwnerInputPiece,
    conversations_client::ConversationsClient, input_target::Target, owner_input_progress::Outcome,
};
use chapchoo_service::{
    AcceptedConversationInput, ConversationInputFuture, ConversationInputProcessor,
    ConversationInputService, ConversationInputWake,
};
use std::sync::atomic::AtomicUsize;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::attachment_pickup_wire::BODY;

struct ObserveSend {
    claims: mpsc::Sender<AcceptedConversationInput>,
    release: CancellationToken,
    wakes: AtomicUsize,
    dispatches: AtomicUsize,
}
impl ConversationInputProcessor for ObserveSend {
    fn process(&self, input: AcceptedConversationInput) -> ConversationInputFuture {
        self.dispatches.fetch_add(1, Ordering::SeqCst);
        let claims = self.claims.clone();
        let release = self.release.clone();
        Box::pin(async move {
            claims
                .try_send(input)
                .map_err(chapchoo_service::ServiceError::infrastructure)?;
            release.cancelled().await;
            Ok(())
        })
    }
    fn wake(&self, _: ConversationInputWake) -> ConversationInputFuture {
        self.wakes.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }
}

type Client = ConversationsClient<tonic::transport::Channel>;

pub(super) async fn exercise(
    context: &capture::Context<'_>,
    scope: &ConversationInputScope<'_>,
    uploads: &[String],
    upload_services: chapchoo_rpc::ChatAttachmentUploadServices,
    processor: Arc<chapchoo_rpc::ConversationControlProcessor>,
    unrelated: &str,
) -> Result<(), TestError> {
    support::scope(async |fixture| {
        let now = AcceptanceTime::System.now()?;
        let (claims, mut dispatched) = mpsc::channel(2);
        let observe = Arc::new(ObserveSend {
            claims,
            release: CancellationToken::new(),
            wakes: AtomicUsize::new(0),
            dispatches: AtomicUsize::new(0),
        });
        let release = observe.release.clone();
        let core = Arc::new(chapchoo_service::ConversationService::new(
            context.store.clone(),
        ));
        let rpc = chapchoo_rpc::ConversationServices::new(
            core.clone(),
            Arc::new(ConversationInputService::new(
                context.store.clone(),
                observe.clone(),
                4,
            )?),
            Arc::new(chapchoo_service::ConversationStopService::new(
                context.store.clone(),
                processor.clone(),
            )?),
            Arc::new(chapchoo_service::ConversationAnswerService::new(
                core, processor,
            )?),
            Arc::new(AtomicBool::new(true)),
        )
        .with_attachment_uploads(upload_services);
        let cleanup = rpc.clone();
        let stopped = fixture.shutdown();
        fixture.server(async move {
            let _ = stopped.await;
            release.cancel();
            cleanup.finish().await
        });
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let endpoint = format!("http://{}", listener.local_addr()?);
        let stopped = fixture.shutdown();
        fixture.server(
            Server::builder()
                .add_service(rpc.server())
                .serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
                    let _ = stopped.await;
                }),
        );
        let mut client = Client::connect(endpoint).await?;
        let mut disabled = Client::connect(context.endpoint.to_owned()).await?;
        let full = OwnerInputPiece {
            agent_id: scope.agent_id.into(),
            conversation_id: Some(scope.conversation_id.into()),
            request_id: "attached-pickup-wire".into(),
            target: Some(InputTarget {
                target: Some(Target::SnapshotId(
                    scope
                        .target
                        .snapshot()
                        .ok_or("Missing Ready snapshot")?
                        .as_str()
                        .into(),
                )),
            }),
            total_bytes: u32::try_from(BODY.len())?,
            offset: 0,
            content: BODY.as_bytes().to_vec(),
        };
        let before = context
            .store
            .agent(context.owner, scope.agent_id, now)
            .await?
            .computer;
        let frontier = context.store.waiting_conversation_input_frontier().await?;
        assert_eq!(
            frontier, None,
            "Previous fixture must leave no waiting work"
        );
        denied(
            &mut disabled,
            context.user_key,
            full.clone(),
            uploads,
            Code::Unimplemented,
        )
        .await?;
        denied(
            &mut client,
            context.key,
            full.clone(),
            uploads,
            Code::Unauthenticated,
        )
        .await?;
        denied(
            &mut client,
            context.user_key,
            full.clone(),
            &[],
            Code::InvalidArgument,
        )
        .await?;
        denied(
            &mut client,
            context.user_key,
            full.clone(),
            &["invalid".into()],
            Code::InvalidArgument,
        )
        .await?;
        denied(
            &mut client,
            context.user_key,
            full.clone(),
            &[uploads[0].clone(), uploads[0].clone()],
            Code::InvalidArgument,
        )
        .await?;
        denied(
            &mut client,
            unrelated,
            full.clone(),
            uploads,
            Code::NotFound,
        )
        .await?;
        let unknown_conversation = format!(
            "CV{}",
            scope
                .agent_id
                .strip_prefix('A')
                .ok_or("Expected Agent ID")?
        );
        denied(
            &mut client,
            context.user_key,
            OwnerInputPiece {
                conversation_id: Some(unknown_conversation.clone()),
                ..full.clone()
            },
            uploads,
            Code::AlreadyExists,
        )
        .await?;
        let other_target = Some(InputTarget {
            target: Some(Target::SnapshotId("other-source".into())),
        });
        denied(
            &mut client,
            context.user_key,
            OwnerInputPiece {
                target: other_target.clone(),
                ..full.clone()
            },
            uploads,
            Code::FailedPrecondition,
        )
        .await?;
        let unknown_upload = format!(
            "CA{}",
            scope
                .agent_id
                .strip_prefix('A')
                .ok_or("Expected Agent ID")?
        );
        let mut missing = uploads.to_vec();
        missing[0] = unknown_upload;
        let missing = submit(&mut client, context.user_key, full.clone(), &missing)
            .await
            .err()
            .ok_or("Unavailable draft unexpectedly accepted")?;
        let status = missing
            .downcast_ref::<tonic::Status>()
            .ok_or("Expected RPC rejection")?;
        assert_eq!(status.code(), Code::FailedPrecondition);
        assert_eq!(
            status
                .metadata()
                .get("chapchoo-domain-reason")
                .and_then(|reason| reason.to_str().ok()),
            Some("DOMAIN_REASON_ATTACHMENT_RESELECTION_REQUIRED")
        );
        let policy = context
            .store
            .admin_attachment_limits(context.owner, now)
            .await?;
        let tighter = chapchoo_domain::AttachmentLimits {
            count: std::num::NonZeroU64::MIN,
            ..policy
        };
        context
            .store
            .update_attachment_limits(context.owner, tighter, now)
            .await?;
        denied(
            &mut client,
            context.user_key,
            full.clone(),
            &uploads[..2],
            Code::InvalidArgument,
        )
        .await?;
        context
            .store
            .update_attachment_limits(context.owner, policy, now)
            .await?;

        // Split inside a UTF-8 code point. Reordered IDs, target/conversation
        // swaps, and a text-only final piece cannot finish the same assembly.
        let first = OwnerInputPiece {
            content: full.content[..3].to_vec(),
            ..full.clone()
        };
        let rest = OwnerInputPiece {
            content: full.content[3..].to_vec(),
            offset: 3,
            ..full.clone()
        };
        let mut reordered = uploads.to_vec();
        reordered.reverse();
        let key = context.user_key;
        assert!(matches!(
            submit(&mut client, key, first.clone(), uploads).await?,
            Outcome::Uploading(progress) if progress.next_offset == 3
        ));
        denied(
            &mut client,
            key,
            rest.clone(),
            &reordered,
            Code::AlreadyExists,
        )
        .await?;
        denied(
            &mut client,
            key,
            OwnerInputPiece {
                target: other_target,
                ..rest.clone()
            },
            uploads,
            Code::AlreadyExists,
        )
        .await?;
        denied(
            &mut client,
            key,
            OwnerInputPiece {
                conversation_id: Some(unknown_conversation),
                ..rest.clone()
            },
            uploads,
            Code::AlreadyExists,
        )
        .await?;
        assert_eq!(
            client
                .submit_input(authenticated(rest.clone(), key)?)
                .await
                .err()
                .ok_or("Text-only accepted attached final piece")?
                .code(),
            Code::AlreadyExists
        );
        assert_eq!(
            context.store.waiting_conversation_input_frontier().await?,
            frontier
        );
        let computer = context
            .store
            .agent(context.owner, scope.agent_id, now)
            .await?
            .computer;
        assert_eq!(computer.desired, before.desired);
        assert_eq!(computer.current_request_id, before.current_request_id);
        assert_eq!(observe.dispatches.load(Ordering::SeqCst), 0);
        assert_eq!(observe.wakes.load(Ordering::SeqCst), 0);

        let accepted = receipt(submit(&mut client, key, rest, uploads).await?)?;
        // Lower the mutable limit after admission: neither live nor retained
        // exact recovery is a new Send. Reordering must still be denied.
        context
            .store
            .update_attachment_limits(context.owner, tighter, now)
            .await?;
        assert_eq!(
            receipt(submit(&mut client, key, full.clone(), uploads).await?)?,
            accepted
        );
        denied(
            &mut client,
            key,
            full.clone(),
            &reordered,
            Code::AlreadyExists,
        )
        .await?;
        let input = tokio::time::timeout(Duration::from_secs(5), dispatched.recv())
            .await?
            .ok_or("Missing one normal dispatcher claim")?;
        assert_eq!(input.receipt.id, accepted.id);
        assert_eq!(input.receipt.text.as_str(), BODY);
        super::attachment_pickup_wire::exercise(context, scope, uploads, &input).await?;
        assert_eq!(
            receipt(submit(&mut client, key, full.clone(), uploads).await?)?,
            accepted
        );
        denied(&mut client, key, full, &reordered, Code::AlreadyExists).await?;
        assert_eq!(
            context.store.waiting_conversation_input_frontier().await?,
            frontier
        );
        assert_eq!(observe.dispatches.load(Ordering::SeqCst), 1);
        assert_eq!(observe.wakes.load(Ordering::SeqCst), 0);
        Ok(())
    })
    .await
}

async fn submit(
    client: &mut Client,
    key: &str,
    piece: OwnerInputPiece,
    uploads: &[String],
) -> Result<Outcome, TestError> {
    Ok(client
        .submit_attached_input(authenticated(
            OwnerAttachedInputPiece {
                piece: Some(piece),
                upload_ids: uploads.to_vec(),
            },
            key,
        )?)
        .await?
        .into_inner()
        .outcome
        .ok_or("Missing Send outcome")?)
}

async fn denied(
    client: &mut Client,
    key: &str,
    piece: OwnerInputPiece,
    uploads: &[String],
    code: Code,
) -> Result<(), TestError> {
    let request = piece.request_id.clone();
    let error = submit(client, key, piece, uploads)
        .await
        .err()
        .ok_or("Invalid Send succeeded")?;
    assert_eq!(
        error
            .downcast_ref::<tonic::Status>()
            .map(tonic::Status::code),
        Some(code),
        "{request}: {error}"
    );
    Ok(())
}

fn receipt(outcome: Outcome) -> Result<InputAcceptance, TestError> {
    match outcome {
        Outcome::Accepted(value) => Ok(value),
        Outcome::Uploading(_) => Err("Expected committed Send receipt".into()),
    }
}
