---
title: "Mac Agent Workspaces Decisions"
created: 2026-12-15
tags: [macos, desktop, agent-workspace]
document_role: primary
document_type: adr
snapshot_id: workspace-261215
---

# Mac Agent Workspaces Decisions

- Snapshot: `workspace-261215`
- [Requirements](../requirements/workspace-261215-mac-agent-workspaces.md)
- Autonomous mode. The delegated technical interviewee owns D1–D6.
- The requester set the breaking pre-release boundary. Product scope stays with the requester.

## Decision map

The fixed outcomes are one configurable Mac root, readable stable ownership,
unchanged dedicated environments, verified relocation, private state separation,
and continuity during normal moves. Implementation names, file layout in the
source tree, helper factoring and fixture names remain local choices.

| ID | Decision | Requirements |
| --- | --- | --- |
| D1 | Mac path authority | REQ-1, REQ-2, REQ-3, REQ-6 |
| D2 | Hosted binding proof | REQ-2, REQ-5, REQ-6 |
| D3 | Original file continuity | REQ-3, REQ-5 |
| D4 | Admission and execution | REQ-4, REQ-5 |
| D5 | Root switch and recovery | REQ-4, REQ-5, REQ-6 |
| D6 | Compatibility and rollout | REQ-1, REQ-4, REQ-6 |

## D1. Private Mac catalog (accepted)

For workspace-261215/REQ-1, REQ-2, REQ-3 and REQ-6, use one private SQLite
catalog per macOS user outside the movable tree. Bind stable scope and Agent
IDs to transactionally reserved components and pinned APFS identities. The Mac
revalidates these on reopen. Missing evidence suspends access. A manifest on
the movable volume alone loses inventory on detach and can travel with a clone.
The catalog must survive restart and be backed up with private app data.
Execution authority remains with the existing owners.

## D2. Stable hosted binding (accepted)

For workspace-261215/REQ-2, REQ-5 and REQ-6, authenticate a random per-Agent
secret held in the private Mac catalog over the authenticated channel. Store
only a domain-separated assignment-scoped digest on the server. Require the
existing current account, session, ownership and Mac continuity checks. Pin
and verify the APFS directory locally before readiness and execution admission.
The secret never travels with copied files. A server-side physical directory
witness would require distributed replacement on every copy. Stable binding
avoids that dependency and makes the Mac responsible for physical verification.
Lost private evidence cannot be reconstructed from a folder name.

## D3. Mac original references (accepted)

For workspace-261215/REQ-3 and REQ-5, keep each file's physical identity in
the Mac catalog behind an opaque token scoped to its binding and relative
path. Authorize the exact receipt first and verify the opened descriptor.
Publish a Mac-specific reference, keeping existing non-Mac contracts.
Carry a token across generations only after the source and destination are
verified. Switch mappings with the root. In-place edits retain authorization.
Missing or replaced originals stay missing. Uncertainty blocks relocation.
Rewriting historical paths and witnesses on every server would couple every
move to every previous message. Local evidence must remain durable for as
long as the corresponding original can be read.

## D4. Drain on the admitting execution (accepted)

For workspace-261215/REQ-4 and REQ-5, install durable move-scoped admission
barriers for affected assignments before retiring any owner. Preserve exact
receipt reads, drafts, approvals and already admitted work. Drain in order on
the admitting execution. If new input is necessary or delivery is uncertain,
stop before copying and permit a safe return to normal admission. Use existing
status surfaces for maintenance. Transferring pending work to another
execution would weaken saved dispatch grants and require new replay semantics.
Moves may wait or require retry. Ordinary revocation stays authoritative.

## D5. One commit on the Mac (accepted)

For workspace-261215/REQ-4 through REQ-6, freeze the participant set in a
durable journal. Every active assignment must acknowledge its barrier. Wait
for disconnected active participants. Keep dormant files inventoried and
reserved. Use owner-controlled APFS, descriptor-relative copying and verified
source stability. Commit all paths and original mappings with a single SQLite
generation switch. Preserve originals. Block on conflicting edits. Release
barriers idempotently against the committed generation and retain terminal
move IDs to reject delayed requests. A path commit spanning independent
servers adds a second authority. A partition may delay resumption, never
select a different generation.

## D6. Breaking development cutover (accepted)

For workspace-261215/REQ-1, REQ-4 and REQ-6, ship one storage and protocol
epoch. Coordinate stopped upgrades, archive old state offline and require
explicit reprovisioning of incompatible development Mac assignments. Block
incompatible input. Preserve unrelated account and cloud data. A conversion
tool and distributed rekey would extend support for unreleased formats.
Paired rollback is possible before new writes. No runtime legacy path, mixed
operation or dual write remains. No data deletion, reset, migration or
deployment is authorized by this record.
