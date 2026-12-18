---
title: "Voice and Chat continuity decisions"
created: 2026-12-18
tags: [voice, agent, conversation]
document_role: primary
document_type: adr
snapshot_id: continuity-261218
---

# Voice and Chat continuity decisions

This log records decisions for [continuity-261218/REQ](../requirements/continuity-261218-voice-chat-context.md).
The [technical proposal](../notes/continuity-261218-voice-chat-context.md) describes alternatives for review. Each decision takes effect when recorded below.

## ADR-D1. Return context with the first authorized lease check

For `continuity-261218/REQ-1` and `REQ-4`, the hosting authority returns an explicit, bounded startup snapshot on the initial preparation request, including when history is empty. A separate authenticated read would allow independent retries at the cost of a round trip and another authorization boundary. Bind the result to the exact call and applied operation. Revalidate before disclosing the answer. Renewals and answer checks carry no history. Failed preparation retires this attempt and leaves text available for retry. Accepted by the delegated technical decision owner.

## ADR-D2. Project the applied instruction sources into speech

For `continuity-261218/REQ-1` and `REQ-4`, preserve the applied owner source and persona precedence, with the saved profile as the default identity. Use an explicit voice prompt with native delegation semantics and leave publication and hang-up execution rules in the backing thread. A common intermediate representation could reduce drift but would change the text preparation pipeline. Require exhaustive mapping and effective provider prompt tests. Unmapped material instructions or a shadowing override block voice startup. Accepted by the delegated technical decision owner.

## ADR-D3. Read the visible conversation directly

For `continuity-261218/REQ-2` and `REQ-4`, select the latest exchanges from the single ordered Chat receipt store, including published `send` replies and each retained speech receipt in its current wording. This costs a bounded read per call. A materialized projection would introduce staleness and extra retention. Disable generic startup context and exclude private work. Maintain chronological roles and mark prior speech as potentially partial and all history as background. Include framing in both V3 limits of 128 items and 8,192 estimated tokens. Accepted by the delegated technical decision owner.

## ADR-D4. Sequence delivery at authoritative retirement

For `continuity-261218/REQ-2` through `REQ-4`, request native V3 tail flush and order post-End inputs at server lease retirement, including other devices ahead of the Connector's next poll. Keep admission, active-call steering and accepted work responsive. Preserve delivery IDs and wait for qualified retirement on that exact thread before forwarding. This avoids a new native commit protocol. Neither stop acknowledgement nor physical closure proves durability. Require ordering and complete retained corrections on active, idle and exact-resume paths. If proof fails, block rollout and revisit explicit acknowledgement or scoped reconciliation. Never replay speech as a new request. Accepted by the delegated technical decision owner.

## ADR-D5. Require versioned support across the serving route

For `continuity-261218/REQ-1` and `REQ-4`, require authenticated route capability, a versioned offer, explicit startup grant and effective runtime support. Control rejects unsupported local or forwarded routes and a new Connector rejects unversioned offers or absent grants. Enable only after all serving Control and forwarding hops enforce the check. Unlike a fleet-wide binary floor, this permits independent Connector upgrades at the cost of coordinating the serving tier. Drain new voice admission before rollback, exclude incompatible routes and preserve admitted calls and ordinary text operation. Keep startup content transient and out of logs, route metadata and client responses. Accepted by the delegated technical decision owner.
