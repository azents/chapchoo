---
title: "GitHub Tools for Agents Requirements"
created: 2026-12-23
updated: 2026-12-23
document_role: primary
document_type: requirements
snapshot_id: github-261223
tags: [github, agents, tools, chat]
---

# GitHub Tools for Agents Requirements

- Snapshot: `github-261223`
- Document reference: `github-261223/REQ`

## Problem

An Agent owner needs to delegate GitHub work with a recognizable identity,
understand what access the Agent receives, and tell which changes reached GitHub.

## Primary context

### Primary actor

The owner of a private Agent in a personal or collaborative Team.

### Primary scenario

The owner connects GitHub to an Agent, selects the account and available
access, then asks in Chat for a pull request review and a comment if needed.
The owner sees progress, answers any execution approval, and can verify the
published comment and account from the result.

## Supporting scenarios or effects

- A Team shares an application for individual sign-in.
- An Agent acts as a GitHub bot or uses Git and GitHub CLI on its Computer.
- The owner investigates a failure, changes access, or disconnects one Agent.

## Goals

- Provide a consistent connection and Chat experience on Web, macOS and iOS.
- Make the actual acting identity, access and outcome clear.

## Non-goals

- Operating a Chapchoo-hosted GitHub App or requiring a separate authentication relay.
- Adding a second approval workflow or an independent per-action permission system.
- Adding a GitHub-specific card to the work status panel or shipping another provider.

## Requirements

### REQ-1. Connect an Agent across clients

**Acceptance criteria**

- The owner can connect, inspect, replace and remove GitHub under Agent details
  → Tools on Web, macOS and iOS. Each client reflects the same saved selection.
- Before saving, the owner sees who will act, the connection method, applicable
  access and the Computer authentication setting.
- A failed change preserves the previous saved connection. A failed initial
  setup grants no access. Disconnecting one Agent preserves other Agents' connections.

### REQ-2. Choose who acts

**Acceptance criteria**

- A personal access token (PAT), personal GitHub App sign-in or Team GitHub
  App sign-in enables activity as the connected user. A personal connection
  can serve multiple Agents owned by that user.
- A Team can share its GitHub App for OAuth. Members sign in individually.
  Sharing the app gives no access to another member's authorization or Agents.
- GitHub App installation authentication enables activity as the app's bot.
  The connection belongs to the Agent. Multiple Agents may use the same app.
- The selected identity applies across GitHub activity, including issues,
  pull requests, reviews, comments and newly authored commits.

### REQ-3. Respect effective GitHub access

**Acceptance criteria**

- Where GitHub supports narrower tokens, the owner selects eligible repositories
  and permitted levels for the Agent within the available grant. The selection
  applies to all selected repositories.
- The choices reflect GitHub permissions, including Contents, Issues, Pull
  requests, Actions and Discussions where available. The owner can see
  consequential bundled rights such as deletion or merge before granting them.
- The Agent receives the selected scope. Failure to obtain it cannot silently
  grant wider access. For a PAT or other fixed grant, the UI explains that the
  existing token applies and how to change it at GitHub or replace it.

### REQ-4. Use connected tools on the Computer

**Acceptance criteria**

- The Agent can use GitHub through MCP from a normal Chat request.
- One “Use GitHub authentication on this Computer” switch controls Git and
  GitHub CLI together for the selected Agent. It is off by default. When
  off, Chapchoo supplies no GitHub token to the Computer for this connection.
  GitHub MCP remains available through the connected account.
- When enabled, Git and GitHub CLI use the same identity and effective
  repository and permission scope as the Agent's connection. Before saving,
  the owner can see that other programs run by the Agent may use the token.
- On a shared Mac, enabling this option leaves unrelated Agents and the
  owner's personal Git and GitHub CLI configuration unchanged.

### REQ-5. Follow work in Chat

**Acceptance criteria**

- The existing indicator identifies GitHub use or an approval wait. The
  existing progress area describes the current operation when known.
- Individual calls remain inspectable in Full History. The work status panel
  retains its existing layout.
- Read results include findings and relevant links. Confirmed changes identify
  the acting account and link to the affected GitHub resource when available.

### REQ-6. Answer actual Codex approval requests

**Acceptance criteria**

- A Chat approval corresponds to an outstanding Codex request. Answering
  once allows that request or declines it. Declining a comment leaves it unpublished.
- Service branding follows the registered connection. A GitHub comment
  preview shows the actual acting account, target and proposed body when
  these can be tied to the specific request. Unverified details are omitted
  and the existing general approval remains usable.

### REQ-7. Recover without duplicating work

**Acceptance criteria**

- Insufficient access leads to relevant connection settings. Expired
  authorization that requires user action offers reauthentication.
  Repairing access alone never resubmits a failed write.
- A stop prevents further work. Already completed changes remain visible.
  Chat reports cancellation only for actions known to have stopped before
  dispatch. A started action still settles within its original time limit,
  including across disconnection and restart.
- When success cannot be established, the action fails. Chat and Full
  History preserve the input, the reason for failure and a safe next action
  such as opening the target pull request. A verified result links to the
  original resource where available.
- Failure to verify publication cannot establish that nothing was posted.
  Reconnecting, signing in, checking GitHub and restarting never repeat
  the write. Independent authorized work continues. Only actions that
  require the missing result must wait for proof or fail within their limit.

## Fixed constraints

- Self-hosted installations must be able to use their own GitHub credentials.
- Existing Agent ownership and Team membership boundaries apply. Keep secrets
  out of Chat, approval content, Full History and diagnostics.

## Open assumptions

- The available repositories and permission levels vary by account and app.
  Only choices GitHub can honor are offered.

## Confirmation

Confirmed by the requester on 2026-12-23 before ADR and design decisions began.

The requester confirmed the single Computer opt-in and disclosure in REQ-4 on 2026-12-23.
