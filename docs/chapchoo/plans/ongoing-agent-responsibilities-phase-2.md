---
title: "Ongoing Agent Responsibilities Phase 2"
created: 2026-12-27
tags: [agents, scheduling, implementation]
---

## Phase Execution Plan

- Phase: 2, Schedule, publication and approval
- Branch/base: codex/agent-task-scheduling → codex/agent-tasks-design
- PR boundary: authoritative server time and due-work handling
- Inputs: private task storage and owner fencing from phase 1
- Deliverables: schedule and execution records, atomic occurrence admission,
  direct reminders and report receipts, common permission expiry and owner
  contracts for task reads and controls
- Non-goals: Judge, model-driven execution and new client presentation
- Interfaces: database due-work admission, owned Control worker, current
  conversation receipt and responder operations, generated Client contracts
- Approved Design mechanisms: M2, M5, M6, M7, M9, M10
- Authority references: tasks-261227/REQ-3, REQ-5, REQ-7, REQ-9, REQ-10,
  REQ-11 and REQ-13 and current private owner and conversation Specs
- Design delta: None
- Removal obligations: unbounded answer admission for open action approvals
- Absence verification: late answers rejected using authoritative time even
  before the expiry worker executes. Preserve independent form handling.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Due work and reporting | Primary agent | domain, persistence, service, runtime | Phase 1 private task storage | Idempotent trigger admission, durable wait and publication | Calendar fixtures, overlapping occurrences, lost receipt, owner stop and restart |
| Approval and reads | Primary agent | persistence, service, protocol, RPC, generated clients | Current responder and Agent authority | Common expiry and typed owner operations | Deadline races, forms, exact responder closure, cross-owner rejection |
| Spec and phase checkpoint | Primary agent | docs/chapchoo | Integrated behavior | Owning Specs, authority and delivery evidence | Document validation and independent review |

- Integration order: schedule values, paired schema, admission and report
  operations, worker, approval expiry, RPC and generated clients
- Independent review: tasks_reviewer reviews the stable integrated phase
- Final validation: both database engines with controlled time, native
  fixtures, generated-client tests and repository quality gates
- Scope-drift check: no task-to-approval association. Preserve one result
  per admitted cause and existing reply Work.
- Context checkpoint: record removed path, test evidence and connector inputs
