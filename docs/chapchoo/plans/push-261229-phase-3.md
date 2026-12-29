---
title: "Chat Notifications Phase 3"
created: 2026-12-29
tags: [chat, notifications, delivery]
---

# Phase Execution Plan

- Phase 3 of 4 targets committed publications, registered destinations and
  bounded dispatch under M1, M3–M6, M8 and M10.
- Base `codex/push-chat-ui`, branch `codex/push-delivery`.
- Inputs are the accepted [Requirements](../requirements/push-261229-chat-notifications.md),
  [ADR](../adr/push-261229-chat-notifications.md) and
  [Design](../design/push-261229-chat-notifications.md), plus the private
  read and mute operations introduced by Phase 1.
- Design delta: None.
- Removal obligations are to retire invalid, replaced, resolved and expired
  targets without re-enrolling old publications. Provider authority and
  forwarding must stay outside the owner application interface.

| Workstream | Owner | Paths | Validation |
| --- | --- | --- | --- |
| Publication and durable recovery | Primary | SQLite and PostgreSQL migrations, persistence conversation append and live requests, read cancellation | Rollback, per-recipient uniqueness, missed expiry, claim fencing and replacement tests |
| Destination policy and enrollment | Primary | Client RPC, Hosted settings, paired Mac admission, standalone commands | Scope, source, generation and approved-origin negative tests |
| Dispatch and provider boundary | Primary | Hosted and Standalone runtime composition, transport and forwarding | Recording adapter, bounded retry and independent restart tests |

Implement enrollment and durable source transactions before enabling any
sender. Build the native presentation and protected reply clients in Phase 4.
Run normal local validation and open the complete series before checking
GitHub CI or PR reviews. Retain `/root/push_reviewer` as the independent
feature reviewer. Record verified paths and any provider prerequisites in
the integrated checkpoint.
