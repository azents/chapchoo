---
title: "Independent chat delivery and recovery"
created: 2026-12-31
document_role: primary
document_type: design
snapshot_id: delivery-261231
tags: [chat, delivery, recovery, architecture]
---

# Independent chat delivery and recovery

Snapshot `delivery-261231` · [delivery-261231/REQ](../requirements/delivery-261231-independent-chat-messages.md) · [delivery-261231/ADR](../adr/delivery-261231-independent-chat-messages.md)

A send owns a deadline. A delivery owns a place in Chat. The first
verified delivery consumes its own outstanding send. Later deliveries
still belong in Chat. Only a deliberate new send or retry can authorize
a new attempt.

## Example and scope

| Event in arrival order | Removable requests | Durable user messages |
| --- | --- | --- |
| Send A, then type the same content and send B | A sending, B sending | — |
| B delivers first. A reaches its deadline | A failed | B1 |
| Send Again on A creates C in the same bubble | C sending | B1 |
| A1 arrives late, then A1 repeats | C sending | B1, A1 |
| A second genuine insertion A2 arrives | C sending | B1, A1, A2 |
| C1 arrives | — | B1, A1, A2, C1 |

Removing failed A in place of retry would leave no outstanding bubble.
A1 and A2 would still appear. The example separates actual user-item
insertions from Agent replies, streamed deltas, acceptance and transport
acknowledgements. Those events do not prove delivery.

## Current behavior and gaps

Baseline `60c7beda`. The following are implementation boundaries for
the proposed change. The linked Specs describe the current system.

| Boundary | Evidence and gap |
| --- | --- |
| [Chat storage](../spec/domain/conversation-storage.md#independent-chat-receipts) | Migration 23 makes `source_input_id` unique. [Completion](../../../rust/crates/persistence/src/conversations/delivery.rs) counts messages by operation and can acknowledge closure without a new receipt. Some paths can reuse a consumed nonce. |
| [Waiting](../../../rust/crates/persistence/src/conversations/waiting.rs) and [model reservation](../../../rust/crates/persistence/src/conversations/model_selection/starts.rs) | Every earlier pending row blocks a claim. A conversation-wide pending model start also gates admission. An ERROR row alone does not explain a stuck session. |
| [Connector](../../../rust/apps/chapchoo/src/connector/operations.rs) and [runtime](../../../rust/crates/harness/src/runtime.rs) | AttemptError closes queue work while the registry can retain possible forwarding. The SDK waiter can expire before insertion. A single pending marker and a nonempty registry can then impede unrelated work. |
| [Session setup](../../../rust/crates/harness/src/runtime/setup.rs) | Idle reuse and physical refresh both test settled effects. Active-turn reconnection can already witness a live thread. Deferred setup can release only its waiter and keep waiting. |
| [Client recovery](../spec/domain/conversation-web.md) | Web and Desktop hold shared send locks. iOS matches pending content, gates on general work and keeps a single unconfirmed request. Manual release and one-result reconciliation conflate attempts and results. |

## Design Authority

- Design revision: `1`
- All REQ and ADR references below use snapshot `delivery-261231`.

| ID | Material design mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Conversation-scoped admission and durable replay protection | delivery-261231/REQ-3, REQ-6, ADR-D1 | decided |
| M2 | Independent result keys and transactional Chat append | delivery-261231/REQ-1, REQ-6, ADR-D1, ADR-D2 | decided |
| M3 | Durable publication evidence, attachment ownership and cleanup | delivery-261231/REQ-1, REQ-2, REQ-5, ADR-D2 | decided |
| M4 | Bounded attempt lifecycle, scheduler and model ordering | delivery-261231/REQ-2, REQ-3, REQ-7, ADR-D3 | decided |
| M5 | Native event correlation, replay and acknowledgement | delivery-261231/REQ-1, REQ-6, REQ-7, ADR-D2, ADR-D3 | decided |
| M6 | Live reattachment, finite setup and safe physical replacement | delivery-261231/REQ-7, ADR-D3 | decided |
| M7 | Per-attempt client submission and authenticated recovery | delivery-261231/REQ-2, REQ-4, REQ-8, ADR-D4 | decided |
| M8 | Retry transaction, request removal and result projection | delivery-261231/REQ-1, REQ-3, REQ-5, REQ-6, ADR-D1, ADR-D4 | decided |
| M9 | Versioned owner and Connector protocol, coordinated migration | delivery-261231/REQ-6, REQ-7, REQ-8, ADR-D5 | decided |
| M10 | Private scope, ordered reads, transport and effect permissions | [Owner scope](../spec/domain/agent-ownership.md), [receipt order](../spec/domain/conversation-storage.md#independent-chat-receipts), [Peer delivery](../spec/domain/peer-delivery.md), [native ownership](../spec/domain/native-harness.md) | existing |

## Ownership and data

### M1 · Identity and admission

Keep the [repository identity contract](../spec/domain/repository-identity.md).
Use a fresh opaque client request ID for each deliberate action. Use one
server-issued conversation operation (CO) per accepted attempt. A result
has its own Chat message (CM) ID. Neither a retry parent nor a UI bubble key
is an execution key.

| Durable record | Key and purpose | End of ownership |
| --- | --- | --- |
| Admission | Unique conversation + request namespace + request ID, unique CO. Binds actor, Agent, original target, acceptance, payload fingerprint and optional retry parent | Conversation removal. A compact spent identity survives request removal |
| Closed before admission | Same scoped request key or unbound first-send lookup, actor and optional successor, no CO or dispatch authority. Mutually exclusive with admission under the same reservation lock | Owning conversation or unbound Agent scope removal |
| Outgoing request | CO, attempt order, original deadline, sending or failed, typed cause, claim, current payload reference | Exact success, explicit removal or committed replacement |
| Publication evidence | CO and grant generation, exact execution, source, native session, model reservation, marker, manifest, publication permission spent | Release heavy data under M3. Preserve replay protection |
| Result mapping | Unique producer event key, unique CM, indexed CO with many allowed rows | Same ownership as immutable Chat history |
| Chat message | Existing CM, conversation receipt order, role, body, original acceptance, CO, request provenance | Existing Chat history lifetime |

On first send without a conversation ID serialize selection under the
existing owner and Agent locks. Bind the initial not-started target once.
Resolve retries of that admission against its recorded conversation before
selecting a new one. Carry a stable Agent-scoped first-send lookup through
binding, including a spent reference when the current selection changes.
Reject stale scope. Verify the authenticated caller before disclosing a hit.

All entry points use one Store admission, including ordinary text, attached
input, retry, Standalone commands and paired remote calls. Under the existing
lock order compare exact intent and canonical length-delimited content
fingerprint including ordered file identities. The unique reservation
and outgoing insertion commit together. A concurrent loser rereads the
winner. Exact replay returns the original operation and current disposition
with no wake or new dispatch. Changed intent conflicts. Never search for
duplicate messages by fingerprint. A matching request key is required first.

### M2 · Result commit

For Codex use the bound conversation, native source/session identity and
native item ID as the canonical event key across connections and attempts.
A replayed event keeps its original binding across capture reconstruction.
For a producer without item IDs, persist an event token at the point of
observed insertion, before the first report. Reuse it for every report of
that occurrence. A transport call ID, request ID or new token on receipt
cannot distinguish results. A generic acknowledgement cannot mint a result.

1. Authenticate the live reporting route and narrow to the exact original
   publication evidence under M10. Check the producer key, marker, CO,
   source, payload and file proof. A missing outgoing row is allowed.
2. In one Store transaction lock the scoped operation and existing
   conversation receipt head in consistent order. A known key with equal
   evidence returns its CM. Conflicting owner, operation or evidence fails
   closed. Concurrent unique-key races roll back and compare the winner.
3. For a new key append a USER message from verified content, record the
   mapping and bind its file references. Advance receipt order once. Delete
   only the outgoing row for this exact CO if present, including a failed
   row. Preserve any newer retry. Apply request-level work settlement only
   once. A repeated ACK changes no order, work, read position or notification.
4. Commit before acknowledging, notifying readers or releasing publication
   dependencies. On rollback keep both previous request and receipt head.
   On lost ACK retry evidence publication with the same key.

Use the existing shared CM order for both roles and existing read cursors.
Replace single-row source-input lookups in receipt recovery, status, file
lookup and retry validation with an admission lookup or a bounded ordered
set of CMs, according to the question. A single result is sufficient to
close a request. It never exhausts its set of results.

### M3 · Payload and file lifetime

Detach publication evidence from the cascade on `conversation_inputs`.
Before any physical send can be granted, persist the exact accepted UTF-8
bytes and ordered file manifest by immutable reference in the owning store.
Keep uploader scope, object identity, stage and pickup proof, preview and
original identity distinct. A late reporter supplies evidence, never a
replacement body or arbitrary filesystem path.

Replace the single input-or-message parent for user uploads with immutable
file objects and scoped association rows for outgoing attempts, grants and
result messages. Check composite keys for conversation, owner, file and
ordinal. Each result carries its own authorized original binding. Preserve
Mac token and workspace checks, hosted volume identity and independent
preview availability. Preserve existing Agent-originated file publication.
A retry can share verified bytes but gets a fresh stage and pickup grant.
A partial, changed or missing set fails that action with no text-only send.

Remove immediately withdraws request visibility and retry authority.
Keep bytes for existing results and for an unresolved authorized publication
that can still produce a result. After first success use its immutable
content for further results. Retire an orphan only after definitive
non-publication, or final retirement with producer evidence drained. Drop
only the last reference through existing retirement workers. Never use
elapsed time as proof of non-delivery. If the evidence drain cannot be
verified, isolate the retained objects, report the backlog and grant no
replay. Deleting the owning scope revokes ingestion and follows existing
scope cleanup. Payloads cannot be retrieved through removed request IDs.

## Execution and recovery

### M4 · Deadlines and scheduling

| Boundary | Action | What can happen later |
| --- | --- | --- |
| Before admission | Limit upload and acknowledgement observation to a fixed 30-second client budget from Send, with the existing piece limits | Query by the same identity. A late authenticated admission supplies its original server deadline |
| Accepted | Preserve the existing five minutes from first server acceptance, using database time after lock waits | Recovery never renews the budget. Retry is a new attempt |
| Preparation or transport failure | Record the affected cause and preserve the payload. A definite rejection may end early | A subsequent verified insertion still commits under M2 |
| Native call | Bound the existing ten-second SDK wait by the remaining delivery budget | A lost waiter releases active resources after durable handoff. No new dispatch follows |
| Deadline | The independent database sweep fails overdue claimed and unclaimed requests even without a client or another send | A failed request has no dispatch or readiness lease |

One request can be sending or failed. A missing confirmation is a typed
failure cause. Keep authorization loss, missing files, preparation failure,
unavailable transport and missing delivery evidence distinct. Record the
first applicable terminal cause with the original deadline. A late failure
cannot restore a request consumed by success. Expiry and success lock the
same operation. Sweep in bounded pages with a fair cursor and independent
deadline checks at every effect boundary. Retain existing body and concurrent
work limits. Backpressure before acceptance affects only that submission.

Replace the all-earlier-PENDING predicate with ordering at the short
publication boundary. Scan eligible work fairly, preserving admission order
among ready peers. Skip a request waiting for files, a route, a report or a
setup outcome. Never hold a database transaction during staging or network
I/O. Use the current per-operation claim, recheck actual readiness and target
at handoff and release the publisher once enqueue or refusal is known.
Shared prerequisites can be unavailable for several attempts at once.
Each still has an independent deadline and recovery action.

At native start reservation, snapshot the authorized model, tuning, permission
mode and exact launch for this CO under the model-save lock. Make the unique
reservation operation-scoped. Replace `conversation_model_one_pending_start`
and the global pending-start read for new sends. Serialize saves against
snapshot creation. Retain the existing safety guard on changes that could
alter a live effect. A later choice cannot modify an earlier reservation.
Steering stays on the verified current turn. A busy or changed turn does
not confer authority to start a fallback turn after a possible insertion.

### M5 · From dispatch to a durable result

```mermaid
sequenceDiagram
    participant U as Client
    participant S as Conversation store
    participant C as Connector
    participant N as Codex
    U->>S: Submit request A
    S-->>U: Accepted CO and deadline
    S->>C: Exact grant for CO
    C->>C: Persist marker and spend publication once
    C->>N: Start or steer with marker
    Note over U,S: Expiry can fail A or the owner may later remove it
    N-->>C: Verified item with marker and native ID
    C->>C: Journal event before reporting
    C->>S: Report original grant and stable event
    S->>S: Append CM and remove only A atomically
    S-->>C: Acknowledge event and CM
    S-->>U: Ordered receipt through normal Chat reads
```

Use a durable claim-to-grant transition in the Store. Bind the grant to one
execution and one marker before the Connector can issue a start or steer.
Only the transaction winner receives launch authority. Before external I/O
the physical owner conditionally consumes that authority and durably records
the bound marker in private native storage. One writer per execution and a
unique CO constrain duplicate commands. An ambiguous crash after the grant
never creates a second permission. If the local journal is missing, use
the server's spent record and fail safely. Only a pre-grant lease with
positive evidence of no effect may be reclaimed.

Replace the single slot in [Insertions](../../../rust/crates/harness/src/runtime/app_server/events.rs)
with exact marker correlation across start and steer. Persist binding before
enqueue. Keep a bounded map for live waiters and a durable index for late
events. Remove only the waiter on timeout. Capture the typed native user
item at ingress, including the marker normally omitted for ordinary starts.
Preserve validated thread, actual turn, expected turn for steering and
item identity. Record each distinct insertion even after the first waiter
has completed. Repeated started/completed frames for one item yield one
event. A missing RPC response alone proves nothing. Use exact matching
native insertion evidence independently of the waiting future, including
a verifiable captured item recovered after a crash. Without such evidence
fail the request. Never infer success from equal text, idle or a reply.

Journal the observation before advancing its recoverable capture cursor.
On restart reconcile the journal and the retained source by marker, with
idempotent writes across either crash boundary. The current authenticated
producer drains unacknowledged events in bounded pages with backoff.
A durable ACK releases that event's report slot. Later distinct items can
still resolve the retained binding. Use the same path for text and
[attachment pickup](../../../rust/apps/chapchoo/src/connector/operations/attachments.rs).
Retain each verified original proof before publication. Give each ID-less
producer occurrence a stable journal key before report. If an adapter
cannot establish a stable occurrence, refuse that capability at admission.

Separate active ownership in `InputRegistry` from durable spent evidence.
On attempt failure, including Connector `AttemptError`, transfer possible
effects to the journal, release live capacity and settle linked waiters.
Apply the same rule to failed reports and cancelled observers. Maintain
[publication ordering](../../../rust/apps/chapchoo/src/connector/server_tools/ordering.rs)
for dependent tool calls. Existing tickets resolve recorded or failed.
Release them once. New unrelated calls cannot inherit failed tickets.
Retain actual running child, tool, stop, approval and task ownership.

### M6 · Reconnection and finite setup

Separate proving that a live owner still matches from permission to
replace it. For a replacement connection require the exact Agent,
conversation, execution, snapshot, session, applied instructions, tool
catalogue, GitHub profile, harness supply and verified live channel.
An idle thread can reconnect just as an active one can. Historical
publication evidence has no veto. Keep the old optional tool relay bound
to its own route. Same-connection optional changes and physical changes
still require their actual safety checks. An optional tool outage limits
that capability. Missing required authority fails the affected operation.

Persist setup generation, admission time and absolute expiry on the
startup operation. Use a five-minute maximum from its first admission
and respect shorter existing native timeouts. Each input stops waiting
at its own deadline even when observing another startup. A retry tick
recovers the same generation without extending it. At expiry atomically
fail that generation, release its observers and remove it from the active
deferred queue. Preserve actual outstanding effects separately. A late
report may settle old evidence but cannot activate a newer generation.
Revalidate the live owner afresh. If replacement is unsafe, retain the
physical owner and fail dependent attempts within budget. Never reclaim
a possibly running native process on elapsed time alone.

Keep [Mac interrupted Work recovery](../../../rust/crates/persistence/src/conversations/restart.rs),
scheduled tasks, continuations and answer publication separate from user
requests. A restart may inspect their own evidence. It cannot turn a
failed send into a new prompt.

## Clients and recovery

### M7 · Independent submission

The authenticated owner service is canonical for accepted attempts and
history. Each client keeps a protected recovery entry per submitted draft
until ownership passes to the service. Scope it to installation or server,
account, workspace, Agent and conversation selection. Bind a first send to
the returned conversation exactly once.

- On Send, validate current access, verified connection, valid text and
  the submitted draft's complete upload set. Preserve the existing eligible
  Cloud wake path and restrictions on retired workspaces. Agent activity,
  another upload, another mutation or an earlier failure cannot disable a
  valid send. Status read failure alone cannot invalidate a verified route.
- Freeze the draft generation, attachment references, new ID and local
  deadline. Detach the editor synchronously. Persist before network I/O.
  On storage failure preserve the draft as an actionable local failure.
  A callback may update only its captured entry and cannot clear later edits.
  The existing voice handoff runs for that attempt without owning the editor.
- Protect local recovery using application-private storage with platform
  data protection on native clients. On web use origin-private IndexedDB
  scoped to the authenticated user for pending recovery only. Never store
  session credentials or original access tokens in it. Before submission
  pin immutable app-owned files or retain protected recoverable bytes
  within existing upload limits. Expiring stages alone are insufficient.
  Enforce local quotas and fail only the affected draft on exhaustion.
  Release local data on verified handoff or removal. Purge on logout or access withdrawal,
  isolate account switches and discard stale callbacks. Apply existing
  server-rendered initial reads before merging client recovery.
- On lost response, query the original scoped identity automatically within
  the fixed pre-admission budget. If disconnected, stop network attempts
  and let the deadline elapse. On reopen compare persisted expiry, then
  reconcile by reads alone. Preserve an unaccepted failure locally until
  retry or removal. Exact evidence of acceptance transfers recovery to
  the server's original schedule. A missing page, closed ID, lost socket
  or absent request alone is never delivery proof.
- For an unconfirmed local failure use the original scoped key as a
  conditional parent. Serialize Retry or Remove against M1, including
  first-send lookup. If absent, commit a spent reservation for the old
  key atomically with the fresh admission or removal. Reject delayed
  submissions using that key. If admitted and failed use M8. If still
  sending, delivered or closed, reconcile the actual disposition without
  dispatching a replacement. Retain a scoped removal intent while offline,
  reconcile on return and never queue an offline send.
- Refresh expired stages only on explicit retry. Validate the complete
  frozen selection and require verified re-selection for a changed
  external file. Never silently reuse consumed or withdrawn uploads.
  Failed validation preserves recovery and commits no replacement.

Web replaces the shared pending flags in
[useChatContainer](../../../typescript/apps/web/src/features/computers/chat/containers/useChatContainer.ts).
Desktop replaces one pending send per Agent in
[App](../../../typescript/apps/desktop/src/App.tsx) and
[AgentChat](../../../typescript/apps/desktop/src/AgentChat.tsx).
Use the same keyed reconciliation rules in the shared Chat package.
On iOS replace shared mutation ownership for Send in
[ChatModel](../../../swift/apps/chapchoo-ios/Sources/Features/Chat/ChatModel.swift),
[ChatOutbox](../../../swift/apps/chapchoo-ios/Sources/Features/Chat/ChatOutbox.swift)
and the read store. Retain per-action exclusion for the same button tap or
file change. Decouple the composer from status refresh and other actions.

### M8 · Retry, removal and presentation

[RetryInput](../../../rust/crates/persistence/src/conversations/input_reads.rs)
compares the exact failed CO and request, verifies complete content and
accepts a fresh request in the same transaction that removes its parent.
Maintain a single winning successor per parent. A repeated retry request
recovers the winner even after delivery. A different contender rereads
the winner. Rejection leaves the failed bubble intact. Preserve the
attachment authorization and rebind checks in
[attachment retry](../../../rust/crates/persistence/src/conversations/attachment_retry.rs).
A new draft never inherits retry lineage.

| First transaction to commit | Second transaction's effect |
| --- | --- |
| Success for A | Retry of A finds no failure. Reconcile the existing CM |
| Retry A to C | Late success for A appends A's CM. C continues |
| Remove A | Late success for A appends its CM using the retained grant |
| Remove A or retry A | A competing removal or retry cannot target C |
| Expiry for A | Late success clears only A if still present |

Key a pending bubble by its original attempt lineage and track its current
CO separately. Preserve this key through retry and page refresh. Render
every committed result by CM ID and receipt order. Replace the pending
bubble only on exact current-attempt success. Deduplicate repeated pages
by CM, never CO or text. A previous-attempt result and a sending retry
can coexist. On restart rebuild live bubbles from authenticated retained
requests plus protected local entries. Reconcile result pages, exact
closure hints and per-attempt revisions even when reads complete out of
order. On a stale page, use committed revision or fresh scoped status to
prevent resurrection. A result outside the current viewport follows the
existing history and unread rules.

## M9 · Interfaces and compatibility

Extend [conversations.proto](../../../proto/chapchoo/conversations.proto)
and the matching Control, Peer, Standalone command and paired remote
adapters. Add new fields and methods with fresh numbers. Preserve reserved
fields and existing CM metadata and order. Proposed wire responsibilities:

| Surface | Contract |
| --- | --- |
| SubmitInput, SubmitAttachedInput, RetryInput | Require negotiated request namespace for writes. Return original CO, request ID, accepted time, absolute expiry, target and retry lineage on recovery. Compare all pieces and the final identity under admission lock. Retry and Delete also accept an unresolved original key for conditional closure under M7 |
| InputResult, Inputs, ReadInput, DeleteInput | Expose sending or failed with typed cause and deadline while present. Represent absence separately. Return scoped spent-admission information and paged result CM references independent of the outgoing row. Keep body reads restricted to live ownership. Close only the exact failed CO |
| Messages | Preserve CM ID, receipt cursor and original CO/request provenance. Return all results, including multiple CMs for a CO. Keep page bounds and chunked UTF-8 reads |
| InputCommand and native model reservation | Bind publication generation, exact CO, source, launch, marker and remaining budget. The consumer must hold the one-use authorization at the effect boundary |
| ReportInput and ReportAttachmentPickup | Use a distinct verified insertion event carrying the stable producer key, CO, marker and scoped proof. Return event-specific CM acknowledgement. Keep non-success reports typed. A closure flag alone cannot acknowledge publication |
| Startup observation | Carry generation, absolute expiry, terminal failure reason and target. A new generation cannot inherit old readiness |

Keep existing byte and paging limits. Use bounded continuations for result
references. Regenerate Rust at build, committed Node clients and generated
Swift bindings using [RPC tooling](../../development/rpc.md) and
[iOS tooling](../../development/ios.md). Update DTOs for web server calls,
Tauri commands, remote forwarding, simulator fixtures and protocol fakes.
Keep browser credentials behind [web session admission](../spec/domain/web-session.md).

### Data migration and operational sequence

1. Require a compatible reader/writer set, including paired clients and
   producers. Stop new admissions and quiesce old writers. Settle active
   effects or inventory their exact grants. Drain recoverable journals.
   Capture a consistent operator-controlled restore point. Block cutover
   on any unaccounted live effect. Preserve pairing and application data.
2. Migrate PostgreSQL and SQLite in the repository's normal preparation
   path. Add admission, binding, event and file association records. Replace
   unique `source_input_id` with a nonunique scoped index. Replace the
   single pending model-start index with per-operation enforcement. Keep
   CM and receipt-head uniqueness. Rebuild SQLite tables and dependent
   objects as a verified graph to avoid cascading deletions. Include
   original-scope triggers, upload objects, voice history view, task
   references, notifications, indexes, read positions and immutable guards.
3. Preserve CO, CM, receipt order, original times, targets, payloads,
   failures, file bindings and grants. Backfill read-only mappings by CO
   for historical CMs. Use native keys only when evidenced. Reserve
   historical nonces including ambiguous groups. A legacy nonce alone
   cannot choose a result. Retain known retry links. Use the current CO
   as lineage root where history is missing. Never infer identity by text.
   Pre-cutover removals without durable evidence cannot be reconstructed.
4. Use a distinct protocol epoch for new admissions. A legacy request
   cannot be reinterpreted as a new send. Preserve old authorized reads
   where representable. Require compatible clients for sends and retries
   on both sides of a paired connection. Reject old mutation and report
   formats before dispatch. Allow drained legacy evidence only through
   verified exact migration mappings. Keep original acceptance deadlines.
   Fail overdue or uncertain old transmissions without automatic replay.
   For legacy startup derive expiry from original admission.
5. Verify counts, IDs, body and file integrity, receipt heads, scoped
   uniqueness and referential checks including SQLite `foreign_key_check`.
   Exercise upgraded readers and producers before opening writes. Restore
   the whole pre-write checkpoint on preflight failure. Once new events
   exist, stop affected writes and repair forward. A downgrade to one
   receipt per input cannot preserve multiple results.

Deployment, release and installation are outside this design change.

## M10 · Security and operational evidence

Owner reads and writes recheck authenticated scope, current membership,
Agent ownership, target and installation. Maintain the current User,
session, Team, Computer and conversation lock order and revalidate after
waiting. For publication require the current authorized reporting route
and the exact immutable original execution, source and grant. A successor
connection may carry evidence for the same authorized execution. A new
execution cannot borrow another execution's grant. Drain verified producer
evidence before retirement or source replacement. Once authority has been
withdrawn, reject stale writers. Never let an absent pending row, native
text, a guessed ID or a captured assistant reply authorize an insertion.
Preserve recorded history through source changes.

Monitor admission conflicts, overdue requests by phase, oldest eligible
wait, failed setup generations, late events, duplicate acknowledgements,
unmatched proofs, outstanding journal bytes and cleanup lag. Alert on
overdue work that survives a sweep, sustained growth or a stuck generation.
Expose bounded cause codes and counts. Keep bodies, tokens, original
paths, account identifiers and unbounded event labels out of telemetry.
Diagnose by comparing operation and receipt counts in authorized tooling.
Never repair a missing receipt by issuing another prompt.

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| Reusable consumed nonce, unique source input, first receipt standing for every event | REQ-1, REQ-6, ADR-D1 | M1, M2 | Both schemas, Store reads, migrations and recovery | Replay after deletion, two results per CO, conflict races |
| Input-owned proof cascades, single file parent and closure-only success | REQ-1, REQ-5, ADR-D2 | M2, M3 | Grant, removal, retry, pickup, originals, retirement | Late files after removal and simultaneous new retry |
| Global FIFO claim barrier, model start exclusion and lingering native input slots | REQ-2, REQ-3, REQ-7, ADR-D3 | M4, M5 | Scheduler, reservations, native ingress, report queues and tool tickets | Pause A, prove B delivers, lose A's ACK, verify independent model choices |
| Idle reuse blocked by old evidence and indefinite deferred setup | REQ-7, ADR-D3 | M6 | Both runtime compositions and setup observers | Expire waiter, rotate route and reconnect without duplicate launch |
| Single pending send, content matching, manual confirmation and Set Aside | REQ-4, REQ-5, ADR-D4 | M7, M8 | All client actions, localized copy, accessibility and recovery state | No shared submission guard, identical sends, in-place retry |
| Legacy mutation and acknowledgement contracts | REQ-6, REQ-8, ADR-D5 | M9, compatible reads under M10 | Protocol, generated consumers, Tauri, relay adapters and wire fixtures | Cross-version negative tests and reproducible generation |
| Tests assuming manual release, nonce reuse or suppressed late delivery | REQ-1 through REQ-8, ADR-D1 through ADR-D5 | Behavior matrix below | Replace affected assertions and fixtures in the implementation phase | Verify positive replacements and retained isolation checks |
| Superseded Spec descriptions | REQ-1 through REQ-8 | Verified implementation | Update owning pages with each implemented slice | Review linked pages and contract references together |

No new operator switch, alternate execution mode or user configuration.
Keep physical cleanup, access and actual resource limits. Existing test
coverage for duplicate effects must survive changes to the expected outcome.

## Test Strategy

### E2E first

Start with deterministic user journeys. Instrument the existing fixture
producer to delay acknowledgement, pause before publication, deliver a
named insertion, repeat a report, release events out of order, rotate a
connection and stop at an explicit crash boundary. Test through normal
client actions and authorized reads. Synchronize on recorded facts and
advance controlled clocks. Never send test content to a user's conversation.

| Journey | Primary surface and fixture | Required observations |
| --- | --- | --- |
| A lacks confirmation, B has identical text, C arrives while the Agent works | General browser, Desktop WebView and iOS connected Chat | Three IDs, editable composer, B and C delivered while A waits, A fails without another send |
| Failure, retry and late delivery in the opening example | All three clients, also iOS paired with Mac | Same retry bubble, all and only distinct CMs, consistent order after reload and pagination |
| Removal, original files, retry race from two devices | Browser and paired Mac/iOS with staged original and preview | One winning retry, no text fallback, late result references the correct original, unrelated removal cannot revoke it |
| Local failure before acceptance, expired stages and delayed original | All clients with forced interruption and controlled admission lock | Complete original selection restored on explicit retry, old key fenced atomically if absent, offline removal never schedules a send |
| Lost admission and lost result ACK, killed owner at every handoff | Real server and Standalone fixture with durable storage | Same admission, no automatic execution, restart restores original deadlines and result journal |
| Idle reconnect and active-turn follow-up | Desktop with pinned protocol fixture, hosted Connector | Old timed-out marker, replacement connection, matching session, new input succeeds. Unsafe replacement and stale generation fail safely |
| Scope change and version skew | Two owners, two conversations and migrated stores | No disclosure or replay after logout, account switch, revoked route, expired grant or incompatible writer |

Extend [browser acceptance](../../../typescript/apps/e2e/src/conversation.docker.ts),
[Desktop journeys](../../../typescript/apps/desktop/src/App.spec.ts) and
[connected Chat](../../../swift/apps/chapchoo-ios/UITests/ConnectedChatTests.swift).
Use isolated testenv processes as fixture and clock support. Use targeted
Store and actor tests for transactional and process boundaries that live UI
cannot deterministically place.

- Run [queue](../../../rust/crates/persistence/tests/conversations/outgoing_queue.rs)
  and migration suites on disposable PostgreSQL and SQLite. Seed legacy
  duplicate nonces, prior removals, unstarted targets, failed file sets,
  receipt heads, interrupted Work, notifications and voice history. Verify
  preserved references, atomic rollback, duplicate races and cleanup.
- Extend [wire tests](../../../rust/crates/rpc/tests/component_auth/input_wire.rs),
  [file pickup](../../../rust/crates/rpc/tests/component_auth/attachment_pickup_wire.rs)
  and [session tests](../../../rust/crates/harness/src/runtime/protocol/refresh_tests.rs).
  Exercise stalled waiter, wrong source or marker, repeated starts and
  completions, ID-less producer restart, queue saturation, expired claims,
  changed supply, model saves, tool receipt ordering and cancellation.
- Extend [iOS read tests](../../../swift/apps/chapchoo-ios/Tests/ChatReadTests.swift)
  and client component suites for stale callbacks, independent upload
  failure, crash before acceptance, cursor gaps and previous-attempt results.

Use synthetic users, paired installations and native fixtures. Record fixture
revision, protocol and database versions, selected surface, prerequisite
availability, ordered request and result aliases, deadlines and effect
counts. Capture only redacted assertion evidence. Required deterministic
suites fail on missing prerequisites. Run portable checks and RPC compatibility
in Linux CI. Use the repository Apple gates and one simulator worker for
native journeys. Real-provider and hosted volume checks need explicitly
provisioned isolated credentials and mounts. Record absent optional
prerequisites as skipped. A configured failure fails the run. Do not
substitute fixture success for live evidence.

## Authority and feasibility audit

| Requirement | Mechanisms | Repository evidence and implementation obligation | Assessment |
| --- | --- | --- | --- |
| REQ-1 | M1–M3, M8 | CM ordering already exists. Replace operation uniqueness and separate cascade ownership | Feasible |
| REQ-2 | M3, M4, M7 | Database expiry sweep exists. Persist failure causes, prevent waiter loss from extending work | Feasible |
| REQ-3 | M1, M4–M6 | Claims and markers exist. Split active ownership from stored evidence and remove global start exclusion | Feasible |
| REQ-4 | M4, M7 | Client owners and upload checks are identifiable. Replace shared mutation locks | Feasible |
| REQ-5 | M3, M7, M8 | Existing atomic replacement and original verification support conditional retry and stable presentation | Feasible |
| REQ-6 | M1, M2, M5, M9 | Request and native identifiers exist. Add persistent reservations and journal ID-less observations before ACK | Feasible |
| REQ-7 | M4–M6, M9 | Active-thread reattachment provides a working precedent. Add idle path, finite generation and crash recovery | Feasible |
| REQ-8 | M7–M10 | Shared RPC and remote adapters, dual migration trees and platform fixtures exist. Gate incompatible writers | Feasible |

Every mechanism maps to the cited decisions or preserved Spec authority.
The [alternatives](../adr/delivery-261231-independent-chat-messages.md)
cover separate feeds, self-contained reports, actor recreation, synchronous
submission and mixed writers. The assessment is design-time feasibility.
Storage growth, long-lived unacknowledged file evidence, private browser
storage availability and native crash windows require the tests and
operational checks above. A lost effect with no verifiable producer event
remains a failure. The design promises at-most-once dispatch and faithful
handling of verifiable results, not proof of every external effect.

## Implementation sequence and documentation

1. Establish identity, storage, migration fixtures and versioned protocol.
2. Implement durable producer capture, scheduling, result commit, file
   lifetime and session recovery in both runtime compositions.
3. Switch all clients, complete cross-surface journeys and perform the
   coordinated compatibility checks before enabling new writers.

Keep intermediate changes isolated from live incompatible writers. Update
[conversation storage](../spec/domain/conversation-storage.md),
[Chat](../spec/domain/conversation-web.md),
[native harness](../spec/domain/native-harness.md),
[server tools](../spec/domain/server-tools.md),
[Peer delivery](../spec/domain/peer-delivery.md) and
[iOS](../spec/domain/ios-delivery.md) only with verified behavior.
Local helper boundaries, file names and deterministic fixture layout remain
implementation details.

## Design Approval

- Mode: `Autonomous`
- Decision owner: Dedicated technical interviewee
- Approved on: `2026-12-31`
- Approved Design revision: `1`
- Approved authority IDs: `M1, M2, M3, M4, M5, M6, M7, M8, M9, M10`
- Approved scope: Independent admission and receipt identities, publication
  evidence and file retention, bounded execution and session recovery,
  protected client recovery, conditional retry and removal, coordinated
  protocol migration and existing security controls. Technical approval
  covers the design only.
