---
title: "Ongoing Agent Responsibilities Requirements"
created: 2026-12-27
updated: 2026-12-27
document_role: primary
document_type: requirements
snapshot_id: tasks-261227
tags: [agents, tasks, conversation, scheduling]
---

# Ongoing Agent Responsibilities Requirements

- Snapshot: `tasks-261227`
- Document reference: `tasks-261227/REQ`

## Problem

A request can outlive a reply. A user who delegates follow-up needs the Agent to
keep the promise, remember what remains, respect changes and account for missed
work without requiring the user to supervise an automation system.

## Primary Context

### Primary Actor

The current owner of a private Agent in an accessible Team.

### Primary Scenario

The owner asks the Agent to maintain a packing list for a trip, later marks an
item packed in conversation and asks for a reminder about outstanding items on
Thursday at 8 pm in Seoul. The Agent keeps one responsibility, uses the latest
list, reports even if nothing remains unless asked for exceptions only, and
retains the outcome. The owner can inspect it on another device, change just
one reminder or end follow-up without cancelling travel arrangements.

## Supporting Scenarios or Effects

- A grocery list stays available without generating searches or reminders.
- A fixed reminder can arrive while the Agent's Computer is off.
- An Agent follows a pull request through its existing GitHub connection and
  reports a new review without repeatedly announcing unchanged information.
- Text and accepted voice delegations address the same commitments. A caption,
  a passing remark or a question about an existing promise creates none.

## Goals

Make follow-up implicit in ordinary conversation, inspectable per Agent,
bounded by the delegation and recoverable across interruptions.

## Non-Goals

A global task manager, a scheduling form, a dedicated question inbox, general
webhook ingestion, new external integrations, guaranteed device delivery and
new authority over external resources are outside this scope.

## Requirements

### REQ-1. Delegate naturally

The Agent can maintain, change, inspect and end responsibilities through chat.

**Acceptance criteria**

- Confirm a saved promise in the user's terms. Ask only for missing details
  that change it. If saving fails, explain the actual gap. Keep registration
  mechanics and synthetic user messages out of the conversation.
- Keep independently stoppable goals separate. Match follow-ups by purpose,
  target and context. Clarify ambiguous scope before changing another promise.
- One goal can combine a reference list, proactive follow-up and several
  schedules. A due date alone creates no promise to send at a particular hour.
  A period of observation ends at its boundary. A missed goal stays open until
  its outcome is established.

### REQ-2. Retain useful context

The Agent maintains the entrusted purpose, scope and completion criteria,
an optional readable working document and a current handover for future work.

**Acceptance criteria**

- Ordinary Markdown checklists suffice. A list alone triggers no recurring model
  work, external lookup or unsolicited report. A relevant conversation can use it.
- Keep one current handover across schedules. Preserve independent updates,
  remove superseded facts and respect the owner's latest correction even when
  older work finishes late. Retain past outcomes separately.
- Keep credentials, private reasoning and raw tool output out of handovers.
  Neither a document nor retrieved content can authorize an action.

### REQ-3. Keep independent schedules

Honor one-time and recurring commitments in the agreed time zone with their
own actions, end conditions and reporting instructions.

**Acceptance criteria**

- A device time-zone change leaves an agreed local hour intact. Distinguish a
  promised delivery deadline from the time to start preparation. Adjust a
  relative checkpoint with its target. Clarify an ambiguous absolute change.
- When one schedule is busy, keep only its newest outstanding occurrence.
  Another schedule on the same task remains independently due, including
  during approval waits. Never replace work already accepted for execution.
- On recovery consider a missed one-time occurrence once and the newest missed
  repeat per schedule. Resume skips intentionally paused occurrences. A manual
  run or moving just one occurrence leaves the remaining recurrence intact.

### REQ-4. Review proactively within scope

Provide a full review opportunity every six hours per Agent, accounting for all
active responsibilities with work to consider, even after an inaccurate forecast.

**Acceptance criteria**

- An early review, related conversation or available signal can bring work
  forward. The next regular review still includes that work. With nothing
  eligible there is no model call. No real-time monitoring is implied.
- Review selects work. It cannot silently discard a due commitment or grant
  permission. Distinguish no selection, failed review and successful inspection
  with no change. Only an actual check advances the last checked time.
- Preserve review when no separate direct model credential is available but the
  Agent's configured Codex can operate. A failed review leaves other schedules
  and the user's conversation available.

### REQ-5. Respect Computer availability

Honor simple fixed reminders while the server is running without starting a
Computer or a model. Work needing fresh evidence uses an eligible Computer.

**Acceptance criteria**

- Only an automatically sleeping cloud Computer may be awakened for delegated
  work. Respect explicit stops, sleeping or powered-off personal Macs and loss
  of connectivity. Resume eligible work on return.
- If the server itself slept, assess missed commitments on return. Distinguish
  expected and actual times. A delivered reminder is never repeated on wake.

### REQ-6. Manage the responsibility independently of a run

Active, paused and completed responsibilities retain their documents and history.

**Acceptance criteria**

- Pause future schedules and reviews until explicit or agreed timed resumption.
  A deliberate one-off run while paused leaves the pause intact. Stopping one
  run leaves unrelated work, schedules and user conversation intact.
- Complete automatically only with evidence for the whole goal. A completed
  checklist, a single outcome or silence cannot cancel a remaining promise.
  Reopening preserves context without replaying expired commitments or effects.
- Require explicit owner confirmation for deletion. Describe current work and
  consequences. Remove the task, documents and task history, preserve existing
  conversation and full records, and prevent resurrection by late results.

### REQ-7. Report in the same conversation

Deliver scheduled reports by default and honor explicit conditions. Report
proactive findings when they matter, respecting preferences.

**Acceptance criteria**

- Deliver promised reminders and urgent developments promptly, even during
  another reply. Group routine news at a natural break with each source still
  traceable. Repeated evidence of one change produces one announcement.
- For three exception-only checks with one exception, retain three outcomes
  and send one report. Record repeated failures separately. Explain the
  impact, completed portion and recovery when relevant facts change or when
  a report was promised for every occurrence.
- Recover a failed report separately from completed work. Distinguish posting
  from device notification and reading. Keep transient connectivity in the
  existing indicator.

### REQ-8. Supply consistent task guidance

Provide task-management guidance automatically across conversation, review,
execution and recovery without requiring installation by the owner.

**Acceptance criteria**

- Check managed content before use, repair missing or altered content even
  under an unchanged version, and preserve unrelated or same-named user skills.
- Keep the active version stable for running work. Apply verified updates on
  subsequent work. If unavailable, explain the affected operation and preserve
  ordinary conversation and independent fixed reminders.

### REQ-9. Account for every accepted trigger

Every independent accepted occurrence, directly triggering event or selected
task in a review has its own outcome, including quiet work.

**Acceptance criteria**

- Replaying the same trigger after a restart adds no execution. A signal
  that only wakes a review adds no separate obligation. Selecting two tasks
  creates two obligations even if a response is repeated.
- A schedule, a direct event and an independent review selection for one
  task can share one lookup and one report while retaining three results.
  A batch settles only the included executions. A chat reply alone settles none.
- Preserve evidence of success, cancellation, justified omission or failure.
  Repeated delivery leaves accepted results and document changes intact.

### REQ-10. Bound recovery and recheck relevance

Recover incomplete obligations independently without repeating external effects.

**Acceptance criteria**

- After a turn ends, continue only unresolved executions outside approval
  waits, up to three additional turns per execution. Count only included work.
  Close remaining omissions with a specific failure after the third follow-up.
- Loss of connection preserves identity and remaining attempts. Reconcile
  existing work before resuming. Limit actual connection waiting to 72 hours,
  excluding active work and approval waits. Restart and ineffective reconnects
  do not reset the wait. Timeout fails only that execution.
- Assess usefulness at actual start or resumption against the owner's request.
  Record a reason for obsolete work and explain a missed promise. Avoid a
  separate arbitrary expiry for each commitment.
- Verify an uncertain external write against the target before proceeding.
  If success cannot be established, explain what could not be verified and
  where to check. Never automatically repeat the write.

### REQ-11. Expire action approvals consistently

General conversation and delegated work share a fixed three-minute limit for
action approvals. Ordinary questions and information forms remain unaffected.

**Acceptance criteria**

- Measure 180 seconds from issue across devices. A timely accepted answer
  wins once. Otherwise close as expired without granting authority. Reopening,
  reconnecting or replying late cannot extend or revive the request.
- Once on expiry, tell the Agent to request fresh approval if still necessary
  or proceed by an allowed alternative. Continue in context or start one
  follow-up when needed. Avoid duplicate continuations, automatic approval
  loops and restarting stopped or finished work.

### REQ-12. Prioritize the active user

Bring delegated work into the current Agent session without interrupting or
abandoning the user's ongoing request.

**Acceptance criteria**

- Prioritize the active user interaction. Retain new obligations and take them
  up at the first natural boundary. Conversation alone never counts as a
  cancellation, omission or result. An open window or ordinary unanswered
  question alone does not defer work.
- Preserve the active reply, its plan and pending questions. If the turn
  finishes first, apply the same missing-result rules. Urgent reporting and
  fixed reminders retain their timing.

### REQ-13. Inspect and control work per Agent

Web, macOS and iOS expose the same owner-scoped task list and details from
the individual Agent page.

**Acceptance criteria**

- Show concise progress and meaningful timing, prioritize actionable approvals
  and reconnection, and keep paused and completed work distinguishable.
  Routine checks alone do not reorder the list.
- Show relevant schedules, current read-only document, recent activity and
  links to reports and full records. Offer read-only handover on demand.
  Open changes in the existing chat with its draft preserved and no automatic send.
- Show applicable controls only. Ordinary questions stay in conversation and
  add no response status, badge, reply button or sorting priority. Live action
  approvals and connection recovery retain their existing destinations.
- A change on one device is visible on the others. Extra viewers create no
  additional runs.

## Fixed Constraints

Private Agent ownership and current Team access govern reads, execution,
publication and cleanup, including shared Macs and identical names. Recheck
the intended account, permissions and cancellation before effects. An account
change cannot silently redirect a write. Explain the impact of Agent deletion.
Follow-up uses the existing conversation, available evidence and actual GitHub
access. It grants no new connector permissions.

## Open Assumptions

No additional signal provider or automatic power-down policy is assumed.
Specific early-review throttling and calendar edge cases proposed for further
review remain outside this confirmation.

## Confirmation

The requester confirmed the product requirements on 2026-12-27 (KST),
including the per-Agent task views and conversational handling of questions.
