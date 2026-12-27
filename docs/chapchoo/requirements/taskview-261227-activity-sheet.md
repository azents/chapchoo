---
title: "Agent Tasks in the Activity Sheet"
created: 2026-12-27
updated: 2026-12-27
document_role: primary
document_type: requirements
snapshot_id: taskview-261227
tags: [agents, tasks, conversation]
---

# Agent Tasks in the Activity Sheet Requirements

- Snapshot: `taskview-261227`
- Document reference: `taskview-261227/REQ`

## Problem

An owner checking progress during a conversation has to leave the work status
view and look through Agent settings. A task title alone does not explain what
remains, which schedule will run next or what the Agent last accomplished.

## Primary Context

### Primary Actor

The owner of a private Agent using Web, macOS or iOS.

### Primary Scenario

While chatting, the owner opens the activity indicator, sees a trip preparation
task and opens it. They read the remaining preparations and the next reminder,
inspect the last run, and return to the same conversation with their unsent
message intact.

## Supporting Scenarios or Effects

- Browse other open tasks, inspect completed work or manage an existing task.
- Check the same responsibility from a second authorized device.
- Ask the Agent to make changes through ordinary text or voice conversation.

## Goals

Make progress and timing understandable at a glance. Keep task inspection near
the conversation. Give the same facts and controls on all three clients.

## Non-Goals

Task categories, task icons, special checklist objects, an editable document
surface, a task creation form, a new chat card, a change log for every edit,
and a separate response-needed state are outside this change.

## Requirements

### REQ-1. Inspect tasks from the conversation

**Acceptance criteria**

- Open the existing Activity detail sheet from the chat indicator. Place Tasks
  immediately below the Agent identity and Agent details entry, before Computer
  and settings. Keep the rest of the sheet usable while tasks load or fail.
- Show the open count, up to two rows and View all. Open the full list and
  detail in the same sheet. A preview row goes directly to detail. Back returns
  to the originating level and preserves its place. Close returns to Chat.
- Preserve the conversation, scroll position, draft and attachments. Remove task
  entry points from Agent details. Keep All Agents free of task management.
- Distinguish loading, empty and retryable failure. Completed work stays
  reachable even when there are no open tasks.

### REQ-2. Make the preview match the full list

**Acceptance criteria**

- Count active and paused tasks as open. Show completed tasks separately with
  their count, collapsed initially. Exclude them from the preview.
- Show running work first, then active tasks with a known next scheduled run
  in earliest-first order, then the other active tasks by most recent meaningful
  change. Group paused tasks last among open tasks. A routine check alone
  leaves the order unchanged.
- Take the first two open rows in that order across the entire list. Loading
  further pages must never reveal a higher-ranked row from the same snapshot.
- Each row has a title, the Agent's current summary when available and at most
  one timing or state label. Use the first applicable item in this order.

| Priority | Row label |
| --- | --- |
| 1 | Running |
| 2 | Paused |
| 3 | Completion time |
| 4 | Earliest known next scheduled execution across schedules |
| 5 | Deadline |
| 6 | Last actual check |
| 7 | Leave the label empty |

A review of whether to act does not count as an actual check. Keep task rows
plain. Never infer icons, categories or status from wording.

### REQ-3. Explain progress in the Agent's words

**Acceptance criteria**

- The Agent supplies a short, single-line user-facing summary on creation and
  updates it when a conversation changes the task's meaning or progress.
  Use the same summary in preview, list and detail.
- When an execution changes progress, the Agent can update the summary together
  with its result, working document and handover in one submission. Unchanged
  progress requires no rewrite or separate follow-up action.
- A retried result has one effect. A late result preserves newer task content.
  Missing summaries stay absent until the Agent supplies them. Do not substitute
  instructions, review notes, run evidence or computed checklist totals.

### REQ-4. Read the working document and schedules

**Acceptance criteria**

- Start detail with title, current summary and the More menu. Show the working
  document inline, followed by schedules, activity and handover when present.
- Render ordinary read-only Markdown including headings, lists, task lists,
  links and tables on every client. Checked and unchecked items retain their
  meaning. Tapping a check mark cannot change the document. Keep wide content
  within its section. There is no separate checklist editor or progress meter.
- Give each schedule its own Agent-written purpose title. Show its actual
  recurrence, next occurrence when known and time zone. A one-off move keeps
  the title. Distinguish pending and unresolved timing without inventing dates.
- Keep handover read-only and collapsed until requested. An absent section
  does not generate placeholder facts or sample content.

### REQ-5. Trace actual runs and use existing controls

**Acceptance criteria**

- Activity reflects recorded executions only. Use real run times, states and
  available outcomes. A linked report opens the matching message. Full history
  opens the existing conversation history. Manual edits and reviews add no runs.
- Keep applicable existing controls, including pause, resume, complete, reopen,
  run once, stopping a specific eligible run and confirmed deletion. Respect
  their existing availability, confirmations and effects.
- Keep approval and connection recovery in their established context. Ordinary
  questions stay in Chat. Do not infer an association between a task and a
  conversation-wide prompt, connection problem or external service.
- Remove the “Change in chat” action everywhere. Inspecting or leaving a task
  must never insert a reference, alter a draft or send a message. Owners can
  describe changes directly in the existing conversation.

### REQ-6. Preserve ownership and consistency

**Acceptance criteria**

- Web, hosted and local Mac sessions and authorized iOS sessions show the same
  task facts for the same owner and Agent. Opening a sheet never starts work.
- Switching accounts, servers or Agents never exposes another scope's tasks.
  A stale view cannot overwrite an intervening change. A removed task can be
  left safely. Refreshing shows the latest authorized state.
- Keep existing task data, schedules, history, report destinations and chat
  behavior. The Agent's current reply plan remains independent of ongoing tasks.

## Fixed Constraints

This snapshot revises task presentation and the conversation change shortcut
in [the original task requirements](tasks-261227-agent-responsibilities.md#req-13-inspect-and-control-work-per-agent)
(`tasks-261227/REQ-13`). Existing task admission, scheduling, review, approval,
reporting and recovery semantics continue to apply. Example copy and sample
data in the visual prototype do not define additional behavior.

## Open Assumptions

No remaining product choices. Existing tasks may lack a summary or a schedule
title. Display only known facts and preserve their operation.

## Confirmation

The requester confirmed the full requirements on 2026-12-27 (KST) and
requested implementation and pull request delivery.
