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
Native execution and proactive selection remain outside this boundary.

## Connections

- [Agent ownership](agent-ownership.md) explains private authority and removal.
- [Control runtime](runtime-process.md) owns admission and shutdown.
- [Conversation Work](conversation-storage.md#conversation-work) owns the
  independent reply plan and its lifetime.
- [Transactions](account-transactions.md) owns database admission.

## References

- [Store operations](../../../../rust/crates/persistence/src/conversations/tasks.rs)
- [SQLite and PostgreSQL tests](../../../../rust/crates/persistence/tests/conversations/tasks.rs)
