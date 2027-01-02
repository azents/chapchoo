---
title: "Delegated Work Sessions Design"
created: 2027-01-02
updated: 2027-01-02
tags: [sessions, agents, tasks, architecture]
document_role: primary
document_type: design
snapshot_id: sessions-270101
---

# Delegated Work Sessions Design

The owner keeps one conversation with the main Agent. The Agent can assign
investigation and repair to two Codex sessions under one Task, take a new
question in Chat, then give the repair handover to a third session for review.
The owner can enter the repair session and add a reproduction case. The
repair worker receives the instruction once and the main Agent learns what
changed. Only the main Agent evaluates the combined result and closes the Task.

This is the proposed implementation of
[sessions-270101/REQ](../requirements/sessions-270101-delegated-work-sessions.md)
and [sessions-270101/ADR](../adr/sessions-270101-delegated-work-sessions.md).
The [D1 amendment](../adr/sessions-270101-delegated-work-sessions.md#d1-amendment-dedicated-work-session-schema)
controls history. The [repository review](../notes/sessions-270101-current-system.md)
describes the baseline at `8252c7c8` and the limits of the probes.

## Design Authority

- Design revision: `1`

| ID | Material design mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Main Agent retains the Task, scheduled occurrences, routine and owner communication across multiple assignments. | sessions-270101/REQ-1, [Task execution](../spec/domain/agent-task-storage.md#execution-reviews-and-recovery) | required |
| M2 | Dedicated session history and attribution with stable product IDs independent of Codex threads and live attempts. | sessions-270101/REQ-2, sessions-270101/REQ-3, sessions-270101/ADR-D1 as amended | decided |
| M3 | Independent main runtime and shared compatible Codex workers with exact routing, capture and retirement. | sessions-270101/REQ-6, sessions-270101/ADR-D2, sessions-270101/ADR-D3 | decided |
| M4 | Main Agent supplies scoped handovers and coordinates authorized working directories and integration. | sessions-270101/REQ-5, sessions-270101/REQ-6, sessions-270101/ADR-D4 | decided |
| M5 | Task-detail entry, common transcript and direct participation with persistent sender identity. | sessions-270101/REQ-2, sessions-270101/REQ-3, sessions-270101/REQ-6 | required |
| M6 | Durable private inbox with independent wake-up, owner priority and distinct report and instruction identities. | sessions-270101/REQ-3, sessions-270101/REQ-4, sessions-270101/ADR-D5 | decided |
| M7 | Retain private ownership, original answer rules and main notification policy. | sessions-270101/REQ-5, [live requests](../spec/domain/conversation-storage.md#live-requests-and-original-answers), [notifications](../spec/domain/conversation-storage.md#read-position-and-notification-preference) | existing |
| M8 | Bind worker approvals and private events to verified sources across execution, storage and projection. | sessions-270101/REQ-4, sessions-270101/REQ-5, sessions-270101/ADR-D1 as amended, sessions-270101/ADR-D2, sessions-270101/ADR-D5, sessions-270101/ADR-D7 | derived |
| M9 | Persist exact stop scope across dispatch, reconnect, late reports and recovery. | sessions-270101/REQ-7, sessions-270101/ADR-D2, sessions-270101/ADR-D6 | derived |
| M10 | Per-Agent capacity, ordered eligible admission and bounded recovery with owner-controlled uncertain resend. | sessions-270101/REQ-8, sessions-270101/ADR-D6 | decided |
| M11 | Callback-led supervision with active Task review at the existing default cadence. | sessions-270101/REQ-8, sessions-270101/ADR-D5, [Task review](../spec/domain/agent-task-storage.md#execution-reviews-and-recovery) | required |
| M12 | Automatic availability by current execution capability, independent client upgrades and preservation on rollback. | sessions-270101/REQ-1, sessions-270101/REQ-5, sessions-270101/REQ-7, sessions-270101/REQ-8, sessions-270101/ADR-D7 | decided |

## Ownership and data

Today the selected [conversation](../spec/domain/conversation-storage.md#conversation-identity-and-product-input)
owns Chat input and receipts. Switching it to inspect a worker would redirect
other devices. A scheduled run can share a native submission with other runs.
Neither a native turn nor a Task run uniquely identifies delegated work.

Use the existing authoritative Store on the hosted server or standalone Mac.
Paired clients use their Mac's authority. Apply equivalent constraints in
PostgreSQL and SQLite. The following are logical records, with physical layout
and helper names left to implementation.

| Record | Invariant and write boundary |
| --- | --- |
| Assignment and session | An assignment identifies one piece of work under an Agent and Task. Each session binds to exactly one such scope, with title, Codex identity, authorized folder and handover. A separate replacement gets a distinct session ID and retains the assignment's recovery history. |
| Execution | Each start or resume has its own generation, current executor binding, native thread reference and turn observations. Only one live reservation per session. A reconnect must prove continuity before taking over outstanding operations. |
| Transcript and instructions | Append with a session-local ordinal and unique source occurrence. Repeated occurrences recover the original result. Reject conflicting reuse. Link each submitted instruction to its authenticated author and native observation so a captured echo cannot add a second message. |
| Coordination and effects | Persist inbox origin, source event ID, body, delivery evidence and associated follow-up operation IDs. Bind approval and stop targets to their original executions. Keep recovery consumption with the assignment across generations. |
| Capacity | Store an optional positive owner setting per Agent. Serialize setting changes, eligible reservations and releases against that Agent. The queue retains original acceptance order after restart. |

A session never creates a Chat conversation or changes its selection. Keep
original native state for resume under the managed Agent identity. An idle
history only needs stored records. Reopening the view reads history without
launching Codex. Resumption verifies the original thread, directory and current
permissions. If continuity fails, retain the history and report the reason.
Separate work requires a distinct, visible start.

## Interfaces and presentation

Extend the [owner API](../../../proto/chapchoo/computers.proto),
[control protocol](../../../proto/chapchoo/control.proto) and
[server tools](../../../proto/chapchoo/server_tools.proto) additively.
Regenerate affected bindings using the [RPC workflow](../../development/rpc.md).
Do not overload a main conversation ID or a legacy Stop with a worker target.

| Caller | Contract |
| --- | --- |
| Owner client | List scoped sessions in Task detail, page events by session and ordinal, observe changes, submit an instruction with a stable operation ID, answer the exact approval, stop a selected scope, and read, change or reset the Agent limit. Resume observation from the last contiguous cursor after a gap. |
| Main Agent | Delegate under an existing Task, inspect status and evidence, instruct or resume a session, review a handover and decide follow-up. A repeated operation returns the original assignment. Task edits and run settlement retain their existing authorization. |
| Worker | Receive scoped instructions and use permitted work tools. Report progress, questions, results or failure to its main Agent. No self-approval, Task settlement, sibling direction or owner publication authority follows from this role. |
| Connector or local host | Advertise capability, claim exact pending work, report native acceptance and ordered events, forward scoped requests and answer or stop outcomes. Reject stale execution authority before a side effect. |

Authorize all reads, subscriptions and mutations against the current private
owner, Agent, Task and session relation, including direct IDs and subsequent
pages. Resolve tool authority from the authenticated execution. A supplied
sender label or a report-shaped string conveys no authority.

Extend the [shared Web and Mac views](../../../typescript/packages/chat/src/AgentTasks.tsx)
and [iOS Task view](../../../swift/apps/chapchoo-ios/Sources/Features/Agents/AgentTasksView.swift).
Activity sheet → Task detail → session opens a common event view. Rows show
assignment, status and a monochrome 20 CSS pixel or 20 point Codex mark with
accessible harness identification. Keep the main draft, read position and
Conversation Work independent. Back returns to the originating Task.

Render ordinary Codex replies, plans, command results and file changes directly.
Distinguish the main Agent's labeled assignment, the owner's own message and
Codex output with text and sender treatment. No control transfer is necessary.
Use the Agent detail setting for concurrent work sessions on all clients.
Reject invalid changes without overwriting the saved value. Reset restores five.

## Codex execution

The [current harness](../../../rust/crates/harness/src/runtime.rs) and
[App Server ingress](../../../rust/crates/harness/src/runtime/app_server/live.rs)
assume a single live root. Keep the main runtime separate. Within one Agent,
share a worker App Server when binding, authentication, effective policies and
tool isolation permit it. Separate incompatible scopes. Register each native
thread before routing its events. Resolve requests by process instance, thread,
turn and request identity as applicable. Hold uncorrelated early events until
resolved and reject ambiguity. Never fall back to the most recent thread.

Maintain independent ordered capture for each session. On a gap, recover the
missing source range before advancing the cursor. Release a finished thread's
live handles after durable capture, keeping sibling responders intact. Retire
an unused worker process. Track every managed child so desktop restart can
identify survivors and verify exit before replacing a live binding.

Use permitted Codex defaults for model and reasoning. Report missing or
disallowed Codex and explicitly unsupported harness requests. No Claude
adapter, selector or external desktop integration ships here. Provide the
goal, constraints, relevant decisions and handover without copying the main
transcript. Start in the Agent workspace unless the main Agent has prepared
another authorized location. Check the resolved directory on each start.
The main Agent sequences overlapping edits or prepares folders or worktrees
with existing permissions. Paths grant no privilege. Preserve edits at exit
without automatic Git creation, integration or deletion.

## Instructions, reports and approvals

1. Persist an authorized instruction before dispatch. For direct owner
   input, atomically record a private notice to the main Agent with the
   instruction ID, origin and content. Include its actual delivery state.
   This notice cannot dispatch the instruction again. Tell the worker to
   prioritize owner instructions over conflicting Agent guidance. A completed
   action cannot be undone by input priority.
2. Use the current turn only when native insertion is supported and the
   target still matches. Otherwise keep the instruction pending for the next
   turn. Only matching native evidence establishes delivery. Distinguish a
   confirmed rejection from an unknown outcome. On lost acknowledgement,
   reconcile by original operation and native evidence. Offer explicit owner
   resend with a duplicate-effect warning and a new linked operation ID.
3. Acknowledge a report after durable inbox acceptance. Deduplicate by
   source and event identity, allowing identical text from separate events.
   Wake an eligible idle main runtime even without an open reply goal.
   Use a private input at a safe boundary when busy. Check pending owner
   input first and release arbitration while a report is blocked. Rediscover
   outstanding notices on reconnect. Never fabricate a main ending, Chat
   receipt, reply Work or scheduled occurrence to obtain a turn.
4. Separate inbox acceptance, native insertion and resulting action. Recheck
   authority and stop state before dispatch. Recover an existing delivery
   or follow-up by its durable ID. An expired claim alone cannot authorize
   repeating a possibly submitted effect. The Agent can answer the worker,
   redirect work, consult the owner or take no action.
5. Keep internal content and related tool arguments and results private
   through ingestion, replay, exact-ID reads, Full History and notification
   projection. Publish only a coordination summary in activity history.
   Project ordinary instructions and worker output solely to their work
   session. Only explicit main publication can produce an owner Chat reply.

For a permission request, bind the original occurrence and responder to the
exact session, execution and native request. Use the existing main approval
experience with assignment context. Preserve the original 180-second action
permission deadline, typed answer checks and single effective answer.
Revalidate at admission and immediately before forwarding. Closed, expired
or replaced responders cannot grant permission. Preserve typed forms' own
rules. Only a compatible client may act. Link the notification to the scoped
request under existing eligibility and expiry rules. Worker output and
private inbox events never create unread counts or push candidates.

## Admission, stop and recovery

| Observation | Required transition |
| --- | --- |
| Eligible start or resume | Reserve under the Agent's current limit before dispatch. Choose the oldest eligible request, preserving skipped entries' order. Show why a queued request waits. |
| Reserved, running or awaiting approval | Count one slot per session across Tasks and devices. Direct input to a running worker, answers and stops need no extra slot. Main Chat and idle histories consume none. |
| Limit changes | Recheck waiting work immediately. Lowering preserves occupants and blocks admission while at or above the limit. Raising admits up to the new limit. |
| Disconnect, unresolved stop or uncertain liveness | Preserve the reservation until reconciliation establishes release. Recheck exact native state and recorded effects before any further dispatch. |
| Confirmed exit | Release once and reconsider admission. Retain transcript and report evidence. An exit alone settles neither Task nor scheduled run. |
| Confirmed abnormal exit | Notify main immediately through the private path. Reconcile each sibling independently after shared process loss. |
| Normal exit without a report | Make the gap discoverable at the next review. Keep approval waits distinct. |

Save stop intent against the affected generations and pending operations
before signalling. Serialize selection against admission. Main stop covers
the current main response and its continuations. Current-session stop covers
only the selected worker and its pending continuations. All-stop covers the
Agent's current main and worker work, including queued starts and recovery.
Later independent requests remain eligible. Recheck the stop boundary on
wake-up, reservation, native submission, routine review and restart. A late
report can be retained without reviving stopped work.

During startup, a rejected interrupt can precede the live turn event. Keep
stop pending and target the exact observed turn as soon as it exists. Show
completion only with terminal evidence. Never kill a shared process to stop
one session. Report an unconfirmed stop truthfully even when a sibling is
still responsive.

The main Agent may authorize one automatic recovery after a confirmed failure
when repeating the failed step is demonstrably safe. Persist consumption with
the assignment before the attempt. Only verified progress such as a newly
completed step reopens that budget. Reconnect, replacement, another callback
or elapsed time cannot reset it. A second failure without progress requires
a main Chat explanation and an actionable next step. Unknown effects stay
ineligible for automatic replay.

Active Tasks enable fallback review through the existing routine clock
(currently six hours). Include relevant session state, missing reports and
handover in the scoped review. The main Agent may request an earlier check.
Keep routine selection, existing run follow-ups and worker recovery budgets
independent. No per-session polling timer is needed.

## Adoption and operations

Add the new records without converting old conversations or runs. Existing
Agents start with no sessions and an unset limit. Verify upgrade on populated
stores, including drafts, read positions, permissions, schedules and native
bindings. Deploy compatible storage and handlers before advertising support.

| Combination | Behavior |
| --- | --- |
| Updated standalone Mac with older iPhone | The Mac can delegate immediately. The phone retains main Chat and legacy main stop. Use an updated client for work history, intervention and scoped approval. |
| Updated client with older host | Keep main Chat. Omit unsupported operations. Never submit a session action to a legacy Chat endpoint. |
| Supported hosted server with unavailable or older Connector | Preserve authorized history reads and drafts. Hold execution until the authenticated live route advertises support again. |
| Compatible host and executor | Enable automatically without an owner activation switch. Recheck the live connection generation after every reconnect. |

An incompatible approval surface cannot publish an actionable legacy prompt.
Keep the request pending under its original rules and direct the owner to a
capable client. For controlled rollback, suspend new admissions, reconcile
reserved work and in-flight effects, and retain transcripts, inbox, answer
evidence, stops and budgets. Refuse destructive schema downgrade with retained
data. Unexpected capability loss follows the disconnect path.

Use existing diagnostics to distinguish queue wait, reservation count, main
input latency, report age, unknown insertion, approval expiry, missing reports,
stop confirmation and shared process exits. Correlate opaque operation and
execution IDs without logging bodies, tool payloads, secrets or workspace
contents. Check memory and tool load with multiple Agents. An Agent limit
does not constrain aggregate machine load.

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| [One root per App Server connection](../../../rust/crates/harness/src/runtime/app_server/live.rs) assumed for worker events | sessions-270101/ADR-D2 | M3 and M8 route by actual thread and responder. Main retains its independent root. | Worker ingress, pending requests, stop, cleanup and fixtures | Interleave identical request numbers on siblings. No default-root delivery or sibling cancellation. |
| [Single current capture](../../../rust/crates/harness/src/capture.rs) used as the only source for a binding | sessions-270101/ADR-D1 as amended, sessions-270101/ADR-D2 | M2 and M3 maintain independent worker capture. Retain main capture. | Worker source, cursor and restart paths | Reverse resume with overlapping ordinals. No shared cursor, overwritten file or worker record in Chat. |
| [Single tracked child per Mac binding](../../../rust/apps/desktop/src/workspaces/mod.rs) | sessions-270101/ADR-D2 | M3 accounts for main and compatible worker processes separately. | Registration, exit, crash recovery and corresponding tests | Restart with both roles live. Verify exact cleanup, no overwritten registration or orphan. |

Preserve existing RPCs, data, configuration, main-only tests and unrelated ACP
paths. Regenerate affected clients and check the diff for lost legacy fields.
Update stale single-runtime descriptions in the Living Spec as each change
ships. No previous worker schema, rollout switch or worker UI needs deletion.

## Test Strategy

Start with an owner-visible flow on Web, macOS and iOS. Seed two owners,
two Agents, a populated main conversation with a draft and unread message,
an active Task and a future occurrence. Delegate investigation and repair,
intervene in repair, approve exactly one worker, commission independent
review and return to main Chat. Assert sender attribution after reopening,
a usable main reply during work and independent Task completion. Repeat on
hosted and paired routes, including standalone Mac operation.

| Requirement | Decisions and mechanisms | Feasibility evidence and discriminating check |
| --- | --- | --- |
| sessions-270101/REQ-1 | D1, D2, D5 → M1, M2, M3, M6 | Feasible. Task and reply lifetimes already differ. Check a short reply with zero sessions and a long Task with three. Verify the next occurrence survives worker exits. |
| sessions-270101/REQ-2 | D1, D3, D7 → M2, M5, M12 | Feasible. Extend existing Task views. Verify accessible marks, ordinary event kinds, reverse navigation and independent paging across two siblings. |
| sessions-270101/REQ-3 | D1, D2, D5 → M2, M5, M6 | Feasible with pending delivery. Inject during startup, live turn and idle resume. Confirm one input, one private notice, preserved origin and no premature delivery claim. |
| sessions-270101/REQ-4 | D1, D5 → M6, M8, M11 | Feasible via dedicated wake-up. Existing ending-bound continuations cannot wake an idle main with no goal. Crash before and after insertion, repeat a report and assert no duplicate assignment or private payload in history. |
| sessions-270101/REQ-5 | D2, D4, D5, D7 → M4, M7, M8, M12 | Conditional on exact native correlation. With main and two sibling prompts open, answer one after reconnect. Reject another owner, stale answers and forged origins. Inspect notification candidates and unread positions. |
| sessions-270101/REQ-6 | D1–D4, D7 → M2, M3, M4, M5, M12 | Conditional on supported Codex builds. Verify reverse resume in distinct folders, missing state, revoked folder access, default settings and unsupported harness requests. |
| sessions-270101/REQ-7 | D2, D5–D7 → M3, M6, M9, M12 | Conditional on native stop evidence. Race all three stops with startup, callbacks, pending admissions and newer turns. Leave one sibling awaiting approval. |
| sessions-270101/REQ-8 | D5–D7 → M6, M9, M10, M11, M12 | Feasible. Race six admissions across devices, lower to three, raise and reset. Force process loss, missed reports, a second failure after restart and explicit resend after ambiguous delivery. |

Use deterministic Codex protocol fixtures, controlled clocks and barriers
at claim, insertion, answer and exit. Run Store concurrency, duplicate event,
migration and rollback checks on both engines. Use testenv only for isolated
host prerequisites, seeded services and fault injection beyond the UI.
Exercise old and new client and Connector combinations in both directions.
Use unique synthetic private markers to check transcript, tool fields,
activity, raw history reads, diagnostics and push payloads for leakage.

Run deterministic checks in the repository's normal Rust, browser and native
lanes. Run affected native flows locally before submission and retain the
existing Apple workflow policy. Record fixture revision, OS, Codex version,
route capabilities, database version and credential availability only.
Keep redacted event sequences, store assertions, timing, screenshots and test
results. Use isolated authorized test identities for live checks. Optional
live runs may skip only when prerequisites are absent and the reason is
recorded. A requested live run with missing prerequisites stays unverified.
Fail observed misrouting, leaks, stale authority or duplicate effects.
Preserve intermittent failures for diagnosis.

## Feasibility, alternatives and delivery

The [shared process probe](../notes/sessions-270101-current-system.md#shared-worker-process-probe)
confirmed targeted interruption after observing a live turn. The
[directory probe](../notes/sessions-270101-current-system.md#working-directories-in-a-shared-codex-process)
confirmed reverse restoration with distinct directories. Both used isolated
synthetic inputs and a closed model endpoint. They establish a credible
implementation path. They leave real model behavior, concurrent edits,
approvals, crash recovery and supported-version coverage unverified.

Before enabling a worker route, prove correlated event, tool, permission,
resume and interrupt behavior on its supported Codex versions. Keep the
route unavailable if required correlation cannot be established. Revisit
D2 if compatible sharing proves infeasible. Shared process failure can
interrupt several sessions. Main-coordinated folders still allow conflicting
edits. Measure resource usage and validate handover quality during rollout.

The ADR records the alternatives including Chat-backed history, a process
per worker, managed worktrees, a shared input queue and manual activation.
The design introduces no additional provider or configuration mode.
Helper names, module layout, equivalent transaction implementations and
fixture organization remain implementation choices.

1. Establish scoped persistence, ownership, capability contracts and upgrade fixtures.
2. Implement shared Codex execution, capture, scoped approval and targeted stop.
3. Integrate private delivery, supervision, admission and recovery with main Agent tools.
4. Connect the three clients, validate full flows and mixed versions, and enable proven routes.

Update the connected Task, conversation, server tool, native runtime and
client wiki pages with verified behavior as it lands. Mark the Requirements
and Design implemented together only after complete verification.

## Design Approval

- Mode: Collaborative
- Decision owner: Requester
- Approved on: 2027-01-02
- Approved Design revision: `1`
- Approved authority IDs: M1, M2, M3, M4, M5, M6, M7, M8, M9, M10, M11, M12
- Approved scope: The complete first-release design for delegated Codex work
  sessions under Agent-owned Tasks, including dedicated history, shared
  compatible worker processes, workspace coordination, direct participation
  on Web, macOS and iOS, private supervision, scoped approvals and stops,
  configurable capacity, bounded recovery and mixed-version operation.
