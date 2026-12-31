//! A bounded replay pass drains durable native insertion evidence.

use super::*;

#[derive(Default)]
pub(super) struct Cursor {
    snapshot: Option<SnapshotId>,
    after: u64,
    through: Option<u64>,
    retry_at: Option<tokio::time::Instant>,
}

impl Cursor {
    pub(super) fn may_retry(&self, now: tokio::time::Instant) -> bool {
        self.retry_at.is_none_or(|retry_at| retry_at <= now)
    }
}

pub(super) async fn advance(
    native: NativeHandle,
    channel: Channel,
    origin: captured::CaptureSource,
    key: BearerSecret,
    stop: CancellationToken,
    mut cursor: Cursor,
) -> Result<Cursor, AppError> {
    let Some(source) = native.capture_reader().current_source().await? else {
        return Ok(Cursor::default());
    };
    let Some(boundary) = source.current_boundary()? else {
        return Ok(Cursor::default());
    };
    if cursor.snapshot.as_ref() != Some(&boundary.snapshot) {
        cursor.snapshot = Some(boundary.snapshot.clone());
        cursor.after = 0;
        cursor.through = None;
    }
    let journal = source.clone();
    let after = cursor.after;
    let through = cursor.through;
    let batch =
        tokio::task::spawn_blocking(move || journal.pending_input_insertions(None, after, through))
            .await??;
    if batch.entries.is_empty() {
        cursor.after = 0;
        cursor.through = None;
        cursor.retry_at = None;
        return Ok(cursor);
    }
    cursor.through = Some(batch.through);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    cursor.retry_at = None;
    for insertion in batch.entries {
        if stop.is_cancelled() || tokio::time::Instant::now() >= deadline {
            break;
        }
        cursor.after = insertion.sequence;
        let report = publish_exact(channel.clone(), &origin, &key, &boundary, &insertion);
        if matches!(tokio::time::timeout_at(deadline, report).await, Ok(Ok(()))) {
            let journal = source.clone();
            tokio::task::spawn_blocking(move || journal.acknowledge_input_insertion(&insertion))
                .await??;
        } else {
            cursor.retry_at = Some(tokio::time::Instant::now() + Duration::from_secs(2));
        }
    }
    Ok(cursor)
}

async fn publish_exact(
    channel: Channel,
    origin: &captured::CaptureSource,
    key: &BearerSecret,
    boundary: &chapchoo_harness::CaptureBoundary,
    insertion: &chapchoo_harness::InputInsertion,
) -> Result<(), AppError> {
    let grant = &insertion.publication;
    let command = captured::InputCommand {
        agent_id: grant.agent_id.clone(),
        conversation_id: grant.conversation_id.clone(),
        operation_id: grant.operation_id.clone(),
        target: Some(wire_target(boundary)),
        publication: None,
    };
    if let Some(attachment) = &grant.attachment {
        return super::super::operations::publish_attachment_insertion(
            channel,
            key,
            captured::InputInsertionReport {
                source: Some(origin.clone()),
                command: Some(command),
                publication_id: grant.marker.clone(),
                event: Some(captured::input_insertion_report::Event::NativeItemId(
                    insertion.native_item.clone(),
                )),
            },
            attachment,
        )
        .await;
    }
    let mut client = ConnectorCaptureClient::new(channel)
        .max_encoding_message_size(64 * 1024)
        .max_decoding_message_size(64 * 1024);
    super::super::operations::publish_input_insertion(
        &mut client,
        origin.clone(),
        key,
        command,
        grant.marker.clone(),
        insertion.native_item.clone(),
    )
    .await
}

fn wire_target(boundary: &chapchoo_harness::CaptureBoundary) -> captured::NativeTarget {
    captured::NativeTarget {
        snapshot_id: boundary.snapshot.as_str().to_owned(),
        native_session_id: boundary.native_session.as_str().to_owned(),
    }
}

pub(super) async fn drain_after_retirement(
    capture: CaptureLog,
    owner: chapchoo_harness::NativeAuthenticationBinding,
    channel: Channel,
    origin: captured::CaptureSource,
    key: &BearerSecret,
) -> Result<(), AppError> {
    let boundary = capture
        .current_boundary()?
        .ok_or("Retired native source is unavailable")?;
    loop {
        let journal = capture.clone();
        let execution = owner.execution_id.clone();
        let batch = tokio::task::spawn_blocking(move || {
            journal.pending_input_insertions(Some(&execution), 0, None)
        })
        .await??;
        if batch.entries.is_empty() {
            break;
        }
        for insertion in batch.entries {
            publish_exact(channel.clone(), &origin, key, &boundary, &insertion).await?;
            let journal = capture.clone();
            tokio::task::spawn_blocking(move || journal.acknowledge_input_insertion(&insertion))
                .await??;
        }
    }
    let execution = owner.execution_id.clone();
    let count = tokio::task::spawn_blocking(move || capture.settled_input_count(&execution))
        .await??
        .ok_or("Retired native input journal is unavailable")?;
    let mut client = ConnectorCaptureClient::new(channel)
        .max_encoding_message_size(64 * 1024)
        .max_decoding_message_size(64 * 1024);
    client
        .seal_input_publications(request(
            captured::InputPublicationDrain {
                source: Some(origin),
                agent_id: owner.agent_id,
                conversation_id: owner.conversation_id,
                execution_id: owner.execution_id,
                target: Some(wire_target(&boundary)),
                settled_count: i64::try_from(count)?,
            },
            key,
        )?)
        .await?;
    Ok(())
}
