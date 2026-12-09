---
title: "Desktop Server Connections Phase 3"
created: 2026-12-09
tags: [desktop, client, implementation]
---

# Phase Execution Plan

- Phase: 3 of 3, use remote Agents and Chat through shared workflows.
- Branch/base: `codex/desktop-client-workflows` → `codex/desktop-client-sessions`.
- PR boundary: shared Agent catalog and creation, shared Chat and settings,
  owned file operations, and activation after integrated acceptance.
- Inputs: verified Client addresses, account sessions, workspace selection and
  the desktop context shell.
- Deliverables: Agent creation and model connection, a real hosted response,
  scoped Chat reads and writes, Activity and History, approvals, Stop and files
  in the approved shared presentation.
- Non-goals: provider registration, desktop server mode, and new hosted
  administration capabilities.
- Interfaces: exact account/workspace/Agent scope, generated Client RPC inputs,
  shared workflow ports and owner-specific execution capabilities.
- Approved Design mechanisms: M6–M8, with M3 and M4 for session binding.
- Authority: REQ-4, REQ-7, REQ-8, ADR-D2–ADR-D4 and the existing private owner
  conversation, authentication and attachment Specs.
- Design delta: None.
- Removal obligations: retire unscoped Agent IDs and direct Standalone
  singleton calls from shared controllers. Remove the development-only gate
  once complete acceptance supports enabling Client mode in package builds.
- Absence verification: context collision and late response journeys, complete
  Standalone regression coverage, and reads/mutations through both adapters.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Hosted operation adapter | Primary agent | Native client operations and generated protocol projections | Verified session and scoped workspace | Typed Client methods with server-owned permission and receipt behavior | Disposable server and exact scope fixtures |
| Shared Agent workflows | Primary agent | Desktop Agent list and creation/settings controllers | Desktop adapters and existing design system | Same Agent creation and model connections in both contexts | Creation, duplicate prevention, uncertain results and permissions |
| Shared Chat and files | Primary agent | Chat views and action/reader adapters, native transfer | Hosted conversation and file capability | Scoped messages, approvals, Activity, History, settings and originals | Standalone and hosted journeys |
| Activation and verification | Primary agent | Desktop shell, E2E, current Specs | All three workstreams and qualified fixtures | Signed installed app verified against the confirmed matrix | Local hosted server and CI |

- Integration order: scoped native Client calls, common Agent workflows, common
  Chat controllers and file actions, then complete validation and activation.
- Independent review: `/root/client_phase_reviewer` reviews the integrated diff.
- Scope-drift check: preserve existing ownership boundaries and avoid offering
  remote actions the current owner cannot perform.
- Final validation: existing PR checks, source-to-generated protocol verification,
  real hosted file/runtime prerequisites, signed native review, and current Specs.

## Validation checkpoint

- Client and Standalone use one Agent wizard and Chat surface with scoped native
  adapters. The installed-app release gate stays closed pending native acceptance.
- The desktop browser suite checks late Send receipts across colliding Agent IDs
  and session loss during an open Chat, alongside Standalone regressions.
- The disposable local Hosted pickup test passed against the product backend,
  Docker Computer Connector, deterministic Codex fixture and versioned RustFS.
  It verifies original content and the Agent's published attachment at the server
  boundary.
- The signed app on macOS 27 opened the Client surface, verified the loopback
  descriptor, signed in, and reused the Keychain session after reinstall.
  The live RPC exposed the server's twenty-item pagination limit. The corrected
  app listed the remote Agent, opened Chat, uploaded two fixture attachments,
  and kept the account rail operable while the Agent sidebar was collapsed.
- The complete signed Client journey and appearance checks on older supported
  macOS releases remain part of release qualification.
- The previous phase passed all 17 CI jobs in 23 minutes 20 seconds. The macOS
  native job waited five minutes for a runner and spent 12 minutes 45 seconds
  building and running the Rust test target.
