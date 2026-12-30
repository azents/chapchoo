---
title: "Independent chat messages and delivery results"
created: 2026-12-31
document_role: primary
document_type: requirements
snapshot_id: delivery-261231
tags: [chat, delivery, recovery]
---

# Independent chat messages and delivery results

Snapshot `delivery-261231` · Document `delivery-261231/REQ`

## Problem

A missing confirmation for one send can occupy the composer or prevent a
later connection from using the conversation. A real delivery can also
arrive after the original request has gone away.

## Primary Context

### Primary Actor

An authorized owner chatting with an Agent on iOS, macOS or the web.

### Primary Scenario

The owner sends a message, gets no confirmation and sends another message
while the Agent is busy. The second send proceeds independently. The first
succeeds or fails on its own deadline. The owner can retry a failure in
place and can still see every actual delivery, including late ones.

## Supporting Scenarios or Effects

A result can arrive twice, out of order, after removal, during a retry or
after reconnect. An idle Agent must remain usable after earlier failures.

## Goals

Keep a connected conversation writable and its transcript faithful to delivery.
Make failures actionable on the affected message.

## Non-Goals

No offline sending, automatic retry of a failed message, change to model
response time limits, or change to who can use a conversation.

## Requirements

### REQ-1. Independent results

A request and its results have independent identities and lifetimes.

**Acceptance criteria**

- Recording a delivery result and removing its matching outstanding request
  take effect together. A result remains valid when that request is absent.
- Every distinct result appears once, including multiple results for one
  request, in any arrival order. A repeated result adds nothing.
- Removing a failed request does not suppress a later actual delivery.

### REQ-2. Bounded failure

A send stays in progress until success or failure. Missing confirmation
by the deadline is a failure reason.

**Acceptance criteria**

- With no further user action a timed-out send fails and retains its text
  and attachments for retry or removal. There is no separate unconfirmed state.
- Reconnection, reopening and restart preserve the original delivery deadline.
  A late success can still resolve that exact failure.

### REQ-3. Independent attempts

Each send has its own outcome and time budget.

**Acceptance criteria**

- A new send neither completes an old send nor changes its deadline.
- A stalled, failed or removed attempt cannot hold up unrelated sends.
  Receiving one result changes only its matching request.

### REQ-4. Available composer

An authorized owner with a verified connection can submit valid messages
while other work continues.

**Acceptance criteria**

- A busy Agent, another submission, a missing receipt or an earlier failure
  leaves the composer available. No manual release or delivery check is required.
- Sending identical text and attachments again is allowed.

### REQ-5. Retry in place

Send Again retries the failed message with its complete original contents.

**Acceptance criteria**

- One existing bubble returns to sending with a fresh attempt and deadline.
  Failure returns it to failed. Success shows the actual delivery.
- Retry alone adds no bubble. An earlier attempt's late result remains
  visible without settling the retry. Two actual deliveries both appear.

### REQ-6. Duplicate handling

Distinguish the owner's intent to send again from repeated transport of
one request or result.

**Acceptance criteria**

- Each press of Send for a submitted draft creates an independent request.
  The same request executes at most once, even after its removal or restart.
- Content equality never merges messages. A repeated result is recognized
  independently of the request. A failed send is never automatically reissued.

### REQ-7. Session recovery

The conversation remains usable across delivery failures and reconnection.

**Acceptance criteria**

- An old failure cannot block reuse of a live session, including after a long
  idle interval. Session preparation itself terminates within a bounded time.
- After interruption, requests and results recover independently. Reconnecting
  alone never repeats a previously dispatched message.

### REQ-8. Consistent recovery across clients

The same owner observes the same delivery semantics across supported clients.

**Acceptance criteria**

- Exercise the scenarios above on web, macOS and iOS, including linked iOS
  and Mac use, with reordered results, disconnection and restart.
- The shared delivery service and Codex integration preserve those outcomes
  when the original client is no longer active.

## Fixed Constraints

Preserve conversation privacy, access checks, source boundaries, attachment
integrity and existing conversation history. A delivery result records the
owner's message reaching the Agent. Agent replies remain separate messages.

## Open Assumptions

No outstanding product choice within the agreed scope.

## Confirmation

The requester specified the send, retry and independent result behavior,
then directed technical design against the consolidated scope on 2026-12-31
(KST). Technical decisions are delegated. Implementation is separate.
