//! A download retains one exact, verified descriptor for a bounded live route.
use chapchoo_harness::{AttachmentDirectory, OpenAttachmentFile};
use chapchoo_protocol::{
    control::{OriginalLocation, ReadSharedOriginal, ReadSharedOriginalResult},
    conversations::ChatOriginalChunk,
};
use chapchoo_rpc::StagedOriginalIdentifier;
use std::{collections::BTreeMap, io, path::PathBuf, sync::Arc, time::Duration};
use tokio::time::Instant;

use super::hosted_identity::SavedVolume;

const CHUNK: u64 = 32 * 1024;
const IDLE_BUDGET: Duration = Duration::from_secs(15);
const CONCURRENT: usize = 4;

pub(super) struct OriginalSource {
    pub directory: AttachmentDirectory,
    pub workspace: PathBuf,
    pub identify: Arc<StagedOriginalIdentifier>,
    pub volume: SavedVolume,
    #[cfg(target_os = "macos")]
    pub references: Arc<dyn super::MacReferences>,
}

struct OriginalRead {
    file: OpenAttachmentFile,
    location: OriginalLocation,
    next: u64,
    expires: Instant,
}

#[derive(Default)]
pub(super) struct OriginalReads {
    reading: BTreeMap<String, OriginalRead>,
}

impl OriginalReads {
    pub fn expire(&mut self) {
        self.reading.retain(|_, read| read.expires > Instant::now());
    }

    pub async fn read(
        &mut self,
        source: Option<&Arc<OriginalSource>>,
        request: ReadSharedOriginal,
    ) -> Option<ReadSharedOriginalResult> {
        let source = source?.clone();
        self.expire();
        let location = request.location?.decode_location()?;
        let scope = request.scope?;
        if request.read_id.is_empty() || request.read_id.len() > 128 {
            return None;
        }
        let previous = self.reading.remove(&request.read_id);
        if request.offset == 0 && (previous.is_some() || self.reading.len() >= CONCURRENT) {
            return None;
        }
        let (result, continuation) = tokio::task::spawn_blocking(move || {
            if request.offset == 0 {
                if !source
                    .volume
                    .matches(&location.identity_kind, &location.volume_identity)
                    || source.directory.check_location(&source.workspace).is_err()
                {
                    return (None, None);
                }
                #[cfg(target_os = "macos")]
                let relative = match source.references.lookup(&location.file_identity) {
                    Ok(p) if location.path.is_empty() => p.to_string_lossy().into_owned(),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        return (Some(missing()), None);
                    }
                    _ => return (None, None),
                };
                #[cfg(not(target_os = "macos"))]
                let Some(relative) = PathBuf::from(&location.path)
                    .strip_prefix(&source.workspace)
                    .ok()
                    .and_then(|path| path.to_str())
                    .map(str::to_owned)
                else {
                    return (None, None);
                };
                let file = match source.directory.open_regular(&relative) {
                    Ok(file) => file,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        return (Some(missing()), None);
                    }
                    Err(_) => return (None, None),
                };
                let Ok(identity) =
                    (source.identify)(file.descriptor(), std::path::Path::new(&relative))
                else {
                    return (None, None);
                };
                if identity.kind != location.identity_kind
                    || identity.volume != location.volume_identity
                {
                    return (None, None);
                }
                if identity.file != location.file_identity {
                    return (Some(missing()), None);
                }
                let Ok(format) = file.raster_format() else {
                    return (None, None);
                };
                let raster_content_type = match format {
                    Some(chapchoo_harness::AttachmentRasterFormat::Png) => "image/png",
                    Some(chapchoo_harness::AttachmentRasterFormat::Jpeg) => "image/jpeg",
                    Some(chapchoo_harness::AttachmentRasterFormat::WebP) => "image/webp",
                    Some(chapchoo_harness::AttachmentRasterFormat::Gif) => "image/gif",
                    None => "",
                };
                let read = OriginalRead {
                    file,
                    location,
                    next: 0,
                    expires: Instant::now() + IDLE_BUDGET,
                };
                piece(read, scope.probe, raster_content_type)
            } else if let Some(read) =
                previous.filter(|read| read.location == location && read.next == request.offset)
            {
                piece(read, false, "")
            } else {
                (None, None)
            }
        })
        .await
        .ok()?;
        if let Some(read) = continuation {
            self.reading.insert(request.read_id, read);
        }
        result
    }
}

fn missing() -> ReadSharedOriginalResult {
    ReadSharedOriginalResult {
        missing: true,
        chunk: None,
    }
}

fn piece(
    mut read: OriginalRead,
    probe: bool,
    raster_content_type: &str,
) -> (Option<ReadSharedOriginalResult>, Option<OriginalRead>) {
    let size_bytes = read.file.size_bytes();
    let offset = read.next;
    let length = if probe {
        0
    } else {
        (size_bytes - offset).min(CHUNK) as usize
    };
    let Ok(content) = read.file.read_chunk(offset, length) else {
        return (None, None);
    };
    read.next += length as u64;
    read.expires = Instant::now() + IDLE_BUDGET;
    (
        Some(ReadSharedOriginalResult {
            missing: false,
            chunk: Some(ChatOriginalChunk {
                size_bytes,
                offset,
                content,
                display_name: String::new(),
                raster_content_type: raster_content_type.into(),
                confirmed_missing: None,
            }),
        }),
        (!probe && read.next < size_bytes).then_some(read),
    )
}
