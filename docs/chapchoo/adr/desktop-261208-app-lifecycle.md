---
title: "Standalone Runtime Ownership Follows the Application"
created: 2026-12-08
updated: 2026-12-08
tags: [standalone, macos, lifecycle]
document_role: primary
document_type: adr
snapshot_id: desktop-261208
---

# Standalone Runtime Ownership Follows the Application

- [Requirements](../requirements/desktop-261208-app-lifecycle.md)

## ADR-D1. Own local execution in the Tauri application process

Supersede [the background ownership and attachment decisions](standalone-261208-background-runtime.md).
The app process owns local storage, Control and the independent Connector for
each Agent. It serves its WebView through existing typed Tauri commands. The
bundle requires no Service Management registration or separate IPC socket.

Authority: REQ-2, REQ-3.

## ADR-D2. Keep the application running with the window closed

Closing the only window hides it. Reopening via the Dock shows the same window.
Quit closes admission and completes the existing native retirement path before
the app exits. The [exact work Stop decision](standalone-261208-background-runtime.md#adr-d3-interrupt-the-exact-local-conversation-work)
continues to govern the per-Agent Stop action.

Authority: REQ-1, REQ-2.

## ADR-D3. Confirm the exit of Codex App Server

The macOS execution owner watches its exact App Server process before releasing
it to run. Give Codex time to handle its native interruption and closed input,
then signal that identified process if it remains active. Use the kernel exit
event to confirm retirement. Codex keeps its own policy for commands and any
background work they start.

Authority: REQ-2.
