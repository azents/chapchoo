---
title: "GitHub Agent Tools Phase 3 Execution"
created: 2026-12-23
tags: [github, agents, tools]
---

# Phase Execution Plan

- Phase: 3, execution and settlement
- Branch/base: `codex/github-tool-execution` → `codex/github-app-authorization`
- Approved Design: [revision 1](../design/github-261223-agent-tools.md)
- Approved mechanisms: M4, M5, M6, M8, M9
- Authority: `github-261223/REQ-2`–`REQ-5`, `github-261223/REQ-7`, `github-261223/ADR-D3`–`ADR-D5`, corrected `github-261223/ADR-D7`
- Design delta: None

| Workstream | Owner | Paths | Integration boundary | Validation |
| --- | --- | --- | --- | --- |
| Tool authority | Primary agent | Persistence external integration preparation and custody, service external MCP runtime | Current execution and selection gate a scope-verified credential for one official endpoint. Keep token authority within Control. | Mixed providers and credential classes, superseded source, scoped user renewal, catalog publication |
| Native Computer access | Primary agent | Connector tool RPC, controlled native profile and Composer-owned processes | One opt-in, live authenticated requests for Git HTTPS or gh, isolated profile with no saved auth | Shared Mac isolation, disabled access, non-GitHub host and no host account fallback |
| Settlement | Primary agent | Control dispatch, Connector results and accepted conversation input | Reuse the existing single-dispatch guard, original deadline and private result handling | Lost acknowledgement, restart, independent work, no replay and retained input |

Remove the MCP-only assumption in preparation and admission for applied
external tools. Preserve ordinary MCP list responses and reservations.
Apply current agent, owner and source revision validation both before and
after issuing credentials. Keep material authority and presentation separate
until Phase 4 binds occurrence evidence to client controls and history.

Integrate and test the official protocol contract with synthetic fixtures.
Live credential-class probes require an authorized disposable setup. Record
any gap without marking that provider path verified. Freeze the integrated
phase for read-only review by `/root/github_tools_reviewer` before opening
the stacked PR.

## Integrated boundary

Control can prepare GitHub and generic MCP tools together, and ordinary MCP
settings remain readable through their existing list. Callback authority is
bound to the authenticated Connector and current Agent execution. Native
credential requests additionally require the saved opt-in, exact selection
and issued grant revisions, supported caller and GitHub hostname. Native
delivery is fenced by the launch process tree and uses the existing private
profile. A missing inspection isolates Git and gh until Control can provide
authority. The standalone Mac and hosted Connector share this credential
protocol.

GitHub dispatch uses the original Control deadline through credential
resolution and provider execution. Transport takes the one-shot claim under
the same Agent team lock that admits Stop. Computer credential delivery
checks Stop both before issuance and at release. A closed waiter cannot
reopen an unsent attempt. After possible
dispatch, an absent reply settles as failure without reopening the request.
The existing captured tool invocation owns the input and possible-effect
evidence. Approval evidence and the visible recovery controls belong to
Phase 4.

## Focused validation

- The combined GitHub and MCP Store suite passes on SQLite and disposable
  PostgreSQL, including opt-in, selection change, other Agent denial,
  withdrawal, and Stop isolation across native work occurrences.
- The external MCP service suite passes, including response loss without
  replay, pre-dispatch authentication failures, and preserved structured
  results. The Mac socket regression proves that an unrelated process cannot
  use the launched Agent's local credential endpoint.
- Rust workspace Clippy, generated Node RPC verification, the RPC package
  type check and build, and the production desktop frontend build pass.
- No live GitHub account, App installation or write has been used. The hosted
  upstream credential-class probes remain distinct from these fixture results.

## Review checkpoint

The assigned independent reviewer checked the integrated phase and accepted
the follow-up changes for exact issued-grant authority, durable Stop ordering,
and native Git and gh isolation. The client phase still owns safe application
of a changed Computer profile at the next idle execution boundary, the
three-platform settings and approval presentation, and assembled acceptance.
