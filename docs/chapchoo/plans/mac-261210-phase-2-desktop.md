---
title: "Mac Agent Execution Host Phase 2 Execution Plan"
created: 2026-12-10
tags: [macos, execution, planning]
---

# Phase Execution Plan

- Phase: 2. Desktop creation and execution lifecycle.
- Branch/base: `codex/mac-agent-execution-desktop` → `codex/mac-agent-execution-host`.
- PR boundary: verified Mac selection, native creation and app-owned hosting.
- Inputs: Phase 1 Client assignment and execution APIs, existing Connector component stream, native Mac process ownership and descriptor-relative storage.
- Deliverables: verified Control discovery, a connected-account This Mac option, exact native preparation and recovery, app-owned Connector participation and retirement.
- Non-goals: availability-aware input admission and Hosted data changes, both assigned to Phase 3.
- Interfaces: the desktop retains authority and sends account requests only on the verified Client channel. It uses short-lived execution credentials on the verified Control channel. The wizard receives capability and normal Agent results.
- Approved Design mechanisms: M1–M4.
- Authority references: REQ-1 through REQ-3, ADR-D1 through ADR-D4, Standalone D8.
- Design delta: None.
- Removal obligations: use the typed environment target from Phase 1. Preserve the existing app-owned Standalone lifecycle.
- Absence verification: Mac selection requires neither a Provider nor a login item. WebView never receives proof, path, or Connector key.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Discovery and publication | Primary agent | desktop Client transport, General Web config, packaging and chart config | existing descriptor and service groups | optional verified Control capability | discovery and deployment contract checks |
| Native creation and supervision | Primary agent | desktop Client host, native workspace and application lifecycle | Phase 1 Client RPCs, existing native owner | scoped recovery and exact Connector lifetime | native acceptance, authority and workspace tests |
| Creation UI | Primary agent | desktop shared Agent wizard and Client adapter | native availability and creation commands | explicit environment choice with existing model and profile steps | production-build browser flow |

- Integration order: discovery, private native storage, creation/recovery, Connector lifecycle, wizard.
- Independent review: `/root/mac_feature_reviewer` reviews the stable integrated phase read-only. The primary agent owns corrections and integrated validation.
- Final validation: dependency and format gates, discovery and UI tests, and local Client/Control plus desktop runtime checks.
- Scope-drift check: server Agent creation is the only new user entry. Operators control publication. M5 and M6 remain required before release.
- Context checkpoint: record implementation paths, completed checks and evidence, and the remaining Chat/attachment integration boundary.

General Web advertises an optional public Control origin. Desktop verifies the
component surface without credentials and uses the existing Client account
authority for assignment. The native owner verifies the retained Agent
workspace descriptor for preparation, reattachment, and launch. Application
shutdown joins retired and active Connector tasks and sends exact native exit
evidence independently of transport errors.

Native Clippy and 14 unit tests passed. The replaced-workspace regression and
13 Desktop browser scenarios passed. General/Admin Web and Desktop format,
lint, typecheck, and builds passed along with unit suites, Helm rendering and
Settings publication checks. General and Admin use the patched Next.js 16.4.6
release. The independent reviewer rechecked shutdown, workspace identity, and
native retirement proof. Phase 3 adds exact hosted dispatch, Chat state,
original attachments, and integrated runtime acceptance.
