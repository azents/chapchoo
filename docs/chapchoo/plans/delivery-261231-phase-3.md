---
title: "Independent Chat delivery phase 3"
created: 2026-12-31
tags: [chat, delivery]
---

# Phase Execution Plan

- Phase: 3. Text results and protocol
- Branch/base: `feat/chat-delivery-receipts` → `fix/chat-idle-session-reattach`
- Inputs: Approved Design revision 1 and PRs 357 and 358.
- Authority: REQ-1, REQ-5, REQ-6, REQ-8 and ADR-D1, D2, D5.
- Approved mechanisms: Text receipt storage and grants from M2–M3 with the
  independent text report interface from M9–M10.
- Design delta: None
- PR boundary: Independent text result storage and the Connector report
  interface. Active producer and client cutover follows.
- Integration order: Preserve receipt order and the attachment, task and
  notification graph. Add scoped publication and receipt transactions.
  Expose exact result identity through generated adapters.
- Removal: Replace single-result uniqueness and separate text delivery
  evidence from the temporary input row. Preserve compatible legacy reads.
- Absence verification: Multiple distinct receipts per operation, exact
  event replay, late results after removal, scoped Work settlement,
  conflicting event claims and safe rollback.
- Independent review: `/root/delivery_reviewer`.

| Workstream | Owner | Scope | Dependency | Evidence |
| --- | --- | --- | --- | --- |
| Storage | Primary agent | PostgreSQL and SQLite migrations, references and downgrade guards | Retained request keys | Both engines preserve existing receipt IDs, order, attachments, work and notifications |
| Text results | Primary agent | Persistence delivery and message operations | Storage constraints | Duplicate, late and conflicting results and exact retry completion |
| Protocol | Primary agent | Conversations protocol and generated adapters | Store interface | Rust and Node generation and wire tests |

Run migration and conversation suites with both databases. Use the
repository's RPC generator and compatibility checks. Compare the integrated
diff to the Design before independent review.

## Checkpoint

The SQLite and PostgreSQL conversation suite passed 53 tests on the final
text-result slice, including successor receipt, conflicting events and
scoped Work settlement. The component credential RPC test, Node generation
check and generated client TypeScript build passed.
Owner admission, attachment results and producer activation follow in phase 4.
Phase 4 must retire unreferenced text grant payloads after definitive
non-publication or final execution retirement and journal drain.
