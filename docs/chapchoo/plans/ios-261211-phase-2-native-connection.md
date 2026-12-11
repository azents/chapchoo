---
title: "iOS Client Parity Phase 2 Execution Plan"
created: 2026-12-11
tags: [ios, client, planning]
---

# Phase 2: Native connection and workspace navigation

## Phase Execution Plan

- Phase: 2, Native connection and workspace navigation
- Branch/base: `codex/ios-native-client-connection` → `main` after the Phase 1 merge
- PR boundary: Native connection, session and workspace ownership.
- Inputs: Phase 1 Client fingerprint and the approved app identifiers.
- Deliverables: Swift bindings, validated HTTPS and LAN HTTP, verified sign-in,
  Keychain sessions, server and account management, and workspace navigation.
- Non-goals: Agent mutations, Chat, and deployment routing.
- Interfaces: Generated Client bindings, typed server records and session-scoped
  RPCs. Feature views consume display values and actions.
- Approved Design mechanisms: M1–M6, M12
- Authority references: REQ-1 through REQ-3, D1–D3, and
  [Design revision 1](../design/ios-261211-client-parity.md).
- Design delta: None
- Removal obligations: Replace the standalone welcome view and smoke journey.
- Absence verification: A fresh launch opens server addition and the previous
  welcome-only code and tests have no callers.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Contracts and transport | Primary agent | `swift/tools`, iOS connection feature | Phase 1 | Generated and verified Client transport | Swift unit and transport tests |
| Session and navigation | Primary agent | iOS composition, settings and workspace views | Verified transport | Scoped app state and native UI | Simulator acceptance |

- Integration order: Bindings, transport, session store, then native routing.
- Independent review: `/root/ios_parity_reviewer`, read-only on the integrated diff.
- Final validation: Swift lint, simulator tests, and both release artifacts.
- Scope-drift check: Preserve the published descriptor and deployment routes.
- Context checkpoint: Phase 3 uses the active verified session for Agents and Chat.

The Release simulator verified first launch, local-address warning, stable
fingerprint and same-socket login, rejection on replacement, peer shutdown,
startup cancellation and socket release, descriptor origin policy, plus
Keychain session and workspace restoration. The simulator app and unsigned
device archive built successfully. Full acceptance still covers live HTTPS
discovery and its redirect policy, account switch and sign-out interactions,
and the Phase 3 Agent and Chat journeys.
