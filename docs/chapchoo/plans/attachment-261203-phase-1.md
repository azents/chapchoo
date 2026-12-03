---
title: "Chat File Exchange Phase 1 Execution Plan"
created: 2026-12-04
tags: [conversation, attachments, persistence]
---

## Phase Execution Plan

- Phase: 1 — Persistence foundation
- Branch/base: `feat/chat-file-exchange-foundation` → `main` (`782620a4`)
- PR boundary: testable metadata and installation policy foundation, no attachment activation
- Inputs: [implementation plan](attachment-261203-implementation.md) and [approved Design Revision 1](../design/attachment-261203-chat-file-exchange.md#design-approval)
- Deliverables: additive SQLite and PostgreSQL schema for ordered/scope-bound ownership, independent pending/preview objects and exact retirement; typed policy with current defaults, checks and Admin-guarded persistence methods; regression coverage including cascade removal and rollback
- Non-goals: no browser, ingress, store calls, cleanup worker, external APIs, native changes, receipt mutations outside metadata migrations, product activation or deployment
- Interfaces: repository-owned DB transactions, private typed IDs, metadata-only storage, durable retirement independent of the owning conversation, Admin authorization using existing verified sessions
- Approved Design mechanisms: M9, M10, M13, M15, M17 (persistence portions)
- Authority references: `attachment-261203/REQ-1`, `REQ-2`, `REQ-3`, `REQ-5`, `REQ-6`, `REQ-7`; `attachment-261203/ADR-D1`, `ADR-D7`, `ADR-D9`, `ADR-D10`; [existing settings pattern](../spec/domain/display-settings.md), [Chat ownership](../spec/domain/conversation-storage.md)
- Design delta: `None`
- Removal obligations: none; do not change existing text receipts, queue, authorization or power behavior
- Absence verification: both migrations add metadata and defaults only, no original or preview bodies, no external deletion or exposed attachment endpoint

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Limits | Primary agent | `rust/crates/domain/src/`; `rust/crates/persistence/src/attachment_limits.rs`, module export and focused policy tests | Existing verified sessions and DB transactions | Typed positive limits/defaults, checked set validation, atomic Admin settings persistence | Domain and real engine authorization/default tests |
| Metadata and retirement | Primary agent | Matched `rust/crates/persistence/migrations/{postgres,sqlite}` additions and focused schema tests | Existing conversation/input and receipt identities | Exact private scoped ownership and cascade-safe retirement bookkeeping | Migration parity, rollback, failed-item and conversation/Agent cascade fixtures |

- Integration order: migration shape → typed policy and Store operations → focused engine tests → scope review → independent review.
- Independent review: `/root/chat-file-exchange-reviewer`, read-only on the stable integrated diff.
- Final validation: root-owned focused Cargo tests with disposable PostgreSQL, affected formatting/lint, document validator, no unapproved entry points or modes.
- Scope-drift check: no physical store I/O, no authority/path exposure, no new product outcomes, no modifications to previous migrations or approved Design.
- Checkpoint: Migration 40 and the Admin-guarded policy repository are implemented; no endpoint consumes them yet. Both engines preserve exact write evidence through owner removal and rollback, prevent key reissuance and scope changes, and preserve existing text rows on empty-schema downgrade. The independent re-review closed the key-reuse, cross-scope, and replacement findings on code tree `f01e0303`. Local checks passed: domain limit tests (2), conversation/authentication integration tests (42; one pre-existing subprocess-only entry point), affected Clippy and document validation. No current product contract changes in the Chat or Admin Specs. Phase 2 owns live storage, queue binding, native transfer, and Agent publication; no Mac or Hosted release qualification was attempted here.
