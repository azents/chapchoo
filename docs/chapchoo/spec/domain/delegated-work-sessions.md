---
title: "Delegated work sessions"
---

# Delegated Work Sessions

An Agent can assign a private Task to one or more native Codex sessions on
a compatible execution host. The Agent retains the Task, schedules, routine
reviews and communication in its main conversation. Each assignment has a
stable product identity. An attempt has its own execution generation and a
native thread and capture source once it starts. Compatible workers can share
a Codex App Server. The main runtime has a separate connection and root.

## Participation and privacy

Open a session from its Task detail on Web, macOS or iOS. Its dedicated
transcript uses stable server ordinals for assignment, owner and Agent
instructions and normalized native display records. Scrolling upward loads
earlier events. Pages are bounded by event count and present complete message
bodies. Reconnected clients fill any gap before adding the newest events.
Web retains the selected session in the URL. Task and session IDs stay
scoped to the same Agent and owner on reads, input, stops and answers.

A direct owner instruction targets one worker, takes priority over instructions
from the main Agent and has an idempotent admission ID. A finished session with
a recorded thread can resume that thread on later input. An owner can explicitly
resend an unconfirmed instruction after a warning about repeated effects.
The resend retains a link to the original instruction and waits for an eligible
generation.

The worker reports progress or outcomes through its session-scoped tool.
Reports and notices of direct owner instructions enter the main Agent's
internal inbox. It reads them at an eligible turn boundary, giving pending
owner input precedence. The routine Task review provides a fallback check for
missing reports. Task detail pages through sessions and coordination summaries.
Coordination shows the source, session and event time. The private report body
stays in the inbox. Worker content is
visible in its session. The main Agent can publish a separate reply in Chat.

A live worker request retains its original responder, occurrence and generation.
The main conversation presents the same typed permission or form UI with the
assignment title. Permission requests use the existing notification routes
and their original 180-second deadline. The start reservation does not change
the approval lifetime.
The notification reference selects the scoped request. Worker transcript
content and internal reports do not create unread counts or notifications.

## Admission and stop

The maximum active work sessions defaults to five per Agent and can be
overridden or reset in Agent Details. A running session, unresolved generation or reservation
occupies one slot. Older eligible work is considered first. Lowering the limit
keeps existing occupants and delays new admission. A confirmed failure can use
one safe recovery authorized by the main Agent. A verified worker result and
successful native finish restore that allowance. When recovery is exhausted,
the main Agent receives a private escalation requesting a Chat explanation
and a concrete next step.

A Connector retains an unstarted launch until it can close its admission.
Confirmed worker or execution retirement releases its slot and retains any
unknown delivery evidence. The main Agent receives a private interruption
report when the exit was unexpected.

When a worker process exits during reconciliation, the Connector keeps its
capture cursor until it has published the remaining events. The recorded turn
result takes precedence over the interruption inferred from exit alone.

Main Chat Stop targets the observed main turn. The session composer Stop
targets the selected worker or its queued start. Stop All Work is available
in Agent Activity and records the worker fence
and the exact current main stop before dispatch, including previously queued
worker starts. Replay of the stop cannot cancel a later independent
assignment. Request admission and delivery recheck native source and stop
state. Late worker reports can be retained without restarting stopped work.

## Connections

- [Private Agent Tasks](agent-task-storage.md) owns responsibilities, schedules and supervision.
- [Conversation storage](conversation-storage.md#live-requests-and-original-answers) owns main Chat request and notification behavior.
- [Control runtime](runtime-process.md) owns connector lifecycle.

## References

- [Approved design](../../design/sessions-270101-delegated-work-sessions.md)
- [Work-session Store](../../../../rust/crates/persistence/src/conversations/work_sessions.rs)
- [Native worker adapter](../../../../rust/apps/chapchoo/src/connector/capture_sync/work_sessions.rs)
- [Owner API](../../../../rust/crates/rpc/src/computers/tasks/work_sessions.rs)
- [Store integration checks](../../../../rust/crates/persistence/tests/conversations/work_sessions.rs)
