---
title: "Same-Chat voice: General Web and exact-thread signaling"
created: 2026-12-16
tags: [voice, chat, web]
---

## Phase Execution Plan

- Phase 3 branch `feat/voice-web-call` targets `feat/voice-call-authority` (#261), on the native caption boundary (#260). Authority: [Requirements](../requirements/voice-261215-same-chat-calls.md), [ADR D1–D10](../adr/voice-261215-same-chat-calls.md), [Design revision 1, M1–M10](../design/voice-261215-same-chat-calls.md). Design delta: None.
- Owner: primary implementer. Web owns the local microphone, peer and playback after a fresh server admission. Signaling must bind to the original tab/call/launch, never create an alternate thread, accept model credentials from the browser, or treat a lease or SDP reply as proof of connected media.
- First integrate browser resource ownership in General Web: explicit start only; end, mute, route change, pagehide and failed connection release capture. A late permission result or answer cannot reopen a closed call. Validate direct media before advertising a working route. Composer replacement is limited to the empty attachment-free Web slot; retain text/attachment Send and native client behavior.
- Execution path: extend the existing authenticated owner and Connector control path, exact-thread offer/answer and call-scoped retirement on the Codex owner. Keep approval/Stop/continuation and ordinary publication paths unchanged. Integrate volatile captions only under their authorized source. Do not implement transcript finality using text or timing guesses: the pinned adapter's ambiguous segments cannot produce durable speech receipts.
- Tests: deterministic browser media/lease races and cleanup, generated contract and native tests, tagged scope and stale-end checks, composer keyboard/attachment regressions, then an end-to-end Web journey. Distinguish actual media from a signaling-only or fixture pass. Physical mobile and authorized provider login require external prerequisites. No release claim without them.
- Validate locally, open the third PR, then check CI and obtain the independent `voice-reviewer` review across all phase heads. Checkpoint records mechanisms implemented, remaining gates, removals and exact local evidence. No merge or deployment.

## Integration checkpoint

- Based on `8cb9dab4` (#261). The General Web composer now requests an owner lease on explicit Call, then opens local capture and exchanges one offer with the Connector on the admitted route. The Connector rechecks the original launch before disclosing an answer and while the call is active. Thread-scoped stop/answer notifications do not grant a new generation. No fallback provider, model credential, alternate thread, or Chat input submission was added.
- M1 replacement: blank or whitespace-only General Web input with no attachment uses Call in place of disabled Send; an active call replaces the editor and picker, not the rest of the conversation. Without the optional call controller the shared component keeps its old behavior. Explicit mute releases capture. Page exit or authority loss aborts this attempt, not accepted work.
- Local evidence: Chromium with a real local WebRTC peer and synthetic tracks tested fresh admission, dismissal before admission, microphone denial, ordinary text/attachment controls, mute/resume and `pagehide` cleanup. Seven browser-resource unit tests cover cancellation/replay races. SQLite and PostgreSQL both passed the original-tab inspection and execution-grant revocation fixture. The harness library passed 130 tests (one ignored), including the scripted native wire. Those are separate fixtures, not a single authenticated provider call.
- Incomplete lanes: M6's typed-only receipt replacement, durable receipt reconciliation and M7 recovery remain inactive. The pinned interface has no qualified finality for the ambiguous sequences in phase 1. Do not mint a receipt or resubmit work on that basis. Real-account two-way desktop/mobile media, full owner-to-native route qualification, normal approvals/one observable work effect and unguided `send` still require verification. Retain the plans; no spec promotion, rollout or release qualification.

### First independent review

`voice-reviewer` accepted the limited #260 and #261 foundations and requested changes on #262 at `ee4b99d8`. The first correction binds physical cleanup to the original wire on worker drop, consumes the native stop reply and retries only explicit rejection or known non-dispatch. The database now returns remaining lease time, which the browser measures from the start of each request using its monotonic clock. Connected UI requires a send/receive audio transceiver and successful remote playback; remote track end releases capture. Tests: twelve browser resource cases including clock skew, stalled renewal, one-way answers and remote track end; the Chromium local-peer journey; the SQLite and PostgreSQL lease fixtures; and the native harness library including stop rejection followed by a scoped retry. Confirmed failure categories and the missing transient caption path remain outstanding review findings.

### Follow-up: provisional display (M5)

The Connector arms the native receiver before publishing the offer. The browser reads bounded batches for the active call through the same exact-route authority as signaling. The owner API rechecks the original grant before disclosing a batch. Keep at most the latest twelve display segments in the Web reading flow. Neither a provisional update nor a caption transport gap produces a Chat receipt, Work operation, durable cursor or diagnostic transcript. Drop the lane when the call retires; clear browser captions on exit or delivery loss. Design delta: None.

The Chromium fixture uses synthetic local WebRTC and a scripted caption endpoint. It covers both speakers, incremental text and a late batch after page exit. The Connector fixture covers wrong tab, replacement route and execution, opaque speaker segment numbering, redacted Debug output and holder drop. These do not qualify a real provider session or durable receipt recovery.
