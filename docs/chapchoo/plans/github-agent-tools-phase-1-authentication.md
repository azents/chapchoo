---
title: "GitHub Agent Tools Phase 1 Authentication"
created: 2026-12-23
tags: [github, agents, tools]
---

# Phase Execution Plan

- Phase: 1, provider and PAT management
- Branch/base: `codex/github-tool-design` → `main`
- PR boundary: Provider adapters, PAT registration and Agent selection RPCs.
- Inputs: [Design revision 1](../design/github-261223-agent-tools.md) and current authentication and private Agent contracts.
- Approved Design mechanisms: M2, M4, M9.
- Authority references: `github-261223/REQ-1`–`REQ-4`, `github-261223/ADR-D1`–`ADR-D3`.
- Design delta: None
- Interfaces: Validated GitHub identity and permissions, SDK-owned provider calls, typed owner connection and credential operations.
- Removal obligations: Keep generic MCP management intact. Runtime admission changes belong to phase 3.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Provider | Primary agent | Rust domain and GitHub SDK adapter | SDK capabilities | Verified identity, scope and bounded provider outcomes | Deterministic transport fixtures and SDK review |
| Authorization | Primary agent | Rust persistence, service, protocol and RPC | Provider contract | Owner-fenced PATs, Agent selections and receipts | SQLite and PostgreSQL contract tests, generated client checks |

Integrate provider evidence before writing the storage and RPC boundary.
Verify actor and scope for each accepted result. Validate cleanup and stale
authority after replacement. Check both directions of Design scope and obtain
read-only review from `/root/github_tools_reviewer` after an integrated diff.
Record changed contracts, provider prerequisites and test evidence at the checkpoint.
GitHub App registration, device session persistence, runtime credential release and client surfaces enter in their owning phases.
