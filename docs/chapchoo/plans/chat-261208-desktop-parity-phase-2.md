---
title: "Standalone Chat Parity Phase 2 Conversation Operations"
created: 2026-12-08
tags: [chat, desktop, plan]
---

# Phase Execution Plan

- Phase: 2. Standalone conversation operations.
- Branch/base: `codex/desktop-chat-operations` → `codex/desktop-chat-parity`.
- PR boundary: local Chat data and controls for the portable workspace.
- Inputs: [approved Design revision 1](../design/chat-261208-desktop-parity.md), the shared workspace from phase 1, and the current local host and database.
- Deliverables: owner-scoped receipt, input, work, record and question reads; exact action results and recovery; model and runtime setup projections; effective system prompt evidence.
- Non-goals: file transfer, file opening, and production Chat cutover.
- Interfaces: the local host lends its existing `LocalOwner` to the Store and services. App-owned Tauri commands accept typed scopes and actions, keep decimal integers exact, and return bounded fields and chunks. The TypeScript adapter populates the portable Chat contract. Hosted owner admission and network entry points remain active.
- Approved Design mechanisms: M2, M3, M4.
- Authority references: `chat-261208/REQ-2`, `chat-261208/REQ-3`, `chat-261208/ADR-D2`, and the [conversation storage](../spec/domain/conversation-storage.md) and [native harness](../spec/domain/native-harness.md) Specs.
- Design delta: None.
- Removal obligations: None in phase 2. Replace the old desktop Chat call sites and remove their narrower command shapes with the renderer in phase 4.
- Absence verification: new commands require the host owner and do not accept a browser-supplied identity. Observation reads do not start Codex or dispatch input. Local permission mode follows harness capabilities.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Owner admission | Primary agent | Rust persistence conversation operations and service facade | Existing `LocalOwner` | Same scoped transaction for both owners | SQLite local caller tests and existing database and RPC parity checks |
| Native commands | Primary agent | Desktop Rust Standalone conversation modules and invoke registration | Owner admission | Typed projection, bounded chunks and exact mutation commands | Native command and real Codex fixture checks |
| Portable reads and desktop adapter | Primary agent | Web Core conversation readers and desktop TypeScript transport | Shared Chat contract and command DTOs | Reads and action results usable by the shared workspace | TypeScript build, exact cursor/receipt tests, Web reference regression checks |

- Integration order: Store admission, service facade, desktop command and projection, TypeScript transport, integrated validation.
- Independent reviewer: `chat_presentation_research` on the stable integrated diff.
- Final validation: root-owned Rust quality, relevant SQLite and hosted tests, native command and Codex smoke, and TypeScript checks for both applications. Use disposable app data.
- Scope-drift check: test read-only operations under a real local owner, deny crossed Agent or source scopes, and preserve request identity through lost responses and retry. Defer attachments and the new production view until their owning phases.
- Context checkpoint: record which adapters and operations are available, tested rejection and recovery cases, and remaining file and cutover prerequisites.

## Delivery checkpoint

The desktop adapter now reads the same receipt, activity, and history
projections as the hosted browser. Local conversation and operation scopes use
the installation owner. Tauri decimal strings preserve receipt order, field
cursors, and typed form integers. The older renderer remains the production
entry point until phase 4.

The managed Codex smoke verified independent replies, native approval,
cross-Agent read rejection, and request recovery before and after publication.
The Web and Web Core unit suites passed 50 and 169 tests, and all 164 Web Chat
component tests passed. A strict-script bundle run covered a receipt cursor
above JavaScript's safe integer range and the minimum signed 64-bit form
answer. The workspace Rust checks and Node/Rust interoperability passed with
disposable SQLite and PostgreSQL fixtures.

Review identified ordering and identity races. The first model save now
checks unresolved handoffs on the applied Agent execution. Local failed-input
deletion verifies the selected input ID in the existing scope transaction.
Both races are covered in the Standalone store fixture. The model ordering
tests also passed for hosted SQLite and PostgreSQL after the correction.
