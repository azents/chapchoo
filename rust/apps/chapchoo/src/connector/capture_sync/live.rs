use super::*;
use chapchoo_harness::{InteractiveRequest, InteractiveResponse, NativeForeground};
pub(super) async fn publish_live(
    native: NativeHandle,
    channel: Channel,
    origin: captured::CaptureSource,
    key: &BearerSecret,
    stop: &CancellationToken,
    published: PublishedRequests,
    sample_sequence: i64,
) -> Result<(), AppError> {
    if stop.is_cancelled() {
        return Ok(());
    }
    let mut client = ConnectorCaptureClient::new(channel)
        .max_decoding_message_size(64 * 1024)
        .max_encoding_message_size(64 * 1024);
    let Some(current) = client
        .current(request(
            captured::CurrentCaptureRequest {
                source: Some(origin.clone()),
            },
            key,
        )?)
        .await?
        .into_inner()
        .conversation
    else {
        return Ok(());
    };
    if current.status != captured::CaptureStatus::Ready as i32 {
        return Ok(());
    }
    let target = captured::NativeTarget {
        snapshot_id: current.snapshot_id.ok_or("Missing source snapshot")?,
        native_session_id: current.native_session_id.ok_or("Missing native session")?,
    };
    let mut pending = None;
    match native.observe().await {
        Ok(observed) => {
            if let Some(model) = observed.model
                && let Some(native) = observed.target.as_ref()
                && native.snapshot.as_str() == target.snapshot_id
                && native.native_session.as_str() == target.native_session_id
            {
                // Bound model observation so it cannot starve foreground and request reporting.
                let report = super::super::models::observe(
                    &mut client,
                    &origin,
                    key,
                    &current.conversation_id,
                    native,
                    model,
                );
                if !matches!(
                    tokio::time::timeout(Duration::from_secs(2), report).await,
                    Ok(Ok(()))
                ) {
                    tracing::debug!("Model observation was not accepted");
                }
            }
            if let Some(position) = observed.position {
                if observed.target.as_ref().is_none_or(|source| {
                    source.snapshot.as_str() != target.snapshot_id
                        || source.native_session.as_str() != target.native_session_id
                }) {
                    return Err("Native observed source changed".into());
                }
                let foreground = match observed.foreground {
                    NativeForeground::Idle => captured::Foreground::Idle,
                    NativeForeground::Running => captured::Foreground::Running,
                    NativeForeground::RequiresAction => captured::Foreground::RequiresAction,
                    NativeForeground::OtherActive => captured::Foreground::OtherActive,
                    NativeForeground::Unknown => return Ok(()),
                };
                if let Some(work) = &observed.work
                    && (work.snapshot.as_str() != target.snapshot_id
                        || work.native_session.as_str() != target.native_session_id)
                {
                    return Err("Native observed source changed".into());
                }
                // Check actual native wait authority before publishing any
                // display lease, even if publishing the request later fails.
                let requests = native.pending_requests().await;
                let activity = if requests.as_ref().is_ok_and(Vec::is_empty) {
                    observed.chat_activity
                } else {
                    None
                };
                pending = Some(requests);
                client
                    .report_native(request(
                        captured::NativeStateReport {
                            source: Some(origin.clone()),
                            conversation_id: current.conversation_id.clone(),
                            target: Some(target.clone()),
                            position: Some(super::position(&position)),
                            foreground: foreground as i32,
                            activity: Some(activity_sample(sample_sequence, activity)),
                            work_id: observed.work.map(|work| work.work_id),
                            preparation: observed.preparation.map(|value| {
                                captured::NativePreparation {
                                    freshness: match value.freshness {
                                        chapchoo_harness::Freshness::Current => {
                                            captured::PreparationFreshness::Current
                                        }
                                        chapchoo_harness::Freshness::TransientLookupFailure => {
                                            captured::PreparationFreshness::TransientLookupFailure
                                        }
                                    } as i32,
                                    node: value.versions.node,
                                    adapter: value.versions.adapter,
                                    codex: value.versions.codex,
                                    github_computer_revision: value.github_computer_revision,
                                }
                            }),
                            authentication_id: observed.authentication_id,
                            applied_supply: observed.applied_supply.map(|supply| {
                                captured::HarnessSupply {
                                    choice: Some(match supply {
                                        chapchoo_domain::HarnessSupply::Managed => {
                                            captured::harness_supply::Choice::Managed(())
                                        }
                                        chapchoo_domain::HarnessSupply::Existing(path) => {
                                            captured::harness_supply::Choice::ExistingCodexPath(
                                                path.as_str().into(),
                                            )
                                        }
                                    }),
                                }
                            }),
                        },
                        key,
                    )?)
                    .await?;
            }
        }
        Err(chapchoo_harness::Error::NotAdmitted) => {}
        Err(error) => return Err(error.into()),
    }
    if stop.is_cancelled() {
        return Ok(());
    }
    let mut active = BTreeMap::new();
    let mut expirations = BTreeMap::new();
    let requests = match pending {
        Some(requests) => requests?,
        None => native.pending_requests().await?,
    };
    for pending in requests {
        let (token, position, kind) = match pending {
            InteractiveRequest::Permission {
                id,
                occurrence,
                request,
            } => {
                expirations.insert(
                    id.clone(),
                    (
                        occurrence.clone(),
                        InteractiveResponse::expire_permission(id.clone(), &request),
                    ),
                );
                (id, occurrence, captured::RequestKind::Permission)
            }
            InteractiveRequest::Form { id, occurrence, .. } => {
                (id, occurrence, captured::RequestKind::Form)
            }
        };
        if active.len() >= 32 {
            return Err("Pending native requests exceeded their bounded profile".into());
        }
        active.insert(
            token.clone(),
            captured::LiveRequestReport {
                source: Some(origin.clone()),
                conversation_id: current.conversation_id.clone(),
                target: Some(target.clone()),
                position: Some(super::position(&position)),
                kind: kind as i32,
                responder_token: token,
                open: true,
            },
        );
    }
    let previous = published.lock().await.clone();
    for (token, report) in previous {
        if stop.is_cancelled() {
            return Ok(());
        }
        if report.conversation_id == current.conversation_id
            && report.target.as_ref() == Some(&target)
            && !active.contains_key(&token)
        {
            let closed = captured::LiveRequestReport {
                source: Some(origin.clone()),
                open: false,
                ..report
            };
            client.report_request(request(closed, key)?).await?;
        }
    }
    for report in active.values() {
        if stop.is_cancelled() {
            return Ok(());
        }
        let observation = client
            .report_request(request(report.clone(), key)?)
            .await?
            .into_inner();
        if observation.approval_expired
            && let Some((occurrence, response)) = expirations.remove(&report.responder_token)
        {
            match native
                .respond_to_expired_permission(occurrence, response)
                .await
            {
                Ok(()) | Err(chapchoo_harness::Error::NotAdmitted) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    *published.lock().await = active;
    Ok(())
}

fn activity_sample(
    sequence: i64,
    activity: Option<chapchoo_domain::NativeChatActivity>,
) -> captured::NativeActivitySample {
    use captured::ChatActivityKind as K;
    use chapchoo_domain::NativeChatActivity as A;
    let (kind, integration_id) = match activity {
        None => (K::Unspecified, None),
        Some(A::Thinking) => (K::Thinking, None),
        Some(A::Computer) => (K::Computer, None),
        Some(A::Writing) => (K::Writing, None),
        Some(A::External(id)) => (K::External, id),
        Some(A::OtherBuiltin) => (K::OtherBuiltin, None),
    };
    captured::NativeActivitySample {
        sequence,
        kind: kind as i32,
        integration_id,
    }
}
