---
title: "Standalone Application Lifecycle Design"
created: 2026-12-08
updated: 2026-12-08
implemented: 2026-12-08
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
retires active Codex App Server processes in parallel. It sends a native
interrupt, closes the protocol and gives Codex time to exit. If needed, it
signals the qualified App Server PID. It clears execution bindings after the
kernel confirms that process exited and retains evidence for conservative
recovery otherwise. Tool-launched background jobs remain under Codex's policy.

Remove the LaunchAgent plist, registration library and socket transport. A
retired worker invocation from an earlier development bundle returns without
opening a window. Existing application data needs no migration.

## Validation

- Verify the native window closes and reopens while the app stays running.
- Exercise independent Connectors, native Stop and retirement on shutdown.
- Verify that a background child can remain alive after the watched App Server
  exits and the Agent can run again on the same boot.
- Verify the packaged application opens its own installation and can quit
  without an enabled background item.

## Design Authority

| Mechanism | Authority |
| --- | --- |
| App-owned installation and typed invocation | REQ-3, ADR-D1 |
| Native close and reopen | REQ-1, ADR-D2 |
| Admission withdrawal and confirmed retirement on Quit | REQ-2, ADR-D2 |
| Kernel-confirmed App Server exit | REQ-2, ADR-D3 |

The requester approved the lifecycle and removal of LaunchAgent ownership on
2026-12-08.
