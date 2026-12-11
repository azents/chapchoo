---
title: "iOS Client Parity Phase 1 Execution Plan"
created: 2026-12-11
tags: [ios, client, planning]
---

# Phase 1: Installation identity

## Phase Execution Plan

- Phase: 1, Installation identity
- Branch/base: `codex/ios-client-parity` → `main`
- PR boundary: Persist and expose the public installation fingerprint.
- Inputs: The approved Design and the existing Client service group.
- Deliverables: SQLite and PostgreSQL Prepare and readiness support,
  anonymous Client fingerprint RPC, and regenerated repository RPC bindings.
- Non-goals: Native screens and deployment routing.
- Interfaces: A Client-only unary method reads the durable public identifier
  from the prepared database.
- Approved Design mechanisms: M1, M4, M12
- Authority references: REQ-1, REQ-2, D1, D2, and the
  [Design](../design/ios-261211-client-parity.md).
- Design delta: None
- Removal obligations: None.
- Absence verification: Admin and Control routes cannot serve the new RPC.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Identity and readiness | Primary agent | `rust/crates/persistence` | Existing Prepare transactions | Persisted singleton | Both database adapters |
| Client RPC | Primary agent | `proto/chapchoo`, `rust/crates/rpc`, generated Node client | Identity store | Anonymous typed response | Service group matrix and binding drift check |

- Integration order: Schema and storage, then RPC and generated bindings.
- Independent review: `/root/ios_parity_reviewer`, read-only on the integrated diff.
- Final validation: Persistence, Client registration, binding, and documentation checks.
- Scope-drift check: Preserve the public discovery descriptor and existing deployment routes.
- Context checkpoint: Swift transport and all native Client features follow this PR.
