---
title: "Standalone Phase 4 Desktop User Journey"
created: 2026-12-08
tags: [desktop, standalone, macos, plans]
---

# Phase Execution Plan

- Phase: 4. Standalone desktop user journey and acceptance
- Branch/base: `codex/standalone-desktop` → `codex/standalone-macos-host`
- PR boundary: Replace the greeting with the Standalone user journey and exercise the Apple Silicon artifact.
- Inputs: Phase 3 Tauri commands and per-Agent native execution routes.
- Deliverables: Open This Mac, connect Codex, save and switch Agents, talk to an Agent and respond to an exact native approval, and choose the Codex runtime.
- Non-goals: External servers, provider pairing, teams, custom workspace roots, and non-macOS builds.
- Interfaces: The React WebView renders typed Tauri responses. Rust keeps installation authority and makes durable read and mutation calls to the existing services.
- Approved Design mechanisms: M1, M3, M6, M8, M9.
- Authority references: [Requirements](../requirements/standalone-261207-first-local-agent.md), [ADR](../adr/standalone-261207-first-local-agent.md), [Design](../design/standalone-261207-first-local-agent.md#design-authority).
- Design delta: `None`.
- Removal obligations: Remove the greeting and its preview expectation.
- Absence verification: Inspect the desktop entry and run the updated production frontend scenarios.

| Workstream | Owner | Paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Desktop screens | Primary agent | `typescript/apps/desktop` and shared asset staging | Typed host | Standalone layout, Agent creation, Codex connection and settings, conversation and approvals | Production-preview Playwright, format, lint, typecheck, build |
| Desktop read boundary | Primary agent | Tauri desktop commands and shared conversation input reads | Native host | Retained input and stable display projection | Desktop and shared Rust checks |
| Bundle and acceptance | Primary agent | Desktop configuration, reusable CI artifact workflow and test fixture | Both workstreams | ARM64 application and recorded verification | Bundle identity, signature, checksum, two-Agent native replies and approvals |

- Integration order: Shared visual assets, desktop IPC and shell, creation and settings, conversation, production preview and Apple Silicon artifact.
- Independent review: `/root/standalone_reviewer` reviews the integrated phase read-only.
- Final validation: Desktop checks, production preview, native fixture and ARM64 package verification.
- Scope-drift check: Check the WebView and release pipeline against the five assigned mechanisms.
- Context checkpoint: Phase 3 draft documents the same-boot process retirement limitation. Release acceptance also requires a live first reply and signed upgrade evidence.

The production-preview scenarios exercise the shared desktop presentation,
the connection prerequisite, Agent switching, approvals, and retained input.
A completed request is read by exact identity even when its message is outside
the visible page. Resuming queued work starts its existing Agent execution
without admitting another message.

The native scenario uses the official Codex binary and disposable Responses
fixture. It reopens saved queued inputs and waits for one Agent's reply
before answering the other Agent's native approval. The packaged app was
opened on Apple Silicon and verified through the Agent list and creation
catalogue with the actual Tauri commands. A model-backed packaged journey
remains separate from the host integration test and preview test.
