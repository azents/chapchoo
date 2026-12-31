//! Durable grant, observation and acknowledgement evidence for the captured native thread.

use super::{File, OpenOptions, Path, private_file};
use crate::Error;
use serde::{Deserialize, Serialize};
use std::os::unix::fs::OpenOptionsExt;
use std::{
    collections::BTreeMap,
    fmt,
    io::{BufRead, BufReader, Read, Write},
    ops::Bound::{Excluded, Included},
    sync::Arc,
};

const MAX_RECORD_BYTES: u64 = 16 * 1024 * 1024;
const REPORT_BATCH_SIZE: usize = 32;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputPublication {
    pub agent_id: String,
    pub conversation_id: String,
    pub execution_id: String,
    pub operation_id: String,
    pub marker: String,
    #[serde(default)]
    pub admission_order: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<AttachmentPublication>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachmentPublication {
    pub stage_call_id: String,
    pub originals: Vec<PublicationOriginal>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationOriginal {
    pub attachment_id: String,
    pub path: String,
    pub identity_kind: String,
    pub volume_identity: Vec<u8>,
    pub file_identity: Vec<u8>,
}

impl fmt::Debug for AttachmentPublication {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AttachmentPublication([REDACTED])")
    }
}

impl fmt::Debug for PublicationOriginal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PublicationOriginal([REDACTED])")
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct InputInsertion {
    pub publication: Arc<InputPublication>,
    pub turn: String,
    pub native_item: String,
    pub sequence: u64,
}

#[derive(Debug, Default)]
pub struct InputInsertionPage {
    pub through: u64,
    pub entries: Vec<InputInsertion>,
}

impl fmt::Debug for InputPublication {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("InputPublication([REDACTED])")
    }
}

impl fmt::Debug for InputInsertion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("InputInsertion([REDACTED])")
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum Record {
    Publication {
        publication: InputPublication,
        expected_turn: Option<String>,
    },
    Observation {
        marker: String,
        turn: String,
        item: String,
    },
    Acknowledgement {
        marker: String,
        item: String,
    },
}

#[derive(Default)]
struct Index {
    publications: BTreeMap<String, (Arc<InputPublication>, Option<String>)>,
    operations: BTreeMap<String, String>,
    items: BTreeMap<String, InputInsertion>,
    first_insertions: BTreeMap<String, u64>,
    pending: BTreeMap<u64, String>,
    sequence: u64,
}

pub(super) struct InputJournal {
    file: File,
    index: Index,
    failed: bool,
}

impl InputJournal {
    pub(super) fn sequence(&self) -> u64 {
        self.index.sequence
    }

    pub(super) fn open(directory: &Path) -> Result<Self, Error> {
        let path = directory.join("input-insertions.jsonl");
        let file = match OpenOptions::new()
            .read(true)
            .append(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(nix::libc::O_NOFOLLOW)
            .open(&path)
        {
            Ok(file) => {
                File::open(directory)
                    .and_then(|directory| directory.sync_all())
                    .map_err(|_| Error::CaptureUnavailable)?;
                file
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                private_file(&path, false)?
            }
            Err(_) => return Err(Error::CaptureUnavailable),
        };
        let mut reader = BufReader::new(file.try_clone().map_err(|_| Error::CaptureUnavailable)?);
        let mut index = Index::default();
        let mut complete_bytes = 0u64;
        loop {
            let mut bytes = Vec::new();
            let length = reader
                .by_ref()
                .take(MAX_RECORD_BYTES + 1)
                .read_until(b'\n', &mut bytes)
                .map_err(|_| Error::CaptureCorrupt)?;
            if length == 0 {
                break;
            }
            let length = u64::try_from(length).map_err(|_| Error::CaptureCorrupt)?;
            if length > MAX_RECORD_BYTES {
                return Err(Error::CaptureCorrupt);
            }
            if bytes.last() != Some(&b'\n') {
                // There is no committed entry after an incomplete final record.
                file.set_len(complete_bytes)
                    .and_then(|()| file.sync_all())
                    .map_err(|_| Error::CaptureUnavailable)?;
                break;
            }
            let record = serde_json::from_slice(&bytes).map_err(|_| Error::CaptureCorrupt)?;
            index.apply(record)?;
            complete_bytes = complete_bytes
                .checked_add(length)
                .ok_or(Error::CaptureCorrupt)?;
        }
        Ok(Self {
            file,
            index,
            failed: false,
        })
    }

    pub(super) fn spend(
        &mut self,
        publication: InputPublication,
        expected_turn: Option<&str>,
    ) -> Result<(), Error> {
        if self.index.publications.contains_key(&publication.marker)
            || self
                .index
                .operations
                .contains_key(&publication.operation_id)
        {
            return Err(Error::OperationConflict);
        }
        self.append(Record::Publication {
            publication,
            expected_turn: expected_turn.map(str::to_owned),
        })
    }

    pub(super) fn observe(&mut self, marker: &str, turn: &str, item: &str) -> Result<bool, Error> {
        let Some((_, expected_turn)) = self.index.publications.get(marker) else {
            return Ok(false);
        };
        if expected_turn
            .as_deref()
            .is_some_and(|expected| expected != turn)
        {
            return Err(Error::CaptureConflict);
        }
        if let Some(previous) = self.index.items.get(item) {
            return if previous.publication.marker == marker && previous.turn == turn {
                Ok(true)
            } else {
                Err(Error::CaptureConflict)
            };
        }
        self.append(Record::Observation {
            marker: marker.to_owned(),
            turn: turn.to_owned(),
            item: item.to_owned(),
        })?;
        Ok(true)
    }

    pub(super) fn pending(
        &self,
        execution: Option<&str>,
        after: u64,
        through: Option<u64>,
    ) -> Result<InputInsertionPage, Error> {
        if self.failed {
            return Err(Error::CaptureUnavailable);
        }
        let through = through.unwrap_or(self.index.sequence);
        let mut entries = Vec::new();
        if through > after {
            for (_, item) in self
                .index
                .pending
                .range((Excluded(after), Included(through)))
            {
                let observed = self.index.items.get(item).ok_or(Error::CaptureCorrupt)?;
                if execution.is_none_or(|execution| observed.publication.execution_id == execution)
                {
                    entries.push(observed.clone());
                    if entries.len() == REPORT_BATCH_SIZE {
                        break;
                    }
                }
            }
        }
        Ok(InputInsertionPage { through, entries })
    }

    pub(super) fn first_insertion(
        &self,
        execution: &str,
        operation: &str,
        marker: &str,
    ) -> Result<Option<u64>, Error> {
        if self.failed {
            return Err(Error::CaptureUnavailable);
        }
        Ok(self
            .index
            .publications
            .get(marker)
            .filter(|(grant, _)| grant.execution_id == execution && grant.operation_id == operation)
            .and_then(|_| self.index.first_insertions.get(marker))
            .copied())
    }

    pub(super) fn has_pending(
        &self,
        execution: &str,
        through: u64,
        exact: &[u64],
    ) -> Result<bool, Error> {
        if self.failed {
            return Err(Error::CaptureUnavailable);
        }
        let candidates = self.index.pending.range(..=through).map(|(_, item)| item);
        let exact = exact
            .iter()
            .filter_map(|sequence| self.index.pending.get(sequence));
        for item in candidates.chain(exact) {
            let insertion = self.index.items.get(item).ok_or(Error::CaptureCorrupt)?;
            if insertion.publication.execution_id == execution {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn acknowledge(&mut self, insertion: &InputInsertion) -> Result<(), Error> {
        let observed = self
            .index
            .items
            .get(&insertion.native_item)
            .ok_or(Error::OperationConflict)?;
        if observed != insertion {
            return Err(Error::OperationConflict);
        }
        if !self.index.pending.contains_key(&insertion.sequence) {
            return Ok(());
        }
        self.append(Record::Acknowledgement {
            marker: insertion.publication.marker.clone(),
            item: insertion.native_item.clone(),
        })
    }

    pub(super) fn settled_count(&self, execution: &str) -> Result<u64, Error> {
        if self.failed {
            return Err(Error::CaptureUnavailable);
        }
        let mut count = 0_u64;
        for item in self
            .index
            .items
            .values()
            .filter(|item| item.publication.execution_id == execution)
        {
            if self.index.pending.contains_key(&item.sequence) {
                return Err(Error::OperationConflict);
            }
            count = count.checked_add(1).ok_or(Error::CaptureCorrupt)?;
        }
        Ok(count)
    }

    fn append(&mut self, record: Record) -> Result<(), Error> {
        if self.failed {
            return Err(Error::CaptureUnavailable);
        }
        let mut bytes = serde_json::to_vec(&record).map_err(|_| Error::CaptureCorrupt)?;
        bytes.push(b'\n');
        if u64::try_from(bytes.len()).map_err(|_| Error::CaptureCorrupt)? > MAX_RECORD_BYTES {
            return Err(Error::NotAdmitted);
        }
        let outcome = self
            .file
            .write_all(&bytes)
            .and_then(|()| self.file.sync_data());
        if outcome.is_err() {
            self.failed = true;
            return Err(Error::CaptureUnavailable);
        }
        self.index.apply(record).inspect_err(|_| self.failed = true)
    }
}

impl Index {
    fn apply(&mut self, record: Record) -> Result<(), Error> {
        match record {
            Record::Publication {
                publication,
                expected_turn,
            } => {
                let marker = &publication.marker;
                let operation = &publication.operation_id;
                if self.publications.contains_key(marker) || self.operations.contains_key(operation)
                {
                    return Err(Error::CaptureCorrupt);
                }
                self.operations.insert(operation.clone(), marker.clone());
                self.publications
                    .insert(marker.clone(), (Arc::new(publication), expected_turn));
            }
            Record::Observation { marker, turn, item } => {
                let (publication, expected_turn) = self
                    .publications
                    .get(&marker)
                    .ok_or(Error::CaptureCorrupt)?;
                if self.items.contains_key(&item)
                    || expected_turn
                        .as_deref()
                        .is_some_and(|expected| expected != turn)
                {
                    return Err(Error::CaptureCorrupt);
                }
                let sequence = self.sequence.checked_add(1).ok_or(Error::CaptureCorrupt)?;
                self.first_insertions.entry(marker).or_insert(sequence);
                self.pending.insert(sequence, item.clone());
                self.items.insert(
                    item.clone(),
                    InputInsertion {
                        publication: publication.clone(),
                        turn,
                        native_item: item,
                        sequence,
                    },
                );
                self.sequence = sequence;
            }
            Record::Acknowledgement { marker, item } => {
                let insertion = self.items.get(&item).ok_or(Error::CaptureCorrupt)?;
                if insertion.publication.marker != marker
                    || self.pending.remove(&insertion.sequence).is_none()
                {
                    return Err(Error::CaptureCorrupt);
                }
            }
        }
        Ok(())
    }
}
