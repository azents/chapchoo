---
title: "Standalone Chat Parity Implementation Plan"
created: 2026-12-08
tags: [chat, desktop, plan]
---

# Standalone Chat Parity Implementation Plan

- [Requirements](../requirements/chat-261208-desktop-parity.md)
- [Decisions](../adr/chat-261208-desktop-parity.md)
- [Approved Design](../design/chat-261208-desktop-parity.md)
- Design revision: `1`.
- Design delta: None.
- Implementation owner: primary agent.
- Independent reviewer: `chat_presentation_research`, read-only for each integrated phase.

| Phase | Mechanisms | Delivery and dependencies | Verification and checkpoint |
| --- | --- | --- | --- |
| 1. Shared Chat workspace | M1 | Move the portable Web Chat presentation and browser interaction to a workspace used by the current web entry point. Preserve web chrome and transport. | Current Web Chat component and app checks, a browser-safe package boundary, and absence of duplicate portable implementations. |
| 2. Standalone conversation operations | M2, M3, M4 | Add complete authorized local reads and control operations in the existing Rust service, store and native adapter. This phase depends on the portable contract from phase 1. | Exercise local source-bound reads, forms, model and setup evidence, and exact accepted operations for both local and hosted callers. |
| 3. Standalone attachments | M5, M6 | Admit the existing attachment store, policy, staging, publication and qualified original access for the native owner. Connect native file operations with the portable contract. Depends on phase 2. | Verify desktop transfer, previews, retry and original identity under the actual local workspace. Check the same storage and privacy behavior on web. |
| 4. Standalone cutover | M1–M6 | Mount the shared workspace with all verified local capabilities and remove the standalone-only renderer and narrow command path. Depends on phases 1–3. | Compare equivalent rendered fixtures and run the installed Mac and Web E2E matrices. Update current Specs, mark the snapshot implemented, and remove temporary plans once implementation and verification are complete. |

The PRs are stacked in phase order. Each phase records its interface, completed
checks, removal and scope checkpoint before the next phase starts. The primary
agent integrates and runs validation and applies justified review findings.
M6 requires real release-profile file identity evidence. Failed baseline tests
must be accounted for without changing their behavioral contract to manufacture
a pass. Use disposable local fixtures and the managed Codex smoke path, and
leave real installation credentials and data outside test inputs.
