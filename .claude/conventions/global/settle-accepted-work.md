---
title: "Fail work whose success cannot be verified without blocking independent work; never add an unconfirmed outcome."
---

# Settle accepted work

- Give accepted work an owner and a bounded deadline that survives retries and restarts. While work is in progress, the owner checks authoritative evidence and recovers the same operation.
- If the owner cannot establish success, record failure with its cause, preserve the user's input, and provide a safe next action. Missing confirmation is a failure reason, not a separate state.
- Keep already-authorized work that does not depend on the failed result available. An optional dependency's failure degrades only its own capability.
- Preserve necessary authorization, safety, and duplicate-effect checks on the affected operation. A missing acknowledgement does not authorize replay.

## Bad

Leave a request in `UNKNOWN`, or fail it but keep unrelated work waiting on it.

## Good

Fail the timed-out request, retain its input and provide recovery. Release independent queued work without replaying the failed request.
