---
title: "Independent Chat delivery phase 1"
created: 2026-12-31
tags: [chat, delivery]
---

# Phase Execution Plan

- Phase: 1. Request keys
- Branch/base: `feat/chat-delivery-store` → `design/chat-delivery-lifecycle`
- Inputs: Design revision 1 and its exact M1–M10 approval.
- Authority: REQ-6 and ADR-D1, D5.
- Approved mechanisms: Request-key retention from M1 and the legacy key fence from M9.
- Design delta: None
- Deliverables: Conversation-scoped keys reserved atomically with new
  outgoing rows and retained independently through removal and delivery.
- Integration: Backfill retained inputs and receipts, then fence queue inserts
  without the corresponding reservation before using the shared Store writer.
- Removal: Eliminate reuse of accepted keys whose outgoing rows are gone.
- Absence verification: Exercise replay after deletion, legitimate identical
  content under fresh keys, and receipt migration with an ambiguous legacy key.
- Independent review: `/root/delivery_reviewer` reviews the stable integrated diff.

| Workstream | Owner | Paths | Dependency | Evidence |
| --- | --- | --- | --- | --- |
| Identity and preservation | Primary agent | Persistence migrations and Store input operations | Existing owner locks and receipt ordering | SQLite and PostgreSQL migration and replay fixtures |

Use the managed Cargo cache and two compile jobs, one test worker. Run the
Store conversation and migration contracts on both engines. Compare completed
removals and changed contracts against the approved Design before opening the
phase PR.

## Checkpoint

Work starts from `bf912727` and `60c7beda`. Request-key retention is the
first Store checkpoint. New-epoch admission, evidence and receipt contracts
follow in phase 2. Producer and client activation follow in phases 3 and 4.

On macOS with isolated PostgreSQL, the `chapchoo-persistence` conversations
suite passed 53 tests. The remaining ignored case is a subprocess entry
point. Regression coverage includes conflicted historical keys, downgrade
refusal after removal, and separate acceptance for identical content.
Rust formatting, document metadata and whitespace checks passed.
