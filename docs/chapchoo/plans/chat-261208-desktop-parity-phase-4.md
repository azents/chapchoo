---
title: "Standalone Chat Parity Phase 4 Workspace Cutover"
created: 2026-12-08
tags: [chat, desktop, plan]
---

# Phase Execution Plan

- Phase: 4. Standalone cutover.
- Branch/base: `codex/desktop-chat-parity-cutover` → `codex/desktop-chat-attachments`.
- PR boundary: the production Standalone Agent route renders the shared Chat workspace and uses the exact authorized desktop operations from phases 2 and 3.
- Inputs: [approved Design revision 1](../design/chat-261208-desktop-parity.md), shared Chat package, same Web reference, local Tauri projections/effects/files, installed window shell, and phase 3 native and browser results.
- Deliverables: shared Agent header, transcript, composer, work, Activity, History, typed questions, model and permission picker, Codex runtime setup, system prompt, and file UI under the native shell. The selected Agent can send, recover, inspect, stop, and share files from existing SQLite data.
- Non-goals: account or Team flows, remote server and Computer controls in Standalone, redesigning the Web reference, or distribution deployment.
- Interfaces: the shared Chat renderer and design-system primitives, transport-injected message and conversation readers, exact local Tauri operations and scoped file callbacks, current Agent navigation, and existing native close/quit behavior.
- Approved Design mechanisms: M1, M2, M3, M4, M5, M6.
- Authority references: [confirmed Requirements](../requirements/chat-261208-desktop-parity.md), [accepted ADR](../adr/chat-261208-desktop-parity.md), and [General Web Chat](../spec/domain/conversation-web.md).
- Design delta: None.
- Removal obligations: retire the independent AgentConversation renderer and styles, legacy narrow chat DTOs and invokes, and isolated expectations superseded by the shared workspace.
- Absence verification: production Agent navigation mounts shared Chat, retired invokes have no registrations or callers, and an existing Standalone conversation and workspace reopen on the new path.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Shared reading and interaction | Primary agent | Chat package portable hooks and General Web adapters | Portable projections and shared renderer | Equivalent owner-guarded latest and older regions, work, question and receipt presentation | Existing Web component tests and exact-cursor regressions |
| Native production composition | Primary agent | Desktop App shell, Chat adapter/controller, native IPC | Shared reader and existing authorized local operations | Native Chat with file picker, approvals, explicit recovery, model and effective prompt, and saved versus applied Codex source | Native integration and desktop browser fixtures, matching view captures |
| Cutover and verification | Primary agent | Retired renderer and commands, package and installation checks, current Specs | Both compositions and existing persisted data | Verified installed Chat with retained data and documented behavior | Installed build, native window and sign-off checks, paired UI fixtures, shared and native quality gates |

- Integration order: expose shared readers and interaction contracts, mount the complete desktop composition, remove superseded code, validate the installed application, promote current Specs, and clean phase plans.
- Independent reviewer: `chat_presentation_research` provides read-only review of the stable integrated phase. The primary agent resolves findings and owns validation.
- Final validation: check equivalent renderer behavior in matching Web and desktop fixture dimensions and display settings, run the existing Web and native Codex matrices, and verify the signed installed desktop bundle with usable project data fixtures.
- Scope-drift check: compare workspace effects and presentation to each approved mechanism and preserve platform-owned window, portability, workspace authority, native approvals, and UI boundaries.
- Context checkpoint: record removal evidence, exact commands and runtime results, verified installation, outstanding prerequisites as applicable, and the Specs linked by the shipped behavior.

## Validation checkpoint

- The shared Chat component suite passed 165 cases. Web and Web Core unit suites passed 50 and 169 cases. Both frontend builds and the touched TypeScript quality checks passed.
- The desktop Vite preview passed eight production-composition cases using scoped IPC fixtures. They cover Agent switching, approval, exact Stop during transcript failure, lost Send receipt recovery, confirmed rejection, resume, and Activity, History and model and runtime settings.
- Both Apple Silicon managed Codex cases passed using the loopback Responses fixture and separate per-Agent Connectors. The cases cover attachment exchange, reopened data, overlapping work, native approval and exact-work Stop. The independent reviewer cleared the three cutover findings after corrections.
- The local arm64 bundle passed checksum and signature verification and was installed. Its signed APFS identity helper distinguished in-place edits and renames from same-byte replacement. The installed window launched and macOS requested authorization for the installation Keychain item. Completing the installed interactive journey remains a separate verification step.
