---
title: "Run a Server Agent on This Mac Requirements"
created: 2026-12-10
tags: [macos, desktop, agent, execution]
document_role: primary
document_type: requirements
snapshot_id: mac-261210
---

# Run a Server Agent on This Mac Requirements

- Snapshot: `mac-261210`
- Document reference: `mac-261210/REQ`

## Problem

A Mac can run Standalone Agents today. An Agent created on a connected Chapchoo
server needs an eligible server-provided execution environment, so the owner
cannot assign that Agent's work to the Mac they are already using.

## Primary Context

### Primary Actor

A user signed into their own account on a Chapchoo server in the macOS app.

### Primary Scenario

The user opens **New Agent** in the connected server account, selects
**This Mac** in **Environment**, completes the existing model and profile steps,
and creates the Agent. The server Agent opens in the existing Chat flow and can
execute work on that Mac in its dedicated workspace.

## Supporting Scenarios

- The owner closes and reopens the window during an active run.
- The owner returns to an Agent while its execution environment is unavailable
  and can still read the conversation and edit a draft.
- The owner quits and reopens the app and can give new work to the same Agents
  once the Mac reconnects.

## Goals

- Make the current Mac an explicit environment choice in connected-server Agent
  creation.
- Keep each Agent's work private to its owner and in a durable, dedicated
  workspace.
- Show whether work can be submitted, queued, or must remain a draft.

## Non-Goals

- A separate enrollment screen or global Mac availability setting.
- Offering the Mac to other server accounts or sharing it with a team.
- Assigning an arbitrary existing directory, reassigning an existing Agent, or
  waking the Mac remotely.

## Requirements

### REQ-1. Choose this Mac when creating an Agent

The macOS app includes **This Mac** in the existing environment selection for
the current connected server account. The final confirmation identifies the
chosen Mac.

**Acceptance criteria**

- The user can choose this Mac or an available server-provided environment in
  the existing form.
- Browsing the form, changing the selection, or cancelling creates no Agent
  assignment or workspace.
- Confirming **Create Agent** applies the choice to that Agent only. When the
  chosen Mac is unavailable, the app communicates the failed or incomplete
  creation without switching the Agent to a different environment.

### REQ-2. Keep the execution and workspace private to the Agent owner

The Mac runs each assigned Agent in its own durable workspace under that Agent's
existing server account ownership.

**Acceptance criteria**

- A different account cannot select the Mac for its Agents through the first
  account's assignment or access the first account's Agents or workspaces.
- Creating two Agents on one Mac gives them separate workspaces. Reopening the
  app preserves each Agent's own workspace and files.
- The owner uses the existing Agent and Chat surfaces to submit work and see
  results produced by the selected Mac.

### REQ-3. Tie hosted execution to the macOS app lifecycle

Closing the window preserves active work. Normal app Quit stops new work
admission on this Mac and ends the app-owned Codex App Server executions.

**Acceptance criteria**

- Closing and reopening the window during work preserves the active execution.
- Normal Quit stops app-owned Codex work. Codex's existing policy governs
  background commands.
- Reopening Chapchoo reconnects the same Mac and assigned Agents. Once connected,
  the Agents can receive new work in their original workspaces. Interrupted
  work does not replay automatically.
- Opening the macOS app is sufficient to start or reconnect this capability
  without a separately installed background login item.

### REQ-4. Base offline sending on user-authorized remote start

When the server is reachable and the execution environment is unavailable, the
owner can send a waiting message only if the owner can start that environment
remotely. Otherwise, the conversation remains readable and the draft stays
editable while message submission is unavailable.

**Acceptance criteria**

- A stopped Cloud Computer the owner can start remotely accepts a waiting
  message through the existing start and delivery flow.
- A disconnected Mac shows an unavailable state in Chat, retains conversation
  history and the draft, and disables message submission, including the send
  keyboard action.
- An offline attempt cannot enqueue a Mac message through a stale view or a
  different client. A rejected submission keeps the draft available.
- Once the Mac can accept work again, the owner can explicitly send the draft.

## Fixed Constraints

- The choice is scoped to the selected Chapchoo server and the Agent owner's
  account. Existing access to private Agents remains in effect.
- The Agent keeps a dedicated workspace on its assigned Mac.
- Standalone Agent ownership and its window-close versus Quit behavior remain
  in effect.

## Open Assumptions

- None for the approved product flow.

## Confirmation

The requester confirmed this Requirements snapshot on 2026-12-09 before ADR
and Design decisions began.
