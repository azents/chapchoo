---
title: "Standalone Phase 1 Native Runtime Plan"
created: 2026-12-08
tags: [desktop, standalone, macos, plans]
---

# Phase Execution Plan

- Phase: `1 — macOS native build and Codex supply`.
- Branch/base: `codex/standalone-native-runtime` → `main`.
- PR boundary: portable project publication and a macOS native Codex supply
  component with separate managed and explicit local modes.
- Inputs: [approved Standalone Design](../design/standalone-261207-first-local-agent.md),
  existing pinned Apple Silicon release and harness contracts.
- Deliverables: Rust harness builds on macOS and the supply component
  qualifies a pinned managed release or an explicit compatible local binary.
- Non-goals: native process retirement, Connector and DB routing, and desktop UI.
- Interfaces: existing `HarnessSupply` choice, explicit app-owned runtime
  cache path, and a release-validated executable for the upcoming macOS native
  owner. Existing Linux native preparation callers keep their current contract.
- Approved Design mechanisms: `M6`, `M7`, `M9`.
- Authority references: `REQ-4`, `ADR-D5`, `ADR-D6`, and
  [native storage and supply](../spec/domain/native-harness.md#storage-preparation-and-applied-supply).
  For preparation portability, use `REQ-1`, `REQ-6`, `ADR-D3`, and the existing
  [preparation contract](../spec/domain/account-storage.md#preparation-binding-and-readiness).
- Design delta: `None`.
- Removal obligations: use a portable equivalent to the private exclusive
  rename. The Desktop runtime ownership replacement remains assigned to phase 3.
- Absence verification: the reusable harness compiles on macOS with the shared
  project publication path selected. The local supply never enters Linux Node
  and ACP preparation.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| File publication | Primary agent | `rust/crates/harness/src/project.rs`, Rust manifests and lock, and the dependency boundary in `scripts/check-rust.sh` | Existing project storage contract | Safe exclusive rename on Linux and macOS | Build and project publication tests |
| Native acquisition | Primary agent | `rust/crates/harness/src/preparation/`, harness public exports | Accepted Codex supply contract | Verified managed release and absolute local binary | Positive and negative fixture cases, exact pinned release qualification |
| Backend build parity | Primary agent | `rust/apps/chapchoo/src/connector/hosted_identity.rs`, `scripts/tests/test_rust_tooling.py` | Existing Linux-only hosted identity observation and Rust validation | Compile the Docker witness variant for its Linux consumer and cross-platform tests. Use one portable `printenv` lookup per variable in the debug-profile test. | Workspace Clippy, witness tests and Rust tooling tests on macOS |
| SQLite preparation parity | Primary agent | `rust/crates/persistence/src/preparation.rs`, `rust/crates/persistence/tests/preparation.rs` | Existing preparation lock and migration transaction | Keep macOS advisory locking off the SQLite inode and out of read-only readiness | Preparation and lock collision tests, live RPC fixture |

- Integration order: portable publication, macOS supply, focused validation.
- Independent review: `/root/standalone_reviewer`, read-only after the complete
  phase diff is stable. Primary agent resolves findings and reruns checks.
- Final validation: locked formatting, Clippy and relevant harness tests on Mac,
  official asset identity and compatibility checks, documentation metadata and
  semantic review against the native harness evidence boundary.
- Scope-drift check: match M6/M7 and macOS preparation under M9, preserving Linux
  runtime and database-lock behavior.
- Context checkpoint: portable publication and the Apple Silicon supply library
  are implemented. The release receipt and directory tree are durable before
  publication. The qualified Local Codex launcher's controlled PATH is passed to
  its caller. Independent review cleared both changes. Workspace Clippy passed.
  The Mac harness suite passed 127 tests including the authenticated release
  archive and the revised supply tests passed again after review. Native SQLite
  tests covered prepared and unbound databases and collision through an alias
  with the durable sidecar lock. The desktop composition and product journey
  remain assigned to phases 2–4.
