//! Bounded, Connector-only reader of an attachment input's unchanged body.

use crate::StagingError;
use chapchoo_crypto::BearerSecret;
use chapchoo_domain::ConversationText;
use chapchoo_protocol::conversations::{
    AttachmentPickupRequest, InputChunk, StagedInputChunkRequest,
    connector_capture_client::ConnectorCaptureClient,
};
use std::sync::Arc;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::Instant,
};
use tokio_util::sync::CancellationToken;
use tonic::{Request, transport::Channel};

const CHUNK_BYTES: usize = 32 * 1024;
const BODY_BYTES: u32 = 16 * 1024 * 1024;

/// Owns its byte-budget permit for as long as the body lives.
pub struct StagedInputBody {
    text: ConversationText,
    _permit: OwnedSemaphorePermit,
}
impl std::fmt::Debug for StagedInputBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StagedInputBody([REDACTED])")
    }
}
impl StagedInputBody {
    pub fn as_str(&self) -> &str {
        self.text.as_str()
    }

    /// No fallback to PullInput. Requires a separate empty terminal response
    /// after the last byte so withdrawal cannot be treated as completion.
    pub async fn pull(
        channel: Channel,
        credential: &BearerSecret,
        pickup: &AttachmentPickupRequest,
        stage_call_id: &str,
        capacity: Arc<Semaphore>,
        deadline: Instant,
        withdrawn: &CancellationToken,
    ) -> Result<Self, StagingError> {
        let mut client = ConnectorCaptureClient::new(channel)
            .max_decoding_message_size(64 * 1024)
            .max_encoding_message_size(64 * 1024);
        let mut authorization: tonic::metadata::AsciiMetadataValue =
            format!("Bearer {}", credential.expose())
                .parse()
                .map_err(|_| StagingError::Authorization)?;
        authorization.set_sensitive(true);
        let mut body = BodyChunks::default();
        loop {
            let mut request = Request::new(StagedInputChunkRequest {
                pickup: Some(pickup.clone()),
                stage_call_id: stage_call_id.to_owned(),
                offset: body.offset()?,
            });
            request
                .metadata_mut()
                .insert("authorization", authorization.clone());
            request.set_timeout(deadline.saturating_duration_since(Instant::now()));
            let chunk = tokio::select! {
                biased;
                () = withdrawn.cancelled() => return Err(StagingError::Withdrawn),
                () = tokio::time::sleep_until(deadline) => return Err(StagingError::Deadline),
                result = client.pull_staged_input(request) => result?.into_inner(),
            };
            if body.push(chunk, &capacity)? {
                return body.finish();
            }
        }
    }
}

#[derive(Default)]
struct BodyChunks {
    bytes: Vec<u8>,
    allocation: Option<(u32, OwnedSemaphorePermit)>,
    completed: bool,
}
impl BodyChunks {
    fn offset(&self) -> Result<u32, StagingError> {
        u32::try_from(self.bytes.len()).map_err(|_| StagingError::Budget)
    }

    fn push(&mut self, chunk: InputChunk, capacity: &Arc<Semaphore>) -> Result<bool, StagingError> {
        let offset = self.offset()?;
        let total = chunk.total_bytes;
        if self.completed
            || chunk.offset != offset
            || total == 0
            || total > BODY_BYTES
            || self
                .allocation
                .as_ref()
                .is_some_and(|(expected, _)| *expected != total)
            || chunk.content.len() > CHUNK_BYTES
        {
            return Err(StagingError::Integrity);
        }
        if chunk.content.is_empty() {
            if offset != total {
                return Err(StagingError::Integrity);
            }
            self.completed = true;
            return Ok(true);
        }
        let size = u32::try_from(chunk.content.len()).map_err(|_| StagingError::Budget)?;
        if offset.checked_add(size).is_none_or(|end| end > total) {
            return Err(StagingError::Integrity);
        }
        if self.allocation.is_none() {
            let permit = capacity
                .clone()
                .try_acquire_many_owned(total)
                .map_err(|_| StagingError::Budget)?;
            self.bytes
                .try_reserve_exact(total as usize)
                .map_err(|_| StagingError::Budget)?;
            self.allocation = Some((total, permit));
        }
        self.bytes.extend(chunk.content);
        Ok(false)
    }

    fn finish(self) -> Result<StagedInputBody, StagingError> {
        if !self.completed {
            return Err(StagingError::Integrity);
        }
        let (_, permit) = self.allocation.ok_or(StagingError::Integrity)?;
        let text = String::from_utf8(self.bytes).map_err(|_| StagingError::Integrity)?;
        Ok(StagedInputBody {
            text: ConversationText::parse(text).map_err(|_| StagingError::Integrity)?,
            _permit: permit,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(offset: u32, total_bytes: u32, content: &[u8]) -> InputChunk {
        InputChunk {
            offset,
            total_bytes,
            content: content.to_vec(),
        }
    }

    #[test]
    fn preserves_body_and_reserves_bytes_until_drop() -> Result<(), StagingError> {
        let text = "  본문 그대로\n";
        let bytes = text.as_bytes();
        let total = u32::try_from(bytes.len()).map_err(|_| StagingError::Budget)?;
        let budget = Arc::new(Semaphore::new(bytes.len()));
        let mut body = BodyChunks::default();
        assert!(!body.push(chunk(0, total, &bytes[..3]), &budget)?);
        assert!(!body.push(chunk(3, total, &bytes[3..]), &budget)?);
        assert_eq!(budget.available_permits(), 0);
        assert!(body.push(chunk(total, total, &[]), &budget)?);
        let body = body.finish()?;
        assert_eq!(body.as_str(), text);
        assert_eq!(budget.available_permits(), 0);
        drop(body);
        assert_eq!(budget.available_permits(), bytes.len());
        Ok(())
    }

    #[test]
    fn rejects_early_terminal_offsets_total_changes_and_excess() -> Result<(), StagingError> {
        let budget = Arc::new(Semaphore::new(5));
        let mut body = BodyChunks::default();
        assert!(!body.push(chunk(0, 5, b"ab"), &budget)?);
        for bad in [
            chunk(2, 5, b""),
            chunk(1, 5, b"bc"),
            chunk(2, 4, b"cd"),
            chunk(2, 5, b"cdef"),
        ] {
            assert!(matches!(
                body.push(bad, &budget),
                Err(StagingError::Integrity)
            ));
        }
        assert!(!body.push(chunk(2, 5, b"cde"), &budget)?);
        assert!(matches!(body.finish(), Err(StagingError::Integrity)));
        assert_eq!(budget.available_permits(), 5);
        assert!(matches!(
            BodyChunks::default().push(chunk(0, 6, b"a"), &budget),
            Err(StagingError::Budget)
        ));
        Ok(())
    }
}
