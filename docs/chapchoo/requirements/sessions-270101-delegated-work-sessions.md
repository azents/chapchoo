---
title: "Delegated Work Sessions Requirements"
created: 2027-01-01
updated: 2027-01-02
tags: [sessions, agents, tasks, chat]
document_role: primary
document_type: requirements
snapshot_id: sessions-270101
---

# Delegated Work Sessions Requirements

- Snapshot: `sessions-270101`
- Document reference: `sessions-270101/REQ`

## Problem

An Agent working on a long request occupies the same conversation the owner
uses for everyday communication. The owner needs one point of contact and a
way to participate in a specific part of the work without managing every worker.

## Primary Context

### Primary Actor

The private owner of a Chapchoo Agent on Web, macOS or iOS.

### Primary Scenario

The owner asks the Agent in main Chat to fix a defect. The Agent delegates
investigation and a fix under one Task, then asks for an independent review.
All three assignments use Codex in the first release.
The owner enters the fix session and adds a reproduction case. The main Agent
learns of the change, handles questions, evaluates results against the updated
goal and reports the outcome in main Chat. Main Chat remains available throughout.

## Supporting Scenarios or Effects

- The owner can leave and return to a work session without taking over supervision.
- A scheduled occurrence can lead to delegated work. Future occurrences stay
  under the main Agent's supervision.
- An interrupted worker can be investigated without stopping unrelated work.

## Goals

- Keep one main conversation, one accountable Agent and independently
  inspectable work sessions.
- Let workers report to the main Agent even when the owner is absent.

## Non-Goals

- A general chat tab manager, an ownership toggle or separate worker inboxes.
- Opening the same session in an external harness application in this release.
- Running or offering Claude Code or other additional harnesses in this release.
- Automatic conversion of a native conversation between different harnesses.
- Requiring owners to configure model or reasoning settings per delegation.

## Requirements

### REQ-1. Delegate parts of an existing Task

The main Agent decides when to work directly and when to delegate. It retains
responsibility for the Task, its schedule, routines and user-facing outcome.

**Acceptance criteria**

- A short request can finish without creating a work session. One Task can
  have multiple sessions, including two sessions using the same harness.
- The owner can continue main Chat while delegated work runs. A reply in main
  Chat can finish while the Task remains active.
- Ending one or all work sessions does not complete the Task or transfer
  responsibility for later scheduled occurrences. The main Agent evaluates
  outstanding work and decides when the Task is complete.

### REQ-2. Find and inspect sessions in context

Sessions are reachable from the Activity Sheet through Task detail on all
three clients. The Conversation Work summary remains specific to main Chat.

**Acceptance criteria**

- Each row identifies the assignment, harness and status. A 20-point or
  20-CSS-pixel monochrome harness mark accompanies the text.
- Selecting a row opens its conversation. Back returns to that Task and
  returning to main Chat preserves the owner's draft.
- Normal harness replies, plans, command results and file changes appear in
  a common presentation where available. A worker can respond normally
  without publishing a message to main Chat.

### REQ-3. Participate directly without a control handoff

The owner and main Agent can both send instructions to a work session.
The worker can distinguish their origins and is instructed to prioritize
the owner when instructions conflict.

**Acceptance criteria**

- Main Agent instructions carry the Agent identity and an assignment label.
  Owner inputs use the owner's message treatment. Responses identify the
  harness. These distinctions survive reopening the conversation.
- A direct owner instruction reaches the selected session and the main Agent
  learns its content. No control transfer or separate owner mode is required.
- A pending instruction is distinguishable from a delivered one. A harness
  that must wait for its next turn does not claim immediate intervention.
  The priority rule cannot undo an action already taken.

### REQ-4. Deliver private reports to the main Agent

A worker can send a result, question, failure or progress message directly
to the main Agent. The main Agent receives the content and knows its origin.

**Acceptance criteria**

- With no new owner input, an idle main Agent can act on a worker's question.
  A busy main Agent can address it when able. The Agent may answer, redirect
  work, consult the owner or decide no further action is needed.
- Reports for two sessions under one Task remain distinguishable. Repeated
  delivery of one report cannot by itself create a second assignment.
- Internal coordination is summarized only in activity history. Its body,
  including any internal tool output, is absent from both visible conversations
  and user-facing history. Ordinary assignment instructions remain visible.

### REQ-5. Preserve privacy, approvals and notification boundaries

Only the authorized owner can inspect or participate in their Agent's sessions.
Delegation respects the permissions and work scope granted to that Agent.

**Acceptance criteria**

- A different owner cannot read, direct, stop or approve a session by referring
  to its Task or session. A worker cannot approve its own request.
- A worker's approval request reaches the owner through the existing main
  approval experience with its originating work identifiable. A decision
  applies only to the intended outstanding request.
- Work session output and internal reports create no push or unread count.
  Owner-facing main Chat messages and approval requests retain existing rules.

### REQ-6. Preserve continuity across Codex work sessions

The first release supports Codex only. Use Codex when allowed and available,
with its default model and reasoning settings. Keep the harness identity
visible in the common work-session experience.

**Acceptance criteria**

- Only supported actions are offered. Report an unavailable or disallowed
  Codex installation. If the owner explicitly asks for an unsupported harness,
  explain its unavailability without silently substituting Codex.
- A new worker receives the relevant goal, decisions, constraints and handover
  for its assignment. A separate Codex review session can use the handover
  without having access to the entire main conversation.
- Finished sessions release execution resources and keep their histories.
  The main Agent can start separate work or resume an existing session.
  Direct owner input can also resume a finished session.
- An unavailable original session remains identifiable. The owner can tell
  when continuity failed and when separate work was started instead.

### REQ-7. Stop at the intended scope

Offer three distinct stop actions with a clear target.

**Acceptance criteria**

- Stopping the main response leaves work sessions running. Stopping the
  current work session leaves the main response and sibling sessions running.
- Stopping all work for the Agent stops its main response and its work
  sessions, including pending continuations of the stopped work.
- Delayed reports, reconnection and routine recovery do not restart stopped
  work or cancel newer work. A stop is not shown as complete while its
  outcome is unknown.

### REQ-8. Detect missing reports and recover within limits

Worker reports drive normal supervision. Active Tasks enable fallback review
at the existing default routine cadence. The main Agent can check earlier.

**Acceptance criteria**

- A confirmed abnormal exit is reported to the main Agent without waiting
  for a routine. A missing report after normal exit is discoverable at review.
  A wait for approval is distinguishable from failure.
- Each Agent defaults to five concurrent work sessions across its Tasks.
  The owner can change that Agent's limit. Main Chat and saved idle histories
  do not use work-session capacity. With five active workers at the default,
  a sixth eligible assignment is visibly waiting and main Chat remains usable.
  An active Task does not require a separate short polling schedule.
- A lost connection alone does not justify repeating an action. For an owner
  input with uncertain delivery, the owner can explicitly resend after a
  duplicate-effect warning.
- The main Agent can assess progress and choose recovery. Repeated failures
  without progress stop automatic attempts even across restart. The owner
  receives the reason and an actionable next step in main Chat.

## Fixed Constraints

Existing main conversations, Tasks, schedules, permissions, drafts and
read state survive adoption. Keep the existing private ownership boundaries
on hosted, standalone and paired Mac routes. An existing Agent with no work
sessions can still be used as before.

## Open Assumptions

- Sharing a folder does not establish safe concurrent editing.
- Live Codex compatibility needs verification for the supported releases,
  including resume, approval, cancellation and in-flight input behavior.

## Confirmation

The requester confirmed all eight requirements on 2027-01-02 before technical decisions began.
On 2027-01-02 the requester clarified that the first implementation covers
Codex only. This clarification supersedes the earlier inclusion of Claude Code
in REQ-6. The requester also specified a configurable default of five
concurrent work sessions per Agent in REQ-8 on 2027-01-02.
