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
    let mut client = ConnectorCaptureClient::new(channel)
        .max_encoding_message_size(64 * 1024)
        .max_decoding_message_size(64 * 1024);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    cursor.retry_at = None;
    for insertion in batch.entries {
        if stop.is_cancelled() || tokio::time::Instant::now() >= deadline {
            break;
        }
        cursor.after = insertion.sequence;
        let grant = &insertion.publication;
        let report = super::super::operations::publish_input_insertion(
            &mut client,
            origin.clone(),
            &key,
            captured::InputCommand {
                agent_id: grant.agent_id.clone(),
                conversation_id: grant.conversation_id.clone(),
                operation_id: grant.operation_id.clone(),
                target: Some(captured::NativeTarget {
                    snapshot_id: boundary.snapshot.as_str().to_owned(),
                    native_session_id: boundary.native_session.as_str().to_owned(),
                }),
                publication: None,
            },
            grant.marker.clone(),
            insertion.native_item.clone(),
        );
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
