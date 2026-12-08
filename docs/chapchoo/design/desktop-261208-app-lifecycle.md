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

## Design Authority

- Design revision: `1`

| ID | Mechanism | Authority | Classification |
| --- | --- | --- | --- |
| L1 | The Tauri process owns the installation and invokes typed operations directly over the existing desktop interface. Each Agent retains its own Connector. | `desktop-261208/REQ-3`, `desktop-261208/ADR-D1` | decided |
| L2 | Window close hides the main window. Reopen restores the same window and work. | `desktop-261208/REQ-1`, `desktop-261208/ADR-D2` | required |
| L3 | Quit cancels startup, withdraws admission, and waits for active Codex App Server retirement before terminating the app. The per-Agent Stop contract remains in force. | `desktop-261208/REQ-2`, `desktop-261208/ADR-D2` | required |
| L4 | The Mac owner confirms the exact App Server exit before clearing its execution binding. Codex continues to govern background commands. | `desktop-261208/REQ-2`, `desktop-261208/ADR-D3` | decided |

## Application ownership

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
Local Codex preparation resolves the npm package to its native executable when
necessary so the watched process is the App Server throughout retirement.

## Removal and Replacement

| Authority | Removal boundary and replacement | Absence verification |
| --- | --- | --- |
| L1 | Remove the LaunchAgent plist, bundle entry, registration code and dependency, and packaging assertions for the old worker. The application starts its own host. A legacy `--standalone-worker` invocation from an earlier installation exits before building the window. | Inspect the unpacked app for the former plist and open the installed app with the old job unloaded. |
| L1 | Remove the worker socket server, its authentication helper and tests for that transport. Tauri invokes the existing operations directly. Keep the existing Keychain item, SQLite data, installation lock and workspaces. | Check that app startup and the existing Agent list work with the old job unloaded and that successful startup creates no worker socket. |
| L4 | Replace descendant-wide macOS exit evidence with exit evidence for the identified Codex App Server. Keep the existing conservative recovery when that exit is unconfirmed. | Exercise retirement with a separate background child that survives, then start the Agent again on the same boot. |

## Test Strategy

| Verification | Scenario and evidence |
| --- | --- |
| Installed macOS end to end | Open the packaged app with the old job unloaded and a retained Agent in the existing installation. Close the window during a run, reopen to the same work, quit, and reopen again to the saved conversation and a new run. Record the bundle revision, gate results and process observations. Keychain access is a local prerequisite. |
| macOS native integration | Use a temporary SQLite installation and workspaces with two distinct Agent fixtures and independent Connectors. Exercise overlapping replies, native approval, Stop, and removal of execution bindings on shutdown using the pinned managed Codex runtime and a loopback model fixture. Disable external plugin sync in the fixture. A separate test reopens the same installation and verifies the saved workspaces. The macOS CI job requires the managed smoke test to pass. |
| macOS process | Run the harness test locally on macOS with controlled subprocesses for confirmed exit and a surviving background child. |
| Desktop browser checks | Run the desktop production browser tests for navigation and window layout using the mocked invoke boundary. These tests need no real account and run in ordinary PR CI. |

The packaged lifecycle check uses a local macOS session because browser
fixtures cannot drive AppKit or the Keychain prompt. Unavailable local Keychain
access blocks that check. The optional packaging workflow verifies the archive
and production frontend. Record a missing prerequisite or skip separately from a
pass. Keep credentials and installation data on the test machine and report
only prerequisite status, commands and results.

## Design Approval

- Mode: Collaborative.
- Decision owner: Requester.
- Approval date: 2026-12-08 KST.
- Approved revision: `1`.
- Approved authority IDs: `L1`, `L2`, `L3`, `L4`.
- Material scope: app-owned Standalone, LaunchAgent removal, native close and
  reopen, and Quit stopping the exact Codex App Server while Codex governs
  background commands.

The requester confirmed the material scope in discussion and approved this
exact revision during PR review after implementation.
