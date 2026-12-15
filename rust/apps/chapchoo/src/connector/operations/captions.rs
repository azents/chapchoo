//! One volatile, source-bound reader on the original Control stream. Drain
//! the native receiver directly; retain segment identity, never caption text.
use super::*;
use chapchoo_harness::{CaptionSpeaker, SpeechUpdate};
use std::sync::Mutex;

#[derive(Clone, Default)]
pub(super) struct Captions(Arc<Mutex<Option<Lane>>>);
struct Lane {
    scope: c::CallCaptionRead,
    source: c::CaptureSource,
    execution: String,
    receiver: mpsc::Receiver<SpeechUpdate>,
    segments: [Option<(String, u32)>; 2],
    next: u32,
}
pub(super) struct Holder(Captions, String);
impl Drop for Holder {
    fn drop(&mut self) {
        if let Ok(mut lane) = self.0.0.lock()
            && lane.as_ref().is_some_and(|v| v.scope.call_id == self.1)
        {
            *lane = None;
        }
    }
}
impl Captions {
    pub(super) fn open(
        &self,
        scope: c::CallCaptionRead,
        source: c::CaptureSource,
        execution: String,
        receiver: mpsc::Receiver<SpeechUpdate>,
    ) -> Option<Holder> {
        let mut current = self.0.lock().ok()?;
        if current.is_some() {
            return None;
        }
        let holder = Holder(self.clone(), scope.call_id.clone());
        *current = Some(Lane {
            scope,
            source,
            execution,
            receiver,
            segments: [None, None],
            next: 0,
        });
        Some(holder)
    }
    pub(super) fn drain(
        &self,
        request: &c::CallCaptionRead,
        source: &c::CaptureSource,
        execution: &str,
    ) -> Option<c::CallCaptionBatch> {
        let mut current = self.0.lock().ok()?;
        let lane = current
            .as_mut()
            .filter(|v| v.scope == *request && v.source == *source && v.execution == execution)?;
        let mut batch = c::CallCaptionBatch::default();
        let mut bytes = 0;
        while batch.deltas.len() < 16 && bytes < 24 * 1024 {
            let delta = match lane.receiver.try_recv() {
                Ok(d) if d.text.len() <= 8 * 1024 && d.item.len() <= 512 => d,
                Err(mpsc::error::TryRecvError::Empty) => break,
                _ => {
                    *current = None;
                    return Some(c::CallCaptionBatch {
                        ended: true,
                        deltas: Vec::new(),
                    });
                }
            };
            let assistant = delta.speaker == CaptionSpeaker::Assistant;
            let slot = &mut lane.segments[usize::from(assistant)];
            let segment = match slot {
                Some((item, n)) if item == &delta.item => *n,
                _ => {
                    lane.next = lane.next.checked_add(1)?;
                    *slot = Some((delta.item, lane.next));
                    lane.next
                }
            };
            bytes += delta.text.len();
            batch.deltas.push(c::CallCaptionDelta {
                segment,
                assistant,
                text: delta.text,
            });
        }
        Some(batch)
    }
}
impl Operations {
    pub(in crate::connector) fn read_captions(
        &self,
        scope: &c::CallCaptionRead,
        source: &c::CaptureSource,
        execution: &str,
    ) -> Option<c::CallCaptionBatch> {
        self.captions.drain(scope, source, execution)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_only_drain_for_the_original_tab_route_and_execution()
    -> Result<(), Box<dyn std::error::Error>> {
        let captions = Captions::default();
        let scope = c::CallCaptionRead {
            agent_id: "agent".into(),
            conversation_id: "chat".into(),
            call_id: "one".into(),
            tab_id: "tab".into(),
        };
        let source = c::CaptureSource {
            session_id: "session".into(),
            control_id: "control".into(),
            connection_id: "connection".into(),
        };
        let (sender, receiver) = mpsc::channel(4);
        let holder = captions
            .open(scope.clone(), source.clone(), "exec".into(), receiver)
            .ok_or("Missing lane")?;
        for (speaker, text) in [
            (CaptionSpeaker::User, "fragment "),
            (CaptionSpeaker::Assistant, "reply"),
            (CaptionSpeaker::User, "continues"),
        ] {
            sender.try_send(SpeechUpdate {
                item: if speaker == CaptionSpeaker::User {
                    "native-user"
                } else {
                    "native-agent"
                }
                .into(),
                speaker,
                text: text.into(),
            })?;
        }
        let mut wrong = scope.clone();
        wrong.tab_id = "other".into();
        assert!(captions.drain(&wrong, &source, "exec").is_none());
        let mut moved = source.clone();
        moved.connection_id = "replacement".into();
        assert!(captions.drain(&scope, &moved, "exec").is_none());
        assert!(captions.drain(&scope, &source, "other").is_none());
        let batch = captions
            .drain(&scope, &source, "exec")
            .ok_or("Missing batch")?;
        assert_eq!(
            batch
                .deltas
                .iter()
                .map(|d| (d.segment, d.assistant, d.text.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (1, false, "fragment "),
                (2, true, "reply"),
                (1, false, "continues")
            ]
        );
        assert!(!format!("{batch:?}").contains("fragment"));
        drop(holder);
        assert!(sender.is_closed());
        assert!(captions.drain(&scope, &source, "exec").is_none());
        Ok(())
    }
}
