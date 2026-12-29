---
title: "Chat Notifications Implementation Plan"
created: 2026-12-29
tags: [chat, notifications]
---

# Chat Notifications Implementation Plan

[Requirements](../requirements/push-261229-chat-notifications.md) ·
[Decisions](../adr/push-261229-chat-notifications.md) ·
[Approved Design](../design/push-261229-chat-notifications.md)

- Authority IDs M1–M10, revision 1.
- Design delta: None.
- Primary owner is the implementation agent. The independent reviewer is
  `/root/push_reviewer`, with read-only access to each integrated phase.

| Phase | Scope and dependency | Design mechanisms |
| --- | --- | --- |
| [1](push-261229-phase-1.md) | Private Store and RPC read state, mutation, baseline and generated clients | M2, M3 read evidence contract, M10 baseline |
| [2](push-261229-phase-2.md) | Web, Mac and iOS unread state, attention, navigation and mute | M2, M3, M9, M10 compatibility |
| [3](push-261229-phase-3.md) | Committed event references, delivery lifecycle, registration and operator trust | M1, M3–M6, M8, M10 |
| [4](push-261229-phase-4.md) | Native notifications, previews, reply/recovery and platform validation | M5–M10 |

Stack each phase on its published predecessor. Open the complete series
before checking GitHub CI or pull request reviews. Each checkpoint records the
changed contracts, E2E evidence, remaining platform prerequisites and removal
obligations. Use deterministic PostgreSQL/SQLite and authenticated RPC fixtures,
browser and native E2E where supported, and an isolated provider recording
fixture. The signed-device gate requires matching publishing authority and an
enrolled physical device. Promote the impacted living Specs as verified paths
land. Archive the completed Design and remove execution plans after final
validation. Follow existing merge and release approval boundaries.
