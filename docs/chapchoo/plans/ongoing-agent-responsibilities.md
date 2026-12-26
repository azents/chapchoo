---
title: "Ongoing Agent Responsibilities Implementation Plan"
created: 2026-12-27
tags: [agents, tasks, implementation]
---

# Ongoing Agent Responsibilities Implementation Plan

[Requirements](../requirements/tasks-261227-agent-responsibilities.md),
[decisions](../adr/tasks-261227-agent-responsibilities.md) and
[approved design](../design/tasks-261227-agent-responsibilities.md) authorize
M1 through M10. Design delta: None.

| Phase | Dependency | Work | Authority |
| --- | --- | --- | --- |
| 1. Private task storage | Main | Preserving storage migrations, scoped Store operations and isolated database tests | M1 and M10 owner reads |
| 2. Schedule, publication and approval | Phase 1 | Schedule and execution persistence, Control scheduling, direct reminders, reports, common expiry, contract generation and loss recovery | M2, M5, M6, M7, M9, M10 |
| 3. Connector and Agent tools | Phase 2 | Managed guidance, selection, authorized tools, turn steering, assignment and result recovery | M3, M4, M5, M8, M10 |
| 4. Client experience and integrated acceptance | Phase 3 | Web, Mac and iOS detail and controls, native installations, acceptance, affected Specs and removal obligations | M10 and evidence across M1–M10 |

The primary agent owns implementation and integrated validation. The exact
independent reviewer is tasks_reviewer, read-only. At each checkpoint record
changed contracts, review resolution and carry-forward limitations. Put each
reviewed phase in a focused stacked PR. Positive cloud wake requires the
trusted predecessor evidence specified in the design. External test accounts
and model access are optional live prerequisites. Deterministic fixtures
exercise the coordinated behavior and do not establish live behavior.

The approval deadline replaces acceptance based on a live responder alone
in Phase 2. Phase 3 replaces task input's text-only encoding and extends the
built-in catalogue. Verify the absence of each replaced path in its owning
phase. Promote the living Specs and remove these temporary plans after
verification. Merge and deployment use the repository's separate approval.
