---
title: "Chat File Exchange Phase 3 Execution Plan"
created: 2026-12-04
tags: [conversation, attachments]
---

# Chat File Exchange Phase 3 Execution Plan

- Branch/base: `feat/chat-file-exchange-product` → `feat/chat-file-exchange-backend` (draft #179, initially `d01e1a7`).
- Boundary: complete private reads, Chat and Admin surfaces, Hosted operation and qualification. Reuse independently implemented submission, publication, retirement and Computer authority.
- Authority: [REQ-1–7](../requirements/attachment-261203-chat-file-exchange.md), [ADR-D1–D11](../adr/attachment-261203-chat-file-exchange.md), [approved Design Revision 1](../design/attachment-261203-chat-file-exchange.md#design-approval). M7–M13, M16, M17; Hosted qualification of M1–M17. Owning Specs: [Chat](../spec/domain/conversation-web.md), [storage](../spec/domain/conversation-storage.md), [peer delivery](../spec/domain/peer-delivery.md), [deployment](../spec/domain/deployment.md).
- Design delta: none for the common contracts and Hosted mechanisms implemented here. The existing profile-scope delta is recorded in the [implementation plan](attachment-261203-implementation.md); do not mark both profiles implemented. Standalone is future work.
- Interfaces: ordered receipt attachment summaries, exact private preview and original scopes, current route and descriptor identity for originals, safe private HTTP content, existing attached Send, existing Admin policy ownership.
- Non-goals and removal obligations: no replacement of text Chat, no generic file proxy or public URLs, no original refresh or version history, no automatic start on reads, no deployment or merge without approval. No existing path removed; verify text-only startup and receipts without attachment storage.

| Workstream | Owner | Owned paths | Output and validation |
| --- | --- | --- | --- |
| Private reads | Primary agent | `rust/`, `proto/`, generated RPC | Owner-scoped metadata and preview reads; exact live Connector and one opened descriptor per original stream; both DBs, negative authority and identity tests |
| Chat | Primary agent | `typescript/apps/web/` | Bounded uploads, one ordered Send, receipt cards and dialog, independent preview and original readiness, private content routes; web checks and browser round trip |
| Admin and Hosted composition | Primary agent | `typescript/apps/admin-web/`, chart, runtime configuration | Typed limits and operator-owned S3 configuration; activation independent from storage availability, text-only baseline and documented cutover using settled ownership |
| Validation and Specs | Primary agent | `testenv/`, integration/E2E, `docs/chapchoo/spec/` | Core Hosted acceptance, fault tests, exact latest CI and independent review; promote only verified decisions |

- Order: scoped metadata and reads → Chat wiring → Admin and Hosted settings → integrated checks and review. Open this stacked PR without merging any phase; check exact heads once the stack is open.
- Reviewer: `/root/chat-file-exchange-reviewer`, read-only on the stable integrated diff.
- Checkpoint: prior real Hosted application fixture proved stopped-Cloud wake, ordered pickup and Agent `send` through a modeled App Server. No stock Codex sandbox file-read or live provider mutation-fault proof. Do not weaken sandbox, TLS, identity or settlement to obtain a passing fixture; keep incomplete paths off in production.
