---
title: "Delegated Work Sessions Phase 2"
created: 2027-01-02
tags: [sessions, agents, runtime]
---

# Phase Execution Plan

- Phase 2, Codex execution.
- Branch and base: `codex/delegated-work-sessions-runtime` on `codex/delegated-work-sessions`.
- PR boundary: independent worker runtime, session-scoped capture, preparation,
  correlated approvals and interruption. The Connector proves the capability
  before accepting execution.
- Inputs: phase 1 scoped identities and approved Design revision 1.
- Deliverables: compatible siblings run in a shared App Server outside the
  main runtime, reopen by their original thread and stop independently.
- Non-goals: owner UI, future harness integration and private report scheduling.
- Interfaces: exact current Connector, Agent and Task scope, product session,
  execution generation, native thread, and native request identity.
- Approved Design mechanisms: M2–M4, M7–M9, M12.
- Authority: REQ-2, REQ-5, REQ-6, REQ-7, ADR-D1 as amended, ADR-D2–D4 and ADR-D7.
- Design delta: None.
- Removal obligations: eliminate the single-root and single capture assumptions
  for worker paths and replace Mac single-child accounting.
- Absence verification: interleave siblings and main; reject stale or
  ambiguous routing and verify recovery detects surviving children.

| Workstream | Owner | Paths | Output | Validation |
| --- | --- | --- | --- | --- |
| Worker runtime | Primary agent | Harness App Server and native capture/storage | Shared compatible process and exact thread dispatch | Deterministic interleaving, interrupt and resume |
| Execution contract | Primary agent | Control proto, RPC, Connector and persistence | Route capability, reservation and source correlation | Stale routes, duplicate native events and scoped answers |
| Mac lifetime | Primary agent | Desktop workspaces and native process registration | Durable registration of all child roles | Recovery, old catalog decode and survivor tests |

Keep main Chat capture independent. Integrate the runtime fixtures before
admitting a worker route. Verify supported native request, replay and stop
behavior before exposing that capability. Independent reviewer
`delegated_sessions_reviewer` reviews the complete stack after publication.
Record changed interfaces, test outcomes, limits and remaining phases in
the phase checkpoint.

## Checkpoint

Worker captures use separate, lock-protected directories and restore
independently. The App Server ingress routes by native thread and tears down
volatile voice state when the driver closes. A single initialized App Server
link can open separate threads with separate captures and directories.
Mac placement records every
surviving process identity, while retaining the legacy shape for one child.
Harness verification exercised these boundaries and the existing caption
flow. Worker launch, capability negotiation, early-frame reconciliation,
scoped approvals and stop remain to be connected through the Connector.
