---
title: "Standalone Application Lifecycle Requirements"
created: 2026-12-08
updated: 2026-12-08
implemented: 2026-12-08
tags: [standalone, macos, lifecycle]
document_role: primary
document_type: requirements
snapshot_id: desktop-261208
---

# Standalone Application Lifecycle Requirements

- Snapshot: `desktop-261208`
- Document reference: `desktop-261208/REQ`

## Primary Scenario

A person running a Standalone Agent closes the Chapchoo window and later opens
it again. The work remains available while Chapchoo is running. When the person
quits Chapchoo, its active Codex executions stop and saved conversations remain
available on the next launch.

## Requirements

### REQ-1. Distinguish closing the window from quitting the app

- Closing the main window leaves the application and its current work running.
- Opening the application again restores the window and the same active work.

### REQ-2. Stop native work on application exit

- Quit stops accepting new work and closes the active Codex App Server processes.
- A tool may leave background work, such as a development server, running under
  the harness's own rules. Its lifetime does not prevent restarting the Agent.
- The next launch shows saved conversations. If execution retirement cannot be
  confirmed, the existing recovery rule applies.

### REQ-3. Start Standalone with the app

- Opening the installed application starts Standalone without an installed or
  enabled background item. Existing application data remains available.

## Confirmation

The requester confirmed the distinction between window close and app Quit,
removed the requirement for LaunchAgent ownership, and confirmed that Quit
targets Codex App Server on 2026-12-08.
