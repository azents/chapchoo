---
title: "Same-Chat voice: discard interrupted speech"
created: 2026-12-16
tags: [voice, chat, storage]
---

## Phase Execution Plan

`feat/voice-speech-retention` on `feat/voice-web-call` (#262). [Requirements](../requirements/voice-261215-same-chat-calls.md) 4, 6, 9 and 10; [D12](../adr/voice-261215-same-chat-calls.md) restores the [completed-speech design](../design/voice-261215-same-chat-calls.md), M5–M7. Design delta: None relative to the original final-only contract.

Primary implementer owns the native terminal fence and regression tests. Review by `voice-reviewer` on the integrated diff. On the original call's terminal item, discard its provisional projection without waiting for a second close notification. A terminal item must not become a speech receipt. Keep ordinary work, text and prior receipts unchanged.

Exercise both interrupted roles, late deltas, missing flat close, actual native ingress, empty capture and independent work. No database mutation, partial-text backfill, raw audio, or work replay belongs to the drop path. Positive persistence of a qualified completed utterance remains a separate acceptance result. No merge or deployment.
