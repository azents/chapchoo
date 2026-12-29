---
title: "Chat Notifications Phase 4"
created: 2026-12-29
tags: [chat, notifications, delivery, ios, desktop]
---

# Phase Execution Plan

- Base is `codex/push-delivery` and phase branch is `codex/push-native`.
- Apply M5–M10 from the [approved Design](../design/push-261229-chat-notifications.md)
  and [Requirements](../requirements/push-261229-chat-notifications.md).
- Design delta: None.
- Replace disabled native delivery paths only when a configured publisher
  route and matching app identity are available. There is no historical enqueue.
- Verify the protected event reference before linking it to existing Chat or
  submitting a reply. Reuse the existing send and explicit recovery contracts.

| Workstream | Owner | Paths | Validation |
| --- | --- | --- | --- |
| Provider and trust | Primary | Delivery service adapters, optional forwarding ingress and effective settings | Recording provider, original expiration, cryptographic interoperability and rejected registrations |
| Mac actions | Primary | Standalone and connected host, native presentation, account-bound Chat opening and reply | Signed local app, inactive window, multiple accounts and ordinary reply receipt |
| iOS presentation and actions | Primary | SwiftUI connection settings, native delegate and service extension, protected pending reply | Swift quality, simulator, signed device only when matching APNs authority is available |
| Release and Spec | Primary | Current client and delivery docs, integration tests | Full-stack local tests, then GitHub CI and review across all four PRs |

Open the final PR before inspecting GitHub CI or reviews. Request the
integrated review from `/root/push_reviewer`. TestFlight and other release
deployments require the existing merge and approval gates.
