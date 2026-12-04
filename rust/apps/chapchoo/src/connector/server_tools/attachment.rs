//! Locally fenced dispatch of an already qualified Agent attachment set.
use super::*;
use chapchoo_harness::{ContinuationRoute, NativeTextTarget};
use chapchoo_protocol::{conversations::NativeTarget, server_tools as wire};
use chapchoo_rpc::{
    AttachmentPublicationClient, AttachmentPublicationError as Error, AttachmentPublicationOutcome,
    PreviewDerivative,
};

#[derive(Clone)]
struct Fence {
    current: CurrentRoute,
    route: ContinuationRoute,
    owner: Arc<ordering::Owner>,
    recipient: Recipient,
    cancel: Arc<handler::Cancel>,
}

impl Fence {
    /// Lock order is route -> launch -> cancellation. Only an in-memory check
    /// or nonblocking channel enqueue may run inside this critical section.
    fn while_current<T>(
        &self,
        target: &NativeTextTarget,
        action: impl FnOnce() -> T,
    ) -> Result<T, Error> {
        let route = lock(&self.current.0);
        if !route
            .as_ref()
            .is_some_and(|(route, _)| route.restore_route.same_generation(&self.route))
        {
            return Err(Error::OwnerChanged);
        }
        self.owner
            .with_attachment_target(&self.recipient, |_, actual| {
                if actual != target {
                    return Err(Error::OwnerChanged);
                }
                self.cancel.before_cancel(action).ok_or(Error::OwnerChanged)
            })
            .ok_or(Error::OwnerChanged)?
    }
}

/// The invocation task must retain the returned observation until settlement.
/// File metadata passed here must come from the authorized retained originals.
pub(super) async fn dispatch(
    state: &State,
    cancellation: Arc<handler::Cancel>,
    receipts: ordering::Wait,
    arguments: Vec<u8>,
    originals: Vec<wire::AttachmentOriginal>,
    previews: Vec<Option<PreviewDerivative>>,
) -> Result<AttachmentPublicationOutcome, Error> {
    if state.external.is_some() || state.stop.is_cancelled() {
        return Err(Error::OwnerChanged);
    }
    let route = state.route.snapshot().map_err(|_| Error::OwnerChanged)?;
    let (target, launch) = state
        .ordering
        .with_attachment_target(&state.recipient, |binding, target| {
            (
                target.clone(),
                wire::AttachmentLaunch {
                    execution_id: binding.execution_id.clone(),
                    operation_id: binding.operation_id.clone(),
                    target: Some(NativeTarget {
                        snapshot_id: target.snapshot.as_str().into(),
                        native_session_id: target.native_session.as_str().into(),
                    }),
                },
            )
        })
        .ok_or(Error::OwnerChanged)?;
    let scope = rpc::scope(&route, &state.recipient);
    let fence = Fence {
        current: state.route.clone(),
        route: route.restore_route,
        owner: state.ordering.clone(),
        recipient: state.recipient.clone(),
        cancel: cancellation.clone(),
    };
    let preflight = fence.clone();
    let expected = target.clone();
    let client = AttachmentPublicationClient::new(route.channel, route.key);
    let prepared = tokio::select! {
        biased;
        _ = cancellation.cancelled() => return Err(Error::OwnerChanged),
        _ = state.stop.cancelled() => return Err(Error::OwnerChanged),
        result = client.prepare(wire::SubmitAttachment {
            scope: Some(scope), launch: Some(launch), send_arguments_json: arguments, originals,
        }, previews, move || preflight.while_current(&expected, || ()).is_ok()) => result?,
    };
    tokio::select! {
        biased;
        _ = cancellation.cancelled() => return Err(Error::OwnerChanged),
        _ = state.stop.cancelled() => return Err(Error::OwnerChanged),
        ready = receipts.ready() => ready.map_err(|_| Error::OwnerChanged)?,
    }
    fence.while_current(&target, || prepared.dispatch())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use chapchoo_domain::{NativeConversationId, SnapshotId};
    use chapchoo_harness::NativeAuthenticationBinding;
    use std::cell::Cell;

    #[tokio::test]
    async fn only_current_route_launch_target_and_uncancelled_call_can_enqueue()
    -> Result<(), AppError> {
        let routes = CurrentRoute::default();
        let key = BearerSecret::generate()?;
        let channel = tonic::transport::Endpoint::from_static("http://127.0.0.1:1").connect_lazy();
        let source = CaptureSource {
            session_id: "session".into(),
            control_id: "control".into(),
            connection_id: "same-public-connection".into(),
        };
        routes.update(channel.clone(), source.clone(), &key)?;
        let recipient = Recipient {
            agent_id: "agent".into(),
            conversation_id: "conversation".into(),
        };
        let ordering = ordering::Ordering::default();
        let binding = NativeAuthenticationBinding {
            agent_id: recipient.agent_id.clone(),
            conversation_id: recipient.conversation_id.clone(),
            operation_id: "first-launch".into(),
            execution_id: "execution".into(),
            authentication_id: "authentication".into(),
            source: [1; 24],
        };
        let owner = ordering.open(binding.clone());
        let target = NativeTextTarget {
            snapshot: SnapshotId::parse("capture".into())?,
            native_session: NativeConversationId::parse("native".into())?,
        };
        let mut fence = Fence {
            current: routes.clone(),
            route: routes.snapshot()?.restore_route,
            owner: owner.clone(),
            recipient,
            cancel: Arc::new(handler::Cancel::default()),
        };
        let calls = Cell::new(0);
        let enqueue = || calls.set(calls.get() + 1);
        assert_eq!(
            fence.while_current(&target, enqueue),
            Err(Error::OwnerChanged)
        );
        owner.bind_verified_target(target.clone());
        fence.while_current(&target, enqueue)?;

        routes.update(channel, source, &key)?;
        assert_eq!(
            fence.while_current(&target, enqueue),
            Err(Error::OwnerChanged)
        );
        fence.route = routes.snapshot()?.restore_route;
        let successor = ordering.open(NativeAuthenticationBinding {
            operation_id: "next-launch".into(),
            ..binding
        });
        assert_eq!(
            fence.while_current(&target, enqueue),
            Err(Error::OwnerChanged)
        );
        successor.bind_verified_target(target.clone());
        fence.owner = successor;
        let wrong_target = NativeTextTarget {
            snapshot: SnapshotId::parse("other".into())?,
            ..target.clone()
        };
        assert_eq!(
            fence.while_current(&wrong_target, enqueue),
            Err(Error::OwnerChanged)
        );
        fence.cancel.notify();
        assert_eq!(
            fence.while_current(&target, enqueue),
            Err(Error::OwnerChanged)
        );
        assert_eq!(calls.get(), 1);
        Ok(())
    }
}
