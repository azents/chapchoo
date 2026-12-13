---
title: "Standalone remote access phase 5"
created: 2026-12-13
updated: 2026-12-13
tags: [relay, ios]
---

# Native iPhone client and acceptance

[Revision 1](../design/relay-261212-standalone-remote-access.md#design-authority),
M1 through M12, REQ-1 through REQ-10. Design delta: None. Use phases 1–4
as the transport, changes, placement and Local account boundaries. The primary
agent implements and validates. The same read-only reviewer /root/relay_review
checks integrated changes after all branches are published per owner direction.

| Order | Scope | Acceptance |
| --- | --- | --- |
| 1 | Add Server scanner and consent. Bind the native Swift gRPC client to the Mac's pinned TLS channel. | E1. Parse a fresh invitation, reject malformed input, compare digits and establish fresh proof. |
| 2 | Store the phone key in Keychain. Scope connections by installation and Local account. | E1/E3. Reuse the current key on re-pairing, restore only after proof, remove stale access without affecting other accounts. |
| 3 | Route the Agent catalog, creation and preparation through the Local service and reuse Chat, work, uploads, decisions and change handling. | E2/E6. First entry opens Home. Preserve cached content and drafts within scope. No mutation replay. |
| 4 | Exercise native Swift against a disposable Mac installation and relay. Validate generated contracts, format, lint, release tests and packaging. | E1–E7. Separate simulator evidence from physical device and production ingress qualification. |

Remove URL-only identity assumptions for paired Macs and omit account addition,
provider selection and Cloud controls on the Local account. Retain direct server
sign-in and navigation. Validate before publishing the cleanup branch.

## Checkpoint

The release simulator paired with a disposable desktop runtime through a TLS
relay, matched the comparison code and read both Agents, the creation catalog
and both model connections on the same Local account. The fixture supplies
the scanned payload to the test target. Physical camera capture, real device
reconnection and production ingress remain release qualification work.
