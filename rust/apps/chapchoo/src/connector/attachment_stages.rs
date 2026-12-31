//! Connection-scoped provisional ownership. Admission is not staging success.

use super::{AppError, BearerSecret, CancellationToken, Channel, Duration, wire};
use chapchoo_harness::ContinuationRoute;
use chapchoo_protocol::conversations::{
    AttachmentPickupRequest, CaptureSource, StagedInputAttachment,
};
use chapchoo_rpc::{
    AttachmentStagingClient, StagedInput, StagedInputBody, StagedOriginalIdentifier,
};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use tokio::{sync::Semaphore, task::JoinHandle, time::Instant};

const MAX_STAGED_SETS: usize = 4;

pub(super) struct AttachmentStages {
    workspace: PathBuf,
    body_capacity: Arc<Semaphore>,
    stages: BTreeMap<String, Stage>,
    identify: Option<Arc<StagedOriginalIdentifier>>,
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
    Forwarding(JoinHandle<()>),
    Cleaning(JoinHandle<std::io::Result<()>>),
}

/// Moving the files to a preflight job is irreversible for this stage.
struct VerifiedFiles<T>(Option<T>);
impl<T> VerifiedFiles<T> {
    fn checkout(&mut self) -> Option<T> {
        self.0.take()
    }
}

impl AttachmentStages {
    pub(super) fn new(
        workspace: PathBuf,
        body_capacity: Arc<Semaphore>,
        identify: Option<Arc<StagedOriginalIdentifier>>,
    ) -> Self {
        Self {
            workspace,
            body_capacity,
            stages: BTreeMap::new(),
            identify,
        }
    }

    pub(super) fn set_identifier(&mut self, identify: Option<Arc<StagedOriginalIdentifier>>) {
        self.identify = identify;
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
        let Some(identify) = self.identify.clone() else {
            return Ok(false);
        };
        let now = Instant::now();
        let Some(expires) = now.checked_add(admission.transfer_window) else {
            return Ok(false);
        };
        if self.stages.len() >= MAX_STAGED_SETS
            || self.stages.contains_key(&call.call_id)
            || self.stages.values().any(|stage| {
                stage
                    .scope
                    .pickup
                    .operation
                    .as_ref()
                    .is_some_and(|prior| prior.operation_id == operation.operation_id)
            })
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
            let files = client
                .stage_on_route(pickup, &key, &workspace, expires, &effect)
                .await?;
            let (files, _) = files.inspect_originals(identify, expires, &effect).await?;
            Ok(files)
        });
        self.stages.insert(
            call.call_id.clone(),
            Stage {
                scope,
                withdrawn,
                expires,
                job: StageJob::Running(job),
            },
        );
        Ok(true)
    }

    /// A result contains measured metadata only, never paths or file bytes.
    pub(super) fn observe(
        &self,
        observation: &wire::ObserveStagedAttachments,
        source: &CaptureSource,
        route: (&str, &ContinuationRoute),
    ) -> Option<wire::StagedAttachmentSet> {
        let stage = self.stages.get(&observation.stage_call_id)?;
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
            originals_qualified: true,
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

    /// Accept only a verified stage and a deployment-qualified original reader.
    pub(super) fn prepare_forward(
        &mut self,
        forward: wire::ForwardStagedAttachments,
        source: &CaptureSource,
        scope: (&wire::CallIdentity, &str, Instant, &ContinuationRoute),
        transport: (Channel, &BearerSecret),
        operations: &super::operations::Operations,
    ) -> Result<bool, AppError> {
        let (channel, key) = transport;
        let Some(identify) = self.identify.clone() else {
            return Ok(false);
        };
        let (call, execution, deadline, generation) = scope;
        let observation = wire::ObserveStagedAttachments {
            stage_call_id: forward.stage_call_id,
            stage: forward.stage,
        };
        let Some(stage) = self.stages.get_mut(&observation.stage_call_id) else {
            return Ok(false);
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
            return Ok(false);
        }
        let StageJob::Verified(files) = &mut stage.job else {
            return Ok(false);
        };
        let credential = BearerSecret::parse(key.expose().to_owned())?;
        let pickup = stage.scope.pickup.clone();
        let Some(operation) = pickup.operation.as_ref() else {
            return Ok(false);
        };
        let Some(target) = operation.target.as_ref() else {
            return Ok(false);
        };
        let thread =
            chapchoo_domain::NativeConversationId::parse(target.native_session_id.clone())?;
        let withdrawn = stage.withdrawn.clone();
        let original_route = stage.scope.generation.clone();
        let dispatch_route = original_route.for_attachment(deadline, withdrawn.clone());
        let capacity = self.body_capacity.clone();
        let Some(dispatch) = operations.attachment_dispatch(&operation.operation_id)? else {
            return Ok(false);
        };
        let Some(files) = files.checkout() else {
            return Ok(false);
        };
        stage.scope.forward_call = Some(call.clone());
        stage.expires = deadline;
        stage.job = StageJob::Forwarding(tokio::spawn(async move {
            let outcome: Result<(), AppError> = async {
                let body = StagedInputBody::pull(
                    channel.clone(),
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
                if !dispatch_route.is_open() {
                    return Ok(());
                }
                let originals = files
                    .prepare_delivery(identify, deadline, &withdrawn)
                    .await?;
                dispatch
                    .deliver(
                        chapchoo_protocol::conversations::AttachmentPickupReport {
                            pickup: Some(pickup),
                            stage_call_id: observation.stage_call_id,
                            inserted_native_message_id: String::new(),
                            originals: Vec::new(),
                        },
                        prompt,
                        originals,
                        super::operations::AttachmentRoute {
                            channel,
                            credential,
                            dispatch: dispatch_route,
                            original: original_route,
                            dispatch_deadline: deadline,
                        },
                    )
                    .await
            }
            .await;
            if outcome.is_err() {
                tracing::debug!("Attachment dispatch did not settle on its original route");
            }
        }));
        Ok(true)
    }

    pub(super) fn withdraw(&self) {
        for stage in self.stages.values() {
            stage.withdrawn.cancel();
        }
    }

    pub(super) fn cancel_call(&self, call: Option<&wire::CallIdentity>) {
        let Some(call) = call else {
            return;
        };
        for stage in self.stages.values().filter(|stage| {
            *call == stage.scope.call || Some(call) == stage.scope.forward_call.as_ref()
        }) {
            stage.withdrawn.cancel();
        }
    }

    pub(super) async fn sweep(&mut self) -> Result<(), AppError> {
        for stage in self
            .stages
            .values()
            .filter(|stage| stage.expires <= Instant::now() || !stage.scope.generation.is_open())
        {
            stage.withdrawn.cancel();
        }
        self.settle(false).await
    }

    pub(super) async fn finish(mut self) -> Result<(), AppError> {
        self.withdraw();
        self.settle(true).await
    }

    async fn settle(&mut self, drain: bool) -> Result<(), AppError> {
        let keys = self.stages.keys().cloned().collect::<Vec<_>>();
        let mut result = Ok(());
        for key in keys {
            let Some(stage) = self.stages.remove(&key) else {
                continue;
            };
            match Self::settle_stage(stage, drain).await {
                Ok(Some(stage)) => {
                    self.stages.insert(key, stage);
                }
                Ok(None) => {}
                Err(error) => result = crate::completion::complete(result, Err(error)),
            }
        }
        result
    }

    async fn settle_stage(stage: Stage, drain: bool) -> Result<Option<Stage>, AppError> {
        let Stage {
            scope,
            withdrawn,
            expires,
            job,
        } = stage;
        let files = match job {
            StageJob::Running(job) if drain || job.is_finished() => match job.await? {
                Ok(files) => files,
                // No stage is available. This does not settle any Send result.
                Err(_) => return Ok(None),
            },
            StageJob::Verified(VerifiedFiles(Some(files))) => files,
            StageJob::Verified(VerifiedFiles(None)) => return Ok(None),
            StageJob::Forwarding(job) if drain || job.is_finished() => {
                job.await?;
                return Ok(None);
            }
            StageJob::Cleaning(job) if drain || job.is_finished() => {
                job.await??;
                return Ok(None);
            }
            job @ (StageJob::Running(_) | StageJob::Forwarding(_) | StageJob::Cleaning(_)) => {
                return Ok(Some(Stage {
                    scope,
                    withdrawn,
                    expires,
                    job,
                }));
            }
        };
        let job = if withdrawn.is_cancelled() || expires <= Instant::now() {
            let cleanup = tokio::task::spawn_blocking(move || files.discard());
            if drain {
                cleanup.await??;
                return Ok(None);
            }
            StageJob::Cleaning(cleanup)
        } else {
            StageJob::Verified(VerifiedFiles(Some(files)))
        };
        Ok(Some(Stage {
            scope,
            withdrawn,
            expires,
            job,
        }))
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
            AttachmentStages::new(workspace.path().into(), Arc::new(Semaphore::new(32)), None);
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
        assert!(stages.stages.is_empty());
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
            publication: None,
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
        let mut stages =
            AttachmentStages::new(root.path().into(), Arc::new(Semaphore::new(32)), None);
        let call = wire::CallIdentity {
            request_id: "computer-request".into(),
            call_id: "stage-call".into(),
            connection_id: "old-route".into(),
        };
        let withdrawn = CancellationToken::new();
        let (release, pause) = tokio::sync::oneshot::channel::<()>();
        stages.stages.insert(
            call.call_id.clone(),
            Stage {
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
            },
        );
        stages.cancel_call(Some(&wire::CallIdentity {
            connection_id: "new-route".into(),
            ..call.clone()
        }));
        assert!(!withdrawn.is_cancelled());
        stages.cancel_call(Some(&call));
        assert!(withdrawn.is_cancelled());
        stages.sweep().await?;
        assert!(stages.stages.contains_key(&call.call_id));
        release.send(()).map_err(|()| "Fixture waiter lost")?;
        stages.finish().await
    }
}
