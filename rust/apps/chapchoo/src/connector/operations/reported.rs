use super::*;
use chapchoo_harness::{
    NativeAnswerObservation, NativePromptAcceptance, NativeReportedOperation, NativeStopObservation,
};
impl Publication {
    pub(super) fn record(&mut self, mut pending: Pending, result: Result<bool, tonic::Status>) {
        match result {
            Ok(recorded) => {
                if recorded
                    && matches!(&pending.0, Report::Input(report) if matches!(
                        report.result, Some(c::input_report::Result::InsertedNativeMessageId(_) | c::input_report::Result::Steered(()))
                    ))
                    && let Some(ticket) = pending.1.ordering.as_mut()
                {
                    ticket.recorded();
                }
                self.settled.push(pending);
            }
            // A refused report is not a durable acknowledgement. Drop only
            // the report owner; native facts still fence later stale dispatch.
            Err(error)
                if matches!(
                    error.code(),
                    tonic::Code::NotFound
                        | tonic::Code::AlreadyExists
                        | tonic::Code::Aborted
                        | tonic::Code::FailedPrecondition
                ) => {}
            Err(_) => self.failed.push(pending),
        }
    }
}
impl Report {
    pub(super) fn native_report(&self) -> Result<NativeReportedOperation, AppError> {
        Ok(match self {
            Self::Input(report) => NativeReportedOperation::Input {
                id: report
                    .command
                    .as_ref()
                    .ok_or("Input report command is absent")?
                    .operation_id
                    .clone(),
                result: match report
                    .result
                    .as_ref()
                    .ok_or("Input report result is absent")?
                {
                    c::input_report::Result::InsertedNativeMessageId(id) => {
                        NativePromptAcceptance::Inserted {
                            native_message_id: id.clone(),
                        }
                    }
                    c::input_report::Result::Steered(()) => NativePromptAcceptance::Steered,
                    c::input_report::Result::Failed(()) => NativePromptAcceptance::Failed,
                    c::input_report::Result::AttemptError(()) => {
                        return Err("Queue attempt error has no known native result".into());
                    }
                },
            },
            Self::Stop(report) => NativeReportedOperation::Stop {
                id: report
                    .command
                    .as_ref()
                    .ok_or("Stop report command is absent")?
                    .operation_id
                    .clone(),
                result: if report.cancel_published {
                    NativeStopObservation::CancelPublished
                } else {
                    NativeStopObservation::Rejected
                },
            },
            Self::Answer(report) => NativeReportedOperation::Answer {
                id: report
                    .command
                    .as_ref()
                    .ok_or("Answer report command is absent")?
                    .operation_id
                    .clone(),
                result: if report.responder_accepted {
                    NativeAnswerObservation::ResponderAccepted
                } else {
                    NativeAnswerObservation::Rejected
                },
            },
            Self::Setup(report) => NativeReportedOperation::Setup {
                id: report.operation_id.clone(),
                result: match report
                    .result
                    .as_ref()
                    .ok_or("Setup report result is absent")?
                {
                    c::setup_report::Result::Ready(target) => {
                        NativeSetupObservation::Ready(NativeTextTarget {
                            snapshot: SnapshotId::parse(target.snapshot_id.clone())?,
                            native_session: NativeConversationId::parse(
                                target.native_session_id.clone(),
                            )?,
                        })
                    }
                    c::setup_report::Result::Failed(failure) => {
                        NativeSetupObservation::Failed(match c::SetupFailure::try_from(*failure)? {
                            c::SetupFailure::NotAdmitted => NativeSetupFailure::NotAdmitted,
                            c::SetupFailure::BeforeNativeLaunch => {
                                match c::CodexLaunchFailure::try_from(report.codex_launch_failure)?
                                {
                                    c::CodexLaunchFailure::Unspecified => {
                                        NativeSetupFailure::BeforeNativeLaunch
                                    }
                                    c::CodexLaunchFailure::SpawnFailed => {
                                        NativeSetupFailure::CodexSpawnFailed
                                    }
                                    c::CodexLaunchFailure::ExecutableMissing => {
                                        NativeSetupFailure::CodexExecutableMissing
                                    }
                                }
                            }
                            c::SetupFailure::NativeRejected => NativeSetupFailure::NativeRejected,
                            c::SetupFailure::SourceUnavailable => {
                                NativeSetupFailure::SourceUnavailable
                            }
                            c::SetupFailure::RetirementUnknown => {
                                NativeSetupFailure::RetirementUnknown
                            }
                            c::SetupFailure::Unspecified => {
                                return Err("Known setup report result is absent".into());
                            }
                        })
                    }
                },
            },
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn replacement_route_recovers_setup_without_reopening_preparation() -> Result<(), AppError>
    {
        let temporary = tempfile::tempdir()?;
        let native = chapchoo_harness::NativeOwner::new(chapchoo_harness::NativeStorage::open(
            temporary.path(),
        )?)?;
        let mut operations = Operations::new(native.handle());
        // The peer cannot serve a setup check or preparation inputs. Recovery
        // must work from the retained local fact, not a new RPC or setup.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let channel =
            tonic::transport::Endpoint::from_shared(format!("http://{}", listener.local_addr()?))?
                .connect_timeout(std::time::Duration::from_millis(100))
                .connect_lazy();
        let key = BearerSecret::generate()?;
        let first = c::CaptureSource {
            session_id: "session".into(),
            control_id: "control".into(),
            connection_id: "first".into(),
        };
        let next = c::CaptureSource {
            connection_id: "next".into(),
            ..first.clone()
        };
        let command = c::SetupCommand {
            expires_at: None,
            operation_id: "setup".into(),
            agent_id: "agent".into(),
            conversation_id: "conversation".into(),
            supply: Some(c::HarnessSupply {
                choice: Some(c::harness_supply::Choice::Managed(())),
            }),
            context: Some(c::setup_command::Context::Initial(
                c::InitialNativeContext {
                    allow_fresh: false,
                    require_retained_source: true,
                },
            )),
        };
        let lease = operations.tool_route(channel.clone(), first.clone(), &key, false)?;
        let old_route = operations
            .tools_route
            .setup_route(&first)
            .ok_or("Missing fixture route")?;
        let authentication = super::super::super::authentication::Authentication::new(
            channel.clone(),
            first.clone(),
            &key,
            &command,
        )?;
        let scope = chapchoo_harness::NativeToolScope {
            agent_id: command.agent_id.clone(),
            conversation_id: command.conversation_id.clone(),
        };
        let tools = super::super::super::server_tools::Provider::new(
            operations.tools_route.clone(),
            scope.clone(),
            operations.ordering.clone(),
        )
        .with_setup_route(old_route.clone(), first.connection_id.clone());
        let setup = NativeSetupRequest {
            operation_id: command.operation_id.clone(),
            scope,
            supply: HarnessSupply::Managed,
            intent: NativeSetupIntent::Initial {
                allow_fresh: false,
                require_retained_source: true,
            },
        };
        let rx = native.handle().admit_setup_with_authentication(
            NativeSetupOperation {
                operation_id: setup.operation_id.clone(),
                scope: setup.scope.clone(),
                supply: setup.supply.clone(),
                intent: setup.intent.clone(),
                instructions: Default::default(),
                tool_catalog: Vec::new(),
                github_profile: Default::default(),
            },
            Arc::new(authentication),
            Arc::new(tools),
            tokio::time::Instant::now() + std::time::Duration::from_secs(300),
        )?;
        let outcome = NativeSetupObservation::Failed(NativeSetupFailure::SourceUnavailable);
        assert_eq!(rx.await??, outcome);
        // The original result never made it to Control.
        drop(lease);
        let _replacement = operations.tool_route(channel.clone(), next.clone(), &key, false)?;
        assert!(!old_route.is_open());
        let mut changed = command.clone();
        changed.context = Some(c::setup_command::Context::Initial(
            c::InitialNativeContext {
                allow_fresh: true,
                require_retained_source: false,
            },
        ));
        assert!(operations.setup(changed, channel.clone(), next.clone(), &key)?);
        assert!(
            operations
                .tasks
                .join_next()
                .await
                .ok_or("Missing conflict task")??
                .is_none()
        );
        assert!(operations.setup(command, channel, next, &key)?);
        let (report, _permit) = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            operations.tasks.join_next(),
        )
        .await?
        .ok_or("Missing setup recovery task")??
        .ok_or("Missing original report")?;
        let wrong = NativeReportedOperation::Setup {
            id: setup.operation_id.clone(),
            result: NativeSetupObservation::Failed(NativeSetupFailure::BeforeNativeLaunch),
        };
        assert!(native.handle().admit_reported(wrong)?.await?.is_err());
        let recovered = native.handle().setup_observation(setup.clone()).await?;
        assert_eq!(recovered.outcome, outcome);
        assert_eq!(
            recovered.connection_id.as_deref(),
            Some(first.connection_id.as_str())
        );
        native
            .handle()
            .admit_reported(report.native_report()?)?
            .await??;
        assert_eq!(
            native.handle().setup_observation(setup).await?.outcome,
            NativeSetupObservation::Unseen
        );
        operations.finish().await?;
        assert_eq!(
            native.finish().await?,
            chapchoo_harness::Retirement::NoNativeStarted
        );
        Ok(())
    }

    #[tokio::test]
    async fn failed_stop_report_does_not_overtake_waiting_answer() -> Result<(), AppError> {
        let temporary = tempfile::tempdir()?;
        let native = chapchoo_harness::NativeOwner::new(chapchoo_harness::NativeStorage::open(
            temporary.path(),
        )?)?;
        let mut operations = Operations::new(native.handle());
        let stop = operations
            .admit(leases::Kind::Stop, "original-stop")?
            .ok_or("Missing Stop permit")?;
        let answer = operations
            .admit(leases::Kind::Answer, "independent-answer")?
            .ok_or("Missing Answer permit")?;
        operations
            .pending
            .extend([(Report::Answer(c::AnswerReport::default()), answer)]);
        let mut attempted = Publication::default();
        attempted.record(
            (Report::Stop(c::StopReport::default()), stop),
            Err(tonic::Status::unavailable(
                "Fixture lost report acknowledgement",
            )),
        );
        let completed = operations.publishing.spawn(std::future::ready(attempted));
        tokio::time::timeout(Duration::from_secs(5), async {
            while !completed.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await?;
        operations.publish(
            tonic::transport::Endpoint::from_static("http://127.0.0.1:1").connect_lazy(),
            c::CaptureSource::default(),
            &BearerSecret::generate()?,
        )?;
        // Inspect the real publisher's selection before polling its I/O.
        assert_eq!(operations.pending.len(), 1);
        assert!(
            operations
                .pending
                .iter()
                .all(|(report, _)| matches!(report, Report::Stop(_)))
        );
        assert!(
            operations
                .admit(leases::Kind::Stop, "original-stop")?
                .is_none()
        );
        assert!(
            operations
                .admit(leases::Kind::Answer, "independent-answer")?
                .is_none()
        );
        // The fixture publisher has no receiving endpoint or native effect.
        operations.publishing.shutdown().await;
        operations.finish().await?;
        native.finish().await?;
        Ok(())
    }

    #[tokio::test]
    async fn input_report_retry_holds_invocation_until_ordered_closure() -> Result<(), AppError> {
        let temporary = tempfile::tempdir()?;
        let native = chapchoo_harness::NativeOwner::new(chapchoo_harness::NativeStorage::open(
            temporary.path(),
        )?)?;
        let mut operations = Operations::new(native.handle());
        let id = "consumed-input";
        let mut permit = operations
            .admit(leases::Kind::Input, id)?
            .ok_or("Missing permit")?;
        let binding = chapchoo_harness::NativeAuthenticationBinding {
            agent_id: "agent".into(),
            conversation_id: "conversation".into(),
            operation_id: "setup".into(),
            execution_id: "execution".into(),
            authentication_id: "authentication".into(),
            source: [1; 24],
        };
        let owner = operations.ordering.open(binding.clone());
        permit.ordering = Some(operations.ordering.begin(&binding, id)?);
        let mut waiting = std::pin::pin!(owner.snapshot()?.ready());
        let report = Report::Input(c::InputReport {
            source: None,
            command: Some(c::InputCommand {
                publication: None,
                agent_id: "agent".into(),
                conversation_id: "conversation".into(),
                operation_id: id.into(),
                target: Some(c::NativeTarget {
                    snapshot_id: "source".into(),
                    native_session_id: "native".into(),
                }),
            }),
            result: Some(c::input_report::Result::Steered(())),
        });
        let mut publication = Publication::default();
        publication.record(
            (report, permit),
            Err(tonic::Status::unavailable("Lost ACK")),
        );
        assert!(publication.settled.is_empty());
        assert!(
            std::future::Future::poll(
                waiting.as_mut(),
                &mut std::task::Context::from_waker(std::task::Waker::noop())
            )
            .is_pending()
        );
        assert!(operations.admit(leases::Kind::Input, id)?.is_none());
        let retry = publication.failed.pop().ok_or("Missing report retry")?;
        publication.record(retry, Ok(true));
        waiting.await?;
        operations.settled.extend(publication.settled);
        assert!(operations.admit(leases::Kind::Input, id)?.is_none());
        // Only the command-checking loop can order registry release. An
        // already absent native fact is also an idempotent closure.
        operations.publish(
            tonic::transport::Endpoint::from_static("http://127.0.0.1:1").connect_lazy(),
            c::CaptureSource::default(),
            &BearerSecret::generate()?,
        )?;
        assert!(operations.admit(leases::Kind::Input, id)?.is_none());
        assert!(
            operations
                .releasing
                .join_next()
                .await
                .ok_or("Missing release")??
                .is_none()
        );
        assert!(operations.admit(leases::Kind::Input, id)?.is_some());
        operations.finish().await?;
        native.finish().await?;
        Ok(())
    }

    #[tokio::test]
    async fn deleted_input_closure_does_not_acknowledge_a_user_receipt() -> Result<(), AppError> {
        let temporary = tempfile::tempdir()?;
        let native = chapchoo_harness::NativeOwner::new(chapchoo_harness::NativeStorage::open(
            temporary.path(),
        )?)?;
        let operations = Operations::new(native.handle());
        let binding = chapchoo_harness::NativeAuthenticationBinding {
            agent_id: "agent".into(),
            conversation_id: "conversation".into(),
            operation_id: "setup".into(),
            execution_id: "execution".into(),
            authentication_id: "authentication".into(),
            source: [1; 24],
        };
        let owner = operations.ordering.open(binding.clone());
        let mut permit = operations
            .admit(leases::Kind::Input, "deleted")?
            .ok_or("Missing permit")?;
        permit.ordering = Some(operations.ordering.begin(&binding, "deleted")?);
        let mut waiting = std::pin::pin!(owner.snapshot()?.ready());
        let mut publication = Publication::default();
        publication.record(
            (
                Report::Input(c::InputReport {
                    source: None,
                    command: Some(c::InputCommand {
                        publication: None,
                        operation_id: "deleted".into(),
                        ..Default::default()
                    }),
                    result: Some(c::input_report::Result::Steered(())),
                }),
                permit,
            ),
            Ok(false),
        );
        assert!(
            std::future::Future::poll(
                waiting.as_mut(),
                &mut std::task::Context::from_waker(std::task::Waker::noop())
            )
            .is_pending(),
            "A closure ACK must not open publication"
        );
        drop(publication);
        assert!(waiting.await.is_err());
        assert!(operations.ordering.begin(&binding, "manual-retry").is_ok());
        operations.finish().await?;
        native.finish().await?;
        Ok(())
    }
    #[tokio::test]
    async fn refused_publication_never_releases_known_native_facts() -> Result<(), AppError> {
        let temporary = tempfile::tempdir()?;
        let native = chapchoo_harness::NativeOwner::new(chapchoo_harness::NativeStorage::open(
            temporary.path(),
        )?)?;
        let mut operations = Operations::new(native.handle());
        assert!(operations.stop(c::StopCommand {
            conversation_id: "conversation".into(),
            operation_id: "operation".into(),
            target: Some(c::WorkTarget {
                source: Some(c::NativeTarget {
                    snapshot_id: "snapshot".into(),
                    native_session_id: "native".into(),
                }),
                work_id: "work".into()
            }),
        })?);
        let pending = operations
            .tasks
            .join_next()
            .await
            .ok_or("Missing native task")??
            .ok_or("Missing known native result")?;
        let mut publication = Publication::default();
        publication.record(
            pending,
            Err(tonic::Status::failed_precondition(
                "Fixture route withdrawal",
            )),
        );
        assert!(publication.settled.is_empty());
        assert!(publication.failed.is_empty());
        let changed = chapchoo_harness::NativeWorkTarget {
            snapshot: SnapshotId::parse("snapshot".into())?,
            native_session: NativeConversationId::parse("native".into())?,
            work_id: "later-work".into(),
        };
        assert!(matches!(
            native
                .handle()
                .admit_stop("operation".into(), changed)?
                .await?,
            Err(chapchoo_harness::Error::OperationConflict)
        ));
        operations.finish().await?;
        native.finish().await?;
        Ok(())
    }
}
