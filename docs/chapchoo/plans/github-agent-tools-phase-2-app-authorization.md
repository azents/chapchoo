---
title: "GitHub Agent Tools Phase 2 App Authorization"
created: 2026-12-23
tags: [github, agents, tools]
---

# Phase Execution Plan

- Phase: 2, GitHub App authorization
- Branch/base: `codex/github-app-authorization` → `codex/github-tool-design`
- PR boundary: Personal and Team registration, per-user device authorization and Agent-owned bot authorization.
- Inputs: [Approved Design revision 1](../design/github-261223-agent-tools.md) and the provider/PAT RPC foundation.
- Approved Design mechanisms: M1, M2, M3, M4, M9.
- Authority references: `github-261223/REQ-1`–`REQ-4`, `github-261223/ADR-D1`–`ADR-D3`.
- Design delta: None
- Interfaces: Typed registration, device status and member grant operations. Agent bindings retain exact source and revision evidence.
- Removal obligations: Preserve the generic MCP reader. Keep replaced GitHub authority unavailable to late device, refresh and selection completions.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| App authorization persistence | Primary agent | Rust persistence, domain, crypto and paired migrations | Owner and Team authorization | Bounded device attempt, member grant, safe replacement and Agent-owned bot material | Mirrored database and ownership tests |
| App authorization operations | Primary agent | Service, RPC, Proto and generated clients | Provider adapter and Store | Device initiation, polling, cancellation, selection and renewal | Provider fixtures, RPC contract and revision replay tests |

Integrate persistence before service/RPC. Validate that one Team member
cannot read another member's device session, token or Agent selection.
Reject expired or superseded completions after restarts. Preserve independent
work when a provider operation fails. Escalate unverified external behavior
through the existing typed failure contract. Record the checkpoint and
request read-only review from `/root/github_tools_reviewer` after local validation.
