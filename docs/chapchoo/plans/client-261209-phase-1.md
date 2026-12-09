---
title: "Desktop Server Connections Phase 1"
created: 2026-12-09
tags: [desktop, client, implementation]
---

# Phase Execution Plan

- Phase: 1 of 3, verify published Client destinations.
- Branch/base: `codex/desktop-client-discovery` → `main`.
- PR boundary: approved snapshots, published General Web discovery descriptor,
  and the credential-free validation boundary in the native host.
- Inputs: approved Design revision 1, existing General Web configuration and
  generated Client stubs, and combined or separate operator deployments.
- Deliverables: an operator can publish one explicit Client origin. The native
  host accepts only a matching descriptor and verified Client services.
- Non-goals: session establishment, credential persistence, context switching,
  remote Agent operations, and toolbar changes.
- Interfaces: `GET /api/client/connection`, its independent runtime setting,
  the typed native verified-destination result, and native error categories.
- Approved Design mechanisms: M1, M2.
- Authority references: REQ-2, ADR-D1, ADR-D2 and the existing account transport.
- Design delta: None.
- Removal obligations: None in this phase. The existing Web and Standalone
  entry points remain the current production callers.
- Absence verification: the descriptor does not fall back to an internal
  backend setting, and validation sends no account credentials.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Publication | Primary agent | General Web config and HTTP route, chart and deployment Spec | Existing mounted General Web | Versioned descriptor and runtime configuration | Config/route tests and chart rendering |
| Native verification | Primary agent | macOS desktop Rust client module and invoke registration | Descriptor and generated Client RPC contracts | Bounded discovery and typed reachability | URL and response cases, Client and Admin fixture paths, native compile |

- Integration order: publication, native transport, cross-boundary checks.
- Independent review: `/root/client_phase_reviewer` reviews the stable integrated
  diff read-only at the primary agent's request.
- Final validation: affected frontend format, lint, types, tests and build;
  targeted native tests, format and Clippy; docs metadata and link checks.
- Scope-drift check: publication and verification only. No new public RPC or
  remote session is introduced.
- Context checkpoint: published descriptor and native verification are
  integrated. The same built General Web artifact returned a mounted descriptor
  and an unpublished 503. The Client/Admin listener check, chart contracts,
  frontend checks and targeted native tests passed. Independent review and
  re-review verified the blank publication case and complete RPC deadline.
  Later phases own sessions, navigation, the toolbar and remote workflows.
