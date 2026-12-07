---
title: "Standalone Implementation Plan"
created: 2026-12-08
tags: [desktop, standalone, macos, plans]
---

# Standalone Implementation Plan

- [Requirements](../requirements/standalone-261207-first-local-agent.md)
- [ADR](../adr/standalone-261207-first-local-agent.md)
- [Approved Design revision 1](../design/standalone-261207-first-local-agent.md#design-approval)
- Approved mechanism IDs: M1–M9, with authority in the approved Design.
- Implementation and validation owner: primary agent.
- Independent reviewer for all phases: `/root/standalone_reviewer`.
- Design delta: `None`.

| Phase | Mechanisms | Boundary and dependencies | Verification |
| --- | --- | --- | --- |
| 1. macOS native build and Codex supply | M6, M7, M9 | Safe exclusive project publication, portable SQLite preparation, and macOS-compatible selection and verification of the Codex executable. Shared Rust harness and preparation boundaries. | Locked Rust quality checks, project publication, SQLite preparation and native RPC, pinned release and local binary qualification. |
| 2. Local installation and Agent authority | M2, M3, M4, M5 | Stable local identity and Computer, SQLite bootstrap, Keychain integration surface, idempotent Agent workspace preparation, per-Agent execution and Connector routing. Owns the existing Local Computer-only lookup replacement. | Populated migration parity, concurrent local routes, exact credential and revocation fences, save interruption and relaunch. |
| 3. Native Connector and application composition | M1, M4, M5, M6, M7, M8 | Build on phases 1–2. Compose native process supervision, Connector lifecycle, embedded typed services and desktop IPC. Keep Linux physical ownership in its platform path. | Mac process retirement, official App Server protocol, two local Connector isolation and approval routing. |
| 4. Standalone user journey and acceptance | M1, M3, M6, M8, M9 | Build on phases 1–3. Replace the greeting and its test with the Agent list, creation and connection flow, runtime setting and conversation. Verify actual ARM64 app and promote living specs. | Desktop quality checks, artifact smoke, packaged E2E with an isolated fixture, and live verification with approved model connections. |

Phase PRs stack in this order and require integration and independent review.
Use the published release and synthetic matching credentials for deterministic
tests. Live model verification and authorized distribution-signed upgrade
checks follow the approved Design's acceptance plan. Keep the product branch
and PRs reviewable. Promote the owning living specs and remove execution plans
after the implemented snapshot and verification are recorded.
