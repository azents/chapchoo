---
title: "GitHub Agent Tools Phase 4 Client Delivery"
created: 2026-12-23
tags: [github, agents, tools, chat]
---

# Phase Execution Plan

- Phase: 4, client delivery and verification
- Branch/base: `codex/github-tool-clients` → `codex/github-tool-execution`
- Approved Design: [revision 1](../design/github-261223-agent-tools.md)
- Approved mechanisms: M1, M7–M9
- Authority: `github-261223/REQ-1`, `github-261223/REQ-3`–`REQ-7`, `github-261223/ADR-D5`–`ADR-D7`
- Design delta: None
- Integrated reviewer: `/root/github_tools_reviewer`

| Workstream | Owner | Paths and interface | Validation |
| --- | --- | --- | --- |
| Client operations | Primary agent | Computers RPC, safe provider discovery, Standalone LocalOwner and pairing boundaries | Account selection, owner/team isolation, same-account renewal, save and adjustment |
| Native settings application | Primary agent | Control preparation metadata, Connector and harness | Apply the selected Computer profile at the next safe idle boundary, preserve current work and captured state |
| Client surfaces | Primary agent | Web Agent Tools, desktop Agent details, iOS Agent details | Consistent configuration and recovery, real saved choices, no status panel insertion |
| Chat evidence | Primary agent | Codex request normalization, project application evidence, progress, Full History | Exact occurrence, confirmed outcome and safe URL, basic approval when proof is incomplete |
| Assembled acceptance | Primary agent | Existing isolated browser, Mac and simulator targets, terminology and current Specs | Route, switching, approval, failed write recovery, and package launch |

Use the existing Agent Details tools entry point. Keep raw credentials and
provider metadata out of client reads. Resolve permission and repository
choices from authenticated provider observations, record mutation receipts,
and distinguish the desired setting from its applied native profile.

Read only the authorized preparation and native occurrence when deriving
branding and comment evidence. Preserve general Codex approvals and the
shared responder checks. Failed result verification preserves input and never
triggers replay. Keep the work status layout intact.

Run focused validation on each surface, then the integrated local gates.
Open the final stacked implementation PR before inspecting remote CI.
Update existing affected local applications after validation. Promote verified
behavior to current Specs only after implementation and acceptance.
