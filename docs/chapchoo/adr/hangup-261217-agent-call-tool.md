---
title: "Agent Voice Hang-up Decisions"
created: 2026-12-17
tags: [voice, chat, backend, frontend]
document_role: primary
document_type: adr
snapshot_id: hangup-261217
---

# Agent Voice Hang-up Decisions

## ADR-D1. Bind the argument-free action before waiting for dispatch

Use the existing fixed native-owner MCP relay and server tool scheduler.
Accept only an empty arguments object. Bind the current authorized lease at
Control admission, before awaiting a dispatch slot. Validate and retire only
that lease in the write transaction. Dispatch-time active-call lookup can end
a replacement call; requiring callers to supply a handle contradicts REQ-1.
Only the fixed built-in `hang_up` receives the tool-specific approval
exemption. External tool settings remain unchanged.

## ADR-D2. Observe authoritative retirement on the existing owner poll

Use the owner-scoped caption poll to carry a distinct lease-retired fact,
including when the Connector cannot supply a batch. Let the existing native
owner recheck retire the sideband; the browser independently closes its media.
A Connector close notification alone is not proof the browser released audio.

Both decisions accepted by the delegated technical decision owner.

## ADR-D3. Preserve the sealed publication catalog during rollout

Keep the canonical `send` catalog and persisted preparation evidence unchanged.
Only the native Relay adds the separate `hang_up` declaration, after its
authenticated Control advertises support. The Relay records whether the
native owner launched with that declaration and exposes it only while the
current route supports it. A lost capability cannot affect `send`. The signal
does not supply runtime authority, and an old route cannot report a hang-up
success. Accepted by the delegated technical decision owner.
