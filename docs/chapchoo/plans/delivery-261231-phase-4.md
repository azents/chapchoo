---
title: "Independent Chat delivery phase 4"
created: 2026-12-31
tags: [chat, delivery]
---

# Phase Execution Plan

- Phase: 4. Producer and session
- Branch/base: `feat/chat-delivery-producer` → `feat/chat-delivery-receipts`
- Inputs: Approved [Design revision 1](../design/delivery-261231-independent-chat-messages.md) and the verified request, reattachment and text result slices.
- Authority: REQ-1–3, REQ-5–8 and ADR-D1, D2, D3, D5.
- Approved mechanisms: Text publication and replay from M5, generation expiry
  from M6, model snapshots from M4 and exact scoped transport from M9–M10.
- Design delta: None.
- PR boundary: Versioned text publication and durable native evidence,
  operation-scoped model reservations and finite native setup. Owner
  admission and attachment associations follow in phase 5.
- Interfaces: Exact text publication grant and expiry, scoped body reads,
  native marker and item key, event-specific acknowledgement, generation
  expiry and original source verification.
- Removal: Replace the singleton native insertion slot and conversation-wide
  model reservation fence on the independent producer path. Replace
  unbounded setup observation with a generation deadline.
- Absence verification: Stall an older request and deliver a newer one,
  expire a deferred generation without revoking live ownership, and replay
  independent results after restart and retry.

| Workstream | Owner | Owned paths | Depends on | Validation |
| --- | --- | --- | --- | --- |
| Generation expiry and model snapshots | Primary agent | Persistence startup, preparation and model selection. Runtime setup and Control command wiring | Original persisted admission time and session ownership | Both stores retain the expiry across observers. Native fixtures verify exact reattachment and bounded setup |
| Text publication grants | Primary agent | Persistence scoped body reads and failure reports. Connector capture wire adapters | Request identity and text-result migrations | An older writer cannot read an independent grant. Exact failure expires only the matching queue row |
| Native producer | Primary agent | Harness App Server insertion ingress, input ownership, private native journal and Connector report consumer | Versioned command and scoped grant | Observe multiple distinct items, restore the journal after restart, acknowledge exact events and release linked tickets |

Integrate generation expiry and exact text claim authority with the native
publication lane. Connect retained proofs to authenticated result reports
on both stores. Keep normal owner submissions on the existing path until
versioned admission, attachment lifetime and coordinated client cutover.

Run the conversation, command and component wire suites, native protocol and
managed Standalone fixtures, generated client verification and Apple gates.
Exercise exact grant/spent denial, dropped acknowledgements and journal
recovery with isolated data. Compare every change and removal to the
  approved mechanisms before requesting read-only review from
`/root/delivery_reviewer`.

Record verified behavior, interfaces, evidence and remaining scope in the
checkpoint before opening the PR. Phase 5 owns the remaining admission,
attachment and scheduling contracts. Phase 6 owns independent clients,
coordinated activation and cross-surface acceptance.

## Checkpoint

The Store conversation suite passed 51 scenarios and exercised the
preserving downgrade guard in the two model fixtures. Both model fixtures
passed after explicitly asserting that guard and retiring their synthetic
records before testing older schemas. The native runtime suite passed 97
tests. Two optional native fixtures were ignored. The fixtures verify the
fixed journal boundary, 40 omitted SDK replies followed by Stop, and
ownership of tool cleanup after its setup expires. Both stores verified
fresh admission after expiry before native authorization and exact late
pre-launch rejection after native authorization.

The Store rejected legacy body reads for independent grants. The
authenticated wire test rejected independent reads and reports for a
legacy grant. Rust all-target checks, Clippy, generated Node reproducibility
and TypeScript compilation passed.

The text producer remains reachable only through an exact publication
grant. The next phase owns versioned submission and claim selection,
attachment retention, and retirement after verified evidence drain.
