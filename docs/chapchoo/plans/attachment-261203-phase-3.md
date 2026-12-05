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
- Checkpoint: the Hosted application fixture uses the compiled Connector, private TLS RustFS and a modeled App Server. Report stock Codex and real provider fault evidence separately; do not infer either from the modeled run. Keep attachment admission off by default.

## Product review and qualification

- First upload resolves the exact private conversation without accepting input or
  waking the Computer; subsequent members and Send use the returned identity.
  An ambiguous Send is checked by the original request and does not replay or
  re-upload. A missing lookup is not proof of rejection.
- Ordered waiting and failed attachments can read settled saved previews under
  exact input ownership, not Computer originals. Receipt reads use independent
  preview and original checks. Confirmed absence stays distinct from denial or
  temporary failure. The Chat boundary distinguishes per-file, aggregate and
  count limits from capacity errors.
- Focused SQLite and PostgreSQL tests cover ordered retained metadata, the saved
  preview and rejection of wrong input and owner scopes. Playwright covers the
  first and existing conversation cases, exact lost-ack lookup, an input preview
  without original network access, and explicit receipt download.
- The Hosted integration separately waits for the exact queue-owned Start and
  ready successor execution, then applies the original 45-second delivery
  budget. It passed with the modeled App Server normally, after a disposable
  RustFS restart between Upload and Send, after replacing the stopped
  Computer's Provider before Send, and after accepting Send while the Provider
  was disconnected. The latter had one retained acceptance before reconnect;
  all passing runs used the original upload IDs and confirmed attributed
  delivery, ordered bytes, Agent publication and original reads. This does not
  explain every earlier failure or change any production timeout or retry.
- Pinned real RustFS and SQLite cover an intentionally lost versioned PUT
  response and, separately, the death of an uploader process after a successful
  PUT response reaches the SDK interceptor but before deserialization. After
  the child is killed and reaped, a different process reopens the database.
  After Agent removal three settled versions retire; both uncertain `PutMayRun`
  entries and their exact bytes remain, with no extra version or delete marker.
  This does not exercise post-deadline expiry, server-side RustFS failure during
  a mutation, or a whole-backend restart. Independent review confirmed this scope.
- Official Codex 0.171.0 passed direct `start` and same-turn `steer` byte reads
  when the existing Full Access preset was selected. The Docker security profile
  and permission defaults are unchanged. This is not evidence for
  `workspace-write` or a substitute for testing the actual Connector.
- Storage location changes remain prohibited for populated namespaces until exact
  version remapping and the real provider cutover procedure are implemented and
  qualified. This is not a claim that the approved cutover or both execution
  profiles have shipped.
