---
title: "Same-Chat voice: native ingress and qualification"
created: 2026-12-16
tags: [voice, chat]
---

## Phase Execution Plan

- Branch/base: `feat/voice-native-ingress` → `main`. Input: approved revision 1. Design delta: None.
- Phase boundary: qualify the pinned App Server's speech evidence before exposing the product call path. Deliver an ingress contract for facts the adapter can substantiate, a privacy boundary and repeatable qualification evidence. No public RPC, UI, migration, fallback recorder, tool instruction or version change.
- Authority: M3–M5, M7; REQ-4, REQ-5, REQ-6, REQ-9, REQ-10; D3, D6, D7, D8, D10. No Design removal in this phase; ordinary capture and work handling must remain intact.
- Primary implementer owns native harness ingress, scoped tests and qualification fixtures. Interface to later phases: only qualified speaker, original call/item and completed speech may become durable. No diagnostic transcript payloads.
- Order: compare real pinned-wire readback of interrupted vs completed input; qualify live event identity and order; implement the proven subset and exercise ingress with non-voice controls. Reconcile missing/excess changes before review.
- Final validation: pinned package with scripted peer, focused harness tests, formatting, documentation validation and capture inspection. Real login and physical mobile media are later gates. No claim that fixture behavior is a production account pass.
- Single read-only reviewer `voice-reviewer` reviews the integrated stable diff. Primary implements corrections. Checkpoint includes proven cases, unqualified sequences and remaining paths before opening the phase PR; a material conflict goes back to design.

### Pinned adapter qualification checkpoint

On official 0.171.0, run two isolated V3 WebRTC calls against the same scripted peer. Send a user delta of the same synthetic text on both. For A, send `turn.done` with that text and wait for the flat final before stopping; for B, wait for the identified delta and stop without sending `turn.done`. Stop using `thread/realtime/stop`, wait for close, kill the App Server, restart on each original native home and read the original thread/session via `thread/realtime/list`, one row per page. Repeat the read. The live flat done occurred in A only. Both calls emitted live item completion and both histories returned ready with the same semantic sequence: session start, identified user voice frame with that text, session closed/ended. Row envelopes carried an item and position; changing IDs/times carry no finality semantics. This is a local scripted result, not a real account test.

Consequently this native history shape alone must not mint a missing receipt, even with stable identity and ready coverage. Existing server receipts still win. No user-visible error, fallback journal, fork or version change. Live attribution, other history shapes, real-device qualification and integrated receipt handling are distinct gates.

For live V3 qualification, also specify a fresh `realtimeSessionId` and check its echo. Interleave user and assistant deltas, finish the assistant before the user with corrected text, repeat the user's final as a new final-only utterance, then stop with a fourth item still open. In the stock process each of the first three had a distinct identified start, identified delta and seal followed by its own flat final on the ordered stream; the fourth sealed on close without a final. The adapter retains open identities, not transcript copies. An intervening same-thread event breaks a pending seal/final pair; a split cannot be repaired by matching words. This qualification is not proof for an unobserved stream shape or provider.

Same-speaker counterexample: send successive user deltas for two utterances, delay the first final until after the second delta and stop before the second final. The pinned binary assigned both deltas to one item, sealed their combined text and emitted the first text as a flat final. Therefore even a contiguous live seal/final pair cannot prove utterance identity. The implemented stream emits provisional display deltas only; no live-final or recovered-receipt authority is established on this interface. The earlier successful sequences remain observations, not a finality criterion.
