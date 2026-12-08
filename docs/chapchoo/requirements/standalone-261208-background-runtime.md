---
title: "Standalone Background Runtime Requirements"
created: 2026-12-08
updated: 2026-12-08
tags: [standalone, macos, agent]
document_role: primary
document_type: requirements
snapshot_id: standalone-261208
---

# Standalone Background Runtime Requirements

- Snapshot: `standalone-261208`
- Document reference: `standalone-261208/REQ`

## Problem

The macOS app currently retires all local Codex executions on Quit. The loss of
process ownership can also leave an execution that cannot safely be replaced
before a reboot.

## Primary Scenario

A local user sends a request to an Agent, quits or loses the desktop interface,
and reopens Chapchoo. The same execution continues and the conversation,
including pending native decisions, becomes available again.

## Requirements

### REQ-1. Reattach to existing work

- Reopening the interface restores access to existing work without starting
  another Codex process, Connector or input.
- The same Mac, per-Agent workspace and Connector, model selection and native
  approval settings remain the operational authority.

### REQ-2. Stop the exact work

- A visible active turn can be stopped using the existing native interrupt.
- A stale Stop cannot affect a replacement execution or a different Agent.

### REQ-3. Recover conservatively from runtime loss

- Restoring the interface is independent of proving a terminated execution.
- When the background execution owner is also lost, preserve the existing
  requirement to prove retirement before starting a conflicting successor.
- A disabled background service reports an actionable macOS setting.

## Fixed Constraints

Standalone remains single-user and executes directly on the Mac. VM isolation,
remote Providers and automatic replay of work are outside this snapshot.

## Confirmation

The requester confirmed the background ownership, reattachment, native Stop
and conservative recovery scope on 2026-12-08.
