---
title: "GitHub Agent Tools Implementation Plan"
created: 2026-12-23
tags: [github, agents, tools]
---

# GitHub Agent Tools Implementation Plan

[Requirements](../requirements/github-261223-agent-tools.md),
[ADR](../adr/github-261223-agent-tools.md) and
[approved Design revision 1](../design/github-261223-agent-tools.md) govern this stack.
The primary agent implements and validates each phase. The read-only reviewer
is `/root/github_tools_reviewer` for all integrated phases.

Design delta: None

| PR | Scope | Boundary and validation |
| --- | --- | --- |
| 1 | M2, M4, M9, provider and PAT management | SDK operations for each credential class, encrypted PATs, Agent selection, paired migrations and generated RPC. Test scope verification, selection ownership, stale edits and receipt replay. |
| 2 | M1–M4, M9, managed GitHub App sign-in | Persist app registrations and member grants. Bind device attempts and renewal to original authority and deadlines. Test Team withdrawal, bot isolation and concurrent refresh. |
| 3 | M4–M6, M8–M9, execution and settlement | Control catalog and once-only dispatch, live Connector release, native Git and gh, terminal failure with retained input. Prove both integration kinds, restart behavior and unaffected native profiles. |
| 4 | M1, M7–M9, client delivery | Web, macOS and iOS configuration, live request projection and Full History. Run deterministic assembled-product journeys and isolated GitHub probes where authorized. Promote verified mechanisms to Living Specs. |

Use disposable GitHub credentials for live probes, injected by the test environment.
Synthetic fixtures drive deterministic CI. Apply removal obligations in their owning
phase. Check captured approval fields and both tool paths using the current client
and previous client contracts. Preserve Agent credentials and history during rollback.
Clean up temporary plans after verification and spec promotion. Record per-phase
commands, evidence and review outcome before progressing the stack.
