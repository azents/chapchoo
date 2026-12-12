---
title: "Relay phase 3 routing and service admission"
created: 2026-12-13
updated: 2026-12-13
tags: [relay, transport]
---

## Phase Execution Plan

Branch codex/relay-admission on codex/relay-client-changes.
[Revision 1](../design/relay-261212-standalone-remote-access.md#design-authority)
authorizes M3, M9 and M10, REQ-6, REQ-7 and REQ-9, ADR-D1, D6 and D7.
Design delta: None. The primary agent owns implementation and evidence.
The same read-only reviewer /root/relay_review checks the integrated diff.

| Order | Paths and dependency | Interface and verification |
| --- | --- | --- |
| 1 | Protobuf and Rust relay, after phase 1 carrier proof | Define host challenge, placement binding and signed grant. Test signature, purpose, installation, lifetime and replay. |
| 2 | Rust relay and operator binaries | Match independent outbound gRPC calls. Bound pending and active streams. Test replacement, cancellation, stale joins, expiry while stalled, recovery and self-hosted independence. |
| 3 | Ingress configuration and disposable acceptance | Route by opaque identifier per call. E4/E5 exercise real HTTP/2 TLS ingress, membership change, concurrent phones, issuer outage and restoration. |
| 4 | Delivery checks, connected Specs | Verify generated bindings, process teardown, release build and existing boundaries. Separate measured local evidence from release infrastructure qualification. |

Carry no account authorization, pairing secrets or content in routing metadata.
No service provisioning or direct server dependency. Device approval, persistent
host settings and phone UI remain phases 4 and 5. No obsolete relay exists to
remove in this phase.

## Verification

The reviewed implementation covers M3, M9 and M10. The ingress checks
used disposable keys and local TLS HTTP/2 ingress. Both modes passed,
including two devices, replacement, constrained forwarding, issuer loss
and renewal after recovery. The five relay tests, Swift carrier probe,
generated Node build, release relay build, Rust lint, 22 CI checks,
18 iOS tests and two release checks passed. Review corrections bound the
lifetime of capacity across both halves, closed abandoned lanes, limited
shutdown and removed ambient credentials from forwarded requests.
The ingress checks include expiry under backpressure and half closure.
No deployment took place. Hosted ingress and physical phone qualification
remain release gates. Design delta: None.
