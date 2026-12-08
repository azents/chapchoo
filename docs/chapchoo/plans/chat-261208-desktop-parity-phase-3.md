---
title: "Standalone Chat Parity Phase 3 File Exchange"
created: 2026-12-08
tags: [chat, desktop, plan]
---

# Phase Execution Plan

- Phase: 3. Standalone attachments.
- Branch/base: `codex/desktop-chat-attachments` → `codex/desktop-chat-operations`.
- PR boundary: native Chat file selection, transfer, preview, and original access for the existing Standalone owner.
- Inputs: [approved Design revision 1](../design/chat-261208-desktop-parity.md), phases 1 and 2, the existing filesystem byte store, attachment staging and publication, and qualified macOS descriptor evidence.
- Deliverables: bounded local uploads and derivatives, exact attached Send and Retry, Connector pickup and publication, retained preview reads and path-bound original probe and actions.
- Non-goals: production Chat cutover and hosted UI changes outside the shared file adapter.
- Interfaces: scoped Tauri file operations, the common AttachmentAccess interface, existing internal Connector staging and tool transport, and descriptor-only APFS evidence from the packaged macOS helper.
- Approved Design mechanisms: M5 and M6.
- Authority references: `chat-261208/REQ-4`, `chat-261208/ADR-D3`, and [accepted attachment exchange decisions](../adr/attachment-261203-chat-file-exchange.md), including `attachment-261203/ADR-D6`.
- Design delta: None.
- Removal obligations: replace the text-only local attachment composition where qualified. The production renderer changes with phase 4.
- Absence verification: no browser path authorizes workspace reads. Pending uploads and retained previews cannot be used as original references. The helper receives authorized descriptors and does not keep running across App operations.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Local attachment admission | Primary agent | Store attachment operations and local filesystem services | Installation and conversation ownership | Exact upload, preview, and message binding under LocalOwner | Private scope and interruption tests, SQLite and hosted regressions |
| Connector composition and identity | Primary agent | Standalone Host, Connector, macOS bundle helper | Local byte store and native workspace | Verified input staging and qualified original publication | Managed Codex file fixture and descriptor proof |
| File actions | Primary agent | Desktop Rust IPC and shared Chat file adapter | Retained metadata and qualified workspace | Native file picker, bounded preview and scoped open/save | Browser and native file controls, original availability and replacement checks |

- Integration order: owner admission, local input and tool composition, descriptor qualification, preview and original actions, shared file controls.
- Independent reviewer: `chat_presentation_research` on the stable integrated diff.
- Final validation: preserve hosted storage and UI checks, exercise local uploads and publication with disposable data, and verify the helper in the macOS bundle before advertising qualified original access.
- Scope-drift check: retain exact limits and operation targets, keep pending and saved previews separate from originals, keep unsupported files or filesystems unavailable, and defer the production workspace switch to phase 4.
- Context checkpoint: record local storage and native effect evidence, changes to the file adapter, release-profile identity properties, remaining app integration, and any unqualified edge cases.

## Integrated checkpoint

- The local owner reserves and explicitly finishes bounded uploads. The existing queue binds the exact ordered set to the input. Each Agent's current Connector stages the bytes and acknowledges native pickup.
- The retained pickup supplies the exact inserted native message ID after the input leaves the queue. The local byte store keeps saved previews separate from the workspace originals.
- The signed native release helper reads APFS evidence from open descriptors. An installed Apple Silicon bundle on macOS 27.2.1 preserved identity on edit and rename and distinguished a replacement with identical bytes. The bundled helper targets macOS 14.0.
- The managed Codex fixture covered overlapping replies, uploaded and published files, full and empty cancelled uploads, rejection of a truncated raster, retained pickup, cross-Agent denial, replacement and symlinks, and original access after reopening and separately losing the preview. The same script passed native approval and Stop.
- Five browser attachment scenarios passed, including a retryable native save failure that returned the serialized IPC code. The same tests retain the Web attachment affordances.
- The independent reviewer cleared all five findings on re-review. The review checked separate namespace locks, post-lock write ownership, explicit completion, raster rejection, and retry after a failed destination.
- The production cutover and removal of the narrow desktop Chat remain assigned to phase 4.
- Design delta: None.
