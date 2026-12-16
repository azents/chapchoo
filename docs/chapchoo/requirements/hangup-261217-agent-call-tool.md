---
title: "Agent Voice Hang-up Requirements"
created: 2026-12-17
tags: [voice, chat, backend, frontend]
document_role: primary
document_type: requirements
snapshot_id: hangup-261217
---

# Agent Voice Hang-up Requirements

- Snapshot: `hangup-261217`
- Document reference: `hangup-261217/REQ`

## Problem and primary scenario

During an owner call in General Web Chat, the Agent can say it will hang up
without actually ending the call. When the Agent explicitly uses its hang-up
tool for the call, the call ends and the owner returns to the normal Chat
composer without clicking End. The browser releases the microphone, playback
and the audio connection even if the media connection remains healthy.

## Requirements

### REQ-1. End the active call with an explicit Agent action

- A successful authorized invocation takes no arguments and retires the sole
  active call in the Agent's own Chat. A spoken promise, caption or generic
  native text alone never performs this action. No second owner click is needed.
- An admitted invocation remains bound to the call as observed at admission,
  even if execution is delayed. It does not retarget a successor. No active
  call or a different private Chat yields no effect.

### REQ-2. Disconnect the browser and keep the current Chat

- On authoritative call retirement the owning browser closes audio capture,
  playback and the peer, and restores the composer without a connection-error
  message for a normal hang-up. The user can explicitly start another call.
- Closing the call does not stop the Computer, cancel Chat work, publish a
  message, or erase previously retained messages or captions. Owner End remains
  available and retains its existing effect.

## Constraints and limits

Use unmodified supported harness releases. The explicit action is the product
contract; a model deciding to invoke the tool from spoken language is not the
same thing as performing the action. Do not classify natural language as an
in-band hang-up command or claim native voice-turn provenance the harness
cannot attest.

## Confirmation

The requester explicitly directed creation of an Agent tool that ends the call
and disconnects the browser on invocation, and confirmed that the tool takes
no call identifier, on 2026-12-17 (KST). No merge or rollout is included.
