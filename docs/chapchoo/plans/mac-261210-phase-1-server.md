---
title: "Mac Agent Execution Host Phase 1 Execution Plan"
created: 2026-12-10
tags: [macos, execution, planning]
---

# Phase Execution Plan

- Phase: 1. Server assignment and Connector authority.
- Branch/base: `codex/mac-agent-execution-host` → `origin/main`.
- PR boundary: server contracts and persistence for assigning an Agent to an account-owned Mac.
- Inputs: approved Design revision 1 and the existing Local Agent slot, Cloud Create and Connector contracts.
- Deliverables: typed creation target, durable same-Mac binding, exact creation and workspace result, account- and execution-scoped Connector bootstrap and withdrawal.
- Non-goals: desktop controls or runtime, offline Send, hosted file transfer.
- Interfaces: signed-in Client calls supply Mac continuity proof. Control accepts existing execution-scoped Connector traffic. Server writes bind account, Computer, Agent and execution under exact current authority.
- Approved Design mechanisms: M1–M4 (server relationships and admission only).
- Authority references: REQ-1 through REQ-3, ADR-D1 through ADR-D3, D4 and the shared identity/Connector Specs.
- Design delta: None.
- Removal obligations: replace Provider-only creation input with the typed environment target.
- Absence verification: generated and existing Cloud callers use the common typed environment contract. Mac assigns an existing Computer rather than bootstrapping a Provider.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Data and transactions | Primary agent | persistence, migrations, domain | current SQLite/PostgreSQL schema | stable assignment, creation receipt and workspace intent, exact grants | both database dialects and populated migration |
| RPC and generated surfaces | Primary agent | proto, service, rpc, RPC consumers | data transactions | typed creation and admission, normal Cloud callers | generated consistency and private RPC tests |
| Current behavior documentation | Primary agent | owning Spec pages | integrated server behavior | current relationships and limits | docs validator and semantic link check |

- Integration order: shared contract, database operations, service/RPC, generated callers, tests and Spec.
- Independent review: `/root/mac_feature_reviewer` reviews the stable complete integrated diff, read-only. Primary agent resolves findings and runs checks.
- Final validation: migration/store contract tests, RPC-generation check, Rust and changed frontend consumers.
- Scope-drift check: shared Local Computer and private Agent slots only. Cloud provisioning, Standalone composition and current Client behavior stay supported.
- Context checkpoint: record applied schema, scoped credentials, changed callers, validation and Phase 2 dependency after integrated review.

The server persists the Mac, Agent workspace intent and exact account-bound
execution reservation. Cloud creation keeps its existing wire tag. Assignments
and execution ownership are independent per Agent. Release and replacement
withdraw only the exact grant. A released reservation cannot be replayed.

SQLite and disposable PostgreSQL schema, Computer, and Team regressions passed.
Standalone regressions, the SQLite RPC authority fixture, the shortened-key
refresh test, focused Clippy, generated contracts, frontend checks, and 12
desktop browser tests passed. The independent reviewer rechecked reservation
replay and key expiry after correction. Phase 2 consumes the new Client
methods and provides the native creation and lifecycle path.
