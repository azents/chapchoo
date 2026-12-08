---
title: "Standalone Application Lifecycle Design"
created: 2026-12-08
updated: 2026-12-08
tags: [standalone, macos, lifecycle]
document_role: primary
document_type: design
snapshot_id: desktop-261208
---

# Standalone Application Lifecycle Design

- [Requirements](../requirements/desktop-261208-app-lifecycle.md)
- [Decisions](../adr/desktop-261208-app-lifecycle.md)

The application manages one lazily opened installation host. Each Tauri command
passes typed arguments directly to the host's existing operation. The host
keeps the current Keychain item, SQLite database, installation lock, workspace
paths and per-Agent Connector ownership.

The main window hides on a close request. A macOS reopen event shows it and
restores focus. On Quit, the app cancels startup, rejects new invocations and
waits for the existing shutdown routine. The routine withdraws admission and
retires active Codex processes in parallel. It clears execution bindings after
confirmed retirement and retains evidence for conservative recovery otherwise.

Remove the LaunchAgent plist, registration library and socket transport. A
retired worker invocation from an earlier development bundle returns without
opening a window. Existing application data needs no migration.

## Validation

- Verify the native window closes and reopens while the app stays running.
- Exercise independent Connectors, native Stop and retirement on shutdown.
- Verify the packaged application opens its own installation and can quit
  without an enabled background item.

## Design Authority

| Mechanism | Authority |
| --- | --- |
| App-owned installation and typed invocation | REQ-3, ADR-D1 |
| Native close and reopen | REQ-1, ADR-D2 |
| Admission withdrawal and confirmed retirement on Quit | REQ-2, ADR-D2 |

The requester approved the lifecycle and removal of LaunchAgent ownership on
2026-12-08.
