use super::*;
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use tokio_stream::wrappers::{ReceiverStream, TcpListenerStream};
use tonic::{Request, Response, Status};
use wire::{
    r#final::Outcome,
    invocation_control::Control,
    invocation_observation::Observation,
    server_tools_server::{ServerTools, ServerToolsServer},
};

#[derive(Default)]
struct Peer {
    opened: AtomicUsize,
    commits: Arc<AtomicUsize>,
}

#[tonic::async_trait]
impl ServerTools for Peer {
    type InvokeStream = ReceiverStream<Result<wire::InvocationObservation, Status>>;
    type PrepareExternalStream = tokio_stream::Empty<Result<wire::ExternalCatalogFrame, Status>>;

    async fn catalog(
        &self,
        _: Request<wire::CatalogRequest>,
    ) -> Result<Response<wire::CatalogResponse>, Status> {
        let mut response = Response::new(wire::CatalogResponse {
            catalog_json: chapchoo_service::ConversationToolBackend::catalog_definition()
                .map_err(|_| Status::internal("Fixture catalogue unavailable"))?,
        });
        response.metadata_mut().insert(
            wire::ATTACHMENT_SEND_METADATA,
            tonic::metadata::MetadataValue::from_static("1"),
        );
        Ok(response)
    }

    async fn invoke(
        &self,
        request: Request<tonic::Streaming<wire::InvocationControl>>,
    ) -> Result<Response<Self::InvokeStream>, Status> {
        let mut input = request.into_inner();
        let Some(Control::SubmitAttachment(submit)) =
            input.message().await?.and_then(|m| m.control)
        else {
            return Err(Status::invalid_argument("Expected attachment Submit only"));
        };
        self.opened.fetch_add(1, Ordering::AcqRel);
        if !matches!(submit.originals.as_slice(), [card] if card.display_name == "card.txt"
            && card.size_bytes == 4 && !card.needs_preview && card.file_identity == [1])
            || !submit.scope.is_some_and(|scope| {
                scope.agent_id == "agent"
                    && scope.conversation_id == "conversation"
                    && scope
                        .source
                        .is_some_and(|source| source.connection_id == "connection")
            })
            || !submit.launch.is_some_and(|launch| {
                launch.operation_id == "operation"
                    && launch.execution_id == "execution"
                    && launch.target.is_some_and(|target| {
                        target.snapshot_id == "snapshot" && target.native_session_id == "native"
                    })
            })
        {
            return Err(Status::invalid_argument("Unexpected publication binding"));
        }
        let result = match submit.send_arguments_json.as_slice() {
            br#"{"action":"finish","message":"unchanged  body"}"# => Ok(Observation::Final(wire::Final {
                outcome: Some(Outcome::ResultJson(
                    br#"{"content":[],"isError":false,"structuredContent":{"message_id":"fixture-receipt"}}"#.to_vec(),
                )),
            })),
            br#"{"action":"finish","message":"lost response"}"# => {
                Err(Status::unavailable("Fixture response lost after commit"))
            }
            _ => return Err(Status::invalid_argument("Send arguments changed")),
        };
        let observe = |observation| wire::InvocationObservation {
            observation: Some(observation),
        };
        let (sender, receiver) = tokio::sync::mpsc::channel(2);
        let token =
            BearerSecret::generate().map_err(|_| Status::internal("Fixture token unavailable"))?;
        sender
            .try_send(Ok(observe(Observation::AttachmentStarted(
                wire::PreviewIngress {
                    invocation: token.expose().into(),
                },
            ))))
            .map_err(|_| Status::internal("Fixture stream unavailable"))?;
        let commits = self.commits.clone();
        tokio::spawn(async move {
            let commit = tokio::time::timeout(Duration::from_secs(3), input.message()).await;
            if matches!(commit, Ok(Ok(Some(frame))) if matches!(frame.control, Some(Control::CommitAttachment(()))))
            {
                commits.fetch_add(1, Ordering::AcqRel);
                let _ = sender.send(result.map(observe)).await;
            }
        });
        Ok(Response::new(ReceiverStream::new(receiver)))
    }

    async fn confirm_external_reuse(
        &self,
        _: Request<wire::ExternalReuse>,
    ) -> Result<Response<wire::ExternalReuseObservation>, Status> {
        Err(Status::unimplemented("Fixture"))
    }
    async fn inspect_git_hub_computer(
        &self,
        _: tonic::Request<chapchoo_protocol::server_tools::GitHubComputerInspection>,
    ) -> Result<
        tonic::Response<chapchoo_protocol::server_tools::GitHubComputerInspectionResult>,
        tonic::Status,
    > {
        Err(tonic::Status::unimplemented(
            "GitHub Computer inspection is outside this fixture",
        ))
    }

    async fn release_git_hub_computer_credential(
        &self,
        _: tonic::Request<chapchoo_protocol::server_tools::GitHubComputerCredentialRequest>,
    ) -> Result<
        tonic::Response<chapchoo_protocol::server_tools::GitHubComputerCredential>,
        tonic::Status,
    > {
        Err(tonic::Status::unimplemented(
            "GitHub Computer credentials are outside this fixture",
        ))
    }

    async fn prepare_external(
        &self,
        _: Request<wire::ExternalPreparation>,
    ) -> Result<Response<Self::PrepareExternalStream>, Status> {
        Err(Status::unimplemented("Fixture"))
    }
    async fn invoke_external(
        &self,
        _: Request<wire::ExternalInvocation>,
    ) -> Result<Response<wire::Final>, Status> {
        Err(Status::unimplemented("Fixture"))
    }
}

#[tokio::test]
async fn card_publication_observes_one_commit_without_replaying_a_lost_result()
-> Result<(), AppError> {
    crate::test_support::scope(async |fixture| {
        let peer = Arc::new(Peer::default());
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = listener.local_addr()?;
        let stop = fixture.shutdown();
        let service = ServerToolsServer::from_arc(peer.clone());
        fixture.server(async move {
            tonic::transport::Server::builder()
                .add_service(service)
                .serve_with_incoming_shutdown(TcpListenerStream::new(listener), async {
                    let _ = stop.await;
                })
                .await
        });
        let key = BearerSecret::generate()?;
        let route = CurrentRoute::default();
        route.update(
            tonic::transport::Endpoint::from_shared(format!("http://{address}"))?
                .connect()
                .await?,
            CaptureSource {
                session_id: "session".into(),
                control_id: "control".into(),
                connection_id: "connection".into(),
            },
            &key,
        )?;
        let ordering = ordering::Ordering::default();
        let owner = ordering.open(NativeAuthenticationBinding {
            agent_id: "agent".into(),
            conversation_id: "conversation".into(),
            operation_id: "operation".into(),
            execution_id: "execution".into(),
            authentication_id: "authentication".into(),
            source: [1; 24],
        });
        owner.bind_verified_target(NativeTextTarget {
            snapshot: SnapshotId::parse("snapshot".into())?,
            native_session: NativeConversationId::parse("native".into())?,
        });
        let temporary = tempfile::tempdir()?;
        let storage = NativeStorage::open(&temporary.path().canonicalize()?)?;
        std::fs::write(storage.workspace().join("card.txt"), b"card")?;
        std::fs::write(storage.workspace().join("damaged"), b"\x89PNG\r\n\x1a\n")?;
        let files = AgentFiles::new(
            &storage,
            Arc::new(|_, _| {
                Ok(chapchoo_rpc::StagedOriginalIdentity {
                    kind: "test-only".into(),
                    volume: vec![2],
                    file: vec![1],
                })
            }),
        )?;
        let (catalog, supported, hangup) = rpc::catalog(
            &route.snapshot()?,
            &Recipient {
                agent_id: "agent".into(),
                conversation_id: "conversation".into(),
            },
        )
        .await?;
        assert!(supported);
        assert!(!hangup);
        let mut state = State::new(
            route,
            Recipient {
                agent_id: "agent".into(),
                conversation_id: "conversation".into(),
            },
            owner.clone(),
            key,
            CancellationToken::new(),
            catalog,
            None,
        );
        state.agent_files = Some(files);
        let call = |receipts, file: &str, args: &[u8]| {
            invoke(
                &state,
                Arc::new(handler::Cancel::default()),
                receipts,
                args.to_vec(),
                vec![file.into()],
            )
        };
        let positive = br#"{"action":"finish","message":"unchanged  body"}"#;
        assert!(call(owner.snapshot()?, "damaged", positive).await.is_err());
        assert_eq!(peer.opened.load(Ordering::Acquire), 0);
        let result = call(owner.snapshot()?, "card.txt", positive).await?;
        assert_eq!(
            result.structured_content.ok_or("Missing fixture receipt")?["message_id"],
            "fixture-receipt"
        );
        assert!(
            call(
                owner.snapshot()?,
                "card.txt",
                br#"{"action":"finish","message":"lost response"}"#
            )
            .await
            .is_err_and(|error| error.message.contains("may have occurred"))
        );
        assert_eq!(peer.opened.load(Ordering::Acquire), 2);
        assert_eq!(peer.commits.load(Ordering::Acquire), 2);
        Ok(())
    })
    .await
}
