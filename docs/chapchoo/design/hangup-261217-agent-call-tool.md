---
title: "Agent Voice Hang-up Design"
created: 2026-12-17
tags: [voice, chat, backend, frontend]
document_role: primary
document_type: design
snapshot_id: hangup-261217
---

# Agent Voice Hang-up Design

## Design Authority

Revision: 4

| ID | Class | Authority | Mechanism |
| --- | --- | --- | --- |
| M1 | decided | ADR-D1; REQ-1 | Expose a fixed built-in `hang_up` through the native-owner relay; strict empty input, fixed owner authority and a named built-in approval exemption. |
| M2 | decided | ADR-D1; REQ-1 | Bind the sole eligible lease at Control admission. Transactionally revalidate and retire only the admitted lease using its existing identity and current source. |
| M3 | decided | ADR-D2; REQ-2 | Observe exact retirement via owner caption polling and normal lease renewal. Abort browser media silently; the Connector stops its original native voice lane independently. |
| M4 | derived | M1; REQ-1 | Use supported V3 startup instructions to tell backing Codex how to invoke the tool. Never encode a call identifier or use text as authority. |
| M5 | decided | ADR-D3; REQ-1, REQ-2 | Preserve the canonical catalog and its sealed evidence. Advertise the local voice tool only after authenticated discovery at launch and on the current route. Verify rollout compatibility, stale-call fencing and browser teardown. |

## Authority and feasibility

The current unique active call, authenticated `ConnectorSource`, launch
application and private owner checks supply the retirement boundary. Start,
renewal, capture and retirement preserve their original lease identities.
No new database schema, invocation history, browser action input or new owner
confirmation pathway is required. Distinguish retired from native caption
closure and network errors. For a remote media close, release media immediately
and confirm whether the exact lease was already retired before issuing an
owner End or showing a connection error. The stock V3 `realtimeStartInstructions` field
can guide the backing model. A fresh tool invocation at Control admission
can act on the sole active call then present; stock Codex does not attest
which earlier spoken turn motivated the invocation. This feature does not
interpret spoken content or promise that the model will choose the tool.

## Removal and Replacement

Keep the fixed `send` validator and augment the native owner's local catalog
after validation, using an authenticated route hint like attachment support.
The starter's launch identity is exchanged only between Connector and Control.
Replace the fixture's native one-tool assumption, not the sealed base catalog.
Leave explicit publication and ordinary approval policies unchanged.

## Test Strategy

Use the packaged browser fixture with a deterministic explicit MCP action
and a media endpoint that remains healthy until the product closes it. Verify
microphone and connection release, composer restoration and no message/work
effect. Use PostgreSQL and SQLite for retired/successor/cross-scope cases and
the existing release compatibility fixture for the stock startup option.
Only synthetic calls and test credentials are used. Missing integration
prerequisites block that evidence; unit tests do not qualify spoken behavior.

## Design Approval

Autonomous mode. The delegated technical decision owner approved revision 4,
exact IDs M1, M2, M3, M4, M5 on 2026-12-17 (KST), including argument-free
invocation, exact lease binding and additive Relay discovery while preserving
the sealed `send` catalog.
