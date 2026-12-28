---
title: "Chat Notifications and Unread Messages Decisions"
created: 2026-12-29
document_role: primary
document_type: adr
snapshot_id: push-261229
tags: [chat, notifications, ios, desktop, web]
---

# Chat Notifications and Unread Messages Decisions

[push-261229/REQ](../requirements/push-261229-chat-notifications.md)
defines the confirmed outcomes. D1–D5 record choices made during product
design and confirmed with the Requirements.

## D1. Use published Chat messages and live permission requests

`push-261229/ADR-D1` · Accepted · 2026-12-29 · Requester

`push-261229/REQ-1`, `push-261229/REQ-6`, `push-261229/REQ-7`

Use the private conversation host's committed incoming messages regardless of
producer. A Hosted server owns Hosted publication even when a Mac performs the
work. The Standalone Mac owns its local publications. This gives progress,
scheduled reports and final replies the same behavior and prevents double
production by a Connector. Identify a message by its immutable receipt. Repeated
text can represent distinct publications. A live permission request has its
own identity and original deadline. It remains independent of message counts.

## D2. Suppress ordinary alerts using evidence of attention

`push-261229/ADR-D2` · Accepted · 2026-12-29 · Requester

`push-261229/REQ-1`, `push-261229/REQ-2`, `push-261229/REQ-6`

An idle Mac can keep Chat open indefinitely. Use foreground visibility of the
specific message together with actual interaction in its conversation. Give
that evidence five seconds to reach the host before it sends ordinary alerts
to the other devices. Apply the interval independently to each publication.
Use OS grouping for related messages. Permit permission alerts immediately
and preserve the original 180-second deadline. Cleanup of delivered alerts
is best effort and independent of the ability to read or respond.

## D3. Keep a shared read position and a separate mute preference

`push-261229/ADR-D3` · Accepted · 2026-12-29 · Requester

`push-261229/REQ-2`, `push-261229/REQ-3`, `push-261229/REQ-4`

The conversation host owns the private reader's position. Preserve the
visit's initial unread divider as the owner reads across devices. Aggregate
counts per Agent and server. Only the native client sees all its independent
connections and can combine their latest totals. A single mute preference
per owner and Agent silences messages and permissions across devices without
changing those totals. Native permission remains local to the app installation.

## D4. Preserve the original conversation and authorization

`push-261229/ADR-D4` · Accepted · 2026-12-29 · Requester

`push-261229/REQ-4`, `push-261229/REQ-5`, `push-261229/REQ-6`

Resolve the original connection when opening or replying. Use ordinary
authenticated text submission for a native reply. Retain failures and let
the owner choose whether to resend or delete. A lost response may conceal a
successful send, so do not automatically submit it again. Keep permission
actions inside the existing live review flow, which checks current authority
and rejects expired requests. A notification conveys no permission.

## D5. Allow independent delivery infrastructure

`push-261229/ADR-D5` · Accepted · 2026-12-29 · Requester

`push-261229/REQ-4`, `push-261229/REQ-7`

Prefer a compatible direct route. Allow a client-selected push service and
optional embedded service on a self-hosted installation. Reserve the official
default without launching a public service. Keep publisher credentials private
and encrypt previews for the receiving device across a forwarder. A working
Mac can present locally. Select one presentation path per destination.
Separate the common notification policy from Apple delivery so a future
Windows or Android client can supply its own delivery adapter. OS permission
or delivery failure must leave the original Chat usable.

## D6. Recover short-lived pending notification deliveries

`push-261229/ADR-D6` · Accepted · 2026-12-29 · Requester

`push-261229/REQ-1`, `push-261229/REQ-2`, `push-261229/REQ-6`, `push-261229/REQ-7`

Retain pending delivery references and their original timing at the conversation
host. A process-only timer loses notifications if the host restarts during the
five-second attention window. Reference the publication or live request and the
intended registration. Keep content in the original records. On restart, resume
only unexpired pending work, rechecking eligibility and ownership before dispatch.
Neither the initial delay nor the approval deadline restarts. Discard stale work
without scanning history to create deliveries on reconnect. This recovery covers
notification delivery only. It never resubmits a user's message or answer.

## D7. Restrict forwarding to destinations approved by the host operator

`push-261229/ADR-D7` · Accepted · 2026-12-29 · Requester

`push-261229/REQ-4`, `push-261229/REQ-7`

The Hosted operator authorizes compatible push service origins. On a personal
Standalone Mac its local owner holds that authority. A client chooses among
those services. Registering a new destination requires approval once on the
host. Accepting arbitrary public HTTPS URLs would let a remote client direct
host traffic and delivery metadata to unapproved parties. Validate the selected
destination again at dispatch. Withdrawing permission stops future dispatch
to that destination. Changing the origin requires fresh authorization and
registration. Selection never grants access to a publisher's signing keys.
