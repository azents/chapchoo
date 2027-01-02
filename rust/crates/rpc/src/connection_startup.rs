//! Client-owned startup dispatch. It never runs inside Connector stream admission.
use crate::PeerDelivery;
use chapchoo_domain::HarnessSupply;
use chapchoo_protocol::{control, conversations as wire};
use chapchoo_service::{
    ComputersService, ConnectionStartupAdmission, ConnectionStartupContext,
    ConnectionStartupTarget, ConversationService,
};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::watch,
    task::{Id, JoinError, JoinSet},
    time::{Instant, MissedTickBehavior},
};

const PAGE_LIMIT: u32 = 20;
const PAGE: usize = PAGE_LIMIT as usize;
const DISPATCH_BACKOFF: Duration = Duration::from_secs(15);

pub async fn reconcile_connection_startups(
    computers: Arc<ComputersService>,
    conversation: Arc<ConversationService>,
    delivery: PeerDelivery,
    admission: Arc<AtomicBool>,
    mut stop: watch::Receiver<bool>,
) {
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut after = None;
    let mut next_attempt = HashMap::<String, Instant>::new();
    let mut inflight = HashMap::<Id, String>::new();
    let mut tasks = JoinSet::new();
    loop {
        if stopped(&stop) {
            break;
        }
        tokio::select! {
            biased;
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    break;
                }
            }
            _ = interval.tick() => {
                if !admission.load(Ordering::Acquire) || stopped(&stop) || inflight.len() >= PAGE {
                    continue;
                }
                let page = match computers.connection_startup_targets(after.as_deref(), PAGE_LIMIT).await {
                    Ok(page) => page,
                    Err(error) => {
                        tracing::warn!(error = ?error, "Connection startup page failed");
                        continue;
                    }
                };
                let wrapped = page.len() < PAGE;
                after = if wrapped { None } else { page.last().map(|target| target.execution_id.clone()) };
                let now = Instant::now();
                next_attempt.retain(|_, until| *until > now);
                for target in page {
                    if stopped(&stop) || inflight.len() >= PAGE {
                        break;
                    }
                    if next_attempt.get(&target.execution_id).is_some_and(|until| *until > now)
                        || inflight.values().any(|existing| existing == &target.execution_id)
                    {
                        continue;
                    }
                    let computers = computers.clone();
                    let conversation = conversation.clone();
                    let delivery = delivery.clone();
                    let task_stop = stop.clone();
                    let execution = target.execution_id.clone();
                    let handle = tasks.spawn(async move {
                        dispatch_target(&computers, &conversation, &delivery, &task_stop, &target).await
                    });
                    inflight.insert(handle.id(), execution);
                }
            }
            finished = tasks.join_next_with_id(), if !tasks.is_empty() => {
                record_finish(&mut inflight, &mut next_attempt, finished);
            }
        }
    }
    while let Some(finished) = tasks.join_next_with_id().await {
        record_finish(&mut inflight, &mut next_attempt, Some(finished));
    }
}

fn stopped(stop: &watch::Receiver<bool>) -> bool {
    *stop.borrow() || stop.has_changed().is_err()
}

fn record_finish(
    inflight: &mut HashMap<Id, String>,
    next_attempt: &mut HashMap<String, Instant>,
    finished: Option<Result<(Id, Pace), JoinError>>,
) {
    let Some(finished) = finished else {
        return;
    };
    match finished {
        Ok((id, pace)) => {
            if let Some(execution) = inflight.remove(&id)
                && pace == Pace::Later
            {
                next_attempt.insert(execution, Instant::now() + DISPATCH_BACKOFF);
            }
        }
        Err(error) => {
            inflight.remove(&error.id());
            tracing::warn!(error = ?error, "Connection startup task failed");
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pace {
    Soon,
    Later,
}

fn setup_pace(
    refresh: bool,
    result: &Result<control::ConnectorInvocationResult, tonic::Status>,
) -> Pace {
    // A new common refresh already owns one persisted operation. Check its
    // observed state on the next tick so a fast turn can be followed promptly.
    // An unresolved repeat follows the normal startup dispatch backoff.
    if refresh
        && result.as_ref().is_ok_and(|reply| {
            reply.outcome == control::ForwardingOutcome::Completed as i32
                && reply
                    .result
                    .as_ref()
                    .is_some_and(|result| result.admitted == Some(true))
        })
    {
        Pace::Soon
    } else {
        Pace::Later
    }
}

async fn dispatch_target(
    computers: &ComputersService,
    conversation: &ConversationService,
    delivery: &PeerDelivery,
    stop: &watch::Receiver<bool>,
    target: &ConnectionStartupTarget,
) -> Pace {
    if stopped(stop) {
        return Pace::Soon;
    }
    let computer_id = &target.computer_id;
    let resolved = match &target.local_agent_id {
        Some(agent) => computers.resolve_local_connector_route(agent).await,
        None => computers.resolve_connector_route(computer_id).await,
    };
    let route = match resolved {
        Ok(Some(route)) => route,
        Ok(None) => return Pace::Soon,
        Err(error) => {
            tracing::warn!(error = ?error, "Connection startup route lookup failed");
            return Pace::Soon;
        }
    };
    if stopped(stop) {
        return Pace::Soon;
    }
    let admissions = match conversation
        .admit_connection_startup(computer_id, &route, &target.execution_id)
        .await
    {
        Ok(admissions) => admissions,
        Err(error) => {
            tracing::warn!(error = ?error, "Connection startup admission failed");
            return Pace::Soon;
        }
    };
    if admissions.is_empty() {
        return Pace::Soon;
    }
    let mut pace = Pace::Soon;
    for admission in admissions {
        if stopped(stop) {
            break;
        }
        let (admission, already_sealed) = match admission {
            ConnectionStartupAdmission::Settled {
                agent_id,
                conversation_id,
                ..
            } => {
                let refresh = async {
                    let selected = conversation
                        .project_instructions_for_startup(&route, &agent_id, &conversation_id)
                        .await?;
                    let catalog = chapchoo_service::ConversationToolBackend::catalog_definition_with_delegation(route.work_sessions)?;
                    conversation
                        .admit_project_refresh(
                            &route,
                            &agent_id,
                            &conversation_id,
                            &selected,
                            &catalog,
                            chapchoo_service::AcceptanceTime::System.now()?,
                        )
                        .await
                }
                .await;
                match refresh {
                    Ok(Some(dispatch)) => (dispatch, true),
                    Ok(None) => continue,
                    Err(error) => {
                        tracing::warn!(error=?error, "Project configuration refresh admission failed");
                        continue;
                    }
                }
            }
            other => (other, false),
        };
        let ConnectionStartupAdmission::Dispatch {
            agent_id,
            conversation_id,
            operation_id,
            computer_request_id,
            execution_id,
            requested_supply,
            fresh_native_allowed,
            require_retained_source,
            context,
            expires_at,
        } = admission
        else {
            continue;
        };
        let allowed = match conversation
            .connection_startup_may_dispatch(computer_id, &route, &operation_id)
            .await
        {
            Ok(allowed) => allowed,
            Err(error) => {
                tracing::warn!(error = ?error, "Connection startup dispatch gate failed");
                continue;
            }
        };
        if !allowed || stopped(stop) {
            continue;
        }
        let draft = chapchoo_service::ConversationInputPreparation {
            agent_id: &agent_id,
            conversation_id: &conversation_id,
            operation_id: &operation_id,
        };
        let preserved = async {
            if already_sealed {
                return Ok::<(), chapchoo_service::ServiceError>(());
            }
            let catalog =
                chapchoo_service::ConversationToolBackend::catalog_definition_with_delegation(
                    route.work_sessions,
                )?;
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                if stopped(stop) || Instant::now() >= deadline {
                    return Err(chapchoo_service::ServiceError::domain(
                        chapchoo_service::DomainReason::InvalidTransition,
                    ));
                }
                let selected = conversation
                    .project_instructions_for_startup(&route, &agent_id, &conversation_id)
                    .await?;
                match conversation
                    .seal_startup_project_instructions(
                        &route,
                        &draft,
                        &selected,
                        &catalog,
                        chapchoo_service::AcceptanceTime::System.now()?,
                    )
                    .await
                {
                    Ok(_) => return Ok(()),
                    Err(error)
                        if error.reason() == chapchoo_service::DomainReason::InvalidTransition =>
                    {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                    Err(error) => return Err(error),
                }
            }
        }
        .await;
        if let Err(error) = preserved {
            tracing::warn!(error=?error, "Project instruction preservation failed before startup");
            if let Err(error) = conversation
                .reject_unsealed_preparation(&route, &draft)
                .await
            {
                tracing::warn!(error=?error, "Unsealed connection preparation could not be settled");
            }
            continue;
        }
        let Some(call_id) = call_id() else {
            tracing::warn!("Connection startup call identity generation failed");
            continue;
        };
        let setup_context = setup_context(context, fresh_native_allowed, require_retained_source);
        let computer = control::ComputerContext {
            computer_id: computer_id.to_owned(),
            request_id: computer_request_id.clone(),
            execution_id,
        };
        let command = control::ConnectorCommand {
            identity: Some(control::CallIdentity {
                request_id: computer_request_id,
                call_id,
                connection_id: String::new(),
            }),
            computer: Some(computer.clone()),
            remaining_ms: 10_000,
            operation: Some(control::connector_command::Operation::Setup(
                wire::SetupCommand {
                    agent_id,
                    conversation_id,
                    operation_id,
                    supply: Some(wire_supply(requested_supply)),
                    context: Some(setup_context),
                    expires_at: Some(expires_at),
                },
            )),
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        // Delivery owns this call until it settles, including on scheduler shutdown.
        let result = if let Some(agent) = &target.local_agent_id
            && delivery.has_private_local_connectors()
        {
            delivery
                .local_connector(agent, &route, command, deadline)
                .await
        } else {
            delivery
                .connector(
                    control::ConnectorInvocation {
                        computer_id: computer_id.to_owned(),
                        local_agent_id: target.local_agent_id.clone(),
                        owner: None,
                        authority: Some(control::PeerAuthority {
                            context: Some(control::peer_authority::Context::Reconciliation(
                                control::ReconciliationAuthority {
                                    computer: Some(computer.clone()),
                                    owner: Some(control::ExpectedOwner {
                                        instance_id: route.component.control_id.clone(),
                                        connection_id: route.component.connection_id.clone(),
                                    }),
                                },
                            )),
                        }),
                        command: Some(command),
                    },
                    deadline,
                )
                .await
        };
        if setup_pace(already_sealed, &result) == Pace::Later {
            pace = Pace::Later;
        }
        if let Err(error) = result {
            tracing::warn!(error = ?error, "Connection startup dispatch failed");
        }
    }
    pace
}

fn call_id() -> Option<String> {
    chapchoo_crypto::BearerSecret::generate()
        .ok()
        .map(|secret| {
            secret
                .digest()
                .as_bytes()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect()
        })
}

fn wire_supply(supply: HarnessSupply) -> wire::HarnessSupply {
    wire::HarnessSupply {
        choice: Some(match supply {
            HarnessSupply::Managed => wire::harness_supply::Choice::Managed(()),
            HarnessSupply::Existing(path) => {
                wire::harness_supply::Choice::ExistingCodexPath(path.as_str().into())
            }
        }),
    }
}

fn setup_context(
    context: ConnectionStartupContext,
    fresh: bool,
    require_retained_source: bool,
) -> wire::setup_command::Context {
    match context {
        ConnectionStartupContext::Initial => {
            wire::setup_command::Context::Initial(wire::InitialNativeContext {
                allow_fresh: fresh,
                require_retained_source,
            })
        }
        ConnectionStartupContext::Existing {
            snapshot,
            native_session,
        } => wire::setup_command::Context::Existing(wire::NativeTarget {
            snapshot_id: snapshot.as_str().into(),
            native_session_id: native_session.as_str().into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_new_refresh_observes_next_tick_without_relaxing_startup_recovery() {
        let reply = |outcome, admitted| {
            Ok(control::ConnectorInvocationResult {
                outcome: outcome as i32,
                result: Some(control::ConnectorResult {
                    admitted,
                    ..Default::default()
                }),
            })
        };
        let accepted = reply(control::ForwardingOutcome::Completed, Some(true));
        assert!(setup_pace(true, &accepted) == Pace::Soon);
        assert!(setup_pace(false, &accepted) == Pace::Later);
        for result in [
            reply(control::ForwardingOutcome::Completed, Some(false)),
            reply(control::ForwardingOutcome::Completed, None),
            reply(control::ForwardingOutcome::Failed, Some(true)),
            Err(tonic::Status::unavailable("Fixture dispatch unavailable")),
        ] {
            assert!(setup_pace(true, &result) == Pace::Later);
        }
    }
}
