---
title: "Chat Notifications and Unread Messages Requirements"
created: 2026-12-29
document_role: primary
document_type: requirements
snapshot_id: push-261229
tags: [chat, notifications, ios, desktop, web]
---

# Chat Notifications and Unread Messages Requirements

- Snapshot ID `push-261229`
- Document reference `push-261229/REQ`

## Problem

People miss Agent messages and time-sensitive permission requests when away from
Chat. A Mac left open at home can make an absent reader appear available.

## Primary Context

### Primary Actor

A private Agent owner who uses Chat across Apple devices and the web.

### Primary Scenario

The owner leaves a Mac running, receives a message on their phone, and either
replies from the notification or returns to the right conversation and reads
from where they left off. The other clients reflect what they read.

## Supporting Scenarios or Effects

A paired Mac can host the conversation itself. A user can also connect to
several independently operated servers and receive a permission request while away.

## Goals

Keep notifications consistent with the conversation, preserve private ownership,
and keep ordinary Chat usable without any notification service.

## Non-Goals

Operating a public push service, shipping Android, Windows or browser push,
per-kind preferences, and guaranteed operating-system delivery or removal.

## Requirements

### REQ-1. Notify for incoming Chat messages

**Acceptance criteria**

- Each new Agent message published to the owner in Chat is eligible, including
  progress messages, questions presented as messages, scheduled reports and
  final replies. The source or completion stage makes no difference.
- Own messages, streaming fragments, internal events, task-only changes,
  history loads and repeated observations of the same publication produce
  no extra alerts. Group message notifications by conversation where supported.
  Do not throttle separate messages with a fixed cooldown or replay old alerts
  when enabling notifications or reconnecting.

### REQ-2. Respect attention on multiple devices

**Acceptance criteria**

- An owner actively reading the arriving message in the foreground conversation
  receives no redundant alert there. If the new message is visible in that chat
  and the owner interacts there within five seconds of arrival, suppress
  pending ordinary alerts on the other devices. Automatic scrolling does
  not qualify. Clear delivered alerts for read messages where supported.
- A running app, an unattended open Mac window, a connected device, background
  refresh, or dismissing a notification alone cannot mark content read or
  suppress another device's alerts. Delivery and cleanup across devices are
  best effort.

### REQ-3. Resume reading and show consistent counts

**Acceptance criteria**

- On iOS, Mac and web, resume at the first unread message with a divider.
  Keep that divider for the visit. A new-message count on the jump control
  takes the user to the latest message. Hide it at the bottom. Once caught up,
  reopening removes the divider.
- Reading advances the owner's position across devices without moving another
  active reader's viewport backwards. Count unread incoming messages per Agent,
  aggregate per server and show the combined count on the native app icon where
  supported. Keep independent servers and accounts separate.
- Hide zero counts. Center badge digits vertically and horizontally for single
  and multiple digits in both themes. Muted conversations retain subdued
  counts and contribute to totals. Reconcile counts when clients reconnect.

### REQ-4. Control and open notifications

**Acceptance criteria**

- Ask for native permission once after the first successful server connection
  or Mac pairing. If denied, guide the user to system settings only on an
  explicit attempt to enable notifications. Reading and sending remain available.
- The conversation menu toggles alerts for that Agent, including approval
  alerts, across the owner's devices. Keep the existing Agent actions accessible.
- Opening an alert takes the owner to its message under the original account,
  server and Agent. Preserve drafts and reading position in the previous chat.
  Recheck access and handle lost connectivity without opening another account.

### REQ-5. Reply from the notification

**Acceptance criteria**

- Where supported, authenticated owners can send a text reply without opening
  the foreground chat. The result appears as their usual outgoing message.
- Retain failed replies for recovery in the originating conversation. Offer
  resend and delete. When delivery may have succeeded, warn about a possible
  duplicate and let the user decide. Never automatically repeat that send.

### REQ-6. Handle permission requests safely

**Acceptance criteria**

- A newly actionable permission request is eligible immediately without the
  ordinary five-second delay. Keep distinct requests separate and omit sensitive
  action details. The alert opens the existing in-app review flow.
- Only a currently authorized owner can act on a live request in the app.
  Opening or redelivering an alert never extends the original three minutes.
  A resolved or expired request cannot be acted on again.

### REQ-7. Support independent installations

**Acceptance criteria**

- Support hosted and directly paired Mac conversations. An active Mac can
  present local alerts. A closed or sleeping host cannot be relied on to
  produce new events. Avoid duplicate local and remote presentation.
- Prefer direct delivery when available. Clients can select a compatible
  push server. Reserve the official default
  for future availability. Operators can optionally enable a push server
  within a self-hosted installation. A default with no available service
  must not appear to provide remote delivery.
- Respect system preview settings. Keep previews encrypted for each recipient
  device when using a forwarding service. Removing access or disconnecting an account
  stops new deliveries for that connection without affecting another.
- Missing permissions, an unsupported build or a push outage must not block
  conversation, approval, task execution or catch-up from the original host.

## Fixed Constraints

Keep support extensible to Windows and Android. Work within ordinary platform
capabilities. Preserve the existing private access and approval boundaries.
Official distribution credentials remain under the publisher's control.

## Open Assumptions

Operating systems control presentation, grouping, background execution and
badge updates. The exact native appearance can vary by OS release.

## Confirmation

On 2026-12-29 KST the requester confirmed all seven requirements, including
centered badge digits, before technical decisions were recorded.
