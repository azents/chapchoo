---
title: "Recover interrupted relay streams across instances"
created: 2026-12-14
tags: [relay, architecture]
document_role: primary
document_type: adr
snapshot_id: reconnect-261214
---

# Recover interrupted relay streams across instances

[reconnect-261214/REQ](../requirements/reconnect-261214-relay-recovery.md)
changes the rotation and placement decisions in
[relay-261214/ADR](relay-261214-session-continuity.md).

## reconnect-261214/ADR-D1. Recover on interruption

For REQ-1 and REQ-2, retain a healthy stream until it ends. Apply the
recovery budget to each interrupted leg independently. This removes
periodic reconnect traffic and permits a gateway to close a request at
any time. Keep the private endpoint proof, generation, bounded ciphertext
windows and authenticated inner pipe.

## reconnect-261214/ADR-D2. Share the temporary transport state

For REQ-1, use one ephemeral Redis domain across replicas for discovery,
admission, generation fencing and unconfirmed frames. An owner directory
alone cannot recover bytes after the previous process exits. Atomically
advance offsets with the corresponding ciphertext. Notifications only
wake readers. Keep data bounded by expiry, capacity and receive credit.
The Mac still authorizes account operations.

For REQ-2, keep memory-only operation for a single process. A configured
pool fails closed on shared-state loss. It can accept new sessions from
empty state. Keep the existing requirement to verify the inner channel
after unrecoverable loss. No durable session or account storage is added.
