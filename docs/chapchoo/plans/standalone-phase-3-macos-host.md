---
title: "Standalone Phase 3 Native Connector and Desktop Host"
created: 2026-12-08
tags: [desktop, standalone, macos, plans]
---

# Phase Execution Plan

- Phase: 3. Native Connector and application composition
- Branch/base: `codex/standalone-macos-host` → `codex/standalone-local-authority`
- PR boundary: Tauri native composition, private gRPC, platform-owned Codex lifecycle, Keychain installation key, and typed desktop commands.
- Inputs: Native runtime supply from phase 1 and installation, Agent save, execution authority and service routing from phase 2.
- Deliverables: The Mac host opens a prepared local installation, recovers pending workspace saves, and supervises separate native executions and Connector streams. The desktop command boundary supports the first-response and approval journey through existing service operations.
- Later phase: React product presentation, packaged scenario and live release acceptance.
- Interfaces: Tauri commands supply installation authority from host state. Shared Connectors use injected private channels. Runtime selection is applied at new physical execution. Native exit and retired authority use the same durable execution identity. Keychain failure is a recoverable startup result.
- Approved mechanisms: M1, M4, M5, M6, M7, M8.
- Authority references: [Requirements](../requirements/standalone-261207-first-local-agent.md), [ADR](../adr/standalone-261207-first-local-agent.md), [Design revision 1](../design/standalone-261207-first-local-agent.md#design-authority), [Native Harness](../spec/domain/native-harness.md), and [Connector credentials](../spec/domain/connector-credentials.md).
- Design delta: `None`.
- Removal obligations: Replace the Linux-only physical path as the desktop option. Keep the Cloud namespace owner active through its existing composition.
- Absence verification: Verify that macOS uses its own supply and retirement, no service port is bound, and terminating one Agent preserves the other Agent's execution and route.

| Workstream | Owner | Paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Shared Connector | Primary agent | Existing Connector implementation and its Rust package boundary | Phase 2 | Injected transport and native runtime for the same Connector lifecycle and reporting implementation | Linux Connector regression tests and an in-memory connection fixture |
| macOS native ownership | Primary agent | Harness process startup, release selection and retirement | Phase 1 and shared Connector | ARM64 App Server owner with exact child ownership retained across guarded shutdown and relaunch | Real pinned App Server, separate workspaces, normal quit, interrupted ownership and pending approval |
| Desktop composition | Primary agent | Tauri Rust application, private services and typed operations | Both workstreams | Durable local installation, Keychain root, private gRPC, bounded calls, per-Agent execution and application shutdown | Local app startup without Docker, two real native runs with isolated synthetic connections and recovery |
| Integration and review | Primary agent | Integrated fixtures and owning live Specs | Completed workstreams | Change and evidence for the desktop host | Locked checks, integrated macOS tests and independent read-only review |

- Integration order: Reusable Connector boundary, macOS runtime and ownership, native service composition and typed commands, then scoped product/runtime verification.
- Independent review: `/root/standalone_reviewer`, requested by the primary agent after full integrated validation.
- Final validation: Apple Silicon package build, existing Linux scope checks, private stream and fresh/reopened installation test, exact two-Agent native protocol and approval checks with isolated fixture credentials.
- Scope-drift check: Compare assigned mechanisms and the Linux-only replacement against the approved authority. Keep the React user journey and artifact acceptance for phase 4.
- Context checkpoint: The host uses typed Tauri operations with a private in-memory gRPC listener. Two separate Connector routes were active for the same Mac. A disposable Responses endpoint required distinct synthetic API keys and confirmed both Agents received real Codex replies, including a native command approval answered through the shared responder. The isolated installation test reopened the same Mac and recovered an interrupted workspace save. The process fixture verifies that retiring one group preserves the other and that a possible detached descendant keeps its own execution fenced. Phase 4 owns the WebView journey, final packaged acceptance, and distribution evidence.

The live host attaches a kernel fork/exit watch before letting Codex execute.
Darwin does not provide a complete descendant feed through this watch. If a
fork or an interrupted host leaves ownership unproven, the host retains that
Agent's exact execution. The reservation transaction records the authenticated
boot proof before launch. Recovery accepts an earlier macOS boot and never
uses persisted process identifiers to signal on reopening. Ordinary shell work
can trigger the recovery restriction because the kernel watch cannot prove
that every child stayed in the observed group. This remains a release-review
blocker for the draft.

For the opt-in native scenario, put the qualified Codex 0.171.0 executable
on `PATH` and run `node testenv/chapchoo/fixtures/standalone-model.cjs --approval`
from the repository root. Pass the printed loopback address in
`CHAPCHOO_TEST_MODEL_FIXTURE` and set `CHAPCHOO_TEST_APPROVALS=1` when running
`cargo test --manifest-path rust/apps/desktop/Cargo.toml --locked -- --ignored real_codex_replies`.
Without the approval option and setting, the fixture waits for both native
requests before releasing their respective replies.
