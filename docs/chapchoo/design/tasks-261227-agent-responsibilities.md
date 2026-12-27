---
title: "Ongoing Agent Responsibilities Design"
created: 2026-12-27
updated: 2026-12-27
document_role: primary
document_type: design
snapshot_id: tasks-261227
tags: [agents, tasks, conversation, scheduling, architecture]
---

# Ongoing Agent Responsibilities Design

- Reference: `tasks-261227/DESIGN`
- Baseline: `b13f39b0`
- Authority: [tasks-261227/REQ](../requirements/tasks-261227-agent-responsibilities.md) and
  [tasks-261227/ADR-D1](../adr/tasks-261227-agent-responsibilities.md#d1-limit-judge-context-to-task-specific-summaries)
- Evidence: [native probes, implementation gaps and acceptance cases](../notes/tasks-261227-feasibility.md)

## Boundaries and current gaps

[Conversation Work](../spec/domain/conversation-storage.md#conversation-work)
tracks a reply with an optional plan. Its finish and ignore operations close
that reply. The conversation-wide continuation budget resets on inputs and
plan edits. Neither the plan nor its budget can represent obligations that
survive a reply. Keep both for their current callers.

The existing backend owns private Agent identity, database admission,
conversation receipts and component authentication. Extend those owners.
The server remains responsible for time, durable commitments, results and
reports even with no clients connected. The Connector runs review and native
execution. A device reads the same facts and sends user commands. No device
timer, optional Redis instance or skill file owns a scheduled occurrence.

```mermaid
flowchart TD
  Owner[Owner in chat or Agent details] --> Store[Private Agent task operations]
  Store --> Due[Server due work]
  Due -->|fixed reminder| Chat[Chat receipts]
  Due -->|review opportunity| Judge[Connector Judge]
  Judge -->|validated selections| Admit[Execution admission]
  Due -->|eligible occurrence| Admit
  Store -->|run once| Admit
  Admit -->|current route| Turn[Agent session]
  Turn -->|per-ID results| Store
  Turn -->|qualified ending| Check[Reconcile assigned IDs]
  Check -->|remaining work| Turn
  Store -->|required reports| Chat
```

## Records and consistency

Add typed operations in domain, persistence, service, RPC and protocol. Use
the existing Store and [transaction rules](../spec/domain/account-transactions.md).
SQLite immediate writes and PostgreSQL row locks must enforce identical
decisions. Scope every operation by installation, current private Agent and
Team authority. Lock in existing authority order before the affected task,
schedule and execution records. Order multi-record mutations by stable ID.
Recheck database time and validity under lock. Keep provider calls, file work,
model calls and stream delivery outside transactions.

| Logical record | Identity and invariant |
| --- | --- |
| Task | Private Agent and immutable task ID. Instruction, scope, completion condition, optional deadline or observation boundary, lifecycle and optional resume instant. Revision checks protect owner corrections. |
| Working document and handover | Optional Markdown and one current handover per task. Use expected versions for independent edits. Handover contains facts, unresolved work and next considerations. A stale result may retain evidence but cannot restore removed content. |
| Schedule | Task and immutable schedule ID. Local recurrence or one-off, zone, end and report conditions, next occurrence, current accepted run and at most one latest pending instant. Preserve intent across zone changes on devices. |
| Review | Agent and opportunity identity. Preserve regular anchor independently of early checks, eligible input revisions, decision or failure, selected IDs and actual check evidence. A review can select nothing. |
| Execution | Task and unique cause. Capture scheduled and actual times, purpose, report promise, current assignment, accumulated connection wait, follow-up count, terminal outcome and evidence. A later edit cannot rewrite earlier results. |
| Assignment | Accepted execution ID and native launch, source and turn. Many IDs can share one turn. Correlate admission and delivery receipts. Retain charge and ending decisions across reconnects. |
| Report | Requirement to post, covered executions and actual conversation receipt. Many obligations can refer to the same message. Preserve reasons for permitted silence. |

Keep reference-only work quiet. Classify what is entrusted through the
instruction, schedule and context. Active, paused and completed are lifecycle
values. Connection, due time, live activity and actual approvals are observations.
An ordinary unanswered question has no transition.

Use the same protected storage, body limits, owner checks and redaction rules
as the corresponding conversation content. Preserve opaque IDs and original
timestamps. Reject out-of-bound writes explicitly. Never truncate instructions,
silently replace a newer document or concatenate an unbounded handover.
A conflicted writer rereads current facts and applies only still-valid changes.
A conflict involving the requested effect requires reconciliation before any
further execution. Never repeat an effect to repair a document conflict.

## Interfaces

- Extend the Client group with typed Agent-scoped list, detail, paged activity,
  handover and control operations. Return stable IDs, revisions, relevant
  timing, action availability and links to authorized receipts. Control inputs
  carry an operation identity, explicit target and expected version. Replaying
  an identical command returns its original outcome. Conflicting reuse fails.
- Extend the current [server tools](../spec/domain/server-tools.md) for scoped
  task lookup, save, schedule changes, lifecycle actions and result submission.
  Seal recipient and source using the current native capability. Do not accept
  owner, Team, route or approval grants from model arguments. Only the owner
  confirmation flow can authorize deletion. Allow submission of owned results
  without a new approval. Keep external operations under their existing policy.
- Extend Control's authenticated Connector path with current review input,
  decision submission, outstanding assignments, start/steer evidence and
  managed-skill material. Reuse bounded, source-consistent transfers and
  current route checks. A partial transfer cannot commit a change. Return
  typed stale authority, changed version and retryable delivery outcomes.
- Define wire contracts under proto/chapchoo. Keep generated Node, desktop
  bridge and Swift consumers aligned with the supported paths. Preserve
  existing message tags, reply-plan methods and approval reply shapes.
  Reject unsupported execution capabilities before dispatch.
- Handle spoken delegations through accepted working-Agent input. A caller
  asking about a prior promise reads current saved facts. A caption, review
  selection or internal steer creates no user receipt. Confirm only committed
  changes, and describe partial success precisely.

## Time, admission and recovery after gaps

Use the existing [Control process lifecycle](../spec/domain/runtime-process.md)
to own bounded due-work processing. Re-read due records on start and after
wake. A timer only schedules the next database check. Multiple Control owners
may compete. Revalidate a due predicate, persist the resulting occurrence or
pending instant and advance the cursor in one transaction. Repeated observations
of the same cause recover the same outcome. Resume outstanding admitted rows
after process loss. Withdraw new admission and drain owned operations on shutdown.

1. Resolve the agreed calendar against its named time zone. Keep the intended
   local rule separate from resolved UTC instants. A changed relative deadline
   moves linked checks. Clarify ambiguous absolute commitments and exceptional
   calendar intent before promising a time. Preserve other recurrences when
   moving one occurrence. Never assign the current device zone on replay.
2. On overlap, retain only the latest pending instant for that schedule. No
   execution exists for a replaceable pending instant. When the active run
   closes, recheck current schedule, pause, end and supersession before
   promoting it. Other schedules proceed independently. During downtime collapse
   missed repeats per schedule and keep a missed one-off once. Re-evaluate
   delayed work for relevance with the user's actual constraints.
3. Key accepted causes by schedule and intended instant, direct event and task,
   or review and selected task. A manual run uses its command identity as the
   direct event. Wake-only signals have no separate execution. Store all valid
   review selections with the decision atomically. A repeated decision never
   creates additional runs.
4. Where both timing and message are fixed, publish through a private server
   operation using existing Chat receipt storage. In the publication transaction
   recheck cancellation and deduplicate the occurrence. The receipt establishes
   delivery to Chat and settles the reminder. If the server itself was absent,
   reconcile missed work before posting. Dynamic content, conditions and
   ambiguous late actions require evaluation.
5. For fresh work recheck the actual Computer and route. Use existing
   [Cloud Start admission](../spec/domain/computer-lifecycle.md) only with
   trusted, still-current evidence of automatic sleep and a matching lifecycle
   predecessor. A later explicit stop wins. There is no positive automatic
   sleep producer in the baseline. Existing stopped Computers therefore wait
   for their normal return. Do not introduce an automatic shutdown policy,
   infer sleep from disconnection or wake personal Macs.

## Selection and managed guidance

At each six-hour Agent boundary include every active responsibility eligible
for proactive work, including those reviewed early. Evaluate a relevant early
opportunity independently. Leave the regular anchor unchanged. Avoid replaying
a backlog of obsolete review prompts on recovery. References alone or fixed
reminders without any additional obligation require no model review.

Under ADR-D1, project only current instruction, current handover and a summary
of recent relevant changes as task content. Generate that summary from scoped
updates during normal management. Include only necessary correlation and timing
metadata for selection. An absent summary stays absent. Keep working documents,
raw messages, transcripts, forms and external outputs out of both Judge paths.

Use the existing [applied authentication boundary](../spec/domain/backend-authentication.md#component-credential-delivery)
on the Connector. Use a supported SDK with an eligible direct API credential.
A ChatGPT sign-in alone supplies no evidence of separate API eligibility.
When direct access is absent, invoke configured Codex for review with fresh,
isolated context. Reuse no working thread, workspace instructions, memory,
external tools or ambient accounts. Require isolation in the actual model
request. Ephemeral history alone cannot prove this. If isolation or authority
fails, retain a failed review and retry only under eligible conditions. Do
not expand input or infer that nothing needs doing.

Both paths use the same review guidance and return selected scoped IDs, concise
reasons and any earlier review suggestions. Validate response completeness,
membership, uniqueness, input freshness and current lifecycle. Discard stale
selections and reconsider changed work. A review cannot approve an effect,
create a Chat receipt or advance last checked time. A completed external
inspection can advance that time even without findings.

The server supplies versioned task guidance. Resolve Connector-managed roots
outside the workspace using current runtime evidence. Verify content and
ownership before use, stage repairs in the managed area and activate only a
complete version. Preserve active versions until their last use ends. Recheck
the same version for tampering. Never overwrite a user or system skill.
Register the managed root on the dedicated Codex owner, preserve other
registrations and verify the exact enabled path via forced skill discovery.
Use typed skill inputs at supported start and steer boundaries. Defer a root
switch that would disturb a live turn. Revalidate on resume. If managed guidance
cannot be repaired, fail the affected operation explicitly, leaving ordinary
Chat and direct reminders available.

## Native execution and approval

Dispatch only under current owner, Team, Agent, execution and Connector
authority. Recheck account identity, permission mode, target, planned effect
and cancellation at action time. Existing GitHub checks and ordinary native
permissions apply. Do not act under a different account on replacement.

Use the working session. When the current launch has an active turn, steer
against its expected turn ID. Otherwise start through existing admission.
Supply the assigned obligations, current scope, documents and evidence as
internal input. Instruct the Agent to finish the user's current step first,
retain the new work and proceed at the first natural opportunity. An ordinary
question, idle window or unrelated conversation does not settle the work.
A steer racing an ending requires checking its actual insertion receipt.
Only established non-admission permits dispatch elsewhere. Reconcile an
ambiguous handoff before starting another turn.

### Common approval clock

Keep the native [live responder](../spec/domain/conversation-storage.md#live-requests-and-original-answers)
as the approval authority. Persist one original issue time and deadline per
action request using authoritative server time at issuance. Expose that same
deadline to every client. Preserve it across presentation, reconnection and
restart. Distinguish actual permission requests from forms and ordinary
questions. Preserve native cancellation and responder invalidation.

- At final answer admission lock the same request used by expiry. Check fresh
  database time against issue plus 180 seconds. A prior accepted answer wins.
  At or beyond the deadline an unanswered live request expires even if expiry
  processing is delayed. The late answer grants nothing. Expiry is distinct
  from a user refusal. Expired history cannot issue a new responder.
- On expiry close the actual native request without authorization through its
  supported response path. Preserve the expiry reason. Deliver one internal
  instruction to seek fresh approval if still necessary or use an allowed
  alternative. If the live turn can continue, supply guidance there. If it
  ends first, use the existing continuation boundary once. Reconcile delivery
  and deduplicate by the expired request. Never auto-request approval again.
  A stopped, cancelled or already settled operation cannot be restarted.
- Reuse the same turn for all admitted causes of continuation when compatible.
  An expiry alone does not spend a missing-result retry. An actual additional
  turn addressing a proven missing result charges that execution once.
  Maintain approval wait and connection wait separately. Exclude the time a
  turn remains blocked on a valid approval from its connection-wait interval.

### The ending is the reconciliation boundary

The [native probe](../notes/tasks-261227-feasibility.md#permission-ownership-constraint)
found the thread active with waitingOnApproval and the turn inProgress.
An approval request, an answer, a delay and a disconnect supply no normal
ending evidence. There is no approval-to-execution association, per-task
approval queue or new serialization rule. No call to the missing-result
reconciler is due while the shared turn is still in progress. This does not
assume that every parallel tool call is suspended.

At a [qualified normal ending](../spec/domain/conversation-storage.md#conversation-goals-and-continuation-decisions),
accept the exact launch, source position and turn only once. Reconcile
accepted assignments against stored terminal results, effective stops and
current authority. A stale captured permission cannot keep an ended turn
alive. A result is independent of whether permission was granted or refused.
For example, A has reported, B is requesting approval and C has yet to report.
While the turn waits, no follow-up starts. If B submits its result and the
turn then ends, only C needs follow-up. If B also omitted its result, both
B and C remain accountable. A separate live turn is outside this ending.

Persist the ending decision with its affected IDs. Include outstanding
evidence and only eligible missing IDs in the next internal delivery. Preserve
user-input priority and the current conversation continuation slot. Charge
each included ID exactly once per admitted follow-up and preserve that
admission across transport retries. A fresh user input or changed plan never
resets these counts. After the third additional turn ends without a result,
record failure for that ID with known progress and remaining work. Abnormal
termination, Stop and loss of a waiter require their own existing evidence.
They cannot masquerade as successful completion or a normal ending.

### Reconnection, results and reporting

- On confirmed connection loss keep assignments and a durable start to the
  current wait. Use elapsed connection waiting across episodes, excluding
  running time and approval waits. A heartbeat without usable recovery cannot
  renew the 72-hour budget. On return reconcile retained live turn, pending
  ending, stored results and effect evidence before dispatching. Resume only
  useful work. At the bound fail the affected execution with specific evidence,
  preserving the task and later occurrences. Reject late conflicting results.
- An authenticated result batch contains distinct execution IDs, outcome,
  evidence or concrete failure, any applicable document or handover updates,
  and report content or permitted silence. Check current assignment per ID.
  Preserve a reason for skipped stale work. Return per-ID receipts. Identical
  replay returns the prior receipt. Conflicting outcomes cannot overwrite it.
  Omitted IDs stay open. A native finish or a message alone cannot complete
  an execution. A shared lookup can support multiple separate results.
- In the same Store operation persist each valid result, applicable edits
  and outstanding report duties. Reconcile a possible external write against
  the real target, using existing evidence. If success cannot be established,
  report the specific failure and inspection path. Never automatically resend
  a potentially applied write. No generic uncertain terminal state is needed.
- Preserve the existing user's reply Work. Publish reports through the same
  authorized Chat receipt mechanism without applying ordinary send actions
  that finish, ignore or replace its plan. Bind the receipt atomically to
  covered duties. A lost acknowledgment reuses the receipt. A publication
  failure retries publication only. Send fixed promises and urgent findings
  promptly, combine routine news at a natural boundary and suppress repeated
  notices of unchanged facts. Explicit every-occurrence promises remain due.
  Neither a receipt nor a notification proves reading.

## Owner controls and clients

Use individual Agent details on web, macOS and iOS. Follow [web rendering](../spec/domain/web-rendering.md)
for authenticated initial HTML and hydration. Push a URL selection for a
different primary detail and support Back. Preserve native sheet navigation,
current selection and drafts. Refresh scoped data on relevant changes and
resume. Invalidate access on owner or Team changes. Device count does not
affect execution.

Present concise current state and real timing. Keep live permissions and
connection recovery in their existing surfaces. Offer a link only when its
destination is established. Show activity and report references separately
from the read-only Markdown document and on-demand handover. Return to the
existing conversation with the selected task as context and no automatic
send. Keep ordinary questions entirely conversational.

| Owner intent | Durable consequence |
| --- | --- |
| Run once | Deduplicate by request. Preserve original repeat and pause. Hide when there is no action. |
| Stop an execution | Fence future dispatch, submissions that would revive the run and further task effects. Notify the active Agent of the stop. Preserve performed effects. Never send a whole-turn Stop for one obligation in a shared turn or guess which pending permit belongs to it. |
| Pause or resume | Suppress future admissions, retain running work, resume at the agreed instant or on request and advance beyond paused occurrences. |
| Complete or reopen | Verify the whole completion criterion including outstanding reporting. Preserve history. Re-evaluate current intent before scheduling reopened work. |
| Confirm deletion | Disclose active work. Remove task-owned records and revoke their authority. Preserve existing Chat and full records. Reject late attempts to recreate the task. |

On Agent removal or Team access loss use the existing private cleanup and
authority checks at admission, handoff and publication. Preserve isolation
across identically named Agents and different accounts on a shared Mac.
The owner must see the effect of Agent deletion on outstanding commitments.

## Migration, operation and rollback

Add paired preserving SQLite and PostgreSQL migrations after the current
schema head, with unique cause and receipt constraints, owner references and
indexes for due work, unresolved results, deadlines and pending publication.
Existing plans and chat history produce zero tasks. Apply approval expiry to
live requests using their original authoritative issue evidence. Do not give
old requests a fresh grace period. Drain incompatible live responders before
cutover if original evidence cannot be established.

Deliver generated contracts and Store support before activating the Control
owner and compatible Connectors. Verify each supported runtime, including
Standalone, before exposing the new actions. Keep fixed time bounds in product
behavior. Do not add user settings, new mandatory infrastructure or a separate
scheduler service. On shutdown stop new claims and drain owners. On rollback
quiesce dispatch and reconcile admissions, pending approvals, deliveries and
publications before changing binaries. Refuse a downgrade that loses data,
bypasses live expiry or silently abandons future commitments. Restore a
consistent supported deployment or roll forward and reconcile actual effects.

Observe lag from intended instant, pending report age, review outcomes,
credential-path availability, managed skill repair, expired requests,
follow-up counts and connection-wait exhaustion. Use bounded reason codes.
Exclude credentials, tool arguments, raw conversation, task text and handovers.
Risks include loss of nuance in D1 summaries, lack of positive sleep evidence
and external changes already in flight at cancellation. Recheck current intent,
defer wake without evidence and disclose known effects.

## Design Authority

- Design revision: `1`
- Requirement references below use the linked tasks-261227 snapshot.
  [Store transaction constraints](../../../.claude/conventions/rust/completed-persistence-operations.md),
  [schema evolution](../../../.claude/conventions/rust/durable-evolution.md)
  and [effect ownership](../../../.claude/conventions/rust/async-effect-ownership.md)
  apply throughout.

| ID | Material mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Private task lifecycle, Markdown, current handover and independent schedule state | tasks-261227/REQ-1, tasks-261227/REQ-2, tasks-261227/REQ-6, [Agent ownership](../spec/domain/agent-ownership.md) | required |
| M2 | Server due-work admission, overlap and recovery on both databases under Control | tasks-261227/REQ-3, tasks-261227/REQ-5, tasks-261227/REQ-9, [runtime owners](../spec/domain/runtime-process.md), Store constraints | derived |
| M3 | Regular and early review with restricted content on direct and Codex paths | tasks-261227/REQ-4, tasks-261227/ADR-D1, [applied authentication](../spec/domain/backend-authentication.md) | decided |
| M4 | Managed skill verification, repair and execution pinning | tasks-261227/REQ-8, [fixed boundaries](../adr/tasks-261227-agent-responsibilities.md#fixed-boundaries) | required |
| M5 | Trigger identities, scoped assignments, independent outcomes and bounded recovery | tasks-261227/REQ-9, tasks-261227/REQ-10, [continuation admission](../spec/domain/conversation-storage.md#conversation-goals-and-continuation-decisions) | derived |
| M6 | Existing native permission responder and live ending evidence | [live requests](../spec/domain/conversation-storage.md#live-requests-and-original-answers), [native harness](../spec/domain/native-harness.md) | existing |
| M7 | Common action expiry and once-only recovery guidance | tasks-261227/REQ-11, M6 live responder contract | required |
| M8 | Same-session steering, user priority and reply isolation | tasks-261227/REQ-12, [Conversation Work](../spec/domain/conversation-storage.md#conversation-work) | required |
| M9 | Direct reminders, durable reporting and Chat receipt correlation | tasks-261227/REQ-5, tasks-261227/REQ-7, tasks-261227/REQ-9, [Chat receipt authority](../spec/domain/conversation-storage.md) | derived |
| M10 | Scoped reads, controls, task tools and cross-device projections | tasks-261227/REQ-1, tasks-261227/REQ-6, tasks-261227/REQ-13, [server tools](../spec/domain/server-tools.md), [web rendering](../spec/domain/web-rendering.md) | derived |

Local names, helper layout, equivalent query construction, fixture organization
and component factoring are implementation details. Preserve the original
conversation plan and continuation counter for their existing use. The
withdrawn approval-mapping proposal provides no authority.

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| Live permission acceptance based solely on a current open responder | tasks-261227/REQ-11 | Current responder plus atomic deadline gate | Store, answer service, clients and retained response delivery | Race late answers and replay across devices. Forms retain existing behavior. |
| Text-only encoding for managed Codex task starts and steers | tasks-261227/REQ-8 | Explicit typed skill plus internal instruction. Preserve ordinary text input | Harness and native fixtures | Inspect actual start and steer frames and require the verified path. |
| Existing built-in catalogue restricted to current operations | tasks-261227/REQ-1, tasks-261227/REQ-9 | Extend only scoped product tools. Preserve existing send, call controls and external approvals | Tool declarations, discovery, dispatch, generated surfaces, fixture expectations and Spec | Compare exact catalogues and verify cross-owner rejection. |

No existing persistent task store, per-task permission mapping or task runner
was found to remove. Do not backfill from plans or drop user skills.

## Test Strategy

Use the [46-case matrix](../notes/tasks-261227-feasibility.md#acceptance-coverage).
Begin with browser E2E for the complete trip journey, then the same owner
across web, desktop and iOS. Include signed-out and other-owner sessions,
voice acceptance, one-time and recurring schedules, duplicate requests,
checklist updates, reporting, reconnect, control and deletion. Exercise
Standalone and distributed paths. Use the isolated test environment for
seeded identity, controlled time, independent servers, fault injection,
native protocol and synthetic GitHub evidence.

| Requirements | Feasibility at design review | Required evidence before shipping |
| --- | --- | --- |
| 1, 2, 6, 13 | Feasible with existing private Agent and detail surfaces | Cross-device trip flow, concurrent handover changes, active stop, draft preservation and ownership revocation |
| 3, 5, 7 | Conditional on trusted sleep evidence for positive wake. Existing stopped Computers stay stopped | Two-owner overlap, time-zone and pause clocks, delivery during unrelated Work, restart and receipt replay, manual stop and actual supported wake proof |
| 4, 8 | Conditional on isolation and verified skill activation in each supported runtime | Compare direct and fallback request content, no-tools review, changed skill repair, active pinning and no ambient identity |
| 9, 10, 12 | Feasible with new per-ID records and existing insertion and ending evidence | Partial batches, duplicate endings, three additional turns, 72 hours excluding approval, interrupted native work and lost external response |
| 11 | Feasible with existing typed responder and new common clock | Race 179 and 180 seconds, ordinary request, form exclusion, native closure, same-turn recovery and no double admission |

Require deterministic tests in affected CI for both databases and eligible
clients. Use synthetic identities and controlled time. Record redacted event
order, correlation IDs, clock values, outcome counts, fixture versions and
screenshots. Capture credential kind and prerequisite availability only.
Run optional live GitHub and native checks with explicitly eligible test
accounts and isolated targets. Missing optional prerequisites are recorded
as skips. A failed enabled check fails its lane. Synthetic results cannot
substitute for claimed live support. Add implementation-time Living Spec
coverage for storage, Control, Connector, approvals, server tools and clients.

## Design Approval

- Mode: Collaborative
- Decision owner: Requester
- Approved on: 2026-12-27 (KST)
- Approved Design revision: 1
- Approved authority IDs: M1, M2, M3, M4, M5, M6, M7, M8, M9, M10
- Approved scope: Ongoing Agent responsibilities as described in revision 1.
