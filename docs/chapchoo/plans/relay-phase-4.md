---
title: "Standalone remote access phase 4"
created: 2026-12-13
updated: 2026-12-13
tags: [relay, desktop]
---

# Mac pairing and local Client service

[Revision 1](../design/relay-261212-standalone-remote-access.md#design-authority)
M1, M2, M4–M7. REQ-1 through REQ-9 and ADR-D2 through D4.
Design delta: None. The primary agent implements and verifies. The same
read-only reviewer /root/relay_review checks the integrated diff. Depends
on the phase 1 binding, phase 2 changes and phase 3 placement.

| Order | Owners and interfaces | Acceptance |
| --- | --- | --- |
| 1 | Shared Protobuf and Rust relay. Invitation, comparison, device proof, durable registration and removal evidence. | E1/E3. Single claim, timeout, denial, replay, stale approval, replacement, pause, isolation and restart. |
| 2 | Desktop standalone installation and host. Separate protected signing identity, outbound lanes, pinned inner TLS and authorized local services. | E3/E4. No listener, old stream cancellation, bounded reconnect, issuer isolation and Quit drain. |
| 3 | Standalone service operations below Tauri, local environment and explicit preparation. | E2. Scope checks, dedicated workspace, receipt lookup, uploads, history, decisions and change hints. Remove hosted-only environment assumptions. |
| 4 | Desktop Settings and paired devices. QR, comparison, access controls and device removal. | E1/E3. Consent, denial, pause, revoke and persistence. Validate generated contracts, frontend, native tests and release composition. |

Keep phone UI and final cross-device E1–E7 in phase 5. Do not change
authority based on names, URLs, routing metadata or user-supplied owners.

## Checkpoint

The inner endpoint gates local routes on a fresh channel and enrollment proof.
The approval attempt determines the recovery lane and registration, so a lost
response does not require replaying approval. Hosted creation explicitly rejects
the local environment. The Mac state and local account remain independent of
relay availability. No design delta.

Desktop browser checks cover confirmation, cancellation, pause and removal.
Native tests cover scoped creation and read-only recovery. The shared changes
passed Swift tests, simulator release and unsigned archive checks. The final
phone journey, physical device qualification and production ingress remain
open. Per owner sequencing, collect reviews after publishing the full stack.
