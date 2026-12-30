---
title: "Independent Chat delivery phase 2"
created: 2026-12-31
tags: [chat, delivery]
---

# Phase Execution Plan

- Phase: 2. Live reattachment
- Branch/base: `fix/chat-idle-session-reattach` → `feat/chat-delivery-store`
- Inputs: Approved Design revision 1 and PR 357.
- Authority: REQ-7, ADR-D3 and M6.
- Design delta: None
- PR boundary: An unchanged live Codex thread can reattach to a verified
  replacement connection even with unresolved input evidence.
- Interfaces: Existing setup requests, source matching, route leases and
  optional-tool confirmation.
- Removal: A retained input effect no longer vetoes exact idle reattachment
  across a connection change.
- Absence verification: The same pending native effect survives reattachment.
  Same-connection reuse and physical replacement preserve their prior checks.
- Independent review: `/root/delivery_reviewer`.

| Workstream | Owner | Paths | Dependency | Evidence |
| --- | --- | --- | --- | --- |
| Live reuse | Primary agent | Harness setup, refresh fixtures and native harness Spec | Existing source qualification | Idle and active thread fixtures, mismatched configuration, closed route and unresolved-effect assertions |

Run the native refresh tests and the macOS pre-push gate. Preserve the new
result writer and client activation for later phases. No schema, wire or
runtime configuration change is required by this slice.

## Checkpoint

Eight native refresh tests passed with macOS's canonical temporary
directory. The fixture preserves the original operation's possible
forwarding after reattachment and observes no optional-tool rebind.
The macOS pre-push gate passed. The local bundle launched with the
installed app's signing identity and verified designated requirement.
