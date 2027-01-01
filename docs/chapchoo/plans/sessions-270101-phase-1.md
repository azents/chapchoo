---
title: "Delegated Work Sessions Phase 1"
created: 2027-01-02
tags: [sessions, agents, persistence]
---

# Phase Execution Plan

- Phase 1, session foundation.
- Branch and base: `codex/delegated-work-sessions` on `main`.
- PR boundary: scoped Task-linked identities, storage and Store access.
- Inputs: approved Design revision 1 and current main agent/task ownership.
- Deliverables: preserving database upgrade on both engines, idempotent assignment identity and private scoped reads.
- Non-goals: worker launch, publication, client controls and feature activation.
- Interfaces: owning Agent and Task, stable session ID and assignment request. The existing conversation selection remains the main Chat authority.
- Approved Design mechanisms: M1, M2, M7, M10, M12.
- Authority: REQ-1, REQ-2, REQ-3, REQ-5, REQ-8, ADR-D1 as amended, ADR-D6, ADR-D7.
- Design delta: None.
- Removal obligations: None for the additive Store change. Runtime replacements belong to phase 2.
- Absence verification: no session IDs in Chat relations, receipts or notification candidates.

| Workstream | Owner | Paths | Output | Validation |
| --- | --- | --- | --- | --- |
| Schema | Primary agent | Persistence migrations and version registry | Scoped records and preserving downgrade | Upgrade and rollback on both engines |
| Ownership | Primary agent | Persistence session module and DTO identity | Main-authorized admission and owner-only reads | Replay, conflict, siblings and foreign Task checks |
| Preferences | Primary agent | Persistence session module | Owner limit storage, default and reset | Owner and stranger authorization and rejected zero |

Integrate schema before operations. Phase 2 owns the execution protocol.
Phase 4 owns the owner-facing wire contract. Verify the Design authority
before integrating and run the focused
Store checks. Check ownership through hosted and standalone admission. The
single independent reviewer is `delegated_sessions_reviewer`. Record
current changes, test outcomes and remaining scope here before advancing.

## Checkpoint

The Store saves Task-linked assignment identity and session metadata,
recovers the same session on request replay, lists private sibling sessions,
and reads or changes the Agent's concurrency preference. Both storage engines
exercise ownership, request replay, separate sibling IDs, preservation of
main conversation selection and rollback protection with retained sessions.
Capture and native execution remain in phase 2.
