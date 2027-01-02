//! Decode only evidence for the exact App Server root thread. Historical RPC
//! results do not enter this live notification lane.
use chapchoo_domain::NativeConversationId;
use serde_json::Value;
use std::{collections::BTreeMap, sync::Mutex};
use tokio::sync::oneshot;

use super::valid_key;
use crate::{CaptureLog, Error, InputPublication, NativeTextTarget};

#[derive(Debug, PartialEq, Eq)]
pub(in crate::runtime) enum Observation<'a> {
    Started {
        turn: &'a str,
    },
    Terminal {
        turn: &'a str,
        normal: bool,
    },
    InputInserted {
        turn: &'a str,
        item: &'a str,
        operation: &'a str,
    },
}

pub(in crate::runtime) fn root_observation<'a>(
    root: &NativeConversationId,
    frame: &'a Value,
) -> Result<Option<Observation<'a>>, Error> {
    let Some(method) = frame["method"].as_str() else {
        return Ok(None);
    };
    if !matches!(
        method,
        "turn/started" | "turn/completed" | "item/started" | "item/completed"
    ) || frame.get("id").is_some()
    {
        return Ok(None);
    }
    let params = &frame["params"];
    let thread = required_key(&params["threadId"])?;
    if thread != root.as_str() {
        return Ok(None);
    }
    let observation = match method {
        "turn/started" if params["turn"]["status"] == "inProgress" => Observation::Started {
            turn: required_key(&params["turn"]["id"])?,
        },
        "turn/started" => return Err(Error::Protocol),
        "turn/completed" => {
            let normal = match params["turn"]["status"].as_str() {
                Some("completed") => true,
                Some("failed" | "interrupted") => false,
                _ => return Err(Error::Protocol),
            };
            Observation::Terminal {
                turn: required_key(&params["turn"]["id"])?,
                normal,
            }
        }
        "item/started" | "item/completed" => {
            let item = &params["item"];
            if item["type"] != "userMessage" || item["clientId"].is_null() {
                return Ok(None);
            }
            Observation::InputInserted {
                turn: required_key(&params["turnId"])?,
                item: required_key(&item["id"])?,
                operation: required_key(&item["clientId"])?,
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(observation))
}

fn required_key(value: &Value) -> Result<&str, Error> {
    value
        .as_str()
        .filter(|key| valid_key(key))
        .ok_or(Error::Protocol)
}

/// One insertion can be in flight on the actor's serial submission lane.
/// Dropping the waiter does not discard this reservation or grant a retry.
#[derive(Clone)]
pub(super) struct Insertions {
    root: NativeConversationId,
    pending: std::sync::Arc<Mutex<Option<Pending>>>,
    verified: std::sync::Arc<Mutex<BTreeMap<String, oneshot::Sender<Inserted>>>>,
}

struct Pending {
    marker: String,
    expected_turn: Option<String>,
    reply: oneshot::Sender<Inserted>,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::runtime) struct Inserted {
    pub(in crate::runtime) turn: String,
    pub(in crate::runtime) item: String,
}

impl Insertions {
    pub(super) fn new(root: NativeConversationId) -> Self {
        Self {
            root,
            pending: Default::default(),
            verified: Default::default(),
        }
    }

    /// Reserve and enqueue together. Only a known pre-publication failure
    /// clears the reservation without a matching live event.
    #[cfg(test)]
    pub(super) fn publish<T>(
        &self,
        expected_turn: Option<&str>,
        enqueue: impl FnOnce(&str) -> Result<T, Error>,
    ) -> Result<(T, oneshot::Receiver<Inserted>), Error> {
        self.publish_marked(expected_turn, None, enqueue)
    }

    pub(super) fn publish_marked<T>(
        &self,
        expected_turn: Option<&str>,
        marker: Option<&str>,
        enqueue: impl FnOnce(&str) -> Result<T, Error>,
    ) -> Result<(T, oneshot::Receiver<Inserted>), Error> {
        let mut slot = self.pending.lock().map_err(|_| Error::Protocol)?;
        if slot.is_some() {
            return Err(if marker.is_some() {
                Error::NotAdmitted
            } else {
                Error::DeliveryUncertain
            });
        }
        let marker = match marker {
            Some(marker) if valid_key(marker) => marker.to_owned(),
            Some(_) => return Err(Error::NotAdmitted),
            None => super::super::observations::token("insertion")?,
        };
        let (reply, receipt) = oneshot::channel();
        let posted = enqueue(&marker)?;
        *slot = Some(Pending {
            marker,
            expected_turn: expected_turn.map(str::to_owned),
            reply,
        });
        Ok((posted, receipt))
    }

    /// The producer spends this exact grant before enqueue. The journal
    /// continues to own observations when an SDK waiter is gone.
    pub(super) fn publish_verified<T>(
        &self,
        capture: &CaptureLog,
        target: &NativeTextTarget,
        publication: &InputPublication,
        expected_turn: Option<&str>,
        deadline: tokio::time::Instant,
        enqueue: impl FnOnce(&str) -> Result<T, Error>,
    ) -> Result<(T, oneshot::Receiver<Inserted>), Error> {
        if !valid_key(&publication.marker)
            || target.native_session != self.root
            || deadline <= tokio::time::Instant::now()
        {
            return Err(Error::NotAdmitted);
        }
        let mut waiters = self.verified.lock().map_err(|_| Error::Protocol)?;
        waiters.retain(|_, sender| !sender.is_closed());
        if waiters.len() >= 32 {
            return Err(Error::NotAdmitted);
        }
        let (reply, receipt) = oneshot::channel();
        capture.spend_input_publication(target, publication.clone(), expected_turn)?;
        if deadline <= tokio::time::Instant::now() {
            return Err(Error::NotAdmitted);
        }
        let posted = enqueue(&publication.marker)?;
        waiters.insert(publication.marker.clone(), reply);
        Ok((posted, receipt))
    }

    pub(super) fn observe_verified(
        &self,
        capture: &CaptureLog,
        frame: &Value,
    ) -> Result<(), Error> {
        let Some(Observation::InputInserted {
            turn,
            item,
            operation,
        }) = root_observation(&self.root, frame)?
        else {
            return Ok(());
        };
        let mut waiters = self.verified.lock().map_err(|_| Error::Protocol)?;
        match capture.observe_input_insertion(operation, turn, item) {
            Ok(true) => {
                if let Some(reply) = waiters.remove(operation) {
                    let _ = reply.send(Inserted {
                        turn: turn.to_owned(),
                        item: item.to_owned(),
                    });
                }
            }
            Ok(false) | Err(Error::CaptureConflict) => {}
            Err(Error::CaptureCorrupt | Error::CaptureUnavailable) => {
                waiters.remove(operation);
            }
            Err(error) => return Err(error),
        }
        Ok(())
    }

    /// Release only a task with an explicit pre-insertion rejection.
    pub(super) fn clear_rejected_task(&self, marker: &str) -> Result<bool, Error> {
        let mut slot = self.pending.lock().map_err(|_| Error::Protocol)?;
        if slot
            .as_ref()
            .is_some_and(|pending| pending.marker == marker)
        {
            *slot = None;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub(super) fn observe(
        &self,
        frame: &Value,
        before_receipt: impl FnOnce(&str) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let Some(Observation::InputInserted {
            turn,
            item,
            operation,
        }) = root_observation(&self.root, frame)?
        else {
            return Ok(());
        };
        let mut slot = self.pending.lock().map_err(|_| Error::Protocol)?;
        let Some(pending) = slot.as_ref().filter(|pending| pending.marker == operation) else {
            return Ok(());
        };
        if pending
            .expected_turn
            .as_deref()
            .is_some_and(|target| target != turn)
        {
            return Err(Error::Protocol);
        }
        before_receipt(operation)?;
        if let Some(pending) = slot.take() {
            let _ = pending.reply.send(Inserted {
                turn: turn.to_owned(),
                item: item.to_owned(),
            });
        }
        Ok(())
    }
}
