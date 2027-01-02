//! Owns delegated work separately from main Chat and the Connector stream.

use super::*;
mod inbox;
mod reports;
use chapchoo_domain::ConversationText;
use chapchoo_harness::{
    InteractiveRequest, NativeAnswerOperation, NativeForeground, NativeWorkerGroup,
    NativeWorkerSession,
};
use reports::Reporter;
use serde::Deserialize;
use std::collections::BTreeSet;

pub(in crate::connector) const PROTOCOL_VERSION: u32 = 1;

pub(super) struct WorkSessions {
    native: NativeHandle,
    inbox: JoinSet<Result<(), AppError>>,
    state: Arc<tokio::sync::Mutex<State>>,
    tick: JoinSet<Result<(), AppError>>,
}

struct State {
    native: NativeHandle,
    group: Option<NativeWorkerGroup>,
    active: BTreeMap<String, Running>,
    unopened: Option<(
        captured::WorkSessionGeneration,
        captured::WorkSessionTerminal,
    )>,
    last_route: Option<WorkerRoute>,
}

struct WorkerRoute {
    channel: Channel,
    source: captured::CaptureSource,
    key: BearerSecret,
}

struct Running {
    generation: captured::WorkSessionGeneration,
    session: NativeWorkerSession,
    reporter: Reporter,
    turn: Option<String>,
    initial_prompt: Option<ConversationText>,
    thread_registered: bool,
    send_attempted: bool,
    cursor: Option<SourcePosition>,
    responders: BTreeSet<String>,
    outcome: Option<captured::WorkSessionTerminal>,
    outcome_reported: bool,
    stop_requested: bool,
    stop_dispatched: bool,
    instruction: Option<InstructionDelivery>,
    confirmed_exit: bool,
}

enum InstructionDelivery {
    Selected(captured::WorkInstruction),
    Settlement(captured::WorkInstructionSettlement),
}
impl WorkSessions {
    pub(super) fn new(native: NativeHandle) -> Self {
        Self {
            native: native.clone(),
            inbox: JoinSet::new(),
            state: Arc::new(tokio::sync::Mutex::new(State {
                native,
                group: None,
                active: BTreeMap::new(),
                unopened: None,
                last_route: None,
            })),
            tick: JoinSet::new(),
        }
    }

    pub(super) fn schedule(
        &mut self,
        channel: Channel,
        source: captured::CaptureSource,
        credential: &BearerSecret,
        route: chapchoo_harness::ContinuationRoute,
    ) -> Result<(), AppError> {
        while let Some(completed) = self.inbox.try_join_next() {
            if completed?.is_err() {
                tracing::debug!("Private work session inbox remains available");
            }
        }
        if self.inbox.is_empty() && route.is_open() {
            let native = self.native.clone();
            let channel = channel.clone();
            let source = source.clone();
            let route = route.clone();
            let key = BearerSecret::parse(credential.expose().to_owned())?;
            self.inbox
                .spawn(async move { inbox::deliver(native, channel, source, &key, route).await });
        }
        while let Some(completed) = self.tick.try_join_next() {
            if completed?.is_err() {
                tracing::debug!(
                    "Work session synchronization will resume from the retained generation"
                );
            }
        }
        if self.tick.is_empty() && route.is_open() {
            let state = self.state.clone();
            let key = BearerSecret::parse(credential.expose().to_owned())?;
            self.tick.spawn(async move {
                state
                    .lock()
                    .await
                    .advance(channel, source, &key, &route)
                    .await
            });
        }
        Ok(())
    }

    pub(super) async fn finish(&mut self) -> Result<(), AppError> {
        let mut result = Ok(());
        while let Some(completed) = self.tick.join_next().await {
            if let Err(error) = completed {
                result = crate::completion::complete(result, Err(error.into()));
            }
        }
        while let Some(completed) = self.inbox.join_next().await {
            if let Err(error) = completed {
                result = crate::completion::complete(result, Err(error.into()));
            }
        }
        let mut state = self.state.lock().await;
        let retirement = state.retire_group().await;
        if let Some(last) = state.last_route.take()
            && (state.unopened.is_some()
                || state.active.values().any(|worker| worker.confirmed_exit))
        {
            let lease = chapchoo_harness::ContinuationRouteLease::open();
            let closed = lease.route();
            drop(lease);
            let mut client = ConnectorCaptureClient::new(last.channel);
            let settle = async {
                state
                    .settle_unopened(&mut client, &last.source, &last.key)
                    .await?;
                while state.active.values().any(|worker| worker.confirmed_exit) {
                    state
                        .reconcile(&mut client, &last.source, &last.key, &closed)
                        .await?;
                    if state.active.values().any(|worker| worker.confirmed_exit) {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
                Ok::<(), AppError>(())
            };
            if !matches!(
                tokio::time::timeout(Duration::from_secs(5), settle).await,
                Ok(Ok(()))
            ) {
                tracing::debug!("Worker settlement will resume on confirmed execution retirement");
            }
        }
        crate::completion::complete(result, retirement)
    }
}

impl State {
    async fn advance(
        &mut self,
        channel: Channel,
        source: captured::CaptureSource,
        key: &BearerSecret,
        route: &chapchoo_harness::ContinuationRoute,
    ) -> Result<(), AppError> {
        self.last_route = Some(WorkerRoute {
            channel: channel.clone(),
            source: source.clone(),
            key: BearerSecret::parse(key.expose().to_owned())?,
        });
        let mut client = ConnectorCaptureClient::new(channel.clone())
            .max_decoding_message_size(64 * 1024)
            .max_encoding_message_size(64 * 1024);
        self.settle_unopened(&mut client, &source, key).await?;
        if self
            .group
            .as_ref()
            .is_some_and(NativeWorkerGroup::is_closed)
        {
            self.retire_group().await?;
        }
        self.reconcile(&mut client, &source, key, route).await?;
        if self.active.is_empty()
            && let Some(group) = self.group.take()
        {
            group.finish().await?;
        }
        if self.group.is_none() && self.active.values().any(|worker| !worker.confirmed_exit) {
            return Ok(());
        }
        if !route.is_open() {
            return Ok(());
        }
        let Some(owner) = self.native.authentication_binding().await? else {
            return Ok(());
        };
        if self
            .group
            .as_ref()
            .is_some_and(|group| !group.compatible_with(&owner))
        {
            return Ok(());
        }
        let scope = captured::WorkSessionRoute {
            source: Some(source.clone()),
            agent_id: owner.agent_id.clone(),
            main_conversation_id: owner.conversation_id.clone(),
        };
        let Some(reservation) = client
            .reserve_work_session(request(scope.clone(), key)?)
            .await?
            .into_inner()
            .reservation
        else {
            return Ok(());
        };
        let generation = captured::WorkSessionGeneration {
            route: Some(scope),
            generation_id: reservation.generation_id,
        };
        let retained = reservation
            .resume_target
            .as_ref()
            .map(|target| {
                chapchoo_domain::NativeConversationId::parse(target.native_session_id.clone())
            })
            .transpose()?;
        let cursor = reservation
            .resume_position
            .map(super::domain_position)
            .transpose()?;
        let prompt = if retained.is_none() {
            Some(assignment_text(
                &reservation.title,
                &reservation.goal,
                reservation.handover.as_deref(),
            )?)
        } else {
            None
        };
        let preflight = if self.group.is_none() {
            let prepared = self.native.prepare_worker(owner.clone()).await?;
            let provider = super::super::authentication::Authentication::for_applied(
                channel, source, key, &owner,
            )?;
            Some((prepared, provider.worker_credentials(&owner).await?))
        } else {
            None
        };
        let (reporter, report_tool) =
            Reporter::start(client.clone(), generation.clone(), key).await?;
        if !route.is_open() {
            return Ok(());
        }
        // Record the pre-native boundary before the launch grant can be committed.
        self.unopened = Some((generation.clone(), captured::WorkSessionTerminal::Failed));
        if !client
            .begin_work_session(request(generation.clone(), key)?)
            .await?
            .into_inner()
            .launch_granted
        {
            return Ok(());
        }
        if stop_requested(&mut client, key, &generation).await? {
            self.unopened = Some((generation, captured::WorkSessionTerminal::Stopped));
            return Ok(());
        }
        let opened = async {
            if let Some((prepared, material)) = preflight {
                self.group = Some(prepared.start(material).await?);
            }
            self.group
                .as_ref()
                .ok_or(chapchoo_harness::Error::Process)?
                .open(
                    &owner,
                    &reservation.session_id,
                    reservation.requested_directory.as_deref(),
                    retained,
                    &[&report_tool],
                )
                .await
        }
        .await;
        let session = match opened {
            Ok(session) => session,
            Err(_) => {
                // Opening an idle thread never submits the assignment or an instruction.
                return Ok(());
            }
        };
        if let Some(expected) = reservation.resume_target {
            let target = wire_target(&session)?;
            if target != expected {
                return Ok(());
            }
        }
        self.unopened = None;
        self.active.insert(
            reservation.session_id,
            Running {
                generation,
                session,
                reporter,
                turn: None,
                initial_prompt: prompt,
                thread_registered: false,
                send_attempted: false,
                cursor,
                responders: BTreeSet::new(),
                outcome: None,
                outcome_reported: false,
                stop_requested: false,
                stop_dispatched: false,
                instruction: None,
                confirmed_exit: false,
            },
        );
        Ok(())
    }

    async fn retire_group(&mut self) -> Result<(), AppError> {
        if let Some(group) = self.group.take() {
            group
                .finish_observing_exit(|| {
                    for worker in self.active.values_mut() {
                        worker.confirmed_exit = true;
                        worker.initial_prompt = None;
                    }
                })
                .await?;
        }
        Ok(())
    }

    async fn settle_unopened(
        &mut self,
        client: &mut ConnectorCaptureClient<Channel>,
        source: &captured::CaptureSource,
        key: &BearerSecret,
    ) -> Result<(), AppError> {
        let Some((mut generation, outcome)) = self.unopened.clone() else {
            return Ok(());
        };
        let previous = generation
            .route
            .as_mut()
            .and_then(|route| route.source.replace(source.clone()))
            .ok_or("Missing worker launch source")?;
        let request = captured::WorkSessionEnded {
            generation: Some(generation),
            outcome: outcome as i32,
            unopened_connection_id: Some(previous.connection_id),
        };
        match client
            .report_work_session_terminal(super::request(request, key)?)
            .await
        {
            Ok(_) => {}
            Err(error) if error.code() == tonic::Code::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        self.unopened = None;
        Ok(())
    }

    async fn reconcile(
        &mut self,
        client: &mut ConnectorCaptureClient<Channel>,
        source: &captured::CaptureSource,
        key: &BearerSecret,
        route: &chapchoo_harness::ContinuationRoute,
    ) -> Result<(), AppError> {
        let mut finished = Vec::new();

        for (id, worker) in &mut self.active {
            if worker.rebind(client, source, key).await.is_err() {
                tracing::debug!("Continuity of the work session could not be established");
                continue;
            }
            if !worker.confirmed_exit {
                worker.reporter.refresh(client, &worker.generation)?;
                if (!worker.thread_registered || worker.initial_prompt.is_some())
                    && worker.start(client, key, route).await.is_err()
                {
                    tracing::debug!("Work session will resume before its first prompt");
                    continue;
                }
            }
            if !worker.stop_requested {
                match stop_requested(client, key, &worker.generation).await {
                    Ok(requested) => worker.stop_requested = requested,
                    Err(_) => tracing::debug!("Work session stop status is unavailable"),
                }
            }
            if !worker.confirmed_exit
                && worker.stop_requested
                && !worker.stop_dispatched
                && let Some(target) = worker.session.observation()?.work
                && worker.turn.as_deref() == Some(target.work_id.as_str())
            {
                worker.stop_dispatched = match worker.session.stop(&target).await {
                    Ok(()) | Err(chapchoo_harness::Error::DeliveryUncertain) => true,
                    Err(_) => false,
                };
            }
            if worker.thread_registered {
                match worker.publish_capture(client, key).await {
                    Err(error)
                        if worker.confirmed_exit
                            && matches!(
                                error.downcast_ref::<chapchoo_harness::Error>(),
                                Some(
                                    chapchoo_harness::Error::CaptureCorrupt
                                        | chapchoo_harness::Error::CaptureConflict
                                )
                            ) =>
                    {
                        tracing::warn!(
                            "Stopped draining an invalid capture after confirmed worker exit"
                        );
                    }
                    Err(_) => {
                        tracing::debug!(
                            "Work session capture will resume from its acknowledged position"
                        );
                        continue;
                    }
                    Ok(false)
                        if worker.confirmed_exit
                            || worker.stop_requested
                            || worker.outcome.is_some()
                            || worker.session.is_closed() =>
                    {
                        continue;
                    }
                    Ok(_) => {}
                }
            }
            if worker.confirmed_exit
                && matches!(
                    worker.outcome,
                    None | Some(captured::WorkSessionTerminal::Uncertain)
                )
            {
                worker.outcome = Some(if worker.stop_requested {
                    captured::WorkSessionTerminal::Stopped
                } else {
                    captured::WorkSessionTerminal::Interrupted
                });
                worker.outcome_reported = false;
            } else if worker.stop_requested
                && matches!(
                    worker.outcome,
                    None | Some(captured::WorkSessionTerminal::Uncertain)
                )
            {
                let observation = worker.session.observation()?;
                if observation.work.is_none()
                    && observation.foreground == NativeForeground::Idle
                    && (!worker.send_attempted || worker.turn.is_some())
                {
                    worker.outcome = Some(captured::WorkSessionTerminal::Stopped);
                    worker.outcome_reported = false;
                }
            }
            if worker.outcome.is_none()
                && !worker.stop_requested
                && route.is_open()
                && worker
                    .synchronize_requests(client, key, route)
                    .await
                    .is_err()
            {
                tracing::debug!("Work session requests will reconcile from the live responder");
            }
            if (matches!(worker.instruction, Some(InstructionDelivery::Settlement(_)))
                || worker.outcome.is_none() && !worker.stop_requested)
                && route.is_open()
                && worker
                    .synchronize_instruction(client, key, route)
                    .await
                    .is_err()
            {
                tracing::debug!(
                    "Work session instructions will be reconciled with the current turn"
                );
            }
            if worker.session.is_closed() && worker.outcome.is_none() {
                worker.outcome = Some(captured::WorkSessionTerminal::Uncertain);
            }
            let Some(outcome) = worker.outcome else {
                continue;
            };
            if worker.outcome_reported {
                continue;
            }
            if report_terminal(client, worker.generation.clone(), outcome, key)
                .await
                .is_err()
            {
                tracing::debug!("Work session outcome was not acknowledged");
                continue;
            }
            worker.outcome_reported = true;
            if outcome != captured::WorkSessionTerminal::Uncertain {
                finished.push(id.clone());
            }
        }
        for id in finished {
            self.active.remove(&id);
        }
        Ok(())
    }
}

impl Running {
    async fn rebind(
        &mut self,
        client: &mut ConnectorCaptureClient<Channel>,
        current: &captured::CaptureSource,
        key: &BearerSecret,
    ) -> Result<(), AppError> {
        let mut resumed = self.generation.clone();
        let route = resumed.route.as_mut().ok_or("Missing worker route")?;
        let previous = route
            .source
            .replace(current.clone())
            .ok_or("Missing worker source")?;
        if &previous == current {
            return Ok(());
        }
        client
            .rebind_work_session(request(
                captured::WorkSessionRebind {
                    running: Some(captured::WorkSessionStarted {
                        generation: Some(resumed.clone()),
                        target: Some(wire_target(&self.session)?),
                    }),
                    previous_connection_id: previous.connection_id,
                },
                key,
            )?)
            .await?;
        self.generation = resumed;
        self.thread_registered = true;
        Ok(())
    }

    async fn start(
        &mut self,
        client: &mut ConnectorCaptureClient<Channel>,
        key: &BearerSecret,
        route: &chapchoo_harness::ContinuationRoute,
    ) -> Result<(), AppError> {
        if !self.thread_registered {
            client
                .observe_work_session_start(request(
                    captured::WorkSessionStarted {
                        generation: Some(self.generation.clone()),
                        target: Some(wire_target(&self.session)?),
                    },
                    key,
                )?)
                .await?;
            self.thread_registered = true;
        }
        if stop_requested(client, key, &self.generation).await? {
            self.stop_requested = true;
            self.initial_prompt = None;
            self.outcome = Some(captured::WorkSessionTerminal::Stopped);
        } else if self.session.is_closed() {
            self.initial_prompt = None;
            self.outcome = Some(captured::WorkSessionTerminal::Failed);
        } else if route.is_open()
            && let Some(prompt) = self.initial_prompt.take()
        {
            self.send_attempted = true;
            match tokio::time::timeout(Duration::from_secs(20), self.session.send(&prompt)).await {
                Ok(Ok(turn)) => self.turn = Some(turn),
                _ => self.outcome = Some(captured::WorkSessionTerminal::Uncertain),
            }
        }
        Ok(())
    }

    async fn synchronize_instruction(
        &mut self,
        client: &mut ConnectorCaptureClient<Channel>,
        key: &BearerSecret,
        route: &chapchoo_harness::ContinuationRoute,
    ) -> Result<(), AppError> {
        if let Some(InstructionDelivery::Settlement(settlement)) = &self.instruction {
            let mut settlement = settlement.clone();
            settlement.generation = Some(self.generation.clone());
            client
                .settle_work_instruction(request(settlement, key)?)
                .await?;
            self.instruction = None;
            return Ok(());
        }
        if self.instruction.is_none() {
            self.instruction = client
                .claim_work_instruction(request(self.generation.clone(), key)?)
                .await?
                .into_inner()
                .instruction
                .map(InstructionDelivery::Selected);
        }
        let Some(InstructionDelivery::Selected(instruction)) = &self.instruction else {
            return Ok(());
        };
        let instruction_id = instruction.id.clone();
        let author = if instruction.author_is_owner {
            "Owner instruction"
        } else {
            "Main Agent instruction"
        };
        let text = ConversationText::parse(format!("{author}\n\n{}", instruction.text))?;
        let marker = format!(
            "{}{}",
            chapchoo_domain::WORK_INSTRUCTION_INSERTION_PREFIX,
            instruction_id
        );
        if !route.is_open() {
            return Ok(());
        }
        let granted = client
            .begin_work_instruction(request(
                captured::WorkInstructionStart {
                    generation: Some(self.generation.clone()),
                    instruction_id: instruction_id.clone(),
                },
                key,
            )?)
            .await?
            .into_inner()
            .launch_granted;
        if !granted {
            self.instruction = None;
            return Ok(());
        }
        let outcome = if route.is_open() {
            self.send_attempted = true;
            match self
                .session
                .apply_instruction(self.turn.as_deref(), &marker, &text)
                .await
            {
                Ok(turn) => {
                    self.turn = Some(turn);
                    captured::WorkInboxOutcome::Inserted
                }
                Err(chapchoo_harness::Error::NotAdmitted) => {
                    captured::WorkInboxOutcome::HeldBeforeInsertion
                }
                Err(_) => captured::WorkInboxOutcome::Uncertain,
            }
        } else {
            captured::WorkInboxOutcome::HeldBeforeInsertion
        };
        // A failed acknowledgement must retry the settlement without issuing native input again.
        let settlement = captured::WorkInstructionSettlement {
            generation: Some(self.generation.clone()),
            instruction_id,
            outcome: outcome as i32,
        };
        self.instruction = Some(InstructionDelivery::Settlement(settlement.clone()));
        client
            .settle_work_instruction(request(settlement, key)?)
            .await?;
        self.instruction = None;
        Ok(())
    }

    async fn synchronize_requests(
        &mut self,
        client: &mut ConnectorCaptureClient<Channel>,
        key: &BearerSecret,
        route: &chapchoo_harness::ContinuationRoute,
    ) -> Result<(), AppError> {
        let mut current = BTreeSet::new();
        for live in self.session.pending()? {
            let (responder, occurrence, kind, question, remaining) = match live {
                InteractiveRequest::Permission {
                    id,
                    occurrence,
                    request,
                } => {
                    let Some(remaining) = self.session.permission_remaining_ms(&id, &occurrence)?
                    else {
                        continue;
                    };
                    (
                        id,
                        occurrence,
                        captured::RequestKind::Permission,
                        serde_json::to_vec(&request)?,
                        Some(remaining),
                    )
                }
                InteractiveRequest::Form {
                    id,
                    occurrence,
                    request,
                } => (
                    id,
                    occurrence,
                    captured::RequestKind::Form,
                    serde_json::to_vec(&request)?,
                    None,
                ),
            };
            if self
                .cursor
                .as_ref()
                .is_none_or(|cursor| cursor.ordinal() < occurrence.ordinal())
            {
                continue;
            }
            let answered = client
                .poll_work_session_request(request(
                    captured::WorkSessionRequest {
                        generation: Some(self.generation.clone()),
                        responder_token: responder.clone(),
                        position: Some(position(&occurrence)),
                        kind: kind as i32,
                        original_question: question,
                        permission_remaining_ms: remaining,
                        open: true,
                    },
                    key,
                )?)
                .await?
                .into_inner();
            current.insert(responder.clone());
            self.responders.insert(responder.clone());
            let Some(answer) = answered.answer else {
                continue;
            };
            if !route.is_open() || stop_requested(client, key, &self.generation).await? {
                return Ok(());
            }
            let target = self.session.target()?;
            let operation = match kind {
                captured::RequestKind::Permission => NativeAnswerOperation::permission(
                    responder.clone(),
                    target,
                    occurrence,
                    responder,
                    &answer,
                )?,
                captured::RequestKind::Form => NativeAnswerOperation::form(
                    responder.clone(),
                    target,
                    occurrence,
                    responder,
                    &answer,
                )?,
                _ => return Err("Invalid work session request kind".into()),
            };
            if route.is_open() {
                match self
                    .session
                    .answer(operation.response, &operation.occurrence)
                {
                    Ok(()) | Err(chapchoo_harness::Error::NotAdmitted) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        let closed: Vec<_> = self.responders.difference(&current).cloned().collect();
        for responder in closed {
            client
                .poll_work_session_request(request(
                    captured::WorkSessionRequest {
                        generation: Some(self.generation.clone()),
                        responder_token: responder.clone(),
                        ..Default::default()
                    },
                    key,
                )?)
                .await?;
            self.responders.remove(&responder);
        }
        Ok(())
    }

    /// Publish one contiguous batch. True means the acknowledged cursor reached EOF.
    async fn publish_capture(
        &mut self,
        client: &mut ConnectorCaptureClient<Channel>,
        key: &BearerSecret,
    ) -> Result<bool, AppError> {
        let capture = self.session.capture();
        let snapshot = capture.snapshot()?;
        let mut pass = capture.begin(&snapshot, self.cursor.as_ref())?;
        for _ in 0..16 {
            let Some(event) = pass.next_event()? else {
                return Ok(true);
            };
            send_event(client, key, &self.generation, &snapshot, &event).await?;
            self.cursor = Some(event.position.clone());
            let frame: WorkCaptureFrame<'_> = serde_json::from_str(&event.raw)?;
            if let WorkCaptureFrame::Started { turn } = frame
                && self.send_attempted
                && self.turn.is_none()
            {
                self.turn = Some(turn.id.to_owned());
            }
            if let WorkCaptureFrame::Completed { turn: observed } = frame
                && self.turn.as_deref() == Some(observed.id)
            {
                self.outcome = Some(match observed.status {
                    Some("completed") => captured::WorkSessionTerminal::Finished,
                    Some("interrupted") if self.stop_requested => {
                        captured::WorkSessionTerminal::Stopped
                    }
                    Some("failed" | "interrupted") => captured::WorkSessionTerminal::Failed,
                    _ => captured::WorkSessionTerminal::Uncertain,
                });
                self.outcome_reported = false;
            }
        }
        Ok(false)
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "method", content = "params")]
enum WorkCaptureFrame<'a> {
    #[serde(rename = "turn/started")]
    Started {
        #[serde(borrow)]
        turn: WorkCaptureTurn<'a>,
    },
    #[serde(rename = "turn/completed")]
    Completed {
        #[serde(borrow)]
        turn: WorkCaptureTurn<'a>,
    },
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Deserialize)]
struct WorkCaptureTurn<'a> {
    id: &'a str,
    status: Option<&'a str>,
}

fn wire_target(session: &NativeWorkerSession) -> Result<captured::NativeTarget, AppError> {
    let target = session.target()?;
    Ok(captured::NativeTarget {
        snapshot_id: target.snapshot.as_str().into(),
        native_session_id: target.native_session.as_str().into(),
    })
}

async fn stop_requested(
    client: &mut ConnectorCaptureClient<Channel>,
    key: &BearerSecret,
    generation: &captured::WorkSessionGeneration,
) -> Result<bool, AppError> {
    Ok(client
        .check_work_session_stop(request(generation.clone(), key)?)
        .await?
        .into_inner()
        .requested)
}

async fn send_event(
    client: &mut ConnectorCaptureClient<Channel>,
    key: &BearerSecret,
    generation: &captured::WorkSessionGeneration,
    snapshot: &SnapshotId,
    event: &chapchoo_harness::CapturedEvent,
) -> Result<(), AppError> {
    let transfer_id = mutation_id()?;
    let total_bytes = u32::try_from(event.raw.len())?;
    let expected_position = position(&event.position);
    let mut offset = 0;
    for content in event.raw.as_bytes().chunks(32 * 1024) {
        let next = offset + u32::try_from(content.len())?;
        let result = client
            .append_work_session_capture(request(
                captured::WorkSessionCapturePiece {
                    generation: Some(generation.clone()),
                    snapshot_id: snapshot.as_str().into(),
                    position: Some(expected_position.clone()),
                    transfer_id: transfer_id.clone(),
                    total_bytes,
                    offset,
                    content: content.to_vec(),
                },
                key,
            )?)
            .await?
            .into_inner()
            .outcome;
        match result {
            Some(captured::capture_piece_result::Outcome::Accepted(accepted))
                if next < total_bytes && accepted.next_offset == next => {}
            Some(captured::capture_piece_result::Outcome::Published(published))
                if next == total_bytes
                    && published.position.as_ref() == Some(&expected_position) => {}
            _ => {
                return Err(
                    "Work session capture acknowledgement does not match its source".into(),
                );
            }
        }
        offset = next;
    }
    Ok(())
}

fn assignment_text(
    title: &str,
    goal: &str,
    handover: Option<&str>,
) -> Result<ConversationText, AppError> {
    let mut prompt = format!("Assignment from your Chapchoo Agent\n{title}\n\n{goal}");
    if let Some(handover) = handover {
        prompt.push_str("\n\nHandover from your Agent\n");
        prompt.push_str(handover);
    }
    prompt.push_str("\n\nContinue this assignment in this session. Send private progress, questions, results or failures to your Agent using the chapchoo_work report tool. The owner may give you direct instructions. Prioritize them over conflicting instructions from the Agent.");
    Ok(ConversationText::parse(prompt)?)
}

async fn report_terminal(
    client: &mut ConnectorCaptureClient<Channel>,
    generation: captured::WorkSessionGeneration,
    outcome: captured::WorkSessionTerminal,
    key: &BearerSecret,
) -> Result<(), AppError> {
    client
        .report_work_session_terminal(request(
            captured::WorkSessionEnded {
                generation: Some(generation),
                outcome: outcome as i32,
                unopened_connection_id: None,
            },
            key,
        )?)
        .await?;
    Ok(())
}
