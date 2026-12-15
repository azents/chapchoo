---
title: "Mac Agent Workspaces Requirements"
created: 2026-12-15
updated: 2026-12-15
tags: [macos, desktop, agent-workspace]
document_role: primary
document_type: requirements
snapshot_id: workspace-261215
---

# Mac Agent Workspaces Requirements

- Snapshot: `workspace-261215`
- Document reference: `workspace-261215/REQ`

## Problem

Mac Agent working directories are buried in application data under opaque names.
A single Mac can run local Agents and Agents from several installations and
accounts. Display names alone cannot tell the owner which files belong together.

## Primary Context

### Primary Actor

A macOS user running Chapchoo on a Mac that supplies Agent execution.

### Primary Scenario

The owner creates a local Agent and supplies this Mac to two server accounts
with identically named Agents. From Mac settings the owner can identify and
open each actual working directory, move them together to a dedicated location,
and continue the same conversations with the same Agents.

## Supporting Scenarios or Effects

- Fresh installations need no setup. Pre-release installations can break compatibility.
- A phone using Relay continues to access the same Mac Agent.
- Removing a drive or disconnecting an account must not cause a fresh workspace
  to replace an existing one.

## Goals

Predictable Agent-owned working directories, readable ownership, and safe
relocation across supported Mac storage without breaking execution continuity.

## Non-Goals

Per-Agent project selection, additional skill installation or memory products,
changes to cloud storage layout, new runtime permissions, and migration of
credentials, conversations or private harness state are excluded.

## Requirements

### REQ-1. One root for the current Mac user

**Acceptance criteria**

- Fresh installs use `~/.chapchoo` without an onboarding choice. The owner can
  select a dedicated root in This Mac settings. The chosen directory itself is
  the root. Choosing before first use requires no data transfer.
- The choice covers all Agents executing on this Mac, including server-owned
  assignments. Signing into a server, using Relay, or connecting to an Agent
  running elsewhere creates no additional local workspace.
- Dedicated single-Agent containers and VMs keep their existing layout.

### REQ-2. Readable, stable ownership

**Acceptance criteria**

- Relative to the root, local Agents use `agents/<agent>/workspace`. Hosted
  Agents use `servers/<server>/accounts/<account>/agents/<agent>/workspace`.
- Use readable initial names including Unicode, safe single folder components
  and short account labels. Resolve collisions within each parent with visible
  suffixes such as `-2`, including case and equivalent Unicode spellings.
- Equal names across servers or accounts stay separate. Renaming a display
  label, switching teams, restarting or reconnecting the same identity preserves
  the assigned location. Names alone never authorize adoption of existing data.
- Disconnecting an account or withdrawing hosting preserves its files. A new
  Agent with a reused name cannot inherit them. Deleting retained data requires
  separate explicit confirmation.

### REQ-3. Locate the actual workspace

**Acceptance criteria**

- The Mac creation flow previews the proposed path and ownership, including
  the connected account when Use this Mac is selected. Cancellation leaves no
  Agent folder. Retrying one save creates at most one workspace.
- Mac settings show the selected root, count, local or server/account ownership
  and paths. Distinguish ambiguous rows with team and handle where applicable.
  Settings and Agent details open existing directories in Finder.
- Launch, resume, managed AGENTS.md updates and workspace files use the same
  directory. Keep other Agent-specific folders possible alongside workspace.
- Root selection and Finder actions stay local. Web, phone and other accounts
  receive no Mac storage configuration or inventory from these controls.

### REQ-4. Explicit, reversible relocation

**Acceptance criteria**

- Use the new layout exclusively after cutover. Previous development builds,
  on-disk layouts and wire contracts need no compatibility mode. Retain
  previous data without silently deleting or adopting it. Offer the default
  or a custom root.
- Show affected Agents and accounts, current and proposed locations, total
  size and interruption before confirmation. Reject inaccessible, unsupported,
  overlapping, occupied or undersized destinations without changing the source.
- Support another suitable local disk. Verify the complete set before switching.
  Show progress and allow hiding and reopening it. Retain originals, show their
  location and size, and never merge or overwrite unrelated files.
- Restoring the default transfers the latest active files. Confirm preservation
  of prior originals and stop for conflicting edits.

### REQ-5. Preserve work and server assignments

**Acceptance criteria**

- Preflight verifies affected assignments and waits for running work and
  pending decisions to finish. Cancellation before starting changes nothing.
- While moving, pause new execution for affected Agents and preserve accepted
  messages in order with visible delivery state. Unaffected Computers continue.
  Remote clients show the hosting Computer's maintenance in the status
  indicator without adding connection errors to Chat.
- After verification the same Agents resume without re-pairing. Conversations,
  current working files, instructions and previously accessible attachment
  originals remain usable under the same access checks. A substituted file
  cannot become an authorized original through relocation.

### REQ-6. Recover without a silent reset

**Acceptance criteria**

- On interruption or restart keep the last verified location authoritative.
  Do not run two copies, expose a partially switched set or recreate a missing
  workspace as empty. Report the affected scope and a safe next action.
- On drive loss suspend affected execution. Reconnect the drive or locate the
  verified original folder and retry. Unrelated workloads stay available.

## Fixed Constraints

The host determines the effective workspace. Folder organization grants no
additional filesystem access. Preserve existing Agent ownership, isolation
between account selections, attachment checks and native execution safeguards.

## Open Assumptions

Example folder labels and UI copy are illustrative. Supported storage must be
able to preserve the required identity and recovery guarantees.

## Confirmation

The requester selected autonomous design on 2026-12-15 in response to the
REQ-1 through REQ-6 brief, explicitly replacing deferred legacy operation
with a clean, breaking pre-release cutover. Relocation within the new layout
retains the continuity requirements above.
