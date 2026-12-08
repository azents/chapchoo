---
title: "Standalone Phase 2 Local Installation and Agent Authority"
created: 2026-12-08
tags: [desktop, standalone, macos, plans]
---

# Phase Execution Plan

- Phase: 2. Local installation and Agent authority
- Branch/base: `codex/standalone-local-authority` → `codex/standalone-native-runtime`
- PR boundary: Durable personal owner, shared Mac, recoverable Agent creation, and separate current execution and Connector authority per Local Agent.
- Inputs: Native runtime and SQLite preparation from phase 1.
- Deliverables: A reopened installation returns the same local owner, personal space and Local Computer. Each saved Agent has a ready workspace and its selected model connection. Two Agents can retain independent current executions, sessions and routes on the shared Computer.
- Later phases: macOS Keychain and Tauri host composition, physical process lifecycle, desktop commands and presentation.
- Interfaces: The Rust host admits a local owner from a prepared SQLite installation. Agent creation accepts a typed local owner and save request. Execution resolves by Agent for Local and by Computer for Cloud. Route operations use the exact admitted session and connection. The host supplies trusted installation key material through existing preparation.
- Approved mechanisms: M2, M3, M4, M5.
- Authority references: [Requirements](../requirements/standalone-261207-first-local-agent.md), [ADR](../adr/standalone-261207-first-local-agent.md), [Design revision 1](../design/standalone-261207-first-local-agent.md#design-authority), [Account Storage](../spec/domain/account-storage.md), [Backend Authentication](../spec/domain/backend-authentication.md), and [Conversation Storage](../spec/domain/conversation-storage.md).
- Design delta: `None`.
- Removal obligations: Remove Computer-only current execution and route authority from Local Connector operations.
- Absence verification: Exercise two routes on one Local Computer and check that stale, cross-Agent and retired execution credentials fail before they can change Agent B or the replacement execution. Run the Cloud lifecycle regression tests.

| Workstream | Owner | Paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Installation admission | Primary agent | Persistence migrations, preparation, account identity and installation module | Phase 1 | Local User with absent sign-in credentials, durable personal context, one Mac and saved runtime selection | Populated migration, wrong root and session admission regression, and reopen tests |
| Agent save | Primary agent | Persistence Agent and workspace operations, shared credential selection and service adapters | Installation admission | Owner-bound Agent receipt, initial selection, workspace intent, readiness and interrupted recovery | Exact replay, conflicting replay, missing connection, recoverable staging and workspace isolation checks |
| Execution and routing | Primary agent | Persistence execution, Connector directory, applied credentials and conversation authority. Shared service and RPC Control registry and startup scheduler | Installation admission and Agent save | Agent-scoped current execution and exact session route, with the Cloud current binding retained | Across Agent A and B, exercise activation, refresh, withdrawal, stale reports, and credential material delivery. Run affected existing RPC, conversation and Cloud tests. |
| Integration and review | Primary agent | Tests and owning live Specs | Completed workstreams | Integrated phase evidence and accurate scope | Locked workspace checks and independent read-only review |

- Integration order: Identity admission, Agent save, current execution and route, credential and conversation consumers, then touched live Specs.
- Independent review: `/root/standalone_reviewer`, requested by the primary agent after full integrated validation.
- Final validation: Mac SQLite and isolated PostgreSQL migration and authority tests, Rust format and lint, and generated RPC contract and interoperability checks when affected. The primary agent owns execution and evidence.
- Scope-drift check: Check the four assigned mechanism IDs and absence of Computer-only Local paths. Existing account credentials, Cloud callers and the physical macOS composition remain at their designated authorities.
- Context checkpoint: Record the current phase evidence and remaining desktop host and user journey work before opening the PR.

## Validation checkpoint

- The Apple Silicon workspace passed `scripts/check-rust.sh` with disposable
  SQLite and PostgreSQL environments, including 650 passing Rust tests and
  48 passing conversation tests. Historical migration fixtures verify both
  populated upgrades and refusal to discard current Local execution authority.
- The Standalone tests verify installation recovery, resumable workspace save,
  independent Agent routes, scoped credential material, queued input
  qualification, and claim recovery before a possible effect.
- The next phase composes these interfaces into the macOS host and verifies the
  actual Codex process, private desktop operation path, and shutdown.
