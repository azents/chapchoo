---
title: "Reconnect through any relay instance"
created: 2026-12-14
implemented: 2026-12-14
tags: [relay, recovery]
document_role: primary
document_type: requirements
snapshot_id: reconnect-261214
---

# Reconnect through any relay instance

The requester confirmed that an open session should survive a brief outage
even when reconnecting reaches another instance. A healthy connection
should remain open. The service should require no special gateway policy.

## REQ-1. Preserve ongoing work

An iPhone using a paired Mac can continue an outstanding operation through a
brief interruption of either or both connections. Any healthy instance in
the same deployment can accept the reconnect. Both devices see one ordered
conversation without resubmission or another pairing prompt.

## REQ-2. Distinguish interruption from disconnection

Delay the disconnect decision for a bounded grace period. End the session
when recovery times out, the device is removed, access expires or continuity
cannot be established safely. Retain single-instance operation without
requiring an external service.
