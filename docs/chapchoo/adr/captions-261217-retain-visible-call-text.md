---
title: "Retention of Voice Captions"
created: 2026-12-17
tags: [backend, voice, chat]
document_role: primary
document_type: adr
snapshot_id: captions-261217
---

# Retention of Voice Captions

## ADR-D1. Commit trusted caption pulls before display

For `captions-261217/REQ-1` and `REQ-3`, use the current correlated call caption
pull, recheck the owner and original route and call binding in the same write
transaction, then expose text only through stored Chat reads. Uploading browser
text would confer publication authority; saving only on End would lose text
on disconnect; pushing native deltas would capture outside the display boundary.
Use the existing serial browser pull. Merge accepted snapshots in transaction
order, not as proof of precise rendering or native ordering. Missing captions
do not remove saved entries. Accepted by the delegated decision owner.

## ADR-D2. Retain one current speech row, without a seal or revision history

For `captions-261217/REQ-1` through `REQ-3`, store speech separately from the
immutable input and publication records, but in the same ordered owner read.
An authoritative bounded head reread replaces potentially stale caption text
without introducing versions or cursor state. An asynchronous promotion job
would leave two display paths and a timing-dependent gap at hang-up or reload.
Accepted by the delegated decision owner.
