---
title: "Preserve an active Mac session across relay stream changes"
created: 2026-12-14
implemented: 2026-12-14
tags: [relay, continuity]
document_role: primary
document_type: requirements
snapshot_id: relay-261214
---

# Relay session continuity

## REQ-1. Continue the active session

An iPhone using a paired standalone Mac can keep using its account when an
intermediary limits the lifetime of a streaming request. The user should not
need to change gateway timeouts, pair again or resubmit an action. In-flight
requests and subscriptions continue in order across replacement streams.

## REQ-2. Respect the existing trust boundary

Stream replacement must preserve device removal, grant expiry, cancellation
and the original account boundary. An unrecoverable interruption must end the
channel without transparently reissuing a user action.
