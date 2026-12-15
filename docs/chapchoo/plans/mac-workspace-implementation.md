---
title: "Mac workspace implementation and phase execution"
created: 2026-12-15
tags: [desktop, macos]
---

# Mac workspace implementation plan

[Requirements](../requirements/workspace-261215-mac-agent-workspaces.md) ·
[ADR](../adr/workspace-261215-mac-agent-workspaces.md) ·
[Design revision 2](../design/workspace-261215-mac-agent-workspaces.md)

Design delta: None.

Ship one integrated implementation PR on the design branch because the incompatible
epoch must land with all consumers. No mixed release, live upgrade, or data reset.
Primary agent owns all changes and integration. Sole independent reviewer
`mac_workspace_reviewer` reviews the complete integrated diff read-only.

## Phase Execution Plan

- Phase: 1 of 1, storage through runtime and client acceptance
- Branch/base: codex/mac-agent-workspaces → codex/mac-workspace-design
- PR boundary: coordinated epoch across desktop, server and clients
- Authority: workspace-261215 M1–M11, REQ-1–6, ADR-D1–D6
- Design delta: None

| Order | Owner | Scope | Integration and removal | Verification |
| --- | --- | --- | --- | --- |
| 1 | Primary | M1–M5, M10–M11. Rust harness, desktop, persistence, protocol and generated clients | Replace Mac nested layout, physical server witness and absolute original references. Preserve dedicated directories. | Identity, path, replay, SQL and original tests |
| 2 | Primary | M6–M9. Maintenance, execution, storage and recovery | Replace unfenced entry points. Preserve withdrawal semantics. | Concurrency, interrupted moves, drive and account faults |
| 3 | Primary | M1, M3, M7, M9. Desktop settings, creation, details, status clients | Bind the effective root and scoped status. Remove stale UI assumptions. | Desktop fixtures, web and iOS checks |
| 4 | Primary | M1–M11. E2E, docs, release checks | Verify absence of legacy paths and mixed peers. Update owning Specs and remove plan after validation. | Two isolated APFS volumes, distinct installations and account fixtures, no user secrets. Record blocked live checks. |

Checkpoint at every boundary against authority IDs, interfaces, unverified
coverage, regression risk and exclusions. Check current Spec connections, app
build and native tests before review. Do not provision services or deploy.
