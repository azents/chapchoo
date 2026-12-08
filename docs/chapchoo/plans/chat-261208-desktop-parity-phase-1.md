---
title: "Standalone Chat Parity Phase 1 Shared Workspace"
created: 2026-12-08
tags: [chat, desktop, plan]
---

# Phase Execution Plan

- Phase: 1. Shared Chat workspace.
- Branch/base: `codex/desktop-chat-parity` → `main`.
- PR boundary: shared browser-safe Chat workspace used by the existing General Web page.
- Inputs: [approved Design revision 1](../design/chat-261208-desktop-parity.md) and the current Web Chat and common UI.
- Deliverables: shared Chat presentation, editor, scroll and focus behavior, activity and history surfaces, common copy, and control types.
- Interfaces: application wrapper supplies page chrome, context-specific destinations, initial data, settings controllers, and file addresses. Native probe, open and save actions and external Markdown destinations land with the native integrations in phases 3 and 4.
- Approved mechanism: M1.
- Authority: `chat-261208/REQ-1`, `chat-261208/ADR-D1`, and scoped TypeScript package rules.
- Design delta: None.
- Removal obligations: move the portable web implementation to shared ownership.
- Absence verification: the production Web Chat imports the shared renderer and has no second copy of the moved components. The native cutover is owned by phase 4.

| Workstream | Owner | Owned paths | Output | Validation |
| --- | --- | --- | --- | --- |
| Presentation and interaction | Primary agent | Shared chat workspace and current Web Chat feature | Portable renderer and interactions, with web-specific shell and transport composing it | Component harness and existing web interaction tests |
| Package wiring | Primary agent | Workspace manifests, Next config, and lockfile | Both frontends can build the shared workspace through ordinary package resolution | Workspace lint, format, typecheck, build, and browser-boundary checks |

- Integration order: extract common dependencies, wire the existing web wrapper, update imports and tests.
- Independent reviewer: `chat_presentation_research` on the integrated diff.
- Final validation: current TypeScript and web checks plus the representative Chat component baseline.
- Scope-drift check: confirm the existing hosted behavior and native production entry point are preserved through extraction.
- Context checkpoint: record the portable interface, move and verification evidence, baseline failures, and input required from the native adapter phase.

## Delivery checkpoint

The General Web page supplies the shared workspace with its existing chrome,
locale, authenticated callbacks, and attachment addresses. The Next.js
production build and the existing Storybook stories resolve the same package.
The native shell will supply its own adapter in the remaining phases.

Web and shared workspace format, lint, typecheck, and build passed. The Web
and Web Core unit suites passed 50 and 169 tests. All 164 Chat component
tests passed against the production Storybook bundle. The local browser tests
now place the paste caret explicitly and use the attachment fixture's time
zone so system defaults cannot change the interactions under test.

The independent review found that compiling format validation at module load
would violate the native WebView's script policy. The shared browser code
uses the same synchronous format definitions. The Web Core regression verifies
the module without dynamic code generation. The native command and installed
app checks belong to their delivery phases.
