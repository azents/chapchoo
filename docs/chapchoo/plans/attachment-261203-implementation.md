---
title: "Chat File Exchange Implementation Plan"
created: 2026-12-04
tags: [conversation, attachments]
---

# Chat File Exchange Implementation Plan

- Authority: [REQ-1–7](../requirements/attachment-261203-chat-file-exchange.md), [ADR-D1–D11](../adr/attachment-261203-chat-file-exchange.md), [approved Design Revision 1, M1–M17](../design/attachment-261203-chat-file-exchange.md#design-approval).
- Scope delta from Design Revision 1 (requester clarification, 2026-12-04): this stack implements and qualifies **Distributed Hosted only**. **Standalone is a future capability**, not a second implementation, packaging, or release gate for this stack. Keep the common user/Agent contracts and capability boundaries usable by a future self-contained deployment: isolate Hosted store, volume identity, and runtime composition from common attachment semantics. Do not add speculative Standalone wiring or make Hosted infrastructure a prerequisite of the common contracts. No replacement mechanism is proposed.
- Authority follow-up: REQ-6 and the Revision 1 approval/test matrix still describe both deployments. Reconcile the delivery scope in those records before marking the snapshot implemented; this plan records the scope clarification, not a retroactive edit to that approval. E1 and the Mac portion of I1 are deferred to future Standalone implementation, not counted as passed.
- Owner: primary agent (implementation, integration, validation and review responses). Single independent reviewer: `/root/chat-file-exchange-reviewer` (read-only, each stable integrated phase).
- Stack: from `main` at `782620a4`; open each phase PR before starting the next. Incomplete phases may be published as drafts with the remaining gates listed; independent review is required before readiness. No merge or deployment by this plan.

| Phase | Boundary and dependencies | Approved mechanisms | Validation |
| --- | --- | --- | --- |
| 1 — Persistence foundation | Both DB engines; private attachment ownership/retirement metadata and typed installation policy. Additive with no byte or product endpoint. | M9, M10, M13, M15, M17 (persistence portions) | Owned policy and migration tests, including DB cascades, rollback and exact retirement. |
| 2 — Submission and Computer exchange | Consume the phase 1 schema. Add Chapchoo ingress, deployment store adapters, settlement worker and end-to-end database transactions for intake, explicit Retry, pickup and Agent publication. Extend scoped protocol, Connector and native `start`/`steer` and `send`. No product activation on incomplete paths. | M1–M6, M9, M10, M13–M17 (backend portions) | Atomicity on both DB engines, deterministic dispatch/acknowledgement failures, real byte adapter tests and stock-harness staging validation. |
| 3 — Private reads, product surfaces and qualification | Consume both backend and Computer contracts. Implement separately authorized previews/originals, power-aware browsing, Admin limits and Hosted deployment/cutover composition. Qualify Hosted, promote verified behavior in the owning Specs, and retire temporary plans after verification. | M7–M13, M16, M17 plus Hosted release qualification of M1–M17 | Design E2–E3 and Hosted I1–I3, current Specs, generated-client compatibility and CI. |

Use phase execution plans under this directory for exact paths and interfaces. After each phase record changed interfaces, exact validation and remaining scope, freeze the diff for independent review, and do not advance until the phase PR is open. Review, CI for the exact head, and release evidence are separate.

Existing text and Computer behavior are not removed. Check existing text compatibility, no file bodies in SQL, no second publisher/wake authority, no Hosted local pending mode and no browser/Connector direct store grant. Attachment-bearing traffic cannot activate on a mixed-version path that drops references or cleanup. Use additive migrations, not down migrations to discard data. Storage location changes follow D8; no live multi-store mode.

Use disposable SQLite/PostgreSQL in development. Hosted release verification additionally needs the actual Hosted profile with normal Computer permissions/mounts, isolated browser accounts/Admin, real S3-compatible test storage and an approved harness/model test credential where needed. Mark unavailable prerequisites and evidence separately; do not run against a live installation. Unknown preview failure UX, cancellation and concrete connection recovery are not authorized by the plan. An actual contradiction returns to the appropriate Requirements/ADR review without extrapolating a scope restriction. Keep the corresponding Spec paths current on observable changes; mark Requirements and Design implemented only after scope reconciliation and complete applicable verification.
