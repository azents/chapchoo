//! The stream receives commands without waiting for ICE negotiation. The
//! native worker retains retirement responsibility after replying to Control.
use super::*;
use tokio::time::{Instant, timeout_at};

#[derive(Clone, Default)]
pub(super) struct RetirementFence(Arc<std::sync::Mutex<Option<Arc<ActiveCall>>>>);

struct ActiveCall {
    target: NativeTextTarget,
    offer: c::ConnectorCallLeaseCheck,
    closed: tokio::sync::watch::Receiver<bool>,
    stop: CancellationToken,
}

impl RetirementFence {
    fn install(&self, call: ActiveCall) -> Result<(), AppError> {
        let mut current = self
            .0
            .lock()
            .map_err(|_| "Voice retirement state is unavailable")?;
        if current
            .as_ref()
            .is_some_and(|old| old.target == call.target && !*old.closed.borrow())
        {
            return Err("Previous voice retirement is unconfirmed".into());
        }
        *current = Some(Arc::new(call));
        Ok(())
    }

    pub(super) async fn before_delivery(
        &self,
        target: &NativeTextTarget,
        source: &c::CaptureSource,
        key: &BearerSecret,
        capture: &mut ConnectorCaptureClient<Channel>,
    ) -> Result<(), AppError> {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let current = self
                .0
                .lock()
                .map_err(|_| "Voice retirement state is unavailable")?
                .clone();
            let Some(call) =
                current.filter(|call| &call.target == target && !*call.closed.borrow())
            else {
                return Ok(());
            };
            let mut closed = call.closed.clone();
            if closed.has_changed().is_err() {
                if *closed.borrow() {
                    continue;
                }
                return Err("Native voice retirement could not be confirmed".into());
            }
            let mut check = call.offer.clone();
            check.source = Some(source.clone());
            match timeout_at(deadline, capture.check_call_lease(request(check, key)?)).await? {
                Ok(response)
                    if response.get_ref().remaining_ms > 0 && !call.stop.is_cancelled() =>
                {
                    if closed.has_changed().is_err() && !*closed.borrow() {
                        return Err("Native voice retirement could not be confirmed".into());
                    }
                    let latest = self
                        .0
                        .lock()
                        .map_err(|_| "Voice retirement state is unavailable")?;
                    if latest
                        .as_ref()
                        .is_some_and(|latest| Arc::ptr_eq(latest, &call))
                    {
                        return Ok(());
                    }
                }
                Ok(_) => {
                    call.stop.cancel();
                    timeout_at(deadline, closed.wait_for(|done| *done)).await??;
                }
                Err(error) if error.code() == tonic::Code::NotFound => {
                    // Control can retire this lease ahead of our periodic check.
                    // Ask the original worker to stop and await the native tail.
                    call.stop.cancel();
                    timeout_at(deadline, closed.wait_for(|done| *done)).await??;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}

pub(in crate::connector) struct VoiceDispatch {
    pub offer: wire::VoiceOffer,
    pub source: c::CaptureSource,
    pub identity: wire::CallIdentity,
    pub execution: String,
    pub channel: Channel,
    pub sender: mpsc::Sender<wire::ConnectorFrame>,
    pub stream: CancellationToken,
    pub deadline: Instant,
}
impl VoiceDispatch {
    fn reply(&self, answer: Option<String>) -> bool {
        self.reply_outcome(answer, false)
    }
    fn reply_outcome(&self, answer: Option<String>, unsupported: bool) -> bool {
        self.sender
            .try_send(wire::ConnectorFrame {
                payload: Some(wire::connector_frame::Payload::Result(
                    wire::ConnectorResult {
                        identity: Some(self.identity.clone()),
                        execution_id: self.execution.clone(),
                        ready: true,
                        admitted: Some(answer.is_some()),
                        voice_answer_sdp: answer,
                        voice_adapter_unsupported: unsupported,
                        ..Default::default()
                    },
                )),
            })
            .is_ok()
    }
    async fn check(
        &self,
        key: &BearerSecret,
        startup: bool,
        applied: Option<&str>,
    ) -> Option<(c::ConnectorCallLeaseGrant, Instant)> {
        let before = Instant::now();
        let mut client = ConnectorCaptureClient::new(self.channel.clone());
        let req = request(
            c::ConnectorCallLeaseCheck {
                source: Some(self.source.clone()),
                agent_id: self.offer.agent_id.clone(),
                conversation_id: self.offer.conversation_id.clone(),
                call_id: self.offer.call_id.clone(),
                startup_context_version: if startup { 1 } else { 0 },
                expected_applied_operation_id: applied.map(str::to_owned),
            },
            key,
        )
        .ok()?;
        let grant = client.check_call_lease(req).await.ok()?.into_inner();
        let end = before.checked_add(Duration::from_millis(
            u64::try_from(grant.remaining_ms).ok()?,
        ))?;
        (grant.execution_id == self.execution && end > Instant::now()).then_some((grant, end))
    }
    async fn serve(
        mut self,
        native: NativeHandle,
        key: BearerSecret,
        shutdown: CancellationToken,
        captions: captions::Captions,
        retirement: RetirementFence,
    ) {
        let grant = tokio::select! {
            biased;
            _=shutdown.cancelled()=>return,
            _=self.stream.cancelled()=>return,
            result=timeout_at(self.deadline,self.check(&key, true, None))=>result.ok().flatten()
        };
        let Some((mut grant, expiry)) = grant else {
            self.reply(None);
            return;
        };
        let Some(startup) = grant.startup.take() else {
            self.reply(None);
            return;
        };
        let applied = startup.applied_operation_id;
        let Some(context) = native_context(startup.prompt, startup.history) else {
            self.reply(None);
            return;
        };
        let bound = timeout_at(self.deadline.min(expiry), native.authentication_binding())
            .await
            .ok()
            .and_then(Result::ok)
            .flatten();
        let Some(owner) = bound.filter(|o| {
            o.agent_id == self.offer.agent_id
                && o.conversation_id == self.offer.conversation_id
                && o.operation_id == grant.launch_operation_id
                && o.execution_id == self.execution
                && o.authentication_id == grant.authentication_id
        }) else {
            self.reply(None);
            return;
        };
        let Some(target) = grant.target.as_ref().and_then(|t| {
            Some(NativeTextTarget {
                snapshot: SnapshotId::parse(t.snapshot_id.clone()).ok()?,
                native_session: NativeConversationId::parse(t.native_session_id.clone()).ok()?,
            })
        }) else {
            self.reply(None);
            return;
        };
        let id = self.offer.call_id.clone();
        // Arm the observer before publishing start; this never creates a
        // second thread. Its holder drops on any exit from this worker.
        let _caption_holder = match timeout_at(
            self.deadline.min(expiry),
            native.watch_call_captions(target.clone(), owner.clone(), id.clone()),
        )
        .await
        {
            Ok(Ok(rx)) => captions.open(
                c::CallCaptionRead {
                    agent_id: self.offer.agent_id.clone(),
                    conversation_id: self.offer.conversation_id.clone(),
                    tab_id: self.offer.tab_id.clone(),
                    call_id: id.clone(),
                },
                self.source.clone(),
                self.execution.clone(),
                rx,
            ),
            _ => None,
        };
        let sdp = zeroize::Zeroizing::new(std::mem::take(&mut self.offer.sdp));
        // Bound to the original wire, independent of later credential refresh
        // or mailbox pressure. Cancellation of this worker drops its holder.
        let (hold, lifetime) = tokio::sync::oneshot::channel();
        // There is nothing to drain until the native start is published.
        let (retired, closed) = tokio::sync::watch::channel(true);
        let end_now = CancellationToken::new();
        if retirement
            .install(ActiveCall {
                target: target.clone(),
                offer: c::ConnectorCallLeaseCheck {
                    source: None,
                    agent_id: self.offer.agent_id.clone(),
                    conversation_id: self.offer.conversation_id.clone(),
                    call_id: self.offer.call_id.clone(),
                    startup_context_version: 0,
                    expected_applied_operation_id: None,
                },
                closed,
                stop: end_now.clone(),
            })
            .is_err()
        {
            self.reply(None);
            return;
        }
        let answer = tokio::select! {
            biased;
            _=shutdown.cancelled()=>None,
            _=self.stream.cancelled()=>None,
            _=end_now.cancelled()=>None,
            result=timeout_at(self.deadline.min(expiry),native.exchange_voice_offer(target,owner,id,sdp,context,lifetime,retired))=>result.ok(),
        };
        // An answer can arrive after revocation. Recheck before disclosure,
        // then keep verifying even when the browser disappears without End.
        let validated = if answer.is_some() {
            tokio::select! {
                biased;
                _=shutdown.cancelled()=>None,
                _=self.stream.cancelled()=>None,
                _=end_now.cancelled()=>None,
                r=timeout_at(self.deadline.min(expiry),self.check(&key, false, Some(&applied)))=>r.ok().flatten().filter(|(g,_)|g.target==grant.target && g.launch_operation_id==grant.launch_operation_id && g.authentication_id==grant.authentication_id)
            }
        } else {
            None
        };
        // JSON-RPC method-not-found on this exact start is positive evidence.
        // Unstructured provider messages, permission errors and timeouts are not.
        let unsupported = matches!(
            &answer,
            Some(Err(chapchoo_harness::Error::UnsupportedVoiceAdapter
                | chapchoo_harness::Error::ProtocolRejected {
                    stage: chapchoo_harness::ProtocolStage::Session,
                    code: -32601
                }))
        );
        let answer = answer.and_then(Result::ok);
        if validated.is_some() && unsupported {
            self.reply_outcome(None, true);
        } else if let Some((_, mut until)) = validated
            && let Some(answer) = answer.filter(|s| s.len() <= 48 * 1024)
            && self.reply(Some(answer.as_str().to_owned()))
        {
            loop {
                tokio::select! {
                    _=shutdown.cancelled()=>break,
                    _=self.stream.cancelled()=>break,
                    _=end_now.cancelled()=>break,
                    _=tokio::time::sleep_until(until.min(Instant::now()+Duration::from_secs(2)))=>{}
                }
                if Instant::now() >= until {
                    break;
                }
                let next = tokio::select! {
                    _=shutdown.cancelled()=>break,
                    _=self.stream.cancelled()=>break,
                    _=end_now.cancelled()=>break,
                    r=timeout_at(until,self.check(&key, false, None))=>r.ok().flatten()
                };
                let Some((g, end)) = next else { break };
                if g.target != grant.target
                    || g.launch_operation_id != grant.launch_operation_id
                    || g.authentication_id != grant.authentication_id
                {
                    break;
                }
                until = end;
            }
        } else {
            self.reply(None);
        }
        drop(hold);
    }
}
impl Operations {
    pub(in crate::connector) fn voice(
        &mut self,
        dispatch: VoiceDispatch,
        key: &BearerSecret,
    ) -> Result<bool, AppError> {
        if dispatch.offer.voice_context_version != 1
            || dispatch.offer.sdp.is_empty()
            || dispatch.offer.sdp.len() > 48 * 1024
        {
            return Ok(false);
        }
        let Ok(permit) = self.voice_slot.clone().try_acquire_owned() else {
            return Ok(false);
        };
        let native = self.native.clone();
        let key = BearerSecret::parse(key.expose().to_owned())?;
        let quit = self.stop.clone();
        let captions = self.captions.clone();
        let retirement = self.voice_retirement.clone();
        self.tasks.spawn(async move {
            let _owned = permit;
            dispatch
                .serve(native, key, quit, captions, retirement)
                .await;
            None
        });
        Ok(true)
    }
}

fn native_context(
    prompt: String,
    history: Vec<c::VoiceHistoryItem>,
) -> Option<chapchoo_harness::NativeVoiceContext> {
    use c::voice_history_item::Role;
    use chapchoo_harness::{NativeVoiceContext, NativeVoiceItem, NativeVoiceRole};
    let items = history
        .into_iter()
        .map(|item| {
            let role = match Role::try_from(item.role).ok()? {
                Role::Developer => NativeVoiceRole::Developer,
                Role::User => NativeVoiceRole::User,
                Role::Assistant => NativeVoiceRole::Assistant,
                Role::Unspecified => return None,
            };
            Some(NativeVoiceItem {
                role,
                text: item.text,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(NativeVoiceContext { prompt, items })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lost_native_wire_cannot_confirm_retirement() -> Result<(), AppError> {
        let target = NativeTextTarget {
            snapshot: SnapshotId::parse("snapshot".into())?,
            native_session: NativeConversationId::parse("native".into())?,
        };
        let key = BearerSecret::generate()?;
        let source = c::CaptureSource::default();
        let channel = tonic::transport::Endpoint::from_static("http://127.0.0.1:1").connect_lazy();
        let mut capture = ConnectorCaptureClient::new(channel);
        for drained in [false, true] {
            let retirement = RetirementFence::default();
            let (sender, closed) = tokio::sync::watch::channel(drained);
            retirement.install(ActiveCall {
                target: target.clone(),
                offer: c::ConnectorCallLeaseCheck::default(),
                closed,
                stop: CancellationToken::new(),
            })?;
            drop(sender);
            let result = retirement
                .before_delivery(&target, &source, &key, &mut capture)
                .await;
            if drained {
                result?;
            } else {
                assert_eq!(
                    result
                        .err()
                        .ok_or("Retirement was not verified")?
                        .to_string(),
                    "Native voice retirement could not be confirmed",
                );
            }
        }
        Ok(())
    }
}
