---
title: "Retained Voice Caption Requirements"
created: 2026-12-17
tags: [frontend, backend, voice, chat]
document_role: primary
document_type: requirements
snapshot_id: captions-261217
---

# Retained Voice Caption Requirements

- Snapshot: `captions-261217`
- Document reference: `captions-261217/REQ`

## Problem

During an owner voice call, Chat can show both sides of a conversation and then
lose that text when the call ends. A recognizer's completion signal is not a
suitable condition for retaining text already presented to the user.

## Primary Context

### Primary Actor

A Chat owner speaking with an Agent in an existing Chat.

### Primary Scenario

The owner sees their caption and the Agent's reply in Chat, then ends the call
mid-reply. Both captions remain as text in that Chat, including the portion of
the reply that appeared before the interruption. The owner can reload the page
or reopen the same Chat and read them again without starting a call.

## Supporting Scenarios or Effects

- A normally completed exchange is retained by the same rule.
- Abrupt tab closure, browser loss or a dropped connection does not require the
  owner to reconnect to the call or press End to recover its text.

## Goals

- Preserve both speakers' displayed caption text in the existing private Chat.
- Preserve attribution and a single entry for each utterance during and after
  the call.

## Non-Goals

- Audio recording, re-transcription, historical backfill or native work replay.
- Changes to call admission, microphone controls, or text Send behavior.

## Requirements

### REQ-1. Retain text whether or not speech completes

Keep caption text from both speakers in the same Chat. Presentation, not speech
completion, is the retention threshold. Retention never means that an incomplete
utterance has been declared final.

**Acceptance criteria**

- Both speakers' captions in a normal exchange survive hang-up, reload and
  reopening the Chat.
- The words captioned before an interruption survive those same actions, even
  when no completion signal arrives. Closing the tab without End or losing the
  connection also preserves the text; restoring it does not require a microphone.

### REQ-2. Keep one entry with the caption's wording and speaker

Show retained speech in the Chat's ordinary reading flow as text, not as a
separate call log. Keep the caption wording as presented, under its original
speaker. Growth or correction of a caption updates the same entry. A later
recognition result not made available for caption display must not replace it.

**Acceptance criteria**

- The retained entry substantially matches the caption for that utterance;
  minor wording or line differences are acceptable. Earlier updates do not appear
  as separate messages. An unavailable or empty update does not erase an entry.
- Transition from live caption to history does not produce a duplicate entry or
  a second user action. Distinct utterances with the same wording stay distinct;
  interleaved speech keeps its presentation order and correct speaker labels.

### REQ-3. Keep caption retention within the original private call and Chat

Retain only caption text made available for display under the original call's
valid authority. Retention does not create a new instruction, Agent publication
through Send, approval, wake, work replay, or permission to continue capturing.

**Acceptance criteria**

- Another Chat, Agent, owner, Team or replacement call cannot acquire the
  original call's writing authority. Retained text follows ordinary private Chat
  read access.
- Captions and reconnects do not produce a second native input or execute work.
  Audio, unrelated native or internal output, and diagnostic copies of speech
  are not retained by this feature.

## Fixed Constraints

- Existing typed messages, their provenance and their current access rules are
  unchanged. Ending the call does not cancel already accepted work.
- The prior requirement to keep only finalized speech does not apply to this
  change. Retaining visible fragments does not change the rules for claiming
  native completion.

## Open Assumptions

None. Text offered to the authorized Chat display can survive a disconnect
before rendering; the product does not claim to know what the owner read.
Recognition output not offered for display is outside the retention boundary.

## Confirmation

On 2026-12-17 (KST), after receiving the draft, the requester directed immediate
implementation without further questions and clarified that minor differences
in the text are acceptable. The earlier explicit instruction to retain
interrupted speech remains in effect. Technical choices within this scope
were delegated; no production deployment was authorized.
