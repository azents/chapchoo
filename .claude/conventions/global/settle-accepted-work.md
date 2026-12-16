---
title: "Treat unverifiable success as failure; never model a separate unconfirmed outcome for accepted work."
---

# Settle accepted work

- Give accepted work an owner and a bounded deadline that survives retries and restarts. While work is in progress, the owner checks authoritative evidence and recovers the same operation.
- If the owner cannot establish success, record failure with its cause, preserve the user's input, and provide a safe next action. Missing confirmation is a failure reason, not a separate state.
- Keep evidence of possible late effects to fence them or recover safely. Failure to verify is not proof of non-execution and does not authorize replay.

## Bad

Leave a request in `UNKNOWN` or reset its deadline each time a worker takes it.

## Good

Recover the same request until its deadline. On expiry, fail it with the reason and provide a safe recovery action without replaying an unverified effect.
