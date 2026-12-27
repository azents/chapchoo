---
title: "Private Agent task storage"
---

# Private Agent Task Storage

The Store can retain a responsibility under a private Agent. Each record
holds an instruction, optional Markdown working document, the current
handover and relevant change summary, and separate due and observation
times. It records active, paused or completed lifecycle state. A paused
record may retain a requested resumption time. These Store operations
have no client RPC, timed admission or native action consumer.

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

## Connections

- [Agent ownership](agent-ownership.md) explains private authority and removal.
- [Conversation Work](conversation-storage.md#conversation-work) owns the
  independent reply plan and its lifetime.
- [Transactions](account-transactions.md) owns database admission.

## References

- [Store operations](../../../../rust/crates/persistence/src/conversations/tasks.rs)
- [SQLite and PostgreSQL tests](../../../../rust/crates/persistence/tests/conversations/tasks.rs)
