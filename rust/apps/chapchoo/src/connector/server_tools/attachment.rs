//! Locally fenced dispatch of an already qualified Agent attachment set.
use super::*;
use chapchoo_harness::{
    AttachmentDirectory, AttachmentPreviewWorkers, ContinuationRoute, NativeStorage,
    NativeTextTarget, OpenAttachmentFile,
};
use chapchoo_protocol::{conversations::NativeTarget, server_tools as wire};
use chapchoo_rpc::{
    AttachmentPublicationClient, AttachmentPublicationError as Error, PreviewDerivative,
    StagedOriginalIdentifier,
};

const MAX_FILES: usize = 10;
const MAX_PATH_BYTES: usize = 4096;

#[derive(Clone)]
pub(in crate::connector) struct AgentFiles {
    directory: AttachmentDirectory,
    workspace: std::path::PathBuf,
    identify: Arc<StagedOriginalIdentifier>,
    previews: AttachmentPreviewWorkers,
    capacity: Arc<Semaphore>,
}

impl AgentFiles {
    pub(in crate::connector) fn new(
        storage: &NativeStorage,
        identify: Arc<StagedOriginalIdentifier>,
    ) -> Result<Self, AppError> {
        Ok(Self::from_workspace(
            storage.attachment_workspace()?,
            storage.workspace(),
            identify,
        ))
    }

    pub(in crate::connector) fn from_workspace(
        directory: AttachmentDirectory,
        workspace: std::path::PathBuf,
        identify: Arc<StagedOriginalIdentifier>,
    ) -> Self {
        Self {
            directory,
            workspace,
            identify,
            previews: AttachmentPreviewWorkers::default(),
            capacity: Arc::new(Semaphore::new(1)),
        }
    }
}

pub(super) fn selectors(value: serde_json::Value) -> Result<Vec<String>, rmcp::ErrorData> {
    let invalid = || {
        rmcp::ErrorData::invalid_params(
            "Files must be a nonempty ordered list of distinct workspace-relative paths",
            None,
        )
    };
    let paths: Vec<String> = serde_json::from_value(value).map_err(|_| invalid())?;
    let unique: std::collections::BTreeSet<_> = paths.iter().collect();
    if !(1..=MAX_FILES).contains(&paths.len())
        || unique.len() != paths.len()
        || paths.iter().any(|path| {
            path.len() > MAX_PATH_BYTES
                || path.chars().any(char::is_control)
                || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        })
    {
        return Err(invalid());
    }
    Ok(paths)
}

pub(super) fn advertise(catalog: &mut rmcp::model::ListToolsResult) -> Result<(), AppError> {
    let send = catalog
        .tools
        .first_mut()
        .ok_or("No built-in send declaration")?;
    let properties = Arc::make_mut(&mut send.input_schema)
        .get_mut("properties")
        .and_then(serde_json::Value::as_object_mut)
        .ok_or("Invalid built-in send properties")?;
    properties.insert("files".into(), serde_json::json!({
        "type": "array", "minItems": 1, "maxItems": MAX_FILES, "uniqueItems": true,
        "description": "Files to publish with the message in this conversation, relative to the current workspace.",
        "items": {"type": "string", "minLength": 1, "maxLength": MAX_PATH_BYTES}
    }));
    Ok(())
}

async fn prepare_files(
    files: &AgentFiles,
    paths: Vec<String>,
    fence: &Fence,
    target: &NativeTextTarget,
    permit: &Arc<tokio::sync::OwnedSemaphorePermit>,
) -> Result<Preparation, Error> {
    let mut batch = Preparation {
        descriptors: Vec::with_capacity(paths.len()),
        originals: Vec::with_capacity(paths.len()),
        previews: Vec::with_capacity(paths.len()),
    };
    let mut unique = std::collections::BTreeSet::new();
    for path in paths {
        fence.while_current(target, || ())?;
        let name = path
            .rsplit('/')
            .next()
            .ok_or(Error::InvalidPreparation)?
            .to_owned();
        let full_path = files.workspace.join(&path);
        let full_path = full_path
            .to_str()
            .filter(|value| value.len() <= MAX_PATH_BYTES)
            .ok_or(Error::InvalidPreparation)?
            .to_owned();
        let directory = files.directory.clone();
        let identify = files.identify.clone();
        let charge = permit.clone();
        let (file, identity, physical) = tokio::task::spawn_blocking(move || {
            let _charge = charge;
            let file = directory.open_regular(&path)?;
            let identity = identify(file.descriptor(), std::path::Path::new(&path))?;
            use std::os::unix::fs::MetadataExt;
            let meta = std::fs::File::from(file.descriptor().try_clone_to_owned()?).metadata()?;
            Ok::<_, std::io::Error>((file, identity, (meta.dev(), meta.ino())))
        })
        .await
        .map_err(|_| Error::InvalidPreparation)?
        .map_err(|_| Error::InvalidPreparation)?;
        if !unique.insert(physical) {
            return Err(Error::InvalidPreparation);
        }
        fence.while_current(target, || ())?;
        let (file, preview) = files
            .previews
            .prepare(file)
            .await
            .map_err(|_| Error::InvalidPreparation)?;
        let preview = preview
            .map(|result| PreviewDerivative::from_prepared_png(result.into_png()))
            .transpose()?;
        batch.originals.push(
            wire::AttachmentOriginal {
                display_name: name,
                original_path: if identity.kind == "macos-token-v2" {
                    String::new()
                } else {
                    full_path
                },
                size_bytes: file.size_bytes(),
                identity_kind: identity.kind,
                volume_identity: identity.volume,
                file_identity: identity.file,
                needs_preview: preview.is_some(),
                mac_reference: None,
            }
            .encode_location(),
        );
        batch.descriptors.push(file);
        batch.previews.push(preview);
    }
    Ok(batch)
}

struct Preparation {
    descriptors: Vec<OpenAttachmentFile>,
    originals: Vec<wire::AttachmentOriginal>,
    previews: Vec<Option<PreviewDerivative>>,
}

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

pub(super) fn not_published() -> rmcp::ErrorData {
    rmcp::ErrorData::internal_error("Attachment send stopped before publication", None)
}

pub(super) async fn invoke(
    state: &State,
    cancellation: Arc<handler::Cancel>,
    receipts: ordering::Wait,
    arguments: Vec<u8>,
    paths: Vec<String>,
) -> Result<rmcp::model::CallToolResult, rmcp::ErrorData> {
    let Dispatched { outcome, .. } = dispatch(state, cancellation, receipts, arguments, paths)
        .await
        .map_err(|_| not_published())?;
    // No suspension point between commit enqueue and marking the effect.
    let mut effect = rpc::EffectBoundary::started(state);
    let result = match outcome.observe().await {
        Ok(result) => result,
        Err(Error::Rejected) => {
            effect.settled();
            return Err(rmcp::ErrorData::invalid_params(
                "Attachment publication rejected",
                None,
            ));
        }
        Err(_) => return Err(rpc::unavailable()),
    };
    effect.settled();
    let result: rmcp::model::CallToolResult =
        serde_json::from_slice(&result).map_err(|_| rpc::representation())?;
    if result.result_type.is_some() {
        return Err(rpc::representation());
    }
    Ok(result)
}

struct Dispatched {
    outcome: chapchoo_rpc::AttachmentPublicationOutcome,
    _descriptors: Vec<OpenAttachmentFile>,
    _permit: Arc<tokio::sync::OwnedSemaphorePermit>,
}

async fn dispatch(
    state: &State,
    cancellation: Arc<handler::Cancel>,
    receipts: ordering::Wait,
    arguments: Vec<u8>,
    paths: Vec<String>,
) -> Result<Dispatched, Error> {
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
        route: route.restore_route.clone(),
        owner: state.ordering.clone(),
        recipient: state.recipient.clone(),
        cancel: cancellation.clone(),
    };
    let preflight = fence.clone();
    let expected = target.clone();
    let files = state
        .files_on_route(&route)
        .cloned()
        .ok_or(Error::OwnerChanged)?;
    let permit = Arc::new(
        files
            .capacity
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error::BeforeCommit)?,
    );
    let Preparation {
        descriptors,
        originals,
        previews,
    } = tokio::select! {
        biased;
        _ = cancellation.cancelled() => return Err(Error::OwnerChanged),
        result = prepare_files(&files, paths, &fence, &target, &permit) => result?,
    };
    // Wait before opening the server invocation: it owns an execution slot
    // until commitment, and a preceding input receipt must be free to settle.
    tokio::select! {
        biased;
        _ = cancellation.cancelled() => return Err(Error::OwnerChanged),
        ready = receipts.ready() => ready.map_err(|_| Error::OwnerChanged)?,
    }
    // A refreshed Control route must affirm the same built-in contract and
    // byte ingress. Check the pinned route, never a replacement mid-call.
    if !rpc::catalog(&route, &state.recipient)
        .await
        .is_ok_and(|(catalog, supported, _)| supported && catalog == state.catalog)
    {
        return Err(Error::OwnerChanged);
    }
    fence.while_current(&target, || ())?;
    let client = AttachmentPublicationClient::new(route.channel, route.key);
    let prepared = tokio::select! {
        biased;
        _ = cancellation.cancelled() => return Err(Error::OwnerChanged),
        _ = state.stop.cancelled() => return Err(Error::OwnerChanged),
        result = client.prepare(wire::SubmitAttachment {
            scope: Some(scope), launch: Some(launch), send_arguments_json: arguments, originals,
        }, previews, move || preflight.while_current(&expected, || ()).is_ok()) => result?,
    };
    fence.while_current(&target, || ())?;
    let directory = files.directory.clone();
    let workspace = files.workspace.clone();
    let charge = permit.clone();
    let descriptors = tokio::task::spawn_blocking(move || {
        let _charge = charge;
        directory.check_location(&workspace)?;
        descriptors
            .iter()
            .try_for_each(OpenAttachmentFile::check_unchanged)?;
        Ok::<_, std::io::Error>(descriptors)
    })
    .await
    .map_err(|_| Error::InvalidPreparation)?
    .map_err(|_| Error::InvalidPreparation)?;
    let outcome = fence.while_current(&target, || prepared.dispatch())??;
    Ok(Dispatched {
        outcome,
        _descriptors: descriptors,
        _permit: permit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chapchoo_domain::{NativeConversationId, SnapshotId};
    use chapchoo_harness::NativeAuthenticationBinding;
    use std::cell::Cell;

    mod wire_round_trip;

    #[tokio::test]
    async fn agent_files_require_a_new_witness_after_route_replacement() -> Result<(), AppError> {
        let current = CurrentRoute::default();
        let key = BearerSecret::generate()?;
        let channel = tonic::transport::Endpoint::from_static("http://127.0.0.1:1").connect_lazy();
        let first = CaptureSource {
            session_id: "session".into(),
            control_id: "control".into(),
            connection_id: "first".into(),
        };
        let temporary = tempfile::tempdir()?;
        let storage = NativeStorage::open(&temporary.path().canonicalize()?)?;
        let files = AgentFiles::new(
            &storage,
            Arc::new(|_, _| Err(std::io::Error::other("Fixture does not read originals"))),
        )?;
        current.open(channel.clone(), first.clone(), &key, true)?;
        assert!(matches!(
            current.snapshot()?.files,
            super::super::RouteFiles::Observing
        ));
        current.install_agent_files("first", files.clone());
        let old = current.snapshot()?;
        assert!(matches!(old.files, super::super::RouteFiles::Ready(_)));
        let replacement = CaptureSource {
            connection_id: "replacement".into(),
            ..first
        };
        current.open(channel, replacement, &key, true)?;
        assert!(!old.restore_route.is_open());
        current.install_agent_files("first", files.clone());
        assert!(matches!(
            current.snapshot()?.files,
            super::super::RouteFiles::Observing
        ));
        current.install_agent_files("replacement", files);
        assert!(matches!(
            current.snapshot()?.files,
            super::super::RouteFiles::Ready(_)
        ));
        Ok(())
    }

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
