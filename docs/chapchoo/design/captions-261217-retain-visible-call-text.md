---
title: "Durable Chat Voice Captions"
created: 2026-12-17
tags: [backend, frontend, voice, chat]
document_role: primary
document_type: design
snapshot_id: captions-261217
---

# Durable Chat Voice Captions

## Design Authority

Revision: 1

| ID | Class | Authority | Mechanism |
| --- | --- | --- | --- |
| M1 | decided | ADR-D1; REQ-1, REQ-3 | Validate the bounded correlated Connector response and commit under the same original owner/route/call/execution/source checks as admission, with no browser-provided text. |
| M2 | decided | ADR-D2; REQ-1–3 | Upsert one current speech row per call segment with immutable speaker, Chat receipt ID and shared order on first admission; read the authorized union of speech and ordinary records. No sealing, jobs or replay. |
| M3 | derived | M1, M2; REQ-2 | Render the normal Chat page, not a second caption overlay. Capture bounded voice bodies in the metadata read; reread the latest bounded head instead of verifying a possibly stale recent voice window. Frozen and older paging keep their window contracts. |
| M4 | required | REQ-2 | Indicate speech origin to Chat readers and show plain text under the original role. |
| M5 | derived | M2; REQ-3; Independent chat receipts Spec | Add both database migrations; preserve original receipt and attachment tables. Refuse a downgrade that would delete saved speech. |
| M6 | required | REQ-1–3 | Verify abrupt close, both roles, current text without duplicates, same-chat reads, and denied stale authority using isolated fixtures. |

## Authority and feasibility

Existing voice inspection checks session, current Chat and Agent, tab, original
execution, launch, authentication, source snapshot and native session. Reuse
its locked transaction for speech retention; do not hold locks during network
delivery. An unchanged batch needs no notification. Empty, absent and ended
windows do not delete records. The next authorized current caption may replace
wording; no exact final speech or render acknowledgement is claimed.

The existing receipt allocator supplies stable positions, and the SQL view
leaves message attachments and provenance unchanged. Speech bodies are bounded
and included in the metadata result so concurrent capture cannot corrupt
buffered or streaming pages. A latest reread applies when the client has
already read speech in the recent page. Outside that tail, historical entries
remain available on reentry or older reads. No new interface mode, setting,
revision tracker or Connector upgrade is required. Full fixture readiness
remains a verification obligation, not a rollout claim.

## Removal and Replacement

Replace the Web-only volatile overlay and its caption clearing behavior with
normal receipt rendering (M3); verify by following the poll result, closing
the call, and reopening the same Chat. Keep peer snapshot transport, native
window bounds, private read checks and typed/explicit publication unchanged.

## Test Strategy

Run a focused isolated browser flow with the real owner RPC and persistence
behind an authorized deterministic Connector/native caption fixture. Assert
both speaker entries, an interrupted answer, tab close/reload, no duplicate
after a poll retry, and no new input. Use Postgres and SQLite Store tests for
schema preparation, retained/retired authority, stable IDs and ordering, and
interleaved receipt reads. Use only private disposable fixture state with
synthetic captions; never collect real speech, audio or credentials in failure
logs. Missing prerequisites fail that verification lane; component-only checks
do not count as passing integration. Run normal PR CI.

## Design Approval

Autonomous mode. Delegated decision owner approved revision 1, exact authority
set M1, M2, M3, M4, M5, M6 on 2026-12-17 (KST), including the bounded authoritative
reread, captured body consistency, no revision mechanism, and preserving
downgrade. The scope is caption retention, not deployment or Agent hang-up.
