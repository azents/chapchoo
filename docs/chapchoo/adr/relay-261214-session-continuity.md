---
title: "Relay session continuity decisions"
created: 2026-12-14
tags: [relay, grpc, architecture]
document_role: primary
document_type: adr
snapshot_id: relay-261214
---

# Relay session continuity decisions

The requester confirmed the scope of [relay-261214/REQ](../requirements/relay-261214-session-continuity.md).
Keep a paired Mac session alive across stream changes on ordinary self-hosted
gateways. The [original trust boundaries](relay-261212-standalone-remote-access.md)
still apply.

## relay-261214/ADR-D1. Replace each outer call independently

For relay-261214/REQ-1, keep HTTP/2 heartbeats for liveness and give the
authenticated channel a lifetime independent of either streaming request.
A gateway ended a request after 60 seconds despite successful pings and
bidirectional data. More frequent pings cannot reset an absolute deadline.
Requiring a dedicated proxy would move this problem to every operator.

Negotiate replacement on each leg at initial admission. Rotate negotiated
calls before the observed limit and allow recovery after an earlier reset.
Unmodified peers keep their original stream semantics. This allows a rolling
upgrade, with continuity limited to upgraded legs.

## relay-261214/ADR-D2. Limit resumption to the current binding

For relay-261214/REQ-2, give each endpoint a separate secret and require
an increasing attempt generation on the original replica. Routing metadata
can be shared across the two peers and cannot prove endpoint ownership.
Retire the previous reader before publishing the accepted position.
The Mac keeps its device and account authority. Neither replacement nor
retry extends grant validity.

Keep state for a short recovery period in the owning process. A replica
change, expired window or revoked admission requires normal channel recovery.
Cross-replica persistence would add coordination and retention obligations
beyond the lifetime of the original authenticated socket.

## relay-261214/ADR-D3. Reconcile encrypted frames below the RPC layer

For relay-261214/REQ-1 and REQ-2, retain a bounded window of unconfirmed
ciphertext in each direction on each leg. Release a prefix using the
receiver's accepted count. Backpressure bounds memory when a peer stalls.
An operation may have committed before its reply was interrupted. Retrying
that operation could duplicate its effect. Resend only the missing bytes
of the same stream and leave operation outcomes to the existing Client
protocol.
