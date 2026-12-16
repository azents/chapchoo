//! Volatile captions from the pinned V3 stream. Native segments are display
//! keys, not authoritative utterance IDs; this module cannot output a receipt.
use crate::Error;
use chapchoo_domain::NativeConversationId;
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptionSpeaker {
    User,
    Assistant,
}

/// A provisional delta scoped to the call that owns its receiver. Neither
/// its text nor the native segment key is evidence of completed speech.
pub struct SpeechUpdate {
    pub item: String,
    pub speaker: CaptionSpeaker,
    pub text: String,
}
impl std::fmt::Debug for SpeechUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpeechUpdate")
            .field("speaker", &self.speaker)
            .finish_non_exhaustive()
    }
}

/// A bounded snapshot of provisional text, independent of the reader's pace.
#[derive(Default)]
pub struct CaptionWindow {
    segments: Vec<CaptionSegment>,
    last: [Option<(String, u32)>; 2],
    next: u32,
}

pub struct CaptionSegment {
    pub segment: u32,
    pub speaker: CaptionSpeaker,
    pub text: String,
}

impl std::fmt::Debug for CaptionWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptionWindow").finish_non_exhaustive()
    }
}
impl std::fmt::Debug for CaptionSegment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptionSegment").finish_non_exhaustive()
    }
}

impl CaptionWindow {
    pub fn segments(&self) -> &[CaptionSegment] {
        &self.segments
    }

    pub fn append(&mut self, delta: SpeechUpdate) {
        if !key(&delta.item) {
            return;
        }
        if delta.text.len() > 8192 {
            self.segments.clear();
            // Retire the affected segment until a different item arrives.
            self.last[usize::from(delta.speaker == CaptionSpeaker::Assistant)] =
                Some((delta.item, 0));
            return;
        }
        let slot = &mut self.last[usize::from(delta.speaker == CaptionSpeaker::Assistant)];
        if let Some((item, number)) = slot
            && *item == delta.item
        {
            if let Some(segment) = self.segments.iter_mut().find(|s| s.segment == *number) {
                Self::push(&mut segment.text, &delta.text);
            }
            return;
        }
        let Some(number) = self.next.checked_add(1) else {
            return;
        };
        self.next = number;
        *slot = Some((delta.item, number));
        if self.segments.len() == 12 {
            self.segments.remove(0);
        }
        let mut text = String::new();
        Self::push(&mut text, &delta.text);
        self.segments.push(CaptionSegment {
            segment: number,
            speaker: delta.speaker,
            text,
        });
    }

    fn push(text: &mut String, delta: &str) {
        text.push_str(delta);
        let mut start = text.len().saturating_sub(2048);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        text.drain(..start);
    }
}

pub(crate) struct CodexCaptionLane {
    thread: NativeConversationId,
    session: String,
    open: [Option<String>; 2],
    state: State,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Armed,
    Listening,
    Ended,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Item {
    TranscriptSegment {
        role: CaptionSpeaker,
    },
    Frame {
        channels: Channels,
    },
    #[serde(other)]
    Other,
}
#[derive(Deserialize)]
struct Channels {
    voice_transcript: Speech,
}
#[derive(Deserialize)]
struct Speech {
    role: CaptionSpeaker,
}

fn key(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && s.bytes().all(|b| b.is_ascii_graphic())
}
impl CodexCaptionLane {
    pub(crate) fn new(thread: NativeConversationId, session: String) -> Result<Self, Error> {
        if !key(&session) {
            return Err(Error::NotAdmitted);
        }
        Ok(Self {
            thread,
            session,
            open: [None, None],
            state: State::Armed,
        })
    }
    pub(crate) fn ended(&self) -> bool {
        self.state == State::Ended
    }
    pub(crate) fn observe(&mut self, frame: &Value) -> Option<SpeechUpdate> {
        let p = frame.get("params")?;
        if self.ended()
            || frame.get("id").is_some()
            || p["threadId"].as_str()? != self.thread.as_str()
        {
            return None;
        }
        match frame["method"].as_str()? {
            "thread/realtime/started" => {
                if self.state == State::Listening {
                    self.state = State::Ended
                } else if p["realtimeSessionId"].as_str() == Some(&self.session) {
                    self.state = if p["version"] == "v3" {
                        State::Listening
                    } else {
                        State::Ended
                    };
                }
            }
            _ if self.state != State::Listening => return None,
            "thread/realtime/closed" | "thread/realtime/error" => self.state = State::Ended,
            "thread/realtime/item/started" | "thread/realtime/item/completed" => {
                let i = &p["item"];
                if i["realtimeSessionId"].as_str() != Some(&self.session) {
                    self.state = State::Ended;
                    return None;
                }
                let id = i["id"].as_str().filter(|s| key(s))?;
                if frame["method"] == "thread/realtime/item/completed" {
                    // The session's own terminal item can precede (or be the
                    // last notification before losing) the flat close. Never
                    // seal open speech from this event or accept late deltas.
                    if i["type"] == "realtimeSessionClosed" {
                        self.open = [None, None];
                        self.state = State::Ended;
                        return None;
                    }
                    for slot in &mut self.open {
                        if slot.as_deref() == Some(id) {
                            *slot = None;
                        }
                    }
                    return None;
                }
                let slot = match Item::deserialize(i).ok()? {
                    Item::TranscriptSegment { role }
                    | Item::Frame {
                        channels:
                            Channels {
                                voice_transcript: Speech { role },
                            },
                    } => match role {
                        CaptionSpeaker::User => 0,
                        CaptionSpeaker::Assistant => 1,
                    },
                    Item::Other => return None,
                };
                if self.open[1 - slot].as_deref() == Some(id) {
                    self.state = State::Ended;
                    return None;
                }
                self.open[slot] = Some(id.to_owned());
            }
            "thread/realtime/item/transcript/delta" => {
                let id = p["itemId"].as_str()?;
                let speaker = match self
                    .open
                    .iter()
                    .position(|slot| slot.as_deref() == Some(id))?
                {
                    0 => CaptionSpeaker::User,
                    _ => CaptionSpeaker::Assistant,
                };
                return Some(SpeechUpdate {
                    item: id.to_owned(),
                    speaker,
                    text: p["delta"].as_str()?.to_owned(),
                });
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn emit(lane: &mut CodexCaptionLane, method: &str, mut params: Value) -> Option<SpeechUpdate> {
        params["threadId"] = json!("t");
        lane.observe(&json!({"method":format!("thread/realtime/{method}"),"params":params}))
    }
    fn lane() -> Result<CodexCaptionLane, Box<dyn std::error::Error>> {
        Ok(CodexCaptionLane::new(
            NativeConversationId::parse("t".into())?,
            "s".into(),
        )?)
    }
    #[test]
    fn terminal_item_discards_both_partial_speakers_without_a_flat_close()
    -> Result<(), Box<dyn std::error::Error>> {
        for outcome in ["failed", "ended"] {
            let mut lane = lane()?;
            emit(
                &mut lane,
                "started",
                json!({"version":"v3","realtimeSessionId":"s"}),
            );
            for (id, role) in [("one", "user"), ("two", "assistant")] {
                emit(
                    &mut lane,
                    "item/started",
                    json!({"item":{
                        "id":id,"type":"transcriptSegment","role":role,"realtimeSessionId":"s"
                    }}),
                );
                assert!(
                    emit(
                        &mut lane,
                        "item/transcript/delta",
                        json!({"itemId":id,"delta":"partial"})
                    )
                    .is_some()
                );
            }
            assert!(emit(&mut lane, "item/completed", json!({"item":{
                "id":"end","type":"realtimeSessionClosed","outcome":outcome,"realtimeSessionId":"s"
            }})).is_none());
            assert!(lane.ended());
            for id in ["one", "two"] {
                assert!(
                    emit(
                        &mut lane,
                        "item/transcript/delta",
                        json!({"itemId":id,"delta":"late"})
                    )
                    .is_none()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn requires_qualified_version() -> Result<(), Box<dyn std::error::Error>> {
        for version in [Value::Null, json!("v1"), json!("v2")] {
            let mut lane = lane()?;
            emit(
                &mut lane,
                "started",
                json!({"version":version,"realtimeSessionId":"s"}),
            );
            assert!(lane.ended());
        }
        Ok(())
    }
    #[test]
    fn window_retains_new_segments_after_bursts_and_never_joins_across_a_gap() {
        let mut window = CaptionWindow::default();
        let delta = |item: &str, text: &str| SpeechUpdate {
            item: item.into(),
            text: text.into(),
            speaker: CaptionSpeaker::User,
        };
        for _ in 0..40 {
            window.append(delta("first", "x"));
        }
        assert_eq!(window.segments()[0].text, "x".repeat(40));
        for _ in 0..40 {
            window.append(delta("second", "y"));
        }
        assert_eq!(window.segments()[1].text, "y".repeat(40));
        window.append(delta("capped", &"a".repeat(2047)));
        window.append(delta("capped", "🦀"));
        window.append(delta("capped", "z"));
        assert_eq!(
            window.segments()[2].text,
            format!("{}🦀z", "a".repeat(2043))
        );
        let number = window.segments()[2].segment;
        window.append(delta("capped", &"🦀".repeat(515)));
        assert_eq!(window.segments()[2].segment, number);
        assert_eq!(window.segments()[2].text, "🦀".repeat(512));
        window.append(delta("capped", &"b".repeat(8193)));
        window.append(delta("capped", "stale suffix"));
        assert!(window.segments().is_empty());
        window.append(delta("third", "new speech"));
        assert_eq!(window.segments()[0].text, "new speech");
        assert!(!format!("{window:?}").contains("new speech"));
    }

    /// Normalized stock 0.171.0 V3 trace: when the first final is delayed,
    /// deltas from successive user utterances arrive under one segment ID.
    #[test]
    fn delayed_or_missing_final_never_promotes_the_display_segment()
    -> Result<(), Box<dyn std::error::Error>> {
        for receive_final in [true, false] {
            let mut lane = lane()?;
            emit(
                &mut lane,
                "started",
                json!({"version":"v3","realtimeSessionId":"s"}),
            );
            let mut item = json!({"realtimeSessionId":"s","type":"transcriptSegment","id":"merged","role":"user","text":""});
            emit(&mut lane, "item/started", json!({"item":item}));
            for text in ["first ", "second"] {
                let v = emit(
                    &mut lane,
                    "item/transcript/delta",
                    json!({"itemId":"merged","delta":text}),
                )
                .ok_or("missing display")?;
                assert!(v.text == text && v.item == "merged");
            }
            item["text"] = json!("first second");
            assert!(emit(&mut lane, "item/completed", json!({"item":item})).is_none());
            if receive_final {
                assert!(
                    emit(
                        &mut lane,
                        "transcript/done",
                        json!({"role":"user","text":"first"})
                    )
                    .is_none()
                );
            }
            emit(&mut lane, "closed", json!({}));
            assert!(lane.ended());
        }
        Ok(())
    }
}
