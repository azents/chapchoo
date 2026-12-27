---
title: "Ongoing Agent Responsibilities Phase 3"
created: 2026-12-27
tags: [agents, tasks, implementation]
---

## Phase Execution Plan

- Phase 3, Connector and Agent tools
- Branch and base: codex/agent-task-execution → codex/agent-task-scheduling
- Deliverables: scoped task management and result tools, managed guidance,
  proactive review, current-turn assignment and results, and activity reads
- Authority: approved Design mechanisms M3, M4, M5, M8 and M10 and
  tasks-261227/REQ-1, REQ-2, REQ-4, REQ-5, REQ-7 through REQ-10, REQ-12 and REQ-13
- Design delta: None
- Independent reviewer: tasks_reviewer
- Removal obligations: restricted built-in catalogue, text-only internal task
  input, and ordinary Chat publication for execution obligations
- Non-goals: new client presentation and automatic wake without trusted
  predecessor evidence

| Workstream | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- |
| Task management and receipts | Domain, persistence and server tools | Private storage and schedule admission | Current scoped task lookup, revisioned writes, scheduling and batch results | Both databases, concurrent changes, replay and wrong-owner rejection |
| Model review and skill guidance | Connector, Harness and Control | Private operations and runtime evidence | Six-hour and early review, isolated fallback and verified managed skill | Direct/fallback fixtures, due boundaries, tamper recovery and typed skill input |
| Execution and reconciliation | Persistence, service, Harness and Control | Issued causes and skill activation | Current-turn input, per-execution assignment, bounds and Chat receipt | Exact turn races, three follow-ups, 72-hour cumulative wait, user priority, partial and duplicate results |
| Owner contracts | Protocol, RPC and generated clients | Scoped task and execution store | Activity, run and stop operations for Phase 4 | Client contract parity and protected endpoints |

- Implement protected Store operations first. Populate trusted request
  authority from the existing built-in capability and recheck within each
  mutation. Keep owner-only deletion separate.
- Dispatch under the existing working conversation. Use its qualified ending
  for fallback and missing results. Preserve ordinary answers and live forms.
- Record each durable outcome plus any publication duty before performing
  delivery. Replay stored receipts and reconcile external effects before
  retrying.
- Verify the managed root at registration, activation, use and restore.
  Ordinary Chat and fixed notices remain available when guidance or Judge
  prerequisites fail.
- Final validation: focused isolation and recovery cases, required repository
  hooks and independent review before opening the third stacked PR.

## Current checkpoint

- Phase 1 and Phase 2 are open as #305 and #306. Both branches passed local
  repository hooks. Phase 3 is based on #306 at 4c9b322a.
- The working Agent can use the sealed built-in capability to list, read,
  create and change responsibilities and add a schedule. The owner and the
  working Agent share the same Store operations. Native authorization is
  checked inside the database operation and preserves the owner-only deletion
  boundary. The scoped storage tests pass on SQLite and PostgreSQL.
- The authenticated project preparation response now carries versioned
  guidance. The Connector stages the skill in its current launch area and
  checks the exact enabled path with forced Codex discovery. Activation failures
  leave ordinary Chat available.
- The Connector offers tasks to the existing Codex turn or managed model start.
  It registers a verified skill input and attributes the assignment only after
  a matching captured native insertion. The Store preserves per-execution
  receipts, result replay, connection-wait evidence and reporting duties.
- Hosted Control and Standalone use the same schedule clock. Judge opportunities
  are anchored to six hours and can revisit a relevant change sooner. Review
  runs separately from Chat with scoped task data under the applied credential.
- A moved occurrence retains its calendar identity and repeat rule. Scoped
  activity distinguishes the latest review from a successful inspection.
  Owner commands and activity include schedule timing, executions, report
  references, run once and stop. Presentation and existing local app updates
  are Phase 4.
- The shared SQLite and PostgreSQL scenarios cover exact insertion, result
  replay, independent report publication, manual cancellation, the 72-hour
  limit, three additional turns and movement of a recurring occurrence. The
  native fixture covers explicit task rejection followed by an ordinary steer.
  A pinned Codex 0.171.0 loopback request was inspected with synthetic inputs
  for task-only context and an empty tool list.
- Final gates: independent review of the corrections and repository hooks
  before opening the third stacked PR.
