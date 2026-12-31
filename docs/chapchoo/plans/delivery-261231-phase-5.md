---
title: "Independent Chat delivery phase 5"
created: 2026-12-31
tags: [chat, delivery]
---

# Phase Execution Plan

- Phase: 5. Admission, scheduling and attachments
- Branch/base: `feat/chat-delivery-admission` → `feat/chat-delivery-producer`
- Inputs: Verified request keys, idle reattachment, text result persistence
  and the native producer with bounded setup.
- Authority: [Design revision 1](../design/delivery-261231-independent-chat-messages.md),
  REQ-1–3, REQ-5–8 and ADR-D1–D5.
- Approved mechanisms: Remaining admission, payload, scheduling and transport
  work in M1–M5 and the server contracts in M8–M10.
- Design delta: None.
- PR boundary: Versioned owner mutations, independent queue claims, and
  shared immutable file objects with exact request, grant and result ownership.
- Interfaces: Bound owner request identity, closure and retry lineage.
  Result references have their own continuation. Advertise the Connector
  epoch on its authenticated route and scope every publication to that route.
- Removal: Replace the global FIFO claim barrier, shared report capacity,
  mutable attachment parent and singleton results on the independent path.
- Absence verification: Withhold an older owner or producer acknowledgement,
  deliver a newer operation, then commit multiple distinct late items without
  consuming the newer request. Verify each result still authorizes its files.
- Non-goals: Client composer and coordinated activation follow in phase 6.

| Workstream | Owner | Owned paths | Depends on | Validation |
| --- | --- | --- | --- | --- |
| Owner admission and recovery | Primary agent | Persistence request keys, retry and owner reads. Service and RPC admission | Scoped key migration and exact actor locks | Accept equal content independently. Retain the original binding after selection changes, conditional closure and removal. Race retries on both engines |
| Route and scheduler | Primary agent | Control capabilities, queue claims, service dispatcher and Connector input operations | Independent grants and bounded producer | Stalled report and earlier input cannot hold a newer one. Decline incompatible or stale routes before an effect |
| Ordered attachment evidence | Primary agent | Both schemas, upload, original and staged pickup authorities, native file evidence and retention worker | Immutable upload objects and exact event acknowledgement | Preserve the complete ordered set and originals across a retry and multiple results. Reclaim payload after verified retirement and drain |
| Transport | Primary agent | Conversation, Control and Peer protocols and generated consumers | Integrated contracts | Check authenticated owner and Connector scope, pagination, opaque retries and reproducible generated clients |

Integrate admission and negotiated capability first, then exact dispatch,
report capacity and attachment associations. Verify normal owner and
Connector entry points through isolated fixtures on both engines.

Run migration, owner-admission, component, native and Apple validation before
requesting read-only review from `/root/delivery_reviewer`. Check boundaries
against M1–M5 and M8–M10, and record the verified outcomes and remaining client
work here before opening this PR. Phase 6 owns client submission, complete
paired acceptance, coordinated writer activation and the final Spec update.

## Checkpoint

The SQLite and PostgreSQL queue scenarios exercised independent identical
sends, a first send bound to its original conversation, conditional closure,
competing retries, ordered file associations, multiple late results and
event-specific acknowledgement. Both engines verified that an earlier ready
grant retains its place through the bounded Connector handoff.

The native runtime passed 99 tests, including ready-peer ordering around
observations and buffered result ingress during shutdown. Two optional
fixtures were ignored. The Connector passed 41 tests. The authenticated
route seal requires positive native quiescence and output exhaustion before
reconciliation with the Store inventory authorizes grant reclamation.

The authenticated component RPC suite passed. It preserved the legacy
multipart attachment conflict contract and confirmed that a closed first-send
identity remains closed after a delayed submission. Rust Clippy covered
all targets of the changed packages. The generated Node client reproduced
its tracked bindings and compiled.

The versioned server contracts are available for authenticated client
integration. The ordinary client entry points remain on the legacy path.
