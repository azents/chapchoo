---
title: "Relay session continuity design"
created: 2026-12-14
implemented: 2026-12-14
tags: [relay, grpc, macos, ios]
document_role: primary
document_type: design
snapshot_id: relay-261214
---

# Relay session continuity design

## Design Authority

Revision 1 traces [relay-261214/REQ](../requirements/relay-261214-session-continuity.md)
through [relay-261214/ADR](../adr/relay-261214-session-continuity.md).
The existing [Mac account boundary](../adr/relay-261212-standalone-remote-access.md)
and [placement contract](../spec/domain/deployment.md#standalone-relay-processes)
remain in force.

| ID | Mechanism | Classification | Authority |
| --- | --- | --- | --- |
| M1 | Preserve the active TLS socket, pending calls and subscriptions | required | REQ-1 |
| M2 | Negotiate and replace the two outer calls independently | decided | REQ-1, ADR-D1 |
| M3 | Bind replacement to a private key, generation and live replica | decided | REQ-2, ADR-D2 |
| M4 | Retain Mac authorization, cancellation, expiry and drain | existing | REQ-2, original Mac account boundary |
| M5 | Reconcile bounded per-leg ciphertext windows without reissuing operations | decided | REQ-1, REQ-2, ADR-D3 |
| M6 | Bound rotation, retries and overlapping response bodies | derived | M2, M3, M4, M5 |

## Lifetime and negotiation

The Mac host and iPhone carrier keep their local byte pipes open while
replacing the gRPC call between each pipe and the broker (M1, M2).
The original Mac challenge or phone ticket still admits the endpoint.
An initial single byte 1 in binary metadata `x-chapchoo-segment-bin`
offers support. An absent offer or an absent initial response header
selects the legacy path. A malformed response fails the negotiation.

The broker returns an independent random 32-byte secret and its accepted
frame count. A replacement uses the same route with that secret, the
endpoint's accepted count and an increasing generation. Counters are
unsigned 64-bit big-endian integers. Keep secrets out of logs and durable
storage. The broker fences the old reader and sender before returning
its count. Both ends check that the binding is unchanged (M3).

Rotate a negotiated call at 35 seconds to leave headroom under a 60-second
request limit. After an unexpected interruption allow ten seconds to
reattach. A successful replacement starts a fresh recovery budget for
the next interruption. Bound each leg to one current and one retiring
response body and charge capacity until both release it. End the channel
on expiry, drain, invalid state or exhausted recovery. Device removal
continues to terminate access at the Mac. Use existing verified channel
recovery if the inner socket ends (M4, M6).

## Ordered delivery

Each sender retains up to eight unconfirmed frames of at most 16 KiB each
per direction per hop. Stop consuming source data at capacity. A receiver
acknowledges each frame with an empty chunk only after admitting the frame
to the surviving pipe. On replacement discard the acknowledged prefix,
reject counts outside the offered range and transmit remaining frames
in order. A lost acknowledgement therefore requires no duplicate write.
Only the application can confirm the outcome of a user action (M5).

## Removal and Replacement

M1 and M2 replace the coupling of one call's completion to lane teardown
only on negotiated legs. The legacy branch and terminal teardown remain
necessary for compatibility and M4. Verify both the legacy channel tests
and a replacement during an active call. The wire schema retains its
methods and fields. Regenerate the Node client comments from the proto
and check generation drift. No stored credentials, fixtures, deployment
settings or persistent records change. The deployment guide replaces the
old unconditional description of forwarding without a replay window.

## Test Strategy

Use a disposable Standalone host, broker and iOS Simulator with fresh
identities, a local TLS certificate and a single-use pairing invitation.
Hold one pairing proof open across the gateway limits below. No shared
account seed, credential snapshot or testenv service is required. Capture
elapsed time, match and disconnect counts and sequence totals only.

| End-to-end case | Required evidence |
| --- | --- |
| Default 60-second proxy limit | One proof completes after two scheduled rotations, one match and zero logical disconnects |
| Forced 12-second request lifetime | One proof survives three early resets, exercising renewal of the recovery budget |
| Both legs forcibly interrupted | Each numbered payload arrives once in order in both directions |

Run the live matrix locally when changing the transport. A missing simulator
or proxy may skip that optional matrix only with an explicit report. Any
failed proof, rematch, disconnect, gap or duplicate fails the scenario.
Require the Rust channel tests and Swift window tests in CI without live
credentials. Cover lost acknowledgements, invalid offsets, stale attempts,
changed secrets, drain, revocation and legacy operation across those suites.

## Design Approval

Collaborative mode. The requester approved preserving the session across
stream replacement without requiring special gateway settings. Recorded
on 2026-12-14 KST for revision 1, M1 through M6. The timing and capacity
values are engineering choices verified against the local matrix.
This retrospective record documents the implementation reviewed in PR
#247. It grants no release or deployment authority.
