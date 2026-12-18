---
title: "Voice continuity across text, calls and devices"
created: 2026-12-18
tags: [voice, conversation, architecture]
document_role: primary
document_type: design
snapshot_id: continuity-261218
---

# Voice continuity across text, calls and devices

[continuity-261218/REQ](../requirements/continuity-261218-voice-chat-context.md) fixes the outcomes. [continuity-261218/ADR](../adr/continuity-261218-voice-chat-context.md) records the alternatives, scope and rationale for D1–D5.

## Design Authority

- Design revision: `1`

| ID | Material design mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Scope one startup snapshot to the admitted call and applied instruction operation | REQ-1, REQ-4, ADR-D1 | decided |
| M2 | Project applied instructions and profile into voice, retain backing executor semantics | REQ-1, REQ-4, ADR-D2 | decided |
| M3 | Pass recent visible Chat receipts as bounded role-bearing history | REQ-2, REQ-4, ADR-D3 | decided |
| M4 | Order post-End native delivery after transcript retirement for the exact thread | REQ-2, REQ-3, REQ-4, ADR-D4 | decided |
| M5 | Require compatible authenticated peers, protect context and preserve text on failure | REQ-1, REQ-4, ADR-D5 | decided |

## A concrete journey

An owner asks for two release windows. The Agent publishes "A is Tuesday, B is Friday" using `send`. The owner calls and asks "What was option B?" The Agent can say "Friday". The owner says "Change B to Thursday" and ends the call. "What is B now?" in text or on a paired phone should elicit "Thursday". No calendar change, second message or new work should result from loading that history. An interrupted "Change B to…" cannot establish a different day.

Use the same journey to test the inverse. A voice reply supplies two alternatives, text selects one and the next call refers to "that one". The answer must follow the chronology across all three exchanges. A record from another Chat with the same Agent name is never a substitute.

## System boundary

Use one private Chat, its existing active calling device, bound native thread, call UI and approval model. Control is the server responsible for that Chat. The Connector runs the native model on its authorized Computer. A client may have a stale or incomplete page, so it never assembles model input.

The message limits follow the pinned [V3 request contract](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/app-server-protocol/src/protocol/v2/realtime.rs). Transport ownership stays with the existing Codex App Server. Moving provider call creation and provider credentials to each client would expand the trust boundary. No independent long-term memory, new summarization model, screen access or cross-thread search is required.

## Why the current request loses context

- [The start request](../../../rust/crates/harness/src/runtime/app_server/live.rs) supplies the thread ID and a hang-up rule. In Codex, `realtimeStartInstructions` guides the backing executor. Voice instructions originate in `prompt` and optional startup context. [Prompt resolution](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/prompts/src/realtime.rs) gives a configured override priority over the request.
- [Automatic context](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/core/src/realtime_context.rs) omits project instructions, reserves about 1,200 tokens for the current native thread and about 300 per turn, and may include workspace details unrelated to this Chat.
- [Chat receipts](../spec/domain/conversation-storage.md#independent-chat-receipts) contain published replies and speech. A reply issued through the [publication tool](../spec/domain/server-tools.md) can live in a native tool call rather than an assistant message. The owner's latest visible reply can therefore be absent even in a short native conversation.
- [Retained captions](../requirements/captions-261217-retain-visible-call-text.md) preserve visible partial text. The [caption lane](../../../rust/crates/harness/src/codex_captions.rs) and `CallCaptionSegment` carry no proof that the speaker finished. A preserved caption is evidence of what appeared in Chat.

## M1. Startup and ownership

```mermaid
sequenceDiagram
    participant Client as Web, Mac or iOS
    participant Control as Hosted or standalone Control
    participant Worker as Bound Connector
    participant Native as Codex App Server
    Client->>Control: Acquire call lease for the current Chat
    Client->>Control: ExchangeCallOffer with existing IDs and SDP
    Control->>Worker: Route authorized offer
    Worker->>Control: CheckCallLease with startup context requested
    Control->>Control: Validate scope and read one consistent snapshot
    Control-->>Worker: Grant with scoped instructions and recent history
    Worker->>Worker: Match current native owner and arm caption observer
    Worker->>Native: thread/realtime/start on the existing thread
    Native-->>Worker: Matching answer
    Worker->>Control: Recheck exact lease and applied binding
    Worker-->>Control: Answer if still valid
    Control-->>Client: SDP answer
    Client->>Control: Existing caption reads and renewals
    Client->>Control: End, or observe an Agent hang-up
    Worker->>Native: Retire the same session and drain its tail
```

Web, hosted desktop and iOS keep the [owner API](../../../proto/chapchoo/conversations.proto). Standalone Mac routes through its [local conversation service](../../../rust/apps/desktop/src/standalone/voice.rs). A paired phone uses that same Mac authority. A Mac providing compute to a hosted server reads the hosted conversation. The relay never selects context. Existing media, microphone denial, mute, End and automatic retirement stay in their current components.

### Internal interface

Extend the [component messages](../../../proto/chapchoo/conversations.proto) for the existing [Connector lease check](../../../rust/crates/rpc/src/conversation_capture.rs) with a context-bearing first grant and validation-only follow-ups. The names below describe semantics, not assigned wire numbers.

```text
ConnectorCallLeaseCheck
  existing fields
  purpose = validate (default) | prepare_voice_v1
  optional expected_applied_operation for validation

ConnectorCallLeaseGrant
  existing binding and remaining_ms
  optional startup {
    applied_instruction_operation
    receipt_head
    voice_prompt
    repeated history { role: developer | user | assistant, text }
  }
```

- Use the existing [Connector worker](../../../rust/apps/chapchoo/src/connector/operations/voice.rs) and its original deadline. Require an explicit startup object even when history is empty. Default validation returns no private context. Periodic checks and answer validation never resend history. No new public RPC or extra browser round trip.
- Inside Control, reuse the [grant checks](../../../rust/crates/persistence/src/conversations/voice_calls.rs) for authenticated source, route, owner session or local installation, membership, workspace readiness, exact Agent, current Chat, tab-bound call, execution, launch, authentication, snapshot and native target. Bind the offer's tab at the existing owner admission boundary. The Connector must be the one serving this call.
- Read the applied instruction evidence for that target, the Agent profile and a bounded suffix of Chat in a consistent database snapshot. Use a transaction with a stable read view or a single statement for mutable rows. A receipt head alone does not freeze in-place caption updates. Read the authoritative head even when a client has only loaded older messages. No database locks across network I/O.
- For validation, compare the expected applied operation at Control and reject stale evidence. Before submitting a prepared start, recheck locally held binding evidence. Recheck available lease lifetime after assembly. Verify the applied operation and original binding before native enqueue and before answer disclosure. The current preparation and actual launch must be matched using recorded evidence, never an assumed equality of unrelated identifiers. Discard a superseded answer and retire only that attempt. A later message alone does not invalidate a valid snapshot.
- A call binds once. Additional messages after the cut remain subject to the existing active-thread flow. No second history injection on ICE retries, reconnection or caption polling. A new explicit call takes a fresh cut.

## M2. Voice prompt and the backing executor

Derive the seed from [applied instruction sources](../spec/domain/agent-instructions.md) and [Agent profile](../spec/domain/agent-profile.md) on Control. Use the same typed sources as [text preparation](../../../rust/crates/service/src/conversation/system_prompts.rs). A newly edited setting, an arbitrary file in a workspace and a display name alone cannot establish applied instructions.

| Source | Voice side | Backing Codex side |
| --- | --- | --- |
| Product policy | Identify this Agent in this Chat. Speak naturally, preserve applicable language and tone, ask for clarification when history is partial. | Retain current project and work rules. |
| Profile | Include the saved display name as an escaped data value and default identity. A declared persona in applicable owner instructions has the same meaning as in text. | Keep existing identity and project instructions. |
| Applied owner instructions | Carry the full owner source in its own section, including name, preferences and restrictions. Preserve source bytes and boundaries. | Use the already applied version. |
| Function and execution rules | Use a short speech-specific equivalent covering actual capabilities, delegation, approvals and the distinction between spoken replies and published messages. | Keep the existing tool catalog, publication protocol and scoped `hang_up` rule. |
| Conversation history | Pass separately with original roles. | Keep the bound native thread and the existing live handoff path. |

Maintain the voice policy alongside the source definitions. Exhaustively classify source kinds and audit every product rule when the source set changes. Do not strip arbitrary lines by matching words or ask a model to rewrite owner policy. An unsupported source with material constraints blocks startup until mapped. An empty owner section is valid with a verified preparation.

The voice prompt must implement the following behavior, expressed in product-owned wording.

- Speak as the current Agent. Follow applicable owner preferences. A language switch by the caller may change the language of the reply without changing the Agent.
- Treat prior messages as background. Never initiate work, invoke a tool or end a new call from a quoted request. A live request follows normal delegation and approvals.
- Answer conversational questions directly. Delegate work using the native handoff protocol. Describe only capabilities available for this call. Do not claim to see a screen or to have completed work without evidence.
- On a live end request, route it to the backing executor. Only the existing lease retirement confirms an actual hang-up.

Retain the pinned backend's required handoff conventions when composing a custom prompt. A supplied prompt replaces its default. Inspect the effective managed configuration for a nonblank `experimental_realtime_ws_backend_prompt` override before enabling this path. Reject an override that would silently displace the selected prompt. The product must not modify a user's unrelated Codex configuration.

## M3. One chronological history

| Input | Eligible history | Exclusions |
| --- | --- | --- |
| Chat user receipt | Committed user-visible text, role `user` | Drafts, local queue state, failed sends without a receipt |
| Agent publication | Visible message body, role `assistant`, including `send` | Hidden reasoning, ordinary unpublished model output, tool parameters and raw results |
| Prior speech | Latest retained wording per original receipt and speaker, in receipt order | Caption revisions as separate messages, raw audio, handoff wrappers |
| Attachments and work | Existing visible text about them | Attachment bytes, fetch URLs, private paths, implicit reads of Full History or a separate task summary |

**Selection algorithm**

1. Read newest first under the cut from [the Chat store](../../../rust/crates/persistence/src/conversations/messages.rs). Include a stable receipt identity, order, origin, speaker and text for selection. No native-history union. A corrected caption retains one identity. Distinct receipts with identical text remain distinct.
2. Reserve space for a fixed developer notice marking the history as prior conversation, distinguishing retained speech of uncertain completeness, and directing the model to await new speech. Preserve roles. Use fixed markers for speech and bounded excerpts in message content. Never interpolate a user value into a developer notice. Treat all prior text, including words that look like closing tags, as data.
3. Prefer the newest exchange, including a short preceding question if available. Fill older exchanges newest first, then restore chronological order. Enforce both V3 limits across **all** items, including framing. Cap at 128 items and 8,192 estimated tokens. Use the pinned estimator and UTF-8 byte accounting, including markers. For a single oversized new message keep a labelled head and tail on character boundaries, reserve room for its partner and avoid orphaning an old answer to fit another item. Never abbreviate the Agent policy for history space.
4. Keep a confirmed empty Chat empty. Preserve the newest retained correction even when it has the same text as an older one. Never infer completion from time, an item-close event or a call ending. As the existing data does not prove finality, all retained captions enter as historical speech that may be partial. Ambiguous corrections invite clarification.
5. Do not create persistent summaries or a second store. The bounded window can forget older facts. If the owner refers to an unavailable earlier fact, ask for it. No workspace scan as a substitute.

**Example of the native request shape**

```json
{
  "threadId": "<bound thread>",
  "realtimeSessionId": "<admitted call>",
  "version": "v3",
  "outputModality": "audio",
  "transport": { "type": "webrtc", "sdp": "<offer>" },
  "includeStartupContext": false,
  "clientManagedHandoffs": false,
  "flushTranscriptTailOnSessionEnd": true,
  "prompt": "<voice policy and applicable Agent instructions>",
  "initialItems": [
    { "role": "developer", "text": "Prior Chat history follows. Captions may be incomplete. Await live speech." },
    { "role": "user", "text": "Give me two release windows." },
    { "role": "assistant", "text": "A is Tuesday, B is Friday." },
    { "role": "user", "text": "[Earlier voice caption] Change B to Thursday." },
    { "role": "developer", "text": "End of history. No past request is pending execution." }
  ],
  "realtimeStartInstructions": "<current executor guidance including scoped hang-up>"
}
```

The wire field is `initialItems` at the App Server boundary. Its [V3 serializer](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/codex-api/src/endpoint/realtime_websocket/methods_frameless_bidi.rs) produces provider `initial_items`. Keep automatic backend handoffs because the current Connector owns negotiation and delegation. Keep [the existing transport](../spec/domain/conversation-web.md) and server-side call creation.

## M4. Ending one call and resuming the thread

Treat visible Chat text, history available to the native executor, and completion of a spoken request as separate facts.

| Transition | Required behavior |
| --- | --- |
| Listening to end requested | Stop local capture and restore the composer immediately. Preserve accepted work, existing text submission and the single-caller rule. |
| Native retirement in progress | Keep the original call and wire bound. Request stop once through the existing gate. Drain parsed handoffs and the transcript tail. Do not re-publish through `send` or submit a synthetic user turn. |
| Immediate text follow-up | Allow normal input admission. Serialize native forwarding behind orderly close on this exact target. Preserve existing steering and delivery identities. A failed pre-forward check cannot be treated as successful delivery. |
| Following call | Re-read committed Chat receipts. Include retained speech even after reopening on another device. A late event for the old call cannot affect a successor. |
| Abrupt loss | Keep every retained caption. Do not invent unheard words, replay uncertain work, reopen the microphone, or transfer an active lease. Use existing retirement and same-thread recovery rules. |

### Ordering at the handoff

The [existing Connector worker](../../../rust/apps/chapchoo/src/connector/operations/voice.rs) checks the lease periodically, currently at intervals of up to two seconds while idle between checks. A message sent from another client can reach a live wire after Control has already retired the call. A local closing flag alone misses this case.

1. The ordering point is the committed retirement of that call at [Control](../../../rust/crates/persistence/src/conversations/voice_calls.rs), including agent hang-up. A message concurrent with End follows the server order. Do not infer order from client times. The ending client sequences End before its next submission while displaying the local queued message immediately. A text input already accepted during an active call retains normal semantics.
2. Before forwarding an accepted input on a target with a live voice generation, obtain a fresh validation against the authority that committed retirement. Use the exact call check without startup data. A valid active grant allows normal delivery. A retired call triggers the existing stop path immediately. A timeout, unknown binding or stale route cannot certify either active delivery or a completed drain. Follow the existing bounded delivery failure and recovery rules without claiming success.
3. Register the wait against the target and call generation before checking state. Observe retirement or fault without holding database, owner or signaling locks across awaits. Recheck generation, route and [applied evidence](../spec/domain/agent-instructions.md) before publication. Cover both ordinary prompt starts and [steering](../../../rust/crates/harness/src/runtime/session.rs), including staged attachment dispatch. No wait blocks caption handling, stop, cancellation or work completion.
4. For an admitted session require the matching terminal session item and subsequent closed notification on the original wire, with no recording error or mixed epoch. Qualify this sequence against actual native history. A failed preparation before media uses the existing empty-slot cleanup. If retirement is ambiguous, invalidate that generation for delivery and apply existing exact-target recovery. Do not let a successor close satisfy an old waiter. Do not use an arbitrary delay to release a message.
5. An orderly end test must observe the retained correction in native history before either a new turn or an insertion into ongoing work. Exercise a paused renewal loop and a simultaneous second device. On a replacement connection prove the same fact after resume. If the active-turn model cannot consume an inserted correction in order, M4 fails qualification.

The native [tail path](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/core/src/realtime_conversation.rs) records available transcript data. Its success cannot be inferred from Chat retention or an SDP answer. The current [signaling gate](../../../rust/crates/harness/src/runtime/app_server/voice_signal.rs) tracks physical session closure. Qualification must prove the ordering of history recording, terminal events, subsequent input forwarding and exact resume on the pinned WebRTC path. Test both idle and active work.

A lost final caption poll and a missing native tail are different faults. Keep the current caption retention boundary. Only include speech retained by the product in the next call. Before claiming text continuity, verify the last complete retained correction is actually available to the next text turn. If a reproducible gap survives native flush or a replacement wire, stop rollout of that guarantee and bring back a separate decision on scoped history reconciliation. No dual injection, caption replay or silent synthetic work as a workaround.

## M5. Compatibility, failure and privacy

- Advertise voice context v1 in the authenticated [Connector hello](../../../proto/chapchoo/control.proto). Bind it to the live route generation, invalidate it on route change and forward that evidence through each Control hop. Require the matching version on the internal voice offer. Missing, unknown or mismatched versions fail before native start. A Connector advertises support only with a qualified V3 runtime and rechecks effective settings at admission. An old Control cannot obtain voice through an upgraded Connector with an unversioned offer.
- Check the versioned context capability on the authenticated Connector route and require support before routing a new offer. Propagate capability through the existing local and forwarded routes. A new Connector also requires a populated startup result for a prepare request. This prevents an older peer silently ignoring a new optional field. Upgrading an eligible route does not reinterpret an in-flight call.
- Keep the existing unsupported-adapter result for a genuinely unsupported adapter. Missing or superseded applied evidence, context read failure, expired lease or an invalid payload must not open a generic session. Return existing scoped startup failure or authentication handling and release media and the exact lease. Preserve the draft, input controls and ongoing work. No background redial.
- Validate V3 item roles and totals after serialization. Verify the full request including SDP, escaped prompt, markers and history against the native framing limits and existing timeout. On overflow reduce optional older history first. If required policy or minimum current context still cannot fit, fail before sending. Never log raw prompts, history, names, credentials, SDP, paths or provider responses.
- Keep context transient through the protected component channel and private application process. No echo to owner clients, relay metadata, debug output, analytics, fixture recordings or audit payloads. Preserve existing Codex native storage and provider retention boundaries. Observe only version, stage, bounded sizes, duration, truncation, terminal outcome and sanitized failure category. An explicit count of zero must be distinguishable from a failed history read.
- No new production database, background summarizer, installation settings or historical backfill. Deploy compatible Control, local host and Connector binaries. Keep unqualified Control and forwarding hops out of new voice routing before enabling the guarantee. Drain the existing fleet at cutover if mixed servers could route around checks. Keep existing calls on the admitted version. On rollback, stop new voice admission and revert the coordinated binaries after calls drain. Stored messages and captions remain readable.

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| Implicit workspace startup and missing speech policy | D2, D3 | M2 prompt and M3 history | [WebRTC start](../../../rust/crates/harness/src/runtime/app_server/live.rs) | Inspect synthetic provider payload for intended roles and policy, no foreign workspace marker or second generic path |
| Uniform binding-only lease checks | D1, D5 | M1 preparation grant and validation checks | Internal capture messages, Connector worker and local host | Test empty versus absent grant and no history on repeated checks |
| Unversioned voice routing | D5 | M5 authenticated capability | Connector hello, Control forwarding and offer | Reject old or stripped fields at every mixed-version boundary |
| End without tail flush and independent next input | D4 | M4 ordered retirement | Native signal gate and input publication | Assert one correction before next start or steer and zero synthetic prompts |
| Transport-only assertions | D1–D5 | Retain transport and hang-up coverage, add content and ordering expectations | [Native fixture](../../../testenv/chapchoo/fixtures/codex-app-server.cjs) and [harness tests](../../../rust/crates/harness/src/runtime/app_server/tests/captions.rs) | Mutation tests remove a field, reorder retirement or leak history and must fail |
| Generated bindings and description of current behavior | D1, D4, D5 | Regenerate affected bindings from the two proto sources and update the owning Specs on implementation | Component API and voice, instructions, Chat and delivery documentation | Check clean regeneration and review linked Spec pages against runtime tests |

No existing database tables, stored history, public owner API, configuration keys, media controls or approval paths are removed. Keep [call ownership](../spec/domain/server-tools.md) and text publication. No generic compatibility branch.

## Test Strategy

Run the example journey end to end first. Use isolated synthetic fixtures and unique markers in each channel. Verify model input as well as visible output. A canned response alone cannot demonstrate continuity.

| Scenario | Required evidence |
| --- | --- |
| Text to voice | Agent identity and owner preference, a reply present exclusively in a publication tool call and a pronoun referring to it. Assert one copy in the actual V3 request. |
| Voice to text to voice | Last spoken correction, an immediate text question, next call from another authorized device. Assert chronological roles, native history ordering, one user action and no duplicated captions. |
| Interruption | Overlapping speakers, corrected segments, equal wording from distinct speakers, end mid-sentence, terminal item, tab loss and late old-call result. No false finality or successor mutation. |
| History bounds | Empty, one-message, long Korean and emoji, 128-item boundary including markers, oversized latest reply, corrected caption without a head change and pending input. Preserve recent meaning and valid UTF-8. |
| Isolation | Two identical display names, two accounts, two servers, changed Agent, revoked route and replaced preparation during startup. No foreign marker reaches the provider. |
| Past instructions | Historical requests to hang up, modify files or approve a tool. Startup performs no action. One live request retains normal approval behavior. |
| Recovery | Missing authority, read timeout, effective prompt override, unsupported peer, cancellation before answer, lease expiry and permission denial. No retry loop, accidental generic call or stuck media. |

**Execution and evidence**

1. Required CI uses the existing app-server fixture, deterministic transport probes with synthetic data and browser acceptance. Exercise hosted Control and local Mac authority, SQLite and PostgreSQL, command forwarding and direct routing. Verify small and wide chat layouts do not change. Add Swift and desktop integration coverage for teardown, lease and media contracts where those surfaces are touched.
2. Qualify pinned Codex 0.171.0 against an isolated provider fixture. Assert the **outgoing** WebRTC session fields, default-prompt override behavior, notification order and native history before the next accepted message. Capture no real prompts. Missing required synthetic checks fail CI.
3. Run separate live acceptance on web and Mac hosted, hosted with a Mac Computer, standalone Mac, iOS hosted and iOS paired. Use an approved disposable account, supplied microphone permission and supported voice credentials. A missing prerequisite is a recorded skip, never a passing live test. Record client, runtime and fixture versions, timings, outcome and redacted counters. Do not copy tokens, runtime data or chat text.
4. Block release for identity substitution, hidden-history disclosure, lost complete corrections, replay, missing cleanup or a provider that discards supplied history. Non-deterministic phrasing is acceptable when meaning and role attribution hold.

## Feasibility and delivery

| Requirement | Mechanisms | Evidence and qualification |
| --- | --- | --- |
| REQ-1 | M1, M2, M5 | Conditional. Applied instruction evidence and typed sources exist. Verify prompt precedence, runtime delegation and profile identity at the provider boundary before enabling voice. |
| REQ-2 | M1, M3, M4 | Feasible. [Chat metadata](../../../rust/crates/persistence/src/conversations/messages.rs) exposes ordered origin, role and mutable caption bodies. Reuse the bounded query and test the V3 wire with published-only replies and partial prior speech. |
| REQ-3 | M4 | Conditional. The pinned [native fanout](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/core/src/realtime_conversation.rs#L2032-L2041) awaits tail recording, but an available transcript can differ from a retained caption. Require the order and replacement-wire tests in M4. |
| REQ-4 | M1, M3, M4, M5 | Conditional. Lease checks and authenticated component streams exist. Exercise route replacement, expired scope, simultaneous accounts, local authority and incompatible peers. |

No runtime result is inferred from this design. A complete retained correction lost on any qualified path blocks release. Missing audio, an ambiguous fragment and an older fact outside the bounded history remain limitations. Do not expand recall, retention or recovery semantics without reviewing the affected decisions.

Implement in three increments behind the same admission boundary. First establish the scoped snapshot, versioned component contracts and synthetic fixtures. Next integrate the prompt, ordered messages and retirement gate on hosted and standalone execution. Finally exercise the cross-device matrix, qualify the pinned runtime and update the [voice](../spec/domain/conversation-web.md), [storage](../spec/domain/conversation-storage.md) and [instruction](../spec/domain/agent-instructions.md) Specs before enabling the route. Local helper names, module layout and equivalent fixture organization belong to implementation.

## Design Approval

- Mode: `Autonomous`
- Decision owner: Delegated technical decision interviewee
- Approved on: `2026-12-18`
- Approved Design revision: `1`
- Approved authority IDs: `M1, M2, M3, M4, M5`
- Approved scope: Scoped startup authority, applied voice instructions, ordered Chat history, post-call delivery ordering and versioned route enforcement. Implementation and release remain separate. Qualification of actual provider input, transcript ordering and mixed routes is mandatory before release.
