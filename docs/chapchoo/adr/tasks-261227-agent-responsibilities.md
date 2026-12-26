---
title: "Ongoing Agent Responsibilities Decisions"
created: 2026-12-27
document_role: primary
document_type: adr
snapshot_id: tasks-261227
tags: [agents, tasks, scheduling, conversation, architecture]
---

# Ongoing Agent Responsibilities Decisions

[Tasks requirements](../requirements/tasks-261227-agent-responsibilities.md) govern
`tasks-261227/REQ`. The requester owns remaining material choices in
collaborative mode. The baseline is `b13f39b0`. The following constraints
were settled during product design. Candidate numbers below belong to this
technical decision log, independently of product discussion numbers.

## Fixed boundaries

| Requirements | Constraint carried into technical design |
| --- | --- |
| tasks-261227/REQ-1, tasks-261227/REQ-2, tasks-261227/REQ-6, tasks-261227/REQ-13 | A private Agent owns enduring responsibilities. Each has an instruction, optional Markdown working document, current handover, independent schedules and execution history. Conversation Work keeps its existing reply and plan lifecycle. Text and accepted voice requests use the same task operations. |
| tasks-261227/REQ-3, tasks-261227/REQ-4, tasks-261227/REQ-5 | The server owns due occurrences, overlap, six-hour review opportunities and direct Chat reminders. The Connector runs selection with eligible applied model access, falling back to configured Codex when separate direct API access is absent. Selection cannot act. Only a positively identified automatic cloud sleep permits wake. |
| tasks-261227/REQ-7, tasks-261227/REQ-9 | Record an execution for each admitted trigger and a distinct result for each ID. Share evidence, submission or a Chat report where appropriate. Separate retry of a report from repeating the original work. |
| tasks-261227/REQ-8 | The server supplies the version and original managed skill. The Connector verifies and repairs its own files outside the workspace, registers the exact root with Codex and preserves the running version. |
| tasks-261227/REQ-9, tasks-261227/REQ-10 | Preserve the execution across recovery. Reconcile before retry. Charge up to three missing-result follow-ups independently. Preserve up to 72 hours of actual connection wait. The Agent assesses delayed work in context. An unverifiable write carries failure evidence and cannot authorize replay. |
| tasks-261227/REQ-11, tasks-261227/REQ-12 | Close unanswered action approvals at 180 seconds across ordinary and delegated work. Continue once with fresh-approval or permitted-alternative guidance. Steer into the live Codex session, prioritize active user work and preserve every new obligation. |

## Material decision map

| Candidate | Consequence | Affected requirements | Initial state |
| --- | --- | --- | --- |
| D1 | Which conversation content, if any, may be passed to periodic selection separately from the working Agent? This controls context disclosure, cost and sensitivity to unrecorded corrections. | tasks-261227/REQ-1, tasks-261227/REQ-2, tasks-261227/REQ-4 | Current |
| D2 | How does the system establish which execution owns a native permission request when several obligations share one turn? This governs batching, waits, cancellation and recovery. | tasks-261227/REQ-9, tasks-261227/REQ-10, tasks-261227/REQ-11, tasks-261227/REQ-12 | Pending |

Record each accepted choice below with its alternatives, rationale and effects.
A proposal in the map confers no implementation authority.

## D1. Limit Judge context to task-specific summaries

- Decision: `tasks-261227/ADR-D1`
- Accepted by the requester on 2026-12-27 (KST)
- Scope: tasks-261227/REQ-1, tasks-261227/REQ-2, tasks-261227/REQ-4

**Question.** How much conversation context may the separate Judge receive
when deciding whether an Agent needs to act?

**Decision.** Limit the task content to the current instruction, current
handover and a summary of recent relevant changes. Enforce this boundary on
both the direct model path and the Codex fallback, including early reviews.
Keep original messages, voice transcripts, unrelated conversation history and
raw tool output out of the review context. The fallback must also exclude
implicit history inherited from the working session. The actual execution
retains the normal Agent conversation.

**Alternative and rationale.** Including the recent linked messages verbatim
could preserve more nuance. A small, consistent summary reduces repeated
disclosure and processing cost across review cycles.

**Consequences.** A summary may miss nuance. Preserve the owner's current
instruction as authoritative, and recheck current scope before acting. A
missing summary cannot authorize fetching raw history. Verify both model
paths with distinctive private text in the source conversation, including a
case where the fallback runs after a normal conversation on the same Computer.

## Decision progress after D1

- [x] D1 accepted. Judge context is bounded on both paths.
- [ ] D2 current. Attribute action approvals when obligations share a turn.

## Decision map review after the native approval probe

- [x] D1 remains the only new material decision.
- [x] D2 withdrawn as redundant. No sequence of approval steps or additional
  execution-specific permission protocol was accepted.

The candidate assumed that a normal native ending could be observed while
the same turn remained blocked on an outstanding approval. The
[approval probe](../notes/tasks-261227-feasibility.md#permission-ownership-constraint)
and [current ending contract](../spec/domain/conversation-storage.md#conversation-goals-and-continuation-decisions)
show why the existing boundaries suffice. The live responder owns the action.
The turn owns its ending. Execution IDs identify obligations and results.
Use the existing approval path and apply tasks-261227/REQ-11 to all action
requests. Apply tasks-261227/REQ-10 at a qualified ending only. Neither
operation needs an approval-to-execution mapping.
