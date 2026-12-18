//! Read the latest volatile window from the native call on its original route.
use super::*;
use chapchoo_harness::{CaptionSpeaker, CaptionWindow};
use std::sync::Mutex;

#[derive(Clone, Default)]
pub(super) struct Captions(Arc<Mutex<Option<Lane>>>);
struct Lane {
    scope: c::CallCaptionRead,
    source: c::CaptureSource,
    execution: String,
    receiver: tokio::sync::watch::Receiver<CaptionWindow>,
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
        receiver: tokio::sync::watch::Receiver<CaptionWindow>,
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
        });
        Some(holder)
    }
    pub(super) fn snapshot(
        &self,
        request: &c::CallCaptionRead,
        source: &c::CaptureSource,
        execution: &str,
    ) -> Option<c::CallCaptionBatch> {
        let current = self.0.lock().ok()?;
        let lane = current
            .as_ref()
            .filter(|v| v.scope == *request && v.source == *source && v.execution == execution)?;
        let window = lane.receiver.borrow();
        let ended = lane.receiver.has_changed().is_err();
        Some(c::CallCaptionBatch {
            ended,
            call_retired: false,
            segments: window
                .segments()
                .iter()
                .map(|s| c::CallCaptionSegment {
                    segment: s.segment,
                    assistant: s.speaker == CaptionSpeaker::Assistant,
                    text: s.text.clone(),
                })
                .collect(),
        })
    }
}
impl Operations {
    pub(in crate::connector) fn read_captions(
        &self,
        scope: &c::CallCaptionRead,
        source: &c::CaptureSource,
        execution: &str,
    ) -> Option<c::CallCaptionBatch> {
        self.captions.snapshot(scope, source, execution)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chapchoo_harness::SpeechUpdate;

    #[test]
    fn caption_snapshot_is_only_for_the_original_tab_route_and_execution()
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
        let (sender, receiver) = tokio::sync::watch::channel(CaptionWindow::default());
        let holder = captions
            .open(scope.clone(), source.clone(), "exec".into(), receiver)
            .ok_or("Missing lane")?;
        for (speaker, text) in [
            (CaptionSpeaker::User, "fragment "),
            (CaptionSpeaker::Assistant, "reply"),
            (CaptionSpeaker::User, "continues"),
        ] {
            sender.send_modify(|w| {
                w.append(SpeechUpdate {
                    item: if speaker == CaptionSpeaker::User {
                        "native-user"
                    } else {
                        "native-agent"
                    }
                    .into(),
                    speaker,
                    text: text.into(),
                })
            });
        }
        let mut wrong = scope.clone();
        wrong.tab_id = "other".into();
        assert!(captions.snapshot(&wrong, &source, "exec").is_none());
        let mut moved = source.clone();
        moved.connection_id = "replacement".into();
        assert!(captions.snapshot(&scope, &moved, "exec").is_none());
        assert!(captions.snapshot(&scope, &source, "other").is_none());
        let batch = captions
            .snapshot(&scope, &source, "exec")
            .ok_or("Missing batch")?;
        assert_eq!(
            batch
                .segments
                .iter()
                .map(|d| (d.segment, d.assistant, d.text.as_str()))
                .collect::<Vec<_>>(),
            vec![(1, false, "fragment continues"), (2, true, "reply"),]
        );
        assert!(!format!("{batch:?}").contains("fragment"));
        drop(sender);
        let ended = captions
            .snapshot(&scope, &source, "exec")
            .ok_or("Missing final batch")?;
        assert!(ended.ended);
        assert_eq!(ended.segments, batch.segments);
        drop(holder);
        assert!(captions.snapshot(&scope, &source, "exec").is_none());
        Ok(())
    }
}
