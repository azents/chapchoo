//! Connection-scoped provisional ownership. Admission is not staging success.

use super::{AppError, BearerSecret, CancellationToken, Channel, Duration, wire};
use chapchoo_harness::ContinuationRoute;
use chapchoo_protocol::conversations::{
    AttachmentPickupRequest, CaptureSource, StagedInputAttachment,
};
use chapchoo_rpc::{AttachmentStagingClient, StagedInput, StagedInputBody, StagedNativePrompt};
use std::{path::PathBuf, sync::Arc};
use tokio::{sync::Semaphore, task::JoinHandle, time::Instant};

pub(super) struct AttachmentStages {
    workspace: PathBuf,
    body_capacity: Arc<Semaphore>,
    slot: Option<Stage>,
}

pub(super) struct StageAdmission<'a> {
    pub(super) execution_id: &'a str,
    pub(super) command_deadline: Instant,
    // Separately bounded work once the command is admitted.
    pub(super) transfer_window: Duration,
    pub(super) generation: ContinuationRoute,
}

struct Stage {
    scope: StageScope,
    withdrawn: CancellationToken,
    expires: Instant,
    job: StageJob,
}

struct StageScope {
    call: wire::CallIdentity,
    forward_call: Option<wire::CallIdentity>,
    pickup: AttachmentPickupRequest,
    execution_id: String,
    generation: ContinuationRoute,
}

impl StageScope {
    fn matches(
        &self,
        observation: &wire::ObserveStagedAttachments,
        source: &CaptureSource,
        route: (&str, &ContinuationRoute),
    ) -> bool {
        let (execution, generation) = route;
        self.generation.same_generation(generation)
            && self.generation.is_open()
            && self.call.call_id == observation.stage_call_id
            && self.pickup.source.as_ref() == Some(source)
            && self.execution_id == execution
            && observation.stage.as_ref().is_some_and(|stage| {
                stage.claim_id == self.pickup.claim_id && stage.input == self.pickup.operation
            })
    }
}

enum StageJob {
    Running(JoinHandle<Result<StagedInput, AppError>>),
    // Do not release the one-set budget while verified provisional bytes exist.
    Verified(VerifiedFiles<StagedInput>),
    Preparing(JoinHandle<Result<Option<PreparedFiles>, AppError>>),
    Prepared(PreparedFiles),
    Cleaning(JoinHandle<std::io::Result<()>>),
}

/// Moving the files to a preflight job is irreversible for this stage.
struct VerifiedFiles<T>(Option<T>);
impl<T> VerifiedFiles<T> {
    fn checkout(&mut self) -> Option<T> {
        self.0.take()
    }
}

struct PreparedFiles {
    files: StagedInput,
    // Retain the budget through the lifetime of the prepared native input.
    prompt: StagedNativePrompt,
}

impl AttachmentStages {
    pub(super) fn new(workspace: PathBuf, body_capacity: Arc<Semaphore>) -> Self {
        Self {
            workspace,
            body_capacity,
            slot: None,
        }
    }

    pub(super) fn admit(
        &mut self,
        identity: Option<&wire::CallIdentity>,
        stage: wire::StageInputAttachments,
        source: CaptureSource,
        key: &BearerSecret,
        channel: Channel,
        admission: StageAdmission<'_>,
    ) -> Result<bool, AppError> {
        let (Some(call), Some(operation)) = (identity, stage.input) else {
            return Ok(false);
        };
        let now = Instant::now();
        let Some(expires) = now.checked_add(admission.transfer_window) else {
            return Ok(false);
        };
        if self.slot.is_some()
            || !admission.generation.is_open()
            || now >= admission.command_deadline
            || now >= expires
            || call.connection_id != source.connection_id
            || stage.claim_id.is_empty()
            || operation.target.is_none()
        {
            return Ok(false);
        }
        let mut client = AttachmentStagingClient::new(channel);
        let pickup = AttachmentPickupRequest {
            source: Some(source),
            operation: Some(operation),
            claim_id: stage.claim_id,
        };
        let key = BearerSecret::parse(key.expose().to_owned())?;
        let workspace = self.workspace.clone();
        let withdrawn = CancellationToken::new();
        let effect = withdrawn.clone();
        let scope = StageScope {
            call: call.clone(),
            forward_call: None,
            pickup: pickup.clone(),
            execution_id: admission.execution_id.into(),
            generation: admission.generation,
        };
        let job = tokio::spawn(async move {
            if Instant::now() >= expires || effect.is_cancelled() {
                return Err("Attachment staging window expired or was withdrawn".into());
            }
            // The workspace belongs to NativeStorage, never a caller-supplied
            // path. Refuse a redirected workspace before creating entries.
            if tokio::fs::canonicalize(&workspace).await? != workspace {
                return Err("Attachment workspace no longer matches native storage".into());
            }
            Ok(client
                .stage_on_route(pickup, &key, &workspace, expires, &effect)
                .await?)
        });
        self.slot = Some(Stage {
            scope,
            withdrawn,
            expires,
            job: StageJob::Running(job),
        });
        Ok(true)
    }

    /// A result contains measured metadata only, never paths or file bytes.
    pub(super) fn observe(
        &self,
        observation: &wire::ObserveStagedAttachments,
        source: &CaptureSource,
        route: (&str, &ContinuationRoute),
    ) -> Option<wire::StagedAttachmentSet> {
        let stage = self.slot.as_ref()?;
        if stage.withdrawn.is_cancelled()
            || stage.expires <= Instant::now()
            || !stage.scope.matches(observation, source, route)
        {
            return None;
        }
        let StageJob::Verified(VerifiedFiles(Some(files))) = &stage.job else {
            return None;
        };
        Some(wire::StagedAttachmentSet {
            stage_call_id: stage.scope.call.call_id.clone(),
            members: files
                .attachments()
                .map(|(id, _, _, size_bytes, sha256)| StagedInputAttachment {
                    attachment_id: id.into(),
                    size_bytes,
                    sha256: sha256.to_vec(),
                })
                .collect(),
        })
    }

    /// Local preflight only. No native effect or receipt follows here until
    /// original identity has been qualified by the native caller.
    pub(super) fn prepare_forward(
        &mut self,
        forward: wire::ForwardStagedAttachments,
        source: &CaptureSource,
        scope: (&wire::CallIdentity, &str, Instant, &ContinuationRoute),
        channel: Channel,
        key: &BearerSecret,
    ) -> Result<(), AppError> {
        let (call, execution, deadline, generation) = scope;
        let observation = wire::ObserveStagedAttachments {
            stage_call_id: forward.stage_call_id,
            stage: forward.stage,
        };
        let Some(stage) = &mut self.slot else {
            return Ok(());
        };
        let deadline = deadline.min(stage.expires);
        if stage.withdrawn.is_cancelled()
            || deadline <= Instant::now()
            || call.connection_id != stage.scope.call.connection_id
            || call.request_id != stage.scope.call.request_id
            || !stage
                .scope
                .matches(&observation, source, (execution, generation))
        {
            return Ok(());
        }
        let StageJob::Verified(files) = &mut stage.job else {
            return Ok(());
        };
        let credential = BearerSecret::parse(key.expose().to_owned())?;
        let pickup = stage.scope.pickup.clone();
        let Some(target) = pickup
            .operation
            .as_ref()
            .and_then(|operation| operation.target.as_ref())
        else {
            return Ok(());
        };
        let thread =
            chapchoo_domain::NativeConversationId::parse(target.native_session_id.clone())?;
        let withdrawn = stage.withdrawn.clone();
        let generation = stage.scope.generation.clone();
        let capacity = self.body_capacity.clone();
        let Some(files) = files.checkout() else {
            return Ok(());
        };
        stage.scope.forward_call = Some(call.clone());
        stage.expires = deadline;
        stage.job = StageJob::Preparing(tokio::spawn(async move {
            let prepared = async {
                let body = StagedInputBody::pull(
                    channel,
                    &credential,
                    &pickup,
                    &observation.stage_call_id,
                    capacity.clone(),
                    deadline,
                    &withdrawn,
                )
                .await?;
                let prompt = files.native_prompt(
                    body.as_str(),
                    chapchoo_harness::MAX_NATIVE_INPUT_FRAME_BYTES,
                    capacity,
                )?;
                drop(body);
                chapchoo_harness::check_codex_attachment_prompt_budget(&thread, prompt.as_str())?;
                files.revalidate(deadline, &withdrawn).await?;
                if !generation.is_open() {
                    return Err("Attachment stage connection was withdrawn".into());
                }
                Ok::<StagedNativePrompt, AppError>(prompt)
            }
            .await;
            match prepared {
                Ok(prompt) => Ok(Some(PreparedFiles { files, prompt })),
                Err(_) => {
                    tokio::task::spawn_blocking(move || files.discard()).await??;
                    Ok(None)
                }
            }
        }));
        Ok(())
    }

    pub(super) fn withdraw(&self) {
        if let Some(stage) = &self.slot {
            stage.withdrawn.cancel();
        }
    }

    pub(super) fn cancel_call(&self, call: Option<&wire::CallIdentity>) {
        if let Some(stage) = &self.slot
            && call.is_some_and(|call| {
                *call == stage.scope.call || Some(call) == stage.scope.forward_call.as_ref()
            })
        {
            stage.withdrawn.cancel();
        }
    }

    pub(super) async fn sweep(&mut self) -> Result<(), AppError> {
        if self.slot.as_ref().is_some_and(|stage| {
            stage.expires <= Instant::now() || !stage.scope.generation.is_open()
        }) {
            self.withdraw();
        }
        self.settle(false).await
    }

    pub(super) async fn finish(mut self) -> Result<(), AppError> {
        self.withdraw();
        self.settle(true).await
    }

    async fn settle(&mut self, drain: bool) -> Result<(), AppError> {
        let Some(Stage {
            scope,
            withdrawn,
            expires,
            job,
        }) = self.slot.take()
        else {
            return Ok(());
        };
        let (files, prompt) = match job {
            StageJob::Running(job) if drain || job.is_finished() => match job.await? {
                Ok(files) => (files, None),
                // No stage is available. This does not settle any Send result.
                Err(_) => return Ok(()),
            },
            StageJob::Verified(VerifiedFiles(Some(files))) => (files, None),
            StageJob::Verified(VerifiedFiles(None)) => return Ok(()),
            StageJob::Preparing(job) if drain || job.is_finished() => match job.await?? {
                Some(prepared) => (prepared.files, Some(prepared.prompt)),
                None => return Ok(()),
            },
            StageJob::Prepared(prepared) => (prepared.files, Some(prepared.prompt)),
            StageJob::Cleaning(job) if drain || job.is_finished() => {
                job.await??;
                return Ok(());
            }
            job @ (StageJob::Running(_) | StageJob::Preparing(_) | StageJob::Cleaning(_)) => {
                self.slot = Some(Stage {
                    scope,
                    withdrawn,
                    expires,
                    job,
                });
                return Ok(());
            }
        };
        let job = if withdrawn.is_cancelled() || expires <= Instant::now() {
            let cleanup = tokio::task::spawn_blocking(move || files.discard());
            if drain {
                cleanup.await??;
                return Ok(());
            }
            StageJob::Cleaning(cleanup)
        } else if let Some(prompt) = prompt {
            StageJob::Prepared(PreparedFiles { files, prompt })
        } else {
            StageJob::Verified(VerifiedFiles(Some(files)))
        };
        self.slot = Some(Stage {
            scope,
            withdrawn,
            expires,
            job,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn expired_stage_command_cannot_occupy_the_transfer_slot() -> Result<(), AppError> {
        let workspace = tempfile::tempdir()?;
        let route = chapchoo_harness::ContinuationRouteLease::open();
        let mut stages =
            AttachmentStages::new(workspace.path().into(), Arc::new(Semaphore::new(32)));
        let channel = tonic::transport::Endpoint::from_static("http://127.0.0.1:1").connect_lazy();
        let key = BearerSecret::generate()?;
        let admitted = stages.admit(
            Some(&wire::CallIdentity {
                connection_id: "route".into(),
                ..Default::default()
            }),
            wire::StageInputAttachments {
                input: Some(chapchoo_protocol::conversations::InputCommand {
                    target: Some(Default::default()),
                    ..Default::default()
                }),
                claim_id: "claim".into(),
            },
            CaptureSource {
                connection_id: "route".into(),
                ..Default::default()
            },
            &key,
            channel,
            StageAdmission {
                execution_id: "execution",
                command_deadline: Instant::now(),
                transfer_window: Duration::from_secs(10),
                generation: route.route(),
            },
        )?;
        assert!(!admitted);
        assert!(stages.slot.is_none());
        assert_eq!(std::fs::read_dir(workspace.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn verified_files_transfer_to_preflight_only_once() {
        let mut verified = VerifiedFiles(Some("owned stage"));
        assert_eq!(verified.checkout(), Some("owned stage"));
        assert_eq!(verified.checkout(), None);
    }

    #[test]
    fn stage_observation_cannot_follow_a_replacement_route_or_claim() -> Result<(), AppError> {
        use chapchoo_protocol::conversations::{InputCommand, NativeTarget};
        let first = chapchoo_harness::ContinuationRouteLease::open();
        let generation = first.route();
        let second = chapchoo_harness::ContinuationRouteLease::open();
        let source = CaptureSource {
            session_id: "session".into(),
            control_id: "control".into(),
            connection_id: "connection".into(),
        };
        let input = InputCommand {
            agent_id: "agent".into(),
            conversation_id: "chat".into(),
            operation_id: "input".into(),
            target: Some(NativeTarget {
                snapshot_id: "snapshot".into(),
                native_session_id: "native".into(),
            }),
        };
        let scope = StageScope {
            call: wire::CallIdentity {
                request_id: "request".into(),
                call_id: "stage".into(),
                connection_id: source.connection_id.clone(),
            },
            forward_call: None,
            pickup: AttachmentPickupRequest {
                source: Some(source.clone()),
                operation: Some(input.clone()),
                claim_id: "claim".into(),
            },
            execution_id: "execution".into(),
            generation: generation.clone(),
        };
        let observe = wire::ObserveStagedAttachments {
            stage_call_id: "stage".into(),
            stage: Some(wire::StageInputAttachments {
                input: Some(input),
                claim_id: "claim".into(),
            }),
        };
        assert!(scope.matches(&observe, &source, ("execution", &generation)));
        assert!(!scope.matches(&observe, &source, ("execution", &second.route())));
        assert!(!scope.matches(&observe, &source, ("replacement-execution", &generation)));
        assert!(!scope.matches(
            &observe,
            &CaptureSource {
                connection_id: "replacement-connection".into(),
                ..source.clone()
            },
            ("execution", &generation)
        ));
        assert!(!scope.matches(
            &wire::ObserveStagedAttachments {
                stage_call_id: "old-stage".into(),
                ..observe.clone()
            },
            &source,
            ("execution", &generation)
        ));
        let mut replacement = observe.clone();
        let stage = replacement.stage.as_mut().ok_or("Missing test stage")?;
        stage.claim_id = "replacement-claim".into();
        assert!(!scope.matches(&replacement, &source, ("execution", &generation)));
        drop(first);
        assert!(!scope.matches(&observe, &source, ("execution", &generation)));
        Ok(())
    }

    #[tokio::test]
    async fn withdrawn_stage_still_owns_in_flight_work() -> Result<(), AppError> {
        let root = tempfile::tempdir()?;
        let route = chapchoo_harness::ContinuationRouteLease::open();
        let mut stages = AttachmentStages::new(root.path().into(), Arc::new(Semaphore::new(32)));
        let call = wire::CallIdentity {
            request_id: "computer-request".into(),
            call_id: "stage-call".into(),
            connection_id: "old-route".into(),
        };
        let withdrawn = CancellationToken::new();
        let (release, pause) = tokio::sync::oneshot::channel::<()>();
        stages.slot = Some(Stage {
            scope: StageScope {
                call: call.clone(),
                forward_call: None,
                pickup: AttachmentPickupRequest::default(),
                execution_id: "execution".into(),
                generation: route.route(),
            },
            withdrawn: withdrawn.clone(),
            expires: Instant::now() + Duration::from_secs(10),
            job: StageJob::Running(tokio::spawn(async move {
                pause.await?;
                Err("Fixture did not stage a file".into())
            })),
        });
        stages.cancel_call(Some(&wire::CallIdentity {
            connection_id: "new-route".into(),
            ..call.clone()
        }));
        assert!(!withdrawn.is_cancelled());
        stages.cancel_call(Some(&call));
        assert!(withdrawn.is_cancelled());
        stages.sweep().await?;
        assert!(stages.slot.is_some());
        release.send(()).map_err(|()| "Fixture waiter lost")?;
        stages.finish().await
    }
}
