---
title: "Native iOS Client Parity Requirements"
created: 2026-12-11
tags: [ios, client, agents, chat]
document_role: primary
document_type: requirements
snapshot_id: ios-261211
---

# Native iOS Client Parity Requirements

- Snapshot: `ios-261211`
- Document reference: `ios-261211/REQ`

## Problem

A Chapchoo user can manage and use their server-backed Agents from Mac Client.
The iOS app currently opens a welcome screen. A user away from their Mac
cannot carry out the same server-backed work in the native iOS app.

## Primary Context

### Primary Actor

A Chapchoo user with an existing account on a server they choose to connect
from an iPhone or iPad.

### Primary Scenario

The user verifies a server address, signs in, and selects a workspace. They
open an existing Agent or create an Agent on an eligible Cloud Computer. They
send a message, review an Agent request, and open an attachment. When they
reopen the app, the last open Agent chat is available when the current account
still has access to it.

## Supporting Scenarios or Effects

- A user with multiple servers, accounts, or workspaces can switch without
  losing their place or exposing information from another scope.
- A self-hosted installation reachable over the local network can be added
  from the same server address flow.
- A user can work with an Agent that was previously assigned to their Mac
  through the Agent's server account.

## Goals

- Provide the user-facing features of connected Mac Client with native iPhone
  and iPad interaction and Chapchoo's design language.
- Keep the device, server, and Agent power and connection states distinguishable.
- Preserve fast, scoped reads and explicit user control over retries,
  connection removal, and credential use.

## Non-Goals

- iPhone or iPad Computer or Provider registration, Connector hosting, or
  Standalone execution on the device.
- Creating a new Agent on an existing Mac remotely from iOS.
- Push notifications in the first scope, installation administration, and
  Agent deletion or forced removal absent from Mac Client.
- Provisioning a local-network HTTP route for a deployed installation. Local HTTP
  is an app capability for an eligible reachable Client endpoint.

## Requirements

### REQ-1. Verify, manage, and switch server connections

The user can manage multiple connections and choose the active server, account,
and workspace.

**Acceptance criteria**

- Adding a server requires a successful anonymous verification before account
  authentication. An installation may advertise a distinct Client API address.
  The user can add an existing account with password login, reauthenticate,
  and sign out.
- The user can add or remove accounts, rename or remove a saved server, and
  switch between authorized workspaces. Temporary connection failure retains
  the saved server and offers retry. Removing a saved connection requires an
  explicit user action.
- Selection and retained data stay scoped to the verified installation address,
  account, and workspace. Switching exposes only the selected scope's data.

### REQ-2. Support explicitly entered local HTTP with a warning

The user can connect to publicly or privately reachable HTTPS servers trusted
by the device and to explicitly entered local-network HTTP servers.

**Acceptance criteria**

- Entering an HTTP server address shows a small inline warning below the address,
  with English copy `HTTP connections are not recommended.` and Korean copy
  `HTTP 연결은 권장하지 않아요.`. The warning leaves eligible local HTTP
  connections available. An HTTPS address does not show this warning.
- Public HTTP destinations and automatic downgrade from HTTPS to HTTP are
  rejected. The local-only restriction also applies to an advertised HTTP
  Client API used for login or authenticated operations.
- For local HTTP, the app remembers an installation fingerprint from the
  verified Client endpoint. It verifies that fingerprint before sending
  login credentials or a saved session on a new connection. A missing or
  unconfirmed value prevents credential transmission.
- Reopening the same installation at the same address can reuse its saved
  session. Restarting or redeploying that installation keeps the fingerprint.
  If the installation at the address changes, the existing account and records
  are retained, the user sees that the server changed, and accepting the
  replacement requires signing in again.
- The fingerprint addresses accidental installation substitution. Local HTTP
  still uses plaintext and the fingerprint is a publicly readable value.

### REQ-3. Navigate natively and resume the last chat

The user can navigate between account controls, the Agent list and details,
and chat using native iOS interaction.

**Acceptance criteria**

- First launch without saved connections leads to server addition. iPhone
  has a compact navigation flow with server and account switching accessible
  from the Agent list. At a regular width, iPad can show the Agent list and
  chat together.
- If the last open screen was an Agent chat, relaunch returns to the same
  server, account, workspace, and Agent chat. Otherwise the last selected
  workspace opens at its Agent list.
- Session expiration leads to reauthentication in the same scope. A deleted
  Agent or an Agent the user can no longer access leads back to the list.

### REQ-4. Create, inspect, and edit Agents

The user can use the Mac Client Agent creation and profile capabilities with
the execution environments available to iOS.

**Acceptance criteria**

- The creation flow retains environment, model connection, and profile steps.
  It displays the server's eligible Cloud choices, validates handle
  availability, and supports the Agent display name, mascot, and palette.
- The user can choose an eligible personal or workspace model connection,
  register a personal model API key, and complete a supported device sign-in.
  Returning from the system browser resumes the correct setup step.
- The Agent list and details display the saved profile and available Computer
  status. The user can edit the name, mascot, and palette and reopen the
  Agent chat. An existing Mac-hosted Agent remains usable through its account.

### REQ-5. Read, send, and recover chat

The user can read and continue an Agent conversation with complete messages,
clear progress, and the existing server delivery rules.

**Acceptance criteria**

- The app promptly displays the latest complete message page and can load
  older messages. It indicates loading until initial content is visible or
  an empty or error result is known. A short transcript sits above the
  composer and later updates retain the user's reading position.
- Returning to a previously opened chat preserves eligible reads and the
  user's draft. A persisted transcript is eligible for display only after
  the server confirms its conversation and latest receipt position. Account
  changes and loss of authorization prevent stale data from being displayed.
- An eligible stopped Cloud Computer can accept a message into the server's
  queue. An unavailable Computer that the user cannot start, including a
  disconnected Mac, leaves history and draft available and disables Send
  and Retry. An unreachable server does not accept actions from a local
  outbox.
- The user can distinguish waiting from failed or delivered messages, manage
  queued inputs, and manually retry eligible failed inputs. App relaunch
  does not resend an undelivered input.
- The user can attach photos and files, observe upload progress and failure,
  and open authorized originals. Image originals support zoom and pan
  in the viewer. The existence of a saved preview does not guarantee access
  to the original.

### REQ-6. Review activity, answer requests, and control execution

The user can manage an Agent's work with the actions available in Mac Client
under the current server account.

**Acceptance criteria**

- The user can see the current activity, inspect a published work plan and
  the full record, respond to current approval, question, or form requests,
  and stop an eligible running Agent task.
- The user can inspect and change the Agent's offered model, reasoning,
  speed, and permission choices. An unset permission choice uses the first
  eligible option in the existing order. Changes apply to new turns.
- The user can view applied system instructions and inspect or edit the
  Agent's remote Codex execution settings. The UI distinguishes saved
  choices from applied ones.
- The user can start, stop, restart, or retry preparation when the server
  permits the action. Stopping an Agent task and stopping its Computer
  remain separate actions.
- When the app returns to the foreground it promptly refreshes the relevant
  conversation, ongoing work, and pending decisions. The Agent's work on
  the server does not depend on whether the iOS app is open.

## Fixed Constraints

- Native user interface and Chapchoo's shared design language on the supported
  iPhone and iPad targets.
- Existing server account permissions, Agent ownership, and per-Agent
  workspace boundaries continue to apply.
- Existing permission fallback order is Approve for me, Full Access, then Ask
  for approval. The harness's eligibility controls the available options.

## Open Assumptions

- The first production distribution can use the current iOS deployment target.
  Release signing and distribution credentials are separate from this scope.

## Confirmation

The requester confirmed this Requirements snapshot on 2026-12-11 KST before
ADR and design decisions began.

On the same date, the requester clarified that local HTTP is an app capability
and does not require publishing a deployment route in this scope.
