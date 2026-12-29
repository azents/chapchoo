---
title: "Chat Notifications Phase 1"
created: 2026-12-29
tags: [chat, notifications]
---

# Phase Execution Plan

- Phase 1 of 4 covers private read state and conversation preferences.
- Branch `codex/push-design` starts from `origin/main`.
- M2, the read-evidence contract of M3 and the migration of M10 implement
  REQ-2 through REQ-4 under D2 and D3.
- Design delta: None.
- No public contract is replaced during this additive phase. The existing
  UI removal obligations are assigned to phase 2.

| Workstream | Owner | Paths and result | Validation |
| --- | --- | --- | --- |
| Store | Primary | Persistence migrations and conversation Store, existing owner checks | Upgrade both dialects, verify initial state, monotonicity, counts and authorization |
| Wire | Primary | Conversation protocol, service and adapters with shared Hosted and Standalone paths | RPC tests and generated clients |
| Spec | Primary | Storage and owner RPC wiki | Check links, schema dependencies and actual behavior |

Integrate Store, service and RPC before running tests. The primary agent runs
the final checks. `/root/push_reviewer` reviews the integrated diff read-only
before commit and PR. Record behavior, validation and unresolved prerequisites
before moving to phase 2.

## Review checkpoint

The independent review identified two gaps in the interaction contract.
Visible receipt bounds are now independent of read advancement, which
preserves gaps when a user opens an isolated later message. The Store
accepts caption receipts as anchors without counting speech as incoming
messages. The independent re-review cleared both findings. Generated Node
and browser wire bindings match the protocol. Scope, baseline, counts and
mutations are exercised through existing conversation and owner RPC fixtures.
