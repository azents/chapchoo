---
title: "Standalone First Local Agent Requirements"
created: 2026-12-07
tags: [desktop, standalone, agent, macos]
document_role: primary
document_type: requirements
snapshot_id: standalone-261207
---

# Standalone First Local Agent Requirements

- Snapshot: `standalone-261207`
- Document reference: `standalone-261207/REQ`

## Problem

The desktop bundle can open a Chapchoo window. A person who wants to use
Chapchoo alone on a Mac needs a complete local journey from opening the app to
receiving a response from their own Agent.

## Primary context

One person opens the packaged macOS app, enters their local space, connects
Codex while creating an Agent, sends a message, and receives a response from
Codex running on that Mac. They can reopen the app and find the same Agent and
its working files.

## Requirements

### REQ-1. Open the local space directly

- A fresh installation opens the local Agent list. An empty list offers
  **New Agent** using the shared desktop presentation and density.
- The person goes directly to the local space. Chapchoo sign-in, account
  selection, Team management, and installation administration belong to
  server-connected experiences.
- The packaged app provides the local product service. A person can open the
  local space on a Mac with Docker absent and with no separately deployed
  Chapchoo server.

### REQ-2. Use the app's current environment as the default Computer

- On macOS, the app uses the Mac where it runs as the default Computer.
  The creation flow already has that destination selected.
- Agents created in the same local space use the same Computer. Each Agent
  receives a separate persistent working space furnished by Chapchoo.
  Creating another Agent preserves the earlier Agent's working files.

### REQ-3. Connect Codex before saving an Agent

- During **New Agent**, the person selects a saved Codex connection or
  completes a new connection before saving the Agent.
- Cancelling creation before the Agent is saved leaves the Agent list
  unchanged. Once saved, the Agent appears in the local list and can be opened.

### REQ-4. Receive a response from the local Agent

- The person opens the saved Agent, sends a text message, and sees an actual
  Codex response in the conversation. The harness executes in the same local
  environment as the desktop app using that Agent's working space.
- While one Agent is working on the Mac, the person can start another Agent
  and receive its response. Each Agent uses its own workspace and selected
  Codex connection during concurrent execution.
- Standalone settings let the person choose **Chapchoo-managed Codex** or
  **Local Codex**. Chapchoo-managed Codex is the default and the app obtains
  its runtime when local execution first needs it.
- With Local Codex selected, the app uses the person's compatible Codex
  installation on the Mac. If that installation is incompatible, the app
  explains that it needs an update and waits for the person to update it or
  change the setting. If it is missing, the app explains how to install it.
- The normal journey requires a usable Codex connection and the network access
  needed by Codex. The local space and saved Agent list remain available when
  the model service is unreachable.

### REQ-5. Honor the harness's permission and approval behavior

- The selected harness's settings are the authority for file access and
  approval behavior throughout the Standalone journey.
- When Codex requests a user decision, the conversation presents the
  harness's request and returns the person's supported decision to Codex.
  The harness decides whether the requested operation can continue.

### REQ-6. Reopen the same local space

- After quitting and reopening the app, the person sees their previously
  saved Agents and finds their working files in the same spaces.
- Opening the app again continues to use the same local Computer.

## Fixed constraints

- Standalone is a personal, single-user product mode. A future external
  server connection has its own account context.
- The shared-Computer relationship follows
  [computer-261102/ADR-D20](../adr/computer-261102-agent-computer-foundation.md#d20-permanent-cloud-dedication-and-shared-local-computer-association).
- Desktop navigation and spacing use the
  [Chapchoo design system](../../../DESIGN.md#balanced-desktop-density).

## Follow-up scope

Follow-up product design can address first-run model-connection onboarding,
selection of existing Mac folders, additional Computers, external server
and account switching, Computer Provider settings for remote connections,
and Server mode.

## Confirmation

The requester approved this Requirements snapshot on 2026-12-07 KST. It
includes the local-first layout and execution environment, model connection
before creation, app-provided Agent workspaces, a real first response on the
Mac, and harness-owned permissions and approvals.

The requester clarified on 2026-12-07 KST that Standalone offers both
Chapchoo-managed and local Codex in settings, defaults to managed Codex, and
shows update guidance when the selected local installation is incompatible.

The requester confirmed on 2026-12-07 KST that the first Standalone release
supports concurrent execution of multiple Agents on the same Mac.
