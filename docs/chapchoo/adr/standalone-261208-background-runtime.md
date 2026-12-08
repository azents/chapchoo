---
title: "Standalone Background Runtime"
created: 2026-12-08
tags: [standalone, macos, architecture]
document_role: primary
document_type: adr
snapshot_id: standalone-261208
---

# Standalone Background Runtime

- Snapshot: `standalone-261208`
- Requirements: [Standalone Background Runtime Requirements](../requirements/standalone-261208-background-runtime.md)

## ADR-D1. User LaunchAgent owns the local runtime

Replace the lifecycle choice in [Standalone ADR-D6](standalone-261207-first-local-agent.md).
App ownership couples the window and its ability to prove native retirement.
An ordinary GUI-owned helper has the same lifecycle coupling when its owner
withdraws it. Register a user LaunchAgent with Service Management and let the
packaged binary enter a headless mode. A common runtime composes independent
Agent workers and Connectors with the existing local services and memory gRPC.
App Quit releases display and client resources. The background item can be
disabled in macOS. Lost native ownership continues to use the established boot
and retirement evidence.

Authority: REQ-1, REQ-3. [Apple background services][sm].

## ADR-D2. Use the installation's existing trust for local attachment

The Tauri client sends the existing command contract to a same-user Unix socket.
The runtime holds the installation lock, SQLite and Codex handles. The client
and runtime authenticate traffic with a distinct key derived from the existing
installation Keychain item. Bound each request and reply to a fresh challenge
and direction. This preserves the desktop API and avoids a listening network
endpoint or an additional account.

Authority: REQ-1, REQ-3.

## ADR-D3. Interrupt the exact local conversation work

Use the existing persisted Stop receipt, execution identifier and qualified
Connector interrupt. Extend owner admission to Standalone's internal local
owner. The current execution and captured work target determine the action.

Authority: REQ-2 and the existing [native conversation contract][harness].

[sm]: https://developer.apple.com/documentation/appkit/managing-ongoing-background-processes-in-your-mac
[harness]: ../spec/domain/native-harness.md
