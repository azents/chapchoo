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

The Connector reserves capacity before admitting a native start. A reservation
can expire before admission. Once admitted, its generation cannot issue
another start. A replacement stream needs the same authenticated executor
and the original generation, thread and capture to take over an observed
worker. A pending start retains its original physical launch binding.

Compatible Codex work shares a process outside main Chat. Each worker owns
its capture and routes operations by native thread and observed turn. The
Mac process catalogue tracks all surviving process identities and reads the
legacy shape. Stopping a worker preserves its siblings.

The separate transcript receives ordered display records and keeps replay
receipts. Private tool payloads stay out of the transcript. Worker permission
requests retain the original responder and occurrence. The native deadline
runs even without a Control stream, and an immutable answer can return to
the same responder after a lost RPC reply.

The Connector advertises no Work Session support at this checkpoint. Later
phases connect delegation tools, the private inbox, recovery and owner views
before enabling the capability.
