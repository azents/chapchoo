---
title: "Relay recovery on any instance"
created: 2026-12-14
implemented: 2026-12-14
tags: [relay, recovery, grpc]
document_role: primary
document_type: design
snapshot_id: reconnect-261214
---

# Relay recovery on any instance

## Design Authority

Revision 1 implements [reconnect-261214/REQ](../requirements/reconnect-261214-relay-recovery.md)
under [reconnect-261214/ADR](../adr/reconnect-261214-relay-recovery.md).

| ID | Mechanism | Classification | Authority |
| --- | --- | --- | --- |
| M1 | Keep healthy calls open and preserve the authenticated pipe during brief loss | required | REQ-1, REQ-2 |
| M2 | Use replica-independent placement, renewal and resume in a shared pool | decided | ADR-D2 |
| M3 | Atomically fence generations and reconcile both ordered ciphertext windows | decided | ADR-D1, ADR-D2 |
| M4 | Bound detached legs by a ten-second grace period and active legs by renewable leases | derived | M1, M2, M3 |
| M5 | Preserve grant checks, Mac authorization and single-instance memory mode | existing | REQ-2, [deployment](../spec/domain/deployment.md) |

## Lifecycle

Each endpoint keeps one outer call. A transport interruption starts a
ten-second reconnect budget. The endpoint retains its TLS pipe, unconfirmed
records and cumulative counts. A replacement proves the private endpoint
key on the same route and increases the generation. The shared service
serializes that decision with every frame, acknowledgement and detach.
An obsolete generation cannot detach its successor. The other leg may
continue to accept data up to its credit limit.

Use server time for shared leases. Detect a crashed owner by lack of
renewal. A live owner cannot extend its peer's lease or a grant.
Bound pending challenges and active routes, expire orphaned state, and
reject invalid counts or missing bindings. A lost wakeup is repaired by
the next lease refresh. Treat the shared store as private, volatile
transport infrastructure. Never replay an application request.

## Removal and Replacement

M1 removes the rotation timer in both modes. M2 replaces affinity and
replica-local lookup for pooled operation. The memory deployment retains
its local registry. Keep the original wire fields and negotiated ACK
format. Regenerate protocol comments and check that current operator
guidance and tests no longer depend on scheduled rotation.

## Test Strategy

Exercise isolated brokers with a disposable Redis server and generated
installation keys. Split placement, registration and admission across
instances. Drop a stream, recover on a fresh instance and compare the
accepted count and ordered bytes in both directions, including lost ACKs.
Test stale attempts, simultaneous loss, expiry, a live peer across grace
and the memory path. Verify that a healthy call outlasts 35 seconds.
Record counts and outcomes only. CI must run the shared tests with its
disposable Redis fixture. Ordinary local tests can omit that fixture.
No account seeds, stored credentials or testenv services are needed.
Missing CI prerequisites, duplicate bytes or unexpected termination fail.

## Design Approval

Collaborative mode. The requester confirmed recovery on interruption
across instances with a grace period on 2026-12-14 KST. Revision 1 covers
M1, M2, M3, M4 and M5. Timing, storage layout and refresh intervals are
engineering choices within that scope.
