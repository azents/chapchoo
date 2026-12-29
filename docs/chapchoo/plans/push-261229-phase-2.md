---
title: "Chat Notifications Phase 2"
created: 2026-12-29
tags: [chat, notifications, web, desktop, ios]
---

# Phase Execution Plan

- Base is `codex/push-design` and phase branch is `codex/push-chat-ui`.
- Phase 2 applies M2, the interaction side of M3, M9 and M10 compatibility
  under REQ-2 through REQ-4 and D2–D3.
- Design delta: None.
- Replace latest-only opening when unread state supplies an anchor. Replace the
  local unseen message label with a shared count while retaining live-question
  and historical navigation behavior.

| Workstream | Owner | Paths | Validation |
| --- | --- | --- | --- |
| Shared web and Mac UI | Primary | Shared Chat and UI packages, General web navigation and desktop Chat | Focused component and browser tests, all supported locales, badge alignment |
| Mac integration | Primary | Hosted and local desktop commands, account navigation and native badge | Rust checks, local app launch and pairing preserved |
| iOS | Primary | Connection and Chat read models, native design-system badge and drawer | Swift checks, simulator render and launch |
| Specs | Primary | Conversation and client wiki pages | Describe verified paths and compatibility |

Run applicable local tests and commit hooks during each phase. Publish the
four PRs before checking GitHub CI or submitted PR reviews. Then check and
resolve findings across the full series. Review the integrated feature with
`/root/push_reviewer` and retain phase-level evidence.
