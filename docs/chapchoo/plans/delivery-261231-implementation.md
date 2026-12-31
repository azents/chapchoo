---
title: "Independent Chat delivery implementation"
created: 2026-12-31
tags: [chat, delivery]
---

# Independent Chat delivery implementation

Authority is [REQ](../requirements/delivery-261231-independent-chat-messages.md),
[ADR](../adr/delivery-261231-independent-chat-messages.md) and approved
[Design revision 1, M1–M10](../design/delivery-261231-independent-chat-messages.md).
Design delta: None.

| Phase | Owner | Delivery boundary | Verification checkpoint |
| --- | --- | --- | --- |
| 1. Request keys | Primary agent | M1 and the legacy fence in M9. Preserve request keys across row removal and migrate historical keys | Both engines reject replay and preserve existing receipt IDs and order |
| 2. Live reattachment | Primary agent | Exact session reattachment from M6. Reuse a verified idle thread across a connection change while retaining previous effect ownership | Native fixtures cover idle reconnection with a pending effect, active reconnection and physical replacement safety |
| 3. Text results and protocol | Primary agent | Text receipt persistence and payload grants from M2–M3, with the independent report interface in M9–M10 | Both engines preserve the receipt graph. Exact replay and conflicting event claims preserve receipt order. Generated report contracts reproduce |
| 4. Producer and session | Primary agent | Text publication and replay in M5, generation expiry in M6, operation-scoped model reservation from M4 and the corresponding M9–M10 boundaries | Both stores reject expired setup generations. The deterministic native producer preserves independent grants and distinct late events across restart |
| 5. Admission, scheduling and attachments | Primary agent | Remaining M1–M5 and M8–M10. Versioned owner admission and recovery, fair dispatch, complete file proofs and result associations, verified retirement and journal drain | The owner-to-producer fixtures cover identical sends, independent failures and late text/file results after rollover. Both stores preserve the full file set through retry and retirement |
| 6. Clients and cutover | Primary agent | M7–M8 and end-to-end M9–M10. Web, Desktop and iOS use the same ordered receipt and request contracts | Browser, Desktop and iOS paired fixtures cover the complete acceptance matrix. Verify preflight, rollout and safe rollback on both engines |

Stack each phase on its predecessor and open the entire stack before polling
GitHub CI and review status. The primary agent implements, validates and fixes
findings. The single read-only independent reviewer is `/root/delivery_reviewer`.
Record changed contracts, validated evidence and remaining risks at each phase
boundary. Phase plans hold their path assignments and detailed checks.

Remove request reuse, single-result and parent-ownership assumptions with the
Store replacement. Remove queue and setup blockers with the runtime
replacement. Remove shared composer and manual release state with the client
replacement. Verify causal outcomes through normal entry points.

Use real SQLite and isolated PostgreSQL, deterministic native fixtures, and
isolated paired client identities. Apple validation uses one simulator worker.
Record optional hosted-volume and real-provider prerequisite availability.
Compare schema graphs and check compatible reads before admitting new writers.
Update the owning Living Specs with verified behavior and mark the snapshot
implemented only after complete validation. Remove these plans after promotion.
Merge and deployment remain separate approval boundaries.
