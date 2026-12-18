---
title: "Voice and Chat continuity requirements"
created: 2026-12-18
updated: 2026-12-18
tags: [voice, agent, conversation]
document_role: primary
document_type: requirements
snapshot_id: continuity-261218
---

# Voice and Chat continuity requirements

- Snapshot: `continuity-261218`
- Document reference: `continuity-261218/REQ`

## Problem

A call can forget the reply the owner just read, introduce a different assistant or claim an unavailable capability. A later text turn or call can lose the last spoken correction.

## Primary actor and scenario

A private Chat owner discusses a choice in text, starts a call in that Chat, refers to the Agent's last reply, corrects the choice aloud, ends the call and resumes in text or another call without repeating the correction.

## Supporting scenarios

The owner can continue on another authorized client of the same Chat. The active Agent may still be working when the call ends.

## Goals and non-goals

Preserve the identity and recent context of one conversation across modalities. Keep the current calling controls and permission model. Cross-Chat memory, a new history product, screen sharing, exhaustive recall, new voice providers and changes to the calling UI are outside this scope.

## Requirements

### REQ-1. Keep the same Agent

Voice and text use the same applicable Agent identity, owner preferences and conversational constraints.

**Acceptance criteria**

- The Agent uses its configured name and language preferences when asked and accurately describes available capabilities.
- Changing clients or switching between text and speech does not silently substitute another identity.

### REQ-2. Continue the visible conversation

A call can refer to recent owner messages, visible Agent replies and prior spoken exchanges in the same Chat.

**Acceptance criteria**

- The owner can ask about the previous reply without repeating its content, including a reply published during work.
- Prior utterances preserve who said what. Old requests are background and never execute again because a call started.
- In long conversations, recent exchanges take priority. An unfinished utterance cannot become a confirmed instruction.

### REQ-3. Preserve continuity after ending a call

The next text exchange and the next call can use the last complete spoken correction retained by the conversation.

**Acceptance criteria**

- A correction immediately followed by hang-up survives a return to Chat on another authorized client.
- Ending a call neither duplicates messages or actions nor cancels accepted work. Incomplete speech remains distinguishable from completed speech.

### REQ-4. Preserve boundaries and recovery

Continuity applies equally to web, Mac and iOS on supported hosted and standalone connections, including a paired phone.

**Acceptance criteria**

- A different Chat, Agent, server or account cannot supply context. Switching or reconnecting never imports unrelated history.
- A genuinely empty Chat supports voice. If the correct Agent or required context cannot be established, the owner can retry without losing text Chat or entering an unrelated call.

## Fixed constraints and open assumptions

Existing access, call ownership, cancellation and approval rules apply. No exact wording or full-history recall is promised. Verification must distinguish retained speech from audio never received.

## Confirmation

The requester confirmed REQ-1 through REQ-4 and their acceptance criteria on 2026-12-18 (KST).
