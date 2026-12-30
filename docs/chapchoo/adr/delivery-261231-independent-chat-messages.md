---
title: "Independent chat delivery decisions"
created: 2026-12-31
document_role: primary
document_type: adr
snapshot_id: delivery-261231
tags: [chat, delivery, architecture]
---

# Independent chat delivery decisions

Snapshot `delivery-261231` · [delivery-261231/REQ](../requirements/delivery-261231-independent-chat-messages.md)

The requester fixed independent send attempts, in-place retry, result identity,
late delivery and failure isolation. The autonomous technical decision owner
selects the mechanisms below. Each decision applies to both server databases
and the Mac installation where applicable.

## delivery-261231/ADR-D1 · Request and result identity

Accepted for delivery-261231/REQ-1, REQ-3, REQ-5, REQ-6 and REQ-8.

Should results have a second feed or extend the ordered Chat history?
Keep immutable Chat messages as the single receipt order. Add a durable
mapping from each source-qualified native insertion to one Chat message.
For an event without a native item ID use a producer token persisted per
actual event before reporting. Conflicting claims for the same event fail.
Multiple distinct events may name the same operation.

Reserve each request ID in its conversation for the conversation lifetime,
binding sender, operation, target intent, content fingerprint and retry
parent. Exact duplicates recover the original admission. Reject changed
payloads. Preserve historical message IDs and order, fence ambiguous legacy
nonces permanently and use operation identity for historical correlation.
Commit each new result and consume only its matching removable request
together. This costs durable identity storage and avoids divergent order,
unread state and result ownership across parallel feeds.

## delivery-261231/ADR-D2 · Evidence for late results and files

Accepted for delivery-261231/REQ-1 through REQ-3 and REQ-5 through REQ-8.

Can a late report carry its own replacement content? Bind the exact payload
and immutable file manifest durably to the authorized grant before dispatch.
Use a durable producer journal with stable event identity, bounded reads and
acknowledgement after commit. Revalidate the current reporter, original
execution, source, grant and file proof. Self-contained reports would expand
the trust boundary and repeat large payloads.

Remove withdraws the outgoing request and its retry authority immediately.
Retain unresolved publication material only while a legitimate late result
can arrive. Reuse immutable receipt content after first success. Release
unreferenced material after proven non-publication or final retirement and
journal drain. Scope destruction revokes ingestion and invokes existing
cleanup. Preserve compact replay evidence for the conversation lifetime.
This adds storage and cleanup obligations without reserving live work slots.

## delivery-261231/ADR-D3 · Publication and reconnection

Accepted for delivery-261231/REQ-2 through REQ-4, REQ-6 and REQ-7.

Should a timeout recreate the actor or release only that attempt's live
ownership? Keep the actor. Persist a single-use publication marker and
freeze the model choice per start before the effect. Serialize only the
short publication boundary for eligible operations. Replace the global
outstanding-start check for independent messages. Only a provably unspent
attempt may regain dispatch authority. A spent grant permits evidence
recovery alone. Separate bounded active calls from late correlation.

Reattach an unchanged, verified live session independently of old markers.
Changing tools or replacing the owner still requires physical safety.
Persist a finite startup deadline, fail that generation on expiry and
fence stale reports. A new safe setup cannot relaunch uncertain work.
Recreating the actor for each timeout would risk duplicate starts and
interrupt live work.

## delivery-261231/ADR-D4 · Client ownership and reconciliation

Accepted for delivery-261231/REQ-1 through REQ-8.

Should each composer wait for admission or give each send its own outbox
entry? Freeze the content, file references, scope and fresh ID at Send, then
release the composer synchronously. Keep protected local recovery scoped to
the account. Bound pre-admission separately and preserve the server's five
minutes from first acceptance. Recover by authenticated status and ordered
messages. Reconnection grants no offline dispatch authority. Ignore stale
callbacks after scope changes.

Condition retry on the exact failed parent and revalidate all files.
Preserve one pending bubble through retries. Render distinct actual results
by message identity. Remove shared busy and content checks, Set Aside and
manual confirmation. This requires coordinated client changes and explicit
reconciliation but keeps a lost response from occupying the composer.

## delivery-261231/ADR-D5 · Compatibility and migration

Accepted for delivery-261231/REQ-1 through REQ-3 and REQ-6 through REQ-8.

Can old and new writers share the same deployment? Use a coordinated
cutover with versioned admission and report paths. Drain old producers,
account for possible effects and preserve all recoverable request and
receipt identities, scopes, deadlines and dependencies. Require the new
request namespace to exclude old wire replays where historical deletion
left no evidence. Fence ambiguous reuse. Preserve authorized compatible
reads and pairing. Verify both stores before admitting new writes.

Dual writes would leave single-receipt writers able to lose or repeat
effects. Restore a consistent pre-write checkpoint only before new writes.
After the first new write use a forward repair.

### D4 addendum · Recovery before confirmed acceptance

For REQ-2, REQ-5 and REQ-6, freeze a complete, bounded, protected selection
before sending. Use private recoverable bytes or an immutable pin. Expiring
upload handles alone lose the original on retry. Release local material on
verified handoff or removal. Revalidate the complete selection for retry.

Serialize explicit retry or removal with admission of the original ID. If
still absent, close it with a durable spent reservation in the same commit.
A separate read could race a delayed submission. While disconnected, retain
only a local removal intent for later reconciliation. Never enqueue a send
for reconnection.
