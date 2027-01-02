---
title: "Delegated Work Sessions Decisions"
created: 2027-01-02
updated: 2027-01-02
document_role: primary
document_type: adr
snapshot_id: sessions-270101
tags: [sessions, agents, tasks, architecture]
---

# Delegated Work Sessions Decisions

[Confirmed requirements](../requirements/sessions-270101-delegated-work-sessions.md)
govern `sessions-270101/REQ`. The requester owns material decisions in
collaborative mode. The [current-system review](../notes/sessions-270101-current-system.md)
records evidence at `8252c7c8`. An open candidate has no implementation authority.

**Current status, 2027-01-02.** D1 through D7 are accepted. The
[D1 amendment](#d1-amendment-dedicated-work-session-schema) supersedes the
original selection. D2 adopts shared worker processes. The six initial areas
yield seven decisions because process lifetime and Claude integration have
different consequences.

## Fixed boundaries

- **REQ-1, REQ-2.** The main Agent owns Task completion, schedules and routines.
  Work sessions belong in Task detail. The current main Chat and Conversation
  Work remain independent of navigation and worker completion.
- **REQ-3, REQ-4, REQ-5.** Preserve the origin of owner input and Agent
  instructions. Internal reports reach the main Agent even while idle.
  Only their summaries enter activity history. Owner approval and notification
  boundaries still apply.
- **REQ-6.** The first implementation supports Codex only. Additional
  harnesses and external desktop participation are outside this snapshot.
- **REQ-7, REQ-8.** Preserve three stop scopes, bounded execution and recovery,
  explicit owner resend after uncertain delivery, and normal routine cadence.
  Recovery cannot restart stopped work.

## Material decision map

| State | Area | Decisions to resolve |
| --- | --- | --- |
| Accepted D1 as amended | Identity and history | Dedicated work-session identities and transcripts linked to Tasks. Keep main Chat storage unchanged. |
| Accepted D2 | Runtime ownership | Share compatible worker sessions of the same harness in one process. Keep the main runtime separate. |
| Accepted D3 | Harness scope | Ship Codex App Server only. Use the direct Claude Agent SDK when Claude Code support is separately scoped. |
| Accepted D4 | Workspace | Main Agent coordinates directories, overlapping edits and integration. No automatic merge or deletion. |
| Accepted D5 | Internal delivery | Dedicated durable inbox for worker reports and direct owner instructions. Prioritize owner Chat and recover pending reports independently. |
| Accepted D6 | Capacity and recovery | Five concurrent workers per Agent by default, configurable. At most one safe automatic recovery per assignment without verified progress. |
| Accepted D7 | Compatibility | Enable on capable routes without an activation switch. Older clients retain main Chat. |

Local names, file layout, equivalent helper structures and fixture organization
remain implementation details. No material decisions have been delegated.

## D1. Reuse conversation storage with a distinct identity per work session (superseded)

**Accepted by the requester on 2027-01-02.** `sessions-270101/ADR-D1` adopts
option A. Allocate a separate Chapchoo conversation ID for each work session,
including siblings running the same harness. Retain that identity on resume.
Bind each to its owning Agent and Task without changing the Agent's main
conversation selection. Reuse record ordering and recovery within each
conversation. Check worker scope for both selected and exact-ID operations.
Keep worker output out of main Chat, unread counts and notification delivery.
Route approvals through the existing owner experience.

Applies to `sessions-270101/REQ-1` through `REQ-6`. The choice concerns the
source of transcript history. It does not settle process placement, private
report storage or workspace isolation.

**A. Reuse conversation records.** Give each worker its own conversation
identity, associate it with the owning Agent and Task, and keep the main
selection unchanged. Reuse ordered capture, record storage and reconciliation.
Keep worker state and attribution separate from main reply state. Scope
session reads and input explicitly. Audit all record readers and publication
paths for accidental visibility, including Full History and tool output.

**B. Use a separate work-session history.** Own the session identity and
ordered transcript in a separate store within the product. This provides
a structural boundary from Chat readers. It also requires a separate contract
for ordered ingestion, missing events, replay, history pagination and
reconciliation with the original native session.

**Evidence.** The [existing association](../spec/domain/conversation-storage.md#conversation-identity-and-product-input)
selects one main conversation per Agent. Both database backends key captured
events by conversation and occurrence, with ordinal uniqueness per conversation.
[Connector discovery](../../../rust/crates/persistence/src/conversations/records.rs),
[main message lookup](../../../rust/crates/persistence/src/conversations/messages.rs)
and [notification handoff](../../../rust/crates/persistence/src/conversations/notification_delivery.rs)
consult the selected association. Repointing that association on entry to a
worker could change unrelated main behavior. Worker approvals must remain
actionable through main Chat even when worker output is excluded.

**Rationale.** A preserves the current main selection and reuses an
existing ordered record boundary. It requires explicit separation of worker
access from owner Chat publication. A separate UI alone cannot enforce it.

**Discriminating check.** Open two workers under one Task, give both the
same first event ordinal and distinct owner inputs, reopen in reverse order,
and verify their individual histories. Main selection, draft and unread count
must remain unchanged. A worker approval must still reach the owner once.
A private report must produce no transcript entry on either side.

## D1 reconsideration

On 2027-01-02 the requester reconsidered the initial selection. Suspend
`sessions-270101/ADR-D1` pending clarification. Neither option is selected.
The confirmed requirements remain in effect. Runtime ownership and all
subsequent decisions remain pending.

## D1 amendment. Dedicated work-session schema

**Accepted by the requester on 2027-01-02.** Option B replaces option A
in `sessions-270101/ADR-D1` for `sessions-270101/REQ-1` through `REQ-6`.
This amendment is the controlling decision for identity and history.

- A Task can own several work sessions. Each has its own stable work-session
  identity, Agent and Task scope, and independent ordered transcript. Retain
  that identity across resumption. Distinguish it from the harness session ID
  and from any particular live execution.
- Keep work-session state and history in a dedicated schema. Do not create
  a Chat conversation, switch the selected conversation, or mirror work events
  into Chat receipts, Conversation Work, notification or unread state.
- Preserve the origin of owner input and main Agent instructions. Ordinary
  harness output, plans, command results and file changes can appear directly
  in the worker transcript. They do not require the main Chat `send` tool.
  Internal reports and private tool traffic remain outside user transcripts.
  Only coordination summaries enter activity history. Main Chat retains its
  existing owner-facing messages and approval experience.
- Reuse capture, ordering and recovery primitives where they can operate on
  a work-session scope without depending on main Chat semantics. This decision
  does not require a separate database service or choose a process topology.

**Rationale.** Main Chat publishes explicit user-facing receipts. A work
session presents a harness event stream with multiple input origins. Sharing
the Chat model would couple their visibility, lifecycle and access rules.
Separate storage requires dedicated history reads, ordering and recovery tests.
The earlier SQLite probe established key uniqueness only.

**Verification target.** Resume two siblings with overlapping native event
numbers and verify their separate histories, author labels and output order.
Opening a worker must leave main Chat selection, receipts and read position
unchanged. Main Chat lookups by explicit ID must not expose worker records.
Replaying a report must not surface its body or duplicate an approval.

## D2. Share compatible work sessions in a harness process

**Accepted by the requester on 2027-01-02.** `sessions-270101/ADR-D2` adopts
option B. Keep the main runtime independent. Share a process across active
work sessions of the same Agent and harness when their execution scopes are
compatible. Session history, input origins, tool authority, approvals and
stop targets remain distinct. Releasing one session must preserve its peers.
Process reuse must not grant access to another session's tools or credentials.

Target a single stop at the intended live session and turn. A timeout does
not authorize killing a shared process for a single stop or declaring that
stop successful. On shared process loss, reconcile each affected session
independently, preserving uncertain effects and intentional stops. A worker
failure does not authorize restarting main Chat.

Applies to `sessions-270101/REQ-1`, `REQ-5`, `REQ-6`, `REQ-7` and `REQ-8`.
Both candidates keep main Chat in its own runtime. The difference is which
workers share a failure boundary. Neither option requires a new Computer or
Connector per worker. Stored histories consume no running process by themselves.

**A. One harness process per active work session.** Give each executing
session an independent process lifetime, tool scope, approval requests and
capture. Terminating an unresponsive harness can target that worker alone.
Release its resources on completion and resume the retained session when
needed. Concurrent sessions incur additional launch and memory costs. A
shared Connector or host failure can still interrupt multiple workers.

**B. Share a worker process across compatible sessions.** Multiplex active
sessions of the same harness where the adapter can distinguish all events,
requests, permissions and cancellation targets. Use separate processes for
incompatible sessions. Sharing can reduce startup and memory overhead, but
a process failure affects every session in it. A single stalled session cannot
be forcibly terminated by killing the shared process without affecting peers.

**Evidence.** [Harness state](../../../rust/crates/harness/src/runtime.rs)
retains one live child and session. [App Server ingress](../../../rust/crates/harness/src/runtime/app_server/live.rs)
tracks one root per connection. The [Mac runtime tracker](../../../rust/apps/desktop/src/workspaces/mod.rs)
requires its recorded child to exit before recording another under the same
binding. [Capture storage](../../../rust/crates/harness/src/capture.rs) locks a
single current source per storage root. Spawning more owners against the
same unchanged storage would fail. Both options need distinct session capture
and accurate tracking of every live process, including after a desktop crash.

**Rationale.** B avoids launching a full process for each compatible session.
The requester accepts the shared failure boundary in exchange for potential
startup and memory savings. Those savings require measurement. Process sharing
does not settle workspace policy or concurrency budgets.

**Discriminating check.** With main Chat and two same-harness workers active,
simulate one nonresponsive worker and a pending approval in its sibling.
Verify the affected workload, the sibling's approval identity, main Chat
responsiveness and the absence of orphan processes after restart.

## D3. Ship Codex first and reserve direct SDK integration for Claude Code

**Accepted by the requester on 2027-01-02.** `sessions-270101/ADR-D3`
implements the scope clarification in `sessions-270101/REQ-6` and preserves
the process boundary in D2. All first-release workers run on Codex App
Server. Validate delegation, review, participation, cancellation and
recovery with distinct Codex sessions. Do not add a Claude runtime,
adapter, dependency, credentials, provider picker or Claude release gate.
This decision leaves existing ACP code unrelated to this feature untouched.

**Future direction.** The requester chose B for a later Claude Code feature.
This is not authority to implement Claude support in this snapshot.
The [adapter source review](../notes/sessions-270101-current-system.md#claude-process-boundary)
found that both Claude options use one local Claude CLI subprocess per
concurrently running query. D2 permits sharing the compatible host layer.
Neither option provides a single shared Claude CLI for two concurrent queries.

**A. Claude ACP adapter over ACP v2.** Share an adapter across compatible
work sessions. Reuse the existing Rust ACP client where supported. This
keeps the integration close to the existing protocol path and leaves the
translation of Claude events to the adapter. Its preview protocol and
adapter versions must be tested together. The current Chapchoo steering
extension is not a prerequisite for user participation. For inputs held
until the next turn, show the pending state until insertion is confirmed.

**B. Direct Claude Agent SDK integration.** Own the bridge between Rust
and the supported SDK runtime. This provides direct access to SDK events
and lifecycle controls while moving event normalization, permission exchanges,
session restoration and interruption handling into Chapchoo's integration.
It does not remove the per-session CLI cost.

**Trade-off.** A could reuse more Rust protocol code. B gives the future
integration direct control of Claude events and approval handling at the
cost of maintaining the bridge. Neither option has been tested live with
Claude. Recheck process sharing and permissions when that work is scoped.

## D4. Let the main Agent coordinate work folders and concurrent edits

**Accepted by the requester on 2027-01-02.** `sessions-270101/ADR-D4`
adopts option A. Start in the authorized default workspace unless the main
Agent specifies another permitted folder. The main Agent coordinates which
sessions may edit together. Where edits may conflict, it prepares separate
folders or Git worktrees as needed, or schedules the edits sequentially.
It also coordinates review and integration. Chapchoo does not automatically
create worktrees, merge changes or delete a folder at session end.

Applies to `sessions-270101/REQ-1`, `REQ-5`, `REQ-6` and `REQ-8`.
The [Codex directory probe](../notes/sessions-270101-current-system.md#working-directories-in-a-shared-codex-process)
supports using distinct working directories under D2. A directory choice
alone gives no additional permissions and provides no security boundary.
In both approaches, keep the assigned location with the session, check it
on resume and surface an unavailable location. Preserve uncommitted work.
Do not silently redirect a session or merge changes on completion.

**A. Main Agent coordinates folders.** Default to the authorized workspace.
The main Agent may specify an existing authorized directory per assignment.
For parallel edits it can prepare separate folders or Git worktrees with
ordinary permitted tools and coordinate integration. When isolation is
unavailable, it sequences overlapping edits. Reviewers can inspect the
actual working tree, including uncommitted changes. This keeps Git policy
outside the product but relies on the Agent to coordinate writers.

**B. Chapchoo manages isolation.** Have the product provision a separate
Git worktree for concurrent writers and serialize edits when it cannot do
so, including outside Git. This makes writer separation more predictable
but requires lifecycle management for base revisions, uncommitted inputs,
disk usage, conflicts, retained changes and cleanup.

**Rationale.** A fits coding and non-coding work with fewer repository
assumptions. It does not guarantee collision prevention. Neither option
grants the main Agent new permission to publish or discard edits.

## D5. Deliver private messages through a dedicated durable inbox

**Accepted by the requester on 2027-01-02.** `sessions-270101/ADR-D5`
adopts option A. The inbox is internal to the main Agent. It carries worker
reports and informs the main Agent of instructions the owner issued directly
in a work session. That notification must not submit the instruction to the
worker a second time. Recover pending delivery independently from owner Chat
after a restart. Give owner input priority when both are waiting. A blocked
report must not hold up the owner's input.

Applies to `sessions-270101/REQ-3` through `REQ-5`, `REQ-7` and `REQ-8`.
The [current delivery constraints](../notes/sessions-270101-current-system.md#private-delivery-to-an-idle-main-agent)
rule out using a worker report as an ordinary owner message or waiting for
a new main turn to end. D1 still governs work-session history in both options.

**Shared outcomes.** The main Agent receives the message body and verified
origin for a worker report or a direct owner instruction in a worker. Wake
an eligible idle Agent promptly. A busy Agent can receive it at a safe input
boundary. Do not wait for a routine or interrupt an owner interaction. Keep
an accepted report recoverable across restart. Respect stop scope and recheck
authority before delivery. Keep coordination out of owner transcripts, reply
Work, notifications and unread counts. Show only a summary in activity.

**A. Dedicated private inbox.** Store pending private messages separately
from Chat inputs. Reuse execution scheduling and native submission where
safe. The inbox owns rediscovery and delivery status. This isolates failures
from owner input and reduces the risk of exposing private reports. It needs
explicit arbitration with owner input and a separate recovery path.

**B. Extend the existing durable input dispatcher.** Support a distinct
internal input type in the same queue as owner input. Reuse its scheduling,
claim and recovery logic. Separate origin and visibility at every stage,
including pickup, errors, history and retry. Avoid delaying an owner message
behind a blocked internal report. This changes the current Chat delivery path.

**Rationale.** A keeps private traffic independent of owner Chat.
Inbox storage alone cannot guarantee that downstream work runs once. Distinguish
report acceptance, confirmed native insertion and any resulting delegation.
Recover the original outcome for repeated delivery of the same report. Do
not resend an instruction with an uncertain effect solely because a reply
was lost. Preserve distinct events with identical text.

## D6. Configurable execution capacity and separate recovery policy

**Capacity accepted by the requester on 2027-01-02.** `sessions-270101/ADR-D6`
sets the default to **five concurrent Codex work sessions per Agent**.
Use one owner-configurable limit across that Agent's Tasks and devices.
The main conversation and idle history do not consume capacity. Count
sessions independently even when they share a Codex process. The sixth
eligible session at the default waits visibly. The setting is independent
of Codex's own subagent configuration. It grants no additional permissions.

**Proposed settings behavior.** Present the limit in Agent details across
Web, macOS and iOS. Use the saved positive integer or the default of five
when unset. Reject invalid values without changing the previous limit.
Offer reset to default. Recheck admission when the value changes. Lowering
the limit lets current work finish and holds new starts until occupancy drops
below the new value. Raising it admits eligible waiting work up to capacity.
Concurrent dispatchers must account for starts already reserved.

Applies to `sessions-270101/REQ-1`, `REQ-3` through `REQ-5`, `REQ-7` and
`REQ-8`. The [existing limits](../notes/sessions-270101-current-system.md#execution-limits-and-cancellation)
measure other kinds of work. The alternatives below were considered and
superseded by the configurable default. None is a measured machine capacity.

**A. Two active workers per Agent.** Run two independent assignments while
keeping main Chat available. A third waits for capacity. This limits how many
workers can load the same Computer or be interrupted by a shared process exit.

**B. Four active workers per Agent.** Allow more independent tasks to run
at once at the cost of additional concurrent model use, local tool activity
and a potentially larger group affected by one worker process failure.

**C. Three active workers per Agent.** The [product comparison](../notes/sessions-270101-current-system.md#concurrent-work-in-other-products)
suggests a third starting point. It accommodates two changes and an independent
investigation. A fourth assignment waits visibly. This is not a measured limit.

**Proposed admission policy**

- Exclude main Chat and retained idle histories. Count starting, running
  and approval-blocked workers. An unresolved stop or connection loss alone
  does not free an occupied slot. Display why work waits. Answering an
  approval or stopping work must never require a new worker slot.
- Admit eligible starts in arrival order. Skip ineligible entries without
  losing their place. Let a direct instruction to a running worker use
  its current slot. Never start a duplicate worker to deliver it.

**Recovery decision, 2027-01-02.** The requester assented to the recommended
single safe recovery. This bounds recovery per assignment without verified
progress. Zero attempts would require owner intervention even after a
confirmed pre-execution failure. Two attempts would allow another repetition
without evidence that the preceding recovery helped.

- If failure is confirmed, notify the main Agent immediately. Permit at
  most one main-Agent-directed automatic recovery per assignment without
  verified progress, after checking whether repeating the step is safe.
  A second failure without progress requires owner attention. A replacement
  session, process restart, repeated report or routine check cannot reset
  the budget. A newly verified completed step can. Track siblings separately.
- Do not automatically repeat uncertain effects. Reconcile first and
  preserve explicit owner resend with a warning. An approval wait does
  not count as a failed attempt.
- Bind stop to the affected work, including queued starts and recovery.
  Preserve that intent across restarts. A stopped main response cannot
  restart because a report arrived. A single worker stop never kills its
  shared process. All-stop covers the Agent's pending and active work, not
  later independent requests. Distinguish requested stop from confirmed exit.

**Verification target.** With five active workers and a sixth waiting, lower
the limit to three. No existing work is cancelled. At three active workers the
sixth still waits. At two it may start. Separately raise a saturated limit
and check waiting work starts without another user message. Reopen through
another client, verify the same value, then reset and verify five. A second
Agent retains its own limit. Exercise slow approvals and simultaneous starts
across Tasks. A per-Agent cap does not bound machine-wide load.

## Open candidate for D7 — mixed versions and rollback

Applies to `sessions-270101/REQ-1` through `REQ-8` and the fixed preservation
constraints. [Current connection checks](../notes/sessions-270101-current-system.md#mixed-versions-and-rollback)
provide a precedent for negotiating individual features. The decision is
when to enable new delegation across the owner's devices.

**A. Enable on compatible execution routes.** A capable host and its current
Connector can execute delegated work. Compatible clients expose the session
UI. An old phone can still use main Chat without blocking a newer Mac from
delegating. It cannot inspect or control workers it does not understand.
The owner may need a newer client to intervene.

**B. Coordinate activation across devices.** Also require the owner to
activate multi-session work after updating the devices they use. Until
activation, keep normal single-session operation on capable hosts. This
lets owners delay delegation during upgrades but adds a setup step and
requires saved activation state. Old devices still need the same safeguards.

**Shared safeguards proposed for either rollout**

- Verify feature support on the authenticated current execution route,
  including after reconnect. A client version or online indicator alone
  cannot authorize execution. Keep main Chat available independently.
- Preserve session histories and drafts. Where the host supports reads,
  allow a capable client to inspect saved sessions even if execution is
  temporarily unavailable. Never reinterpret worker input as a main message.
- Only present a worker approval on a route that can identify the exact
  session and request and return an authorized answer. Otherwise keep it
  pending under its existing rules and direct the owner to a compatible
  client. An old main stop never becomes an all-stop.
- During controlled rollback, stop admitting new workers, reconcile pending
  starts and in-flight operations, and retain private reports, stop intent
  and recovery budgets. If support disappears unexpectedly, do not infer
  completion, replay uncertain input or silently switch sessions. Reject
  any storage downgrade that would discard retained work.

**Recommendation.** A allows independent client upgrades without requiring
owners to manage a rollout switch. Verify both mixed-version directions,
including an older client with an approval pending on a newer host.

## D7. Enable delegation on compatible routes

**Accepted by the requester on 2027-01-02.** `sessions-270101/ADR-D7`
adopts A with the shared safeguards above for `sessions-270101/REQ-1`
through `REQ-8`. A supported standalone Mac or supported server and
execution route can start work immediately. No activation switch or
simultaneous upgrade of the owner's devices is required. An older iPhone
retains main Chat. Only a compatible client can open a session or answer
its scoped approval. Verify support again after reconnect and preserve
pending work across temporary loss of capability.

**Rationale.** Independent upgrades keep delegation available without
allowing an older client's unscoped action to affect a worker.
