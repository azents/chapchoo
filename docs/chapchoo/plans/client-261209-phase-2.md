---
title: "Desktop Server Connections Phase 2"
created: 2026-12-09
tags: [desktop, client, implementation]
---

# Phase Execution Plan

- Phase: 2 of 3, persist and manage scoped desktop sessions.
- Branch/base: `codex/desktop-client-sessions` → `codex/desktop-client-discovery`.
- PR boundary: verified password login, separate account sessions, management and scoped context transitions, and window material integration.
- Inputs: the credential-free discovery and Client transport from phase 1.
- Deliverables: an owned validation attempt can sign in and save exactly one account, and the shell can switch between or recover the saved contexts. Offline removal closes the local session, and the native material follows the approved layout.
- Non-goals: hosted Agent creation, full remote Chat and public Client activation before parity verification.
- Interfaces: typed validation tickets, native registry and exact-context session calls, safe account/workspace projections, and native window geometry.
- Approved Design mechanisms: M3–M6 and M9.
- Authority references: REQ-1, REQ-3–REQ-6, ADR-D3–ADR-D6, the current server session contract and Standalone lifecycle.
- Design delta: None.
- Removal obligations: replace bare-Agent navigation state and the sole WebView toolbar material as their replacements become active.
- Absence verification: context-collision and late-result coverage, native control-center measurements, and current Standalone workspace reuse.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Sessions | Primary agent | Native client state, storage and invoke handlers | Verified origin | Account-scoped sessions, retry, removal and workspace reads | Isolated registry, Keychain and server fixtures |
| Shell | Primary agent | Desktop context, settings and connection views | Native safe projections | Shared navigation, account switcher and connection management | Browser journeys and stale-response tests |
| Window | Primary agent | AppKit material and desktop toolbar styles | Approved native tiers and common layout | Stationary controls and scoped transitions | Native geometry and visual checks |

- Integration order: sessions, context and management, toolbar and integrated desktop verification.
- Independent review: `/root/client_phase_reviewer` provides read-only review of the integrated phase.
- Final validation: desktop frontend checks, native checks, scoped integration and any applicable packaged AppKit evidence.
- Scope-drift check: scope is limited to approved M3–M6 and M9. Activation with remote Agents and Chat belongs to phase 3.
- Context checkpoint: phase 1 validates the mounted endpoint and Client-only
  routing. Account-scoped Keychain storage, interrupted-save recovery, local
  removal, and the development shell are integrated. The browser fixture
  exercised validation, sign-in, account switching, the collapsed rail, and
  offline disconnect. The macOS app was signed, installed, and launched.
  Rotation reconciles pending credential generations, disconnect persists
  withdrawal before Keychain cleanup, and workspace writes use an account lease.
  Interactive AppKit inspection and older macOS material validation remain
  part of the release evidence.
