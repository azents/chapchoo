---
title: "Delegated Work Sessions Implementation Plan"
created: 2027-01-02
tags: [sessions, agents, tasks]
---

# Delegated Work Sessions Implementation Plan

- Scope: [Requirements](../requirements/sessions-270101-delegated-work-sessions.md), [decisions](../adr/sessions-270101-delegated-work-sessions.md) and [approved Design](../design/sessions-270101-delegated-work-sessions.md) revision 1, M1–M12.
- Design delta: None
- Implementation, integration and verification owner: primary agent.
- Independent reviewer: `delegated_sessions_reviewer`, read-only for the integrated stack. Review and GitHub CI checks follow publication of the full PR series.

| Phase | Approved scope | Dependency and integration boundary |
| --- | --- | --- |
| 1. Session foundation | M1, M2, M7, M10, M12 | Add private Task-linked storage and scoped Store operations. Preserve current conversation selection and existing data. |
| 2. Codex execution | M2–M4, M7–M9, M12 | Use the scoped identities for runtime, capture, approval and interruption. Replace the single worker root, capture source and tracked Mac child assumptions. |
| 3. Delegation and supervision | M1, M4, M6, M8–M12 | Connect session operations to main tools, internal inbox, admission, stop and recovery. Exercise restart and receipt boundaries. |
| 4. Owner experience | M5, M7–M10, M12 | Add the owner RPCs and connect Task detail, history, direct input, limit, approval and stop across Web, macOS and iOS. Complete E2E and mixed-version checks, then promote Specs and remove these plans. |

Use both PostgreSQL and SQLite for storage checks. Use deterministic Codex
fixtures and explicit barriers for concurrent turns, approval targeting,
restarts and failure boundaries. Test the primary owner flow with the three
clients. Live Codex tests require a supported build and independent test
credential. Do not copy runtime data or user credentials.

Publish the complete stack before inspecting GitHub CI and reviews. At each
phase record validation results, boundary changes, removal evidence and
remaining work. Keep supported routes unavailable until runtime and approval
evidence meets the Design. Follow project approvals for merge and deployment.
