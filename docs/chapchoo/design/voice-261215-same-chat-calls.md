---
title: "Same-Chat voice calls on General Web"
created: 2026-12-16
tags: [voice, chat, architecture, web]
document_role: primary
document_type: design
snapshot_id: voice-261215
---

# Same-Chat voice calls on General Web

[voice-261215/REQ](../requirements/voice-261215-same-chat-calls.md) defines the confirmed outcomes; [voice-261215/ADR](../adr/voice-261215-same-chat-calls.md) records the ten requester decisions. This is the development design, not a description of a shipped feature. A private owner moves from text to voice and back in the same Chat. Media, work execution and message storage have different owners. Success on one path is not evidence of success on the others.

## Current system and change boundary

- The [Chat reader and composer](../spec/domain/conversation-web.md) already project ordered messages, pending inputs, attachments and work. `typescript/packages/chat/src/components/Chat.tsx` owns the action slot; `web-core/src/conversation-messages.ts` (under `typescript/packages`) reads stored messages. Add a call presentation to this surface, not a second timeline or an audio attachment.
- [Conversation storage](../spec/domain/conversation-storage.md) authorizes private reads and allocates immutable message IDs and conversation-local receipt order. Existing user receipts have typed-input provenance; ordinary assistant text is not a Chat publication. A spoken user message therefore cannot be implemented by invoking first Send or manufacturing input provenance.
- The [native execution owner](../spec/domain/native-harness.md) prepares Codex, binds a thread and applies its existing connection. `rust/crates/harness/src/runtime/app_server.rs` has both start and resume routes. Calling must use the exact bound thread; the text startup path that can create a new thread is not call recovery. `preparation.rs` in that crate pins stock Codex 0.171.0. This design does not change that pin.
- [Connector control](../spec/domain/connector-process.md), [explicit publication](../spec/domain/server-tools.md), captured observations and continuation already exist. Extend the authenticated execution route; do not treat the captured event stream, input dispatcher or `send` handler as a transcript transport. A calling *client* is General Web, independent of which eligible host runs the Agent.

## Design Authority

- Design revision: `1`
- Exact proposed authority ID set: `M1, M2, M3, M4, M5, M6, M7, M8, M9, M10`.
- REQ and D references below are local to `voice-261215`. Each row names the narrowest authority for its mechanism; acceptance evidence is separate.

| ID | Material mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | General Web composer slot and in-place call box; native clients retain text controls | REQ-2, REQ-3, REQ-8; D2 | decided |
| M2 | Exclusive, fenced admission per Chat and retirement independent of work | REQ-1, REQ-5, REQ-7, REQ-9; D1 | derived |
| M3 | Harness-neutral call contract bound to the existing conversation and execution; only Codex translates native data | REQ-1, REQ-5, REQ-8 and harness boundary; D6 | decided |
| M4 | Authorized signaling through the execution host; direct browser/provider WebRTC with existing model auth | REQ-1, REQ-3, REQ-5, REQ-8 and provider boundary; D8 | decided |
| M5 | Volatile speaker/utterance projection reconciled by source identity, never by text | REQ-4, REQ-6, REQ-10; D6, D10 | derived |
| M6 | Trusted completion report; server-only, atomic, origin-qualified ordered receipt | REQ-4, REQ-5, REQ-6, REQ-9, REQ-10; D10; existing conversation storage | decided |
| M7 | Quiet, idempotent catch-up from original-call completed history only when the receipt is missing | REQ-6, REQ-9, REQ-10; D3, D7, D10 | decided |
| M8 | Native work handoff in the exact Codex thread, under normal approvals | REQ-1, REQ-4, REQ-5, REQ-9, REQ-11; D9 | decided |
| M9 | Ordinary continuation, pending input precedence, limits and Stop remain effective in a call | REQ-5, REQ-11; D4 | decided |
| M10 | Keep the ordinary `send` contract and instructions; spoken and explicitly published messages remain independent | REQ-4, REQ-10 and publication boundary; D5; existing server tools | decided |

## Interfaces and sequence

These are semantic operations, not a second public API or fixed wire spellings. Extend existing owner Conversation and authenticated execution/Control contracts (`proto/chapchoo/conversations.proto`, `control.proto` and their owning services); regenerate affected bindings. Keep adapter IDs and provider payloads out of common Chat DTOs.

1. **Admit (M2–M3).** An explicit Call action supplies the selected Chat and a calling-tab instance; the instance identifies a device session, not a credential. The service resolves the authenticated private owner, current Team admission, selected Agent/workspace, exact product conversation and current execution route. Serialize admission on that conversation. Only the winner receives an opaque call identity bound to the tab, execution and original harness source. Before opening the microphone, return the existing-call result to a losing caller. A duplicate start for the same attempt observes that attempt; an uncertain start is not permission to create a second call.
2. **Connect (M4).** After admission, the browser requests microphone access, creates a peer connection and submits its offer for that call. Route only to the current authenticated Connector; its adapter verifies the original loaded thread and uses `thread/realtime/start` with WebRTC and native handoff. Return the matching SDP answer to the admitted tab. Browser and provider exchange audio directly. Signaling is transient; model credentials never enter the browser. Only request same-thread startup context. Do not take context from an unrelated Chat, create another thread or try a second endpoint/account on failure.
3. **Converse (M5–M10).** The adapter emits typed utterance updates and eligible completions, separate from native work and approval effects. The server authorizes transient updates and commits eligible completions; the Web client projects both into the existing reading flow. Neither receiving nor rendering them calls an input API. No media bytes travel in the Chat or Connector reporting contract.
4. **End.** Explicit end, failed setup and loss of the owning tab retire that exact call. Stop microphone tracks and close the peer locally; request native realtime stop on the bound call only. Do not stop the thread or Agent. Clear provisional captions; reconcile already completed evidence separately. Reopening loads ordinary Chat with no capture or implicit restart.

### Admission and failure fences

Use service-owned active-call state and a bounded liveness deadline under the conversation's serialization boundary. Renew only for the admitted tab/call generation while its signaling session is alive. Begin, renew, end and expiry compare the exact generation, not just the conversation ID. Browser unload is a best-effort fast path; the server must retire an orphan even when unload never arrives. Fence late SDP, liveness and end notifications from the successor. The native owner serializes start/stop for the exact bound thread: when upstream stop is thread-scoped, finish or establish retirement of the old native session before starting a successor. A stale stop must never reach a new call. A disconnected caller does not acquire a replacement by waiting. No Redis-only lock, new user setting or account-wide microphone lock.

A retired call's **attribution** is separate from its **active device grant**. Retain non-secret mapping metadata needed to authorize original-call lookup (Chat, issuer/execution binding, call and opaque native lookup reference); ending the call invalidates capture/signaling but not already accepted work or an attributable late completion. On source replacement never relabel past data as belonging to the new execution. On revoked authority, reject further operations and retire media; a new current session is not by itself permission to report for another source. Chat reads continue to enforce current owner access.

### What the caller sees (M1, M4, M5)

Use Call only for a blank/whitespace editor with no selected file; Enter on an empty editor never dials. Nonblank text or an attachment uses ordinary Send. Keep the attachment control in its normal position outside the call. During setup and the call, replace the composer in place, display the Agent, connecting/listening/muted as applicable and provide accessible mute/end actions. Do not leave hidden editor controls keyboard-active. Preserve approval and Stop access outside the editor. Mute ends input capture; resume requires the caller's action. On exit restore text controls and focus without opening the microphone. Honor reduced motion. Do not enable a native shell by virtue of importing the shared component.

Missing provider capability metadata is neither a product state nor an eligibility test. On explicit Call with a voice-capable adapter try the currently bound connection. Name a confirmed limitation only when evidenced. For microphone denial explain how to allow it; for confirmed auth expiry offer reauthentication; for failed connectivity offer text Chat and an explicit retry. If the cause is not established, say the call could not connect and text still works. Do not diagnose provider incompatibility from a network failure. List-of-voices success, an SDP answer and a text-model response do not establish voice entitlement or audible media.

## Utterance, work and storage contracts

**Live attribution (M5).** Map identified native starts and deltas to the original call's scoped utterance, with separate user/Agent roles. Keep fragments in memory only. Finalize only with evidence linking a completed utterance, speaker and final body to that scope. On stock 0.171.0, the flat `thread/realtime/transcript/done` carries thread, role and text, **not item ID**; identified item completion can retain earlier wording. The adapter must qualify a gap-free lifecycle from the same bound session, identified active item and native final boundary, including final-only events. Do not infer a match from adjacent timestamps, same speaker or text. Lost events, splits at handoff and close-induced seals are not proof that speech finished. If unambiguous live attribution cannot be demonstrated for a supported sequence, that live qualification fails; do not silently substitute recovery wording as the live final. D7 changes recovery only.

**Commit (M6).** Connector report: authorized original binding, opaque utterance identity, verified speaker, final text and evidence type. Browser API has no voice-message write operation. Authenticate issuer and recheck owner/Team/current authority and original source before returning even an existing receipt. In one database transaction, serialize on the Chat receipt head, look up the unique scoped source and return its existing immutable message, or allocate one `CM` and receipt order, append the message and bind its unique source. Rollback leaves neither message, mapping nor advanced head. Reject foreign/non-speech facts. Retried reports cannot edit the winner. A retry after lost ACK is safe without persisting a Connector transcript. Return an opaque reconciliation key and the ordinary message identity to authorized readers; never expose native IDs or diagnostic evidence on screen.

Separate server-assigned origin (typed input, explicit publication, completed speech) from role (user, Agent). Constrain typed-input provenance for existing typed rows; constrain both speaker roles for speech without requiring or synthesizing an input ID. Explicit publications retain their existing receipt/attachment semantics. Only the unique scoped utterance association deduplicates speech. Chat reads preserve receipt order, paging and chunked bodies. In the live UI replace the same-source provisional bubble with the durable message regardless of ACK/read ordering; reloading discards all volatile data.

**Recovery (M7).** Reopen reads Chat first. For gaps, the Connector reads the original bound thread/session via `thread/realtime/list` in bounded, ordered pages at a fixed snapshot end. Revalidate authorization on each reporting boundary. Keep an existing receipt; otherwise pass an identified, completed *speech* record through the same transaction. Its wording need not match the last live caption. If there is no such record, leave Chat unchanged. Do not treat arbitrary frames, raw assistant turns, unfinished fragments or empty/pending coverage as proof. Advance a recovery position only after accounted-for completed records are committed; no advancement beyond missing evidence. Unsupported lookup does not mean complete or authorize a second store. Do not open a microphone, resume work or display an error, placeholder or omission notice for catch-up.

**Work (M8–M10).** Use the native, not client-managed, handoff. The original thread handles context, tools, real action approvals and execution; an accepted task can outlive the call. Do not convert a transcript, internal continuation or handoff prompt to Chat input or speech. Preserve existing work-ending and continuation handling in `rust/apps/chapchoo/src/connector/capture_sync/endings.rs`; a speech boundary is not a work ending. A pending user input, approval or Stop has its existing precedence. Receiving a voice receipt must not run typed-input Work transitions. Preserve `send` exactly as available on the actual execution path, including explicit publication independent of voice; if both occur, show both, even with identical wording. Do not instruct either model when to call it in voice mode. Prove acceptance by observable work and approval effects, not transcript history or filtered native notifications.

## Compatibility, operations and delivery

1. Extend both PostgreSQL and SQLite storage with a forward migration. Preserve all existing `CM` IDs, bodies, role, order, attachments and input provenance. Update the role/provenance constraint introduced by migration 23 for the new origin, without weakening ordinary typed-input checks. Do not edit applied migrations. Make old typed-input and publication writers safe during rollout or drain them before enabling calls. Validate backfill and mixed-version reads against real pre-change rows; do not infer speech from historical bodies.
2. Deploy compatible readers/storage and authenticated control/report handlers before enabling the General Web action on a qualifying route. Existing clients retain text Chat. Use existing deployment boundaries; no new runtime mode, relay service, provider fallback or permanent flag. Disable new call admissions first on rollback; retire exact active calls and keep all committed messages readable. Do not run a destructive downgrade if existing voice records cannot be represented. Roll back to a compatible reader or fix forward, never erase Chat history.
3. At ingress, allowlist typed lifecycle/outcome fields before any generic native capture, RPC tracing or diagnostic serialization. Inspect App Server notification dispatch, Connector capture synchronization, error logs, browser persistence, server traces and test artifacts. No audio, interim text, complete raw events, SDP or credentials in those paths. Only completed speech belongs in durable Chat; no Connector transcript spool. Upstream native history is the selected external read source, not a blanket assertion about upstream retention. Operational evidence: coarse stage and failure class, duplicate/denied report counts, call retirement and media connection outcome; no utterance bodies as metrics. Keep user copy separate from diagnostics.
4. Implementation, if later requested: first qualify the stock adapter boundary and privacy; then fenced admission and transactional storage; finally integrate Web UI, native execution and end-to-end tests. Update owning living Specs only for verified shipped behavior. Helper names, exact DTO layout, timeout values within bounded-liveness tests and fixture text are implementation details, not new policy.

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| Send action in the blank, attachment-free General Web composer; editor interactions during a call | REQ-2, REQ-3; D2 | M1 | Replace only that slot/state. Retain attachments, text submission and native shell behavior elsewhere. | Keyboard/IME, empty Enter, selected file, focus and native-host regression tests. |
| Assumption that every `USER` receipt arose from typed input | REQ-4, REQ-6, REQ-10; D10 | M6; retain old input invariants for typed origin | Both databases, constraints, DTO readers, projections and fixture builders; preserve stored rows | Migrate populated databases; persist spoken user entry without input/work rows; existing text/attachment reads unchanged. |

No existing audio relay, product voice-message store or voice provider selector was identified to retire. Do not remove native history, the text queue, approval flow, `send`, normal capture of non-voice evidence or existing message readers. Regenerate clients from the owning contracts rather than maintaining a parallel set of hand-written wire types.

## Test Strategy

E2E first: use one running private Agent and an existing Chat with prior context, a second Chat with a distinct harmless marker, a harmless read-only workspace fixture, an approval-requiring test action, two independent browser sessions for the owner, and another unauthorized account. Record version/host, browser and device family, login **type** and prerequisites, never keys. Use a scripted peer with synthetic media in isolated CI, not as evidence of real provider acceptance. Use testenv for deterministic provider events, transport interruptions, clocks and DB races that a physical microphone cannot reproduce reliably.

| Lane | Exercise | Observable pass condition |
| --- | --- | --- |
| Primary journey, desktop and actual mobile General Web | Text with prior context → Call → two-way speech → request workspace work → end → text follow-up | Same Chat/Agent/workspace/thread; other Chat marker absent; receive and transmit media, not just SDP. Both speakers appear; approval remains usable; exactly one authorized effect. No automatic microphone reopen. |
| Contention and failure | Simultaneous starts, permission denial, auth/network failure, mute, kill calling tab without unload, delayed old end after successor starts | One admitted device; the losing device never opens the microphone. Old grant retires; successor survives stale events. Accepted work and pending approvals survive hang-up. Text remains usable. |
| Receipt and recovery | Corrected/final-only speech, overlapping speakers, handoff split, interruption before final, live/read/recovery reorder, duplicate reports, same words on distinct IDs, restart and original-call history gaps | Correct speaker/body and one `CM` per eligible identity, no interim-only `CM`; recovered text follows D7; quiet missing history. Both DBs preserve order/constraints under parallel reports and rollback. No repeated work. |
| Trust and retention | Foreign/retired execution, unauthorized owner, forged browser body/origin, revocation, raw tool/model events; inspect capture, server and client storage | No unauthorized start, report, receipt or disclosure. No audio, interim text or secret in Chapchoo persistence/diagnostics. Correct late original-call final is accepted once, without reactivating it. |
| Publication and work | Fresh authorized real-model thread with ordinary `send`: neutral spoken question, harmless spoken read, then a typed follow-up after end. Do not mention a tool or how to answer. Exercise denial/approval, Stop and an eligible continuation separately. | Record transient display outcome, final message identity, actual tool invocation, committed explicit publication and visible counts separately. Count both origins when both occur. No assumption that `send` is or is not chosen; no publication of internal work text. |

Use deterministic assertions at the receipt transaction, admission boundary and native owner as diagnostic support; do not multiply full E2Es for every database constraint. CI must fail for deterministic behavior regressions. Live runs require an authorized account, microphone-capable desktop and physical mobile browser, current native connection and consent to run the isolated scenario. Missing prerequisites: report skipped/not qualified, never pass. In a designated qualification run, missing evidence, ambiguous origin, unexpected exposure or unobserved two-way media blocks release. Store redacted stage outcomes, synthetic marker checks, counts and receipt/effect comparisons, not recordings, raw live captions or private conversations.

## Authority and feasibility audit

All ten mechanisms map back to confirmed authority above. All requirements map forward below. This audit distinguishes a credible implementation boundary from an integrated acceptance pass.

| Requirements | Mechanisms | Feasibility and remaining evidence |
| --- | --- | --- |
| REQ-1, REQ-5 | M2, M3, M4, M8, M9 | **Conditional.** Existing native binding, owner/Team checks and scripted handoff support the route. Verify actual same-thread context isolation, approval denial/grant, revocation and one execution effect. |
| REQ-2, REQ-3 | M1, M4 | **Feasible** composer substitution; **conditional** real capture, mute, interruption and focus/device recovery. Exercise desktop/mobile media, attachments, keyboard and reduced motion. |
| REQ-4, REQ-10 | M5, M6, M8, M10 | **Conditional.** Real Chat component rendered the fixture before/after reload (one explicit publication, one spoken user, two distinct same-word Agent utterances, zero unpublished native messages). This is not a transaction test. Stock flat finals alone are **blocked** as an authoritative live write source. Qualify native lifecycle attribution under correction, split, gap and interruption; if no safe mapping exists, return to design, not browser writes or guessed IDs. Natural `send` behavior remains untested. |
| REQ-6, REQ-9 | M2, M5, M6, M7, M8 | **Conditional.** Stock scripted restart readback retained identified items, including wording differences. Actual original-call lookup, safe completion classification, transaction races, orphan cleanup and diagnostic exclusion need integration tests. An isolated 0.177.4 comparison did not establish a general replacement-word or restart fix. No upgrade assumed. |
| REQ-7 | M2 | **Conditional.** Existing service ownership and conversation serialization are reusable; cross-device admission and stale native stop fencing are new and must pass deterministic concurrency and abrupt-close tests. |
| REQ-8 | M1, M3, M4 | **Conditional.** Pinned Codex and a local scripted peer exchanged synthesized audio in both directions. Actual provider auth, direct media/network conditions, desktop and physical mobile capture/playback are release gates. |
| REQ-11 | M8, M9 | **Conditional.** One scripted native handoff produced one exact-thread read-only tool call and returned its result. Existing ending/continuation hooks provide integration points; the probe did not register `send` or validate product approvals. |

No evidence here authorizes a second harness, silent context replacement, verbatim history guarantee, credential switch, product permission bypass or implementation start. If qualification requires one of these, stop the affected lane and revisit its authority.

## Design Approval

- Mode: Collaborative. Decision owner: requester.
- Presented for review: revision `1`, mechanisms `M1, M2, M3, M4, M5, M6, M7, M8, M9, M10`.
- Approved on: 2026-12-16 KST. Approved Design revision: `1`.
- Approved authority IDs: `M1, M2, M3, M4, M5, M6, M7, M8, M9, M10`. Approved scope: the same-Chat General Web call, current-thread execution, server-owned speech receipts and the qualification gates above. Implementation was requested separately with this approval; no release or deployment approval was given.
