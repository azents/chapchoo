---
title: "Desktop Server Connections Requirements"
created: 2026-12-09
tags: [desktop, client, accounts, agents]
document_role: primary
document_type: requirements
snapshot_id: client-261209
---

# Desktop Server Connections Requirements

- Snapshot: `client-261209`
- Document reference: `client-261209/REQ`

## Problem

A person using Chapchoo on macOS can work in the local space. Accessing Agents
owned by their account on another Chapchoo installation requires switching to
the web. Connected desktop work needs the same Agent and Chat workflows as
the local space while keeping each server and account context distinct.

## Primary Context

### Primary Actor

A macOS Chapchoo user with an existing account on a separately running Chapchoo
server.

### Primary Scenario

The person opens Settings, adds a server by address, and passes the server's
desktop connection validation. They sign in, select a workspace, and use an
existing Agent or create one on an environment already offered by the server.
They use the same desktop Chat workflow as in **This Mac**, get a real remote
Agent response, and can switch contexts and return to their work.

## Supporting Scenarios or Effects

- A person adds a second account on the same server and switches between the
  accounts without entering credentials again while both sessions remain valid.
- An expired account stays listed with a reauthentication action. Temporary
  connectivity failures leave the person's other contexts usable.
- The person manages saved server names and accounts from **Server
  connections** in Settings.
- Developers can verify the complete journey with a separately running local
  Chapchoo server and isolated test accounts.

## Goals

- Make adding and validating a self-hosted server discoverable in desktop Settings.
- Provide quick, explicit switching between the local space and saved remote accounts.
- Preserve the server's current account, workspace, and private Agent access rules.
- Use the approved desktop layout and shared design system.

## Non-Goals

Excludes presenting this Mac as a Computer Provider to a connected server,
enrolling or administering providers, desktop Server mode, and adding new
installation or team administration. The connected desktop surface uses the
execution environments the server already offers. Standalone execution remains
part of the local space.

## Requirements

### REQ-1. Keep the local space available

- A fresh app opens **This Mac** directly. The first server is added through
  **Settings → Server connections → Add server**. The separate switcher rail
  appears once a remote account is saved.
- **This Mac** remains directly selectable with no Chapchoo account prompt.
  Failed authentication or connectivity for a remote server does not prevent
  opening the local space.

### REQ-2. Validate a server before opening sign-in

- The person enters one address. The app verifies the server through its
  desktop connection validation endpoint and verifies access to the required
  Client surface before prompting for credentials.
- An unreachable server, unsupported or unexpected response, or unavailable
  Client surface keeps the person on address entry with an actionable result.
  The address stays editable and can be retried. Changing the address requires
  a fresh validation, and cancelling adds no saved connection.
- Successful validation shows the validated destination in sign-in. The app
  adds the server and account only after successful login.

### REQ-3. Sign in and recover each account independently

- The first delivery signs in an existing account with email and password.
  The person can add another account on an already validated server. Repeating
  sign-in for the same account restores its entry without creating a duplicate.
- Each saved account remains independently selectable across app relaunch
  while its session is valid. An expired or revoked session stays listed with
  **Sign in again**. An incorrect credential, a network error, and lost
  workspace access remain distinguishable.
- A connection failure keeps the saved entry. Its error screen offers retry
  and a deliberate disconnect action. The user must explicitly request
  removal of a saved server or account.
- Disconnect removes the selected account from this Mac. Removing a server
  requires confirmation and removes its saved accounts from this Mac. Remote
  accounts, workspaces, Agents, and other saved connections remain available
  according to their own authority.

### REQ-4. Switch workspaces and access the correct Agent context

- A switcher entry selects one server and one account in a single action. The
  server name and selected email identify the active context. Workspace
  selection is scoped to that account, and returning to an accessible context
  restores its most recently selected workspace.
- The app shows the current account's existing workspaces and only the Agents
  that account owns in the selected workspace. It opens the corresponding Agent
  and conversation. A genuinely empty list and a failed read have different
  presentation.
- Changing accounts or workspaces immediately withdraws the previous
  context's data from the visible UI. A late response from an earlier context
  never replaces the active list or detail.

### REQ-5. Manage the saved connections in one place

- Settings groups saved accounts by server and displays the address and each
  account's status and recovery action. An account row has an independent
  disconnect action.
- The person can add another account, rename the server's local display name,
  or remove the entire saved server from its group. The display name change
  is also reflected in the switcher.

### REQ-6. Preserve the approved window behavior

- In the expanded layout the left upper bar spans the navigation area. The
  main upper bar uses a glass treatment, with an empty state and room for a
  compact title. Its lower edge has no rule. Vertical navigation separators
  start below the top bars.
- Collapsing the Agent sidebar keeps the server switcher visible and usable.
  The left upper bar fades out to reveal the main upper bar across the window,
  and the switcher background fades to the main canvas color. Reopening
  reverses these transitions.
- Native window controls and the sidebar toggle retain their positions and
  share a vertical center through the transition. Reduced motion removes the
  transition.

### REQ-7. Match local Agent creation in the connected context

- The desktop Agent list and creation flow provide the same corresponding
  interactions as **This Mac**, including profile image, palette, name, handle,
  saved Codex connection selection, and in-place model connection by ChatGPT
  device flow or API key when the account is authorized to register it.
- The remote user chooses from environments already offered by the selected
  server under its existing creation rules. If there is no eligible environment
  or the current account lacks authority, the desktop reports that condition.
- A successful save opens the remotely owned Agent. Accepted creation remains
  accepted if a subsequent refresh fails. Recovery for an uncertain creation or
  connection registration observes the original outcome before offering a new
  action.

### REQ-8. Match local Chat actions and recovery on an external server

- Connected and Standalone Agents expose the same corresponding Chat surface and
  behavior supported by the existing [Standalone Chat contract](chat-261208-desktop-parity.md).
  For a capable remote Agent, the desktop sends text and Markdown, receives a
  real response, and presents live work and harness requests. The person can
  answer approvals or other supported requests, inspect Activity and History,
  and use Stop, retry, delete, and resume when the current state allows them.
- Attachment selection, sending, previews, opening, and saving work through the
  desktop affordances against the owning server and Agent. The UI distinguishes
  unavailable originals, failed uploads, and a server with no attachment
  capability. Attachments are never silently dropped from a send.
- The person can read the effective system prompt and inspect or save the
  model, tuning, permissions, and Codex setup supported by the selected
  execution environment. Saved and applied choices remain distinct. Codex
  setup follows the execution owner and does not change the runtime selected
  for another context.
- Switching account, losing the connection, or quitting the desktop does not
  issue a Stop for remote work. Returning to the Agent reflects current server
  evidence. Local execution follows the existing desktop lifecycle.

## Fixed Constraints

- Server-side account and workspace authority governs remote reads. Credentials
  and private data stay scoped to their respective server and account.
- An equivalent Agent or Chat interaction has the same user-visible behavior
  in both desktop contexts. Execution environment and server capabilities
  determine availability. The desktop does not supply the remote Computer.
- The first target remains the existing macOS desktop app. The development
  server runs separately from the app. Open-source installations supply
  their own addresses.
- Connection discovery must not disclose private deployment addresses or send
  credentials to an unverified destination.
- Development and local acceptance use a disposable loopback server. A
  remotely deployed installation uses verified secure transport.

## Open Assumptions

- Email-code login, signup, and password reset follow the installation's
  existing General Web policies.
- The approved glass appearance and fixed control geometry apply across the
  supported desktop range. The implementation mechanism is a technical design
  decision.
- A remote acceptance installation supplies an eligible execution environment,
  model access, and the server's attachment prerequisites.

## Confirmation

The requester approved the product design and confirmed this revised
Requirements snapshot on 2026-12-09 KST before material ADR decisions.
The requester then clarified on the same date that connection failures retain
saved entries and that removal requires a deliberate user action.
