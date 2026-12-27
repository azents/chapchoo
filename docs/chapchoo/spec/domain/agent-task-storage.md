---
title: "Private Agent task storage"
---

# Private Agent Task Storage

The Store can retain a responsibility under a private Agent. Each record
holds an instruction, optional Markdown working document, the current
handover and relevant change summary, and separate due and observation
times. It records active, paused or completed lifecycle state. A paused
record may retain a requested resumption time. The owner RPC exposes
paged task metadata, detail, revision-pinned document chunks and explicit
lifecycle actions.

## Access and state

Read and mutation authority uses the existing private Agent gate inside the
transaction. The gate validates current owner and Team membership, the
Agent's current Computer and a ready workspace where required. A deleting
Computer rejects the operation. A task ID from another Agent cannot select
a row. Reads return immutable ID pagination and never interpret an existing
conversation plan as a responsibility.

The owner mutation names a request ID and, for existing work, its expected
revision. Identical repeats return the original typed receipt. Reusing a
request ID with different content or editing an older revision conflicts.
Pause can be applied or rescheduled while active or paused. Explicit resume
applies to paused work, and reopening applies to completed work. An owner
can explicitly complete active or paused work. These actions preserve the
current content. The Store uses database time for acceptance and for
checking a future resumption instant.

## Relations and deletion

Migration 59 adds agent_tasks and agent_task_commands to SQLite and
PostgreSQL with existing Agents as their owner. Each task has its own
opaque ID. A command receipt belongs to one Agent and request ID. It
keeps the request fingerprint, task identity, revision and deletion
result. It carries no title, content or handover. The foreign key to the
Agent removes both tables' records on Agent deletion. The receipt's task
reference survives explicit task deletion within that Agent so replay can
recover its old outcome without recreating a task. A new change to a
deleted task returns not found. Neither path deletes existing conversation
records. Downgrade rejects discarding retained tasks or command receipts.

## Schedule admission and fixed reminders

Migration 60 adds the private task's schedules and scheduled runs. A
schedule admission keeps an immutable schedule identity and a cursor.
The Store compares each due instant against authoritative database time.
Calendar rules use the agreed local time zone. Periods without that local
day are skipped for a monthly day-of-month rule. An unclear transition
requires an explicit resolution. The existing scope locks and paired
database constraints permit a single open run per schedule.

While a run remains open, retain the latest eligible occurrence as the
schedule's pending instant. Advancing its cursor, replacing its pending
instant and admitting a run occur in one transaction. Another schedule on
the same task is independent. Explicit resume excludes instants during
the pause. The agreed automatic resume instant is eligible. Explicit
completion clears future and pending instants and settles queued runs. The
historical schedule and run remain until task deletion.

Control scans while admitted. For a still-current fixed reminder within
its observed running interval, retain the authorization to publish with
its admission. Publish and settle in the same Store operation. Pending
publications retain that authorization across a process restart. Recheck privacy, task state and current due time. Persist one
Chat receipt without creating a user input or settling a reply plan.
Recover an identical successful publication from its receipt. A late
occurrence or an Agent action can be admitted without direct publication.
One occurrence of a recurring schedule can move independently. The Store
tracks its original and moved instants under the same schedule, suppresses
the original, and consumes the moved instant once without shifting later
recurrences. A one-time preparation step can use a fixed lead before its task's
deadline. Updating the deadline moves the outstanding check in the same
transaction. A check already admitted keeps its original execution identity.

## Execution, reviews and recovery

Migration 61 records independent schedule, manual, review and event causes,
native dispatches and their exact run membership. Replayed cause keys return
the same obligation. A single bounded assignment can include several runs of
one or more tasks. Accepted native insertion pins the current conversation,
launch, authentication, and each task revision. A user reply has its own
[Conversation Work](conversation-storage.md#conversation-work).

The Connector can request a bounded review for active tasks enabled for review.
Regular opportunities follow a six-hour cadence. An earlier revisit can be
requested independently of that cadence. The review receives only scoped task
instructions, timing, current handover and a summary of relevant changes.
For a supported API key, the Connector uses the applied model connection
directly. Otherwise, eligible Codex authentication can run an isolated
review turn. An unavailable or invalid review creates no selected runs.
The regular clock still supplies subsequent opportunities.

The Connector verifies managed task guidance before supplying it to native work.
It checks the expected version and contents, repairs missing or changed managed
files, and preserves other skills. Task results require the current assignment
and name exact run IDs. The Store settles included runs independently, with
their evidence and applicable document and handover changes. Ordinary replies
cannot settle assigned runs.

Only unresolved runs qualify for up to three follow-up turns. Actual connection
wait is accumulated per run and limited to 72 hours. Active native work and
approval waits do not consume that budget. A timed-out run retains its outcome
without closing unrelated runs. A verified delayed report can be linked from
task activity to its immutable Chat receipt. Routine reports wait for a natural
conversation boundary; fixed reminders use their independent publication path.

## Owner surfaces

The individual Agent details page on Web, macOS and iOS links to Tasks. Hosted
and paired Mac routes apply the same private owner checks. The web route
server-renders an admitted list or selected detail. A client can page through
task summaries and recent runs and read the Markdown document and handover at
a specific revision.

The view shows the task's lifecycle, applicable schedule times, review facts and
recent outcomes. Owner controls follow the available lifecycle and run state.
A detail can return to the existing conversation with an editable task reference,
open a confirmed report, or open Full History. These actions preserve the
composer draft. The Agent task list can direct the owner to Chat when one of its runs is
waiting for a usable Computer connection, or when the current conversation
has an open action approval. The list does not attribute approval to a run.
Approvals, ordinary questions and connection recovery use the existing Chat
surfaces.

## Connections

- [Agent ownership](agent-ownership.md) explains private authority and removal.
- [Control runtime](runtime-process.md) owns admission and shutdown.
- [Conversation Work](conversation-storage.md#conversation-work) owns the
  independent reply plan and its lifetime.
- [Transactions](account-transactions.md) owns database admission.

## References

- [Store operations](../../../../rust/crates/persistence/src/conversations/tasks.rs)
- [SQLite and PostgreSQL tests](../../../../rust/crates/persistence/tests/conversations/tasks.rs)
- [Dispatch storage](../../../../rust/crates/persistence/migrations/postgres/00000000000061_agent_task_dispatch/up.sql)
- [Connector review](../../../../rust/apps/chapchoo/src/connector/capture_sync/task_review.rs)
- [Owner task RPC](../../../../rust/crates/rpc/src/computers/tasks.rs)
