---
title: "Agent task feasibility and open boundaries"
created: 2026-12-27
tags: [agents, tasks, research]
---

# Agent task feasibility and open boundaries

Baseline `b13f39b0`. Inputs are the [requirements](../requirements/tasks-261227-agent-responsibilities.md)
and the [decision map](../adr/tasks-261227-agent-responsibilities.md). This is a
pre-design feasibility assessment. The probes below do not demonstrate a live
task run. References to REQ numbers use the tasks-261227 snapshot.

## Responsibility and delivery

| Scope | Current evidence | Consequence |
| --- | --- | --- |
| REQ-1, 2, 6, 13 | [Private Agent access](../spec/domain/agent-ownership.md) and [Conversation Work](../spec/domain/conversation-storage.md#conversation-work) exist. Work closes on finish or ignore. The [plan type](../../../rust/crates/domain/src/conversation_work.rs) holds a status and text. | Feasible. Keep one independent long-lived owner per responsibility. Reuse the individual Agent entry points, owner access checks and conversation. A plan reset must never clear a responsibility. |
| REQ-3, 5, 7 | [Control](../spec/domain/runtime-process.md) owns execution-side effects. [Server tools](../spec/domain/server-tools.md) require a live owner. [Cloud Start](../spec/domain/computer-lifecycle.md) can follow a waiting user input. | Conditional. A direct reminder needs server-side publication into existing Chat receipts without manufacturing a native sender or changing reply Work. No cloud auto-sleep producer or durable sleep cause was found. Require positive evidence before waking. A generic stopped state, lost heartbeat or old queued message cannot serve as proof. |
| REQ-4, 8 | [Applied authentication](../spec/domain/backend-authentication.md#component-credential-delivery) supports external ChatGPT tokens and API keys with different uses. [Native preparation](../../../rust/crates/harness/src/preparation.rs) pins Codex 0.171.0. | Conditional. Use only a current grant eligible for that operation. A ChatGPT sign-in alone is insufficient evidence of direct API eligibility. Keep fallback inside Codex. Verify selection isolation and D1 with identical input fixtures on both paths. |
| REQ-9, 10, 12 | [Continuation admission](../../../rust/crates/persistence/src/conversations/continuation.rs) charges a shared conversation budget that ordinary user input can reset. [Endings](../../../rust/apps/chapchoo/src/connector/capture_sync/endings.rs) require retained live evidence. | Feasible with independent execution accounting. A shared native ending must reconcile only its bound executions. An already admitted continuation or completed effect must not be replayed from historical frames. |
| REQ-11, 12 | [Responder admission](../spec/domain/conversation-storage.md#live-requests-and-original-answers) fences one answer per token. [Codex approvals](../../../rust/crates/harness/src/runtime/app_server/tools.rs) identify a turn and request, without a Chapchoo task execution ID. [Forms](../../../rust/crates/harness/src/runtime/app_server/live.rs) are distinct. | Feasible with the existing responder and qualified ending. Race expiry against answer admission at authoritative time. A delayed sweeper must never make an expired answer valid. Preserve the original responder, form semantics and closed history. |

## Candidate flow to validate

1. Admit a task change against current owner, Team and Agent. Preserve separate
   instruction and document freshness when a late result arrives. A user edit
   takes precedence over a stale handover.
2. Use existing database transaction boundaries on SQLite and PostgreSQL.
   Advance an eligible schedule or accept a review selection together with
   durable execution identity. Use the schedule and due instant, event and task,
   or review and selected task for duplicate detection. A wake-only signal
   creates no execution. A busy schedule retains its latest pending instant.
3. For a fixed reminder, publish once against the current private conversation
   and retain its receipt. For other work, recheck access, current instructions,
   actual effects and runtime readiness before dispatch. Preserve the same ID
   when a response is lost. Never construct a second live turn from a timeout.
4. Associate accepted start or steer evidence with the included executions.
   A shared turn may satisfy several IDs. Persist each accepted result with its
   applicable document update and report obligation. Deduplicate the Chat receipt
   separately. A task report must have no reply-Work completion side effect.
5. An approval wait leaves the turn active. At a proven normal ending,
   reconcile only IDs assigned to that turn and exclude settled work.
   Combine compatible expiry and missing-result continuation work into one
   admission. Keep task retries independent of new user messages, plan changes
   and the conversation counter. Preserve connection wait across restart.
6. For an approval issued at T, race one terminal decision at T + 180 seconds.
   Only an accepted answer strictly before the boundary can win. On expiry
   grant no permission and forward the recovery instruction once if still
   relevant. Avoid restarting a stopped run or interrupting unrelated work.

## Native capability probe

On 2026-12-27 KST, the pinned macOS executable generated its local App Server
schema. Both turn/start and turn/steer accept explicit skill inputs. Steering
requires an expected turn ID. The [current adapter](../../../rust/crates/harness/src/runtime/app_server.rs)
encodes one text item in both paths and must gain typed skill support.

In an isolated empty home and workspace, initialize App Server, register a
temporary managed directory using skills/extraRoots/set and call skills/list
with forceReload. Repeat with a replacement directory containing a same-named
fixture and changed description. Both reads returned the intended exact enabled
path and corresponding description. This verifies discovery and replacement
only. Active-turn pinning, same-name user files, ACP behavior, model use and
version repair still require tests. No account login or inference was needed.

## Critical acceptance probes

- Run the trip scenario on web, macOS and iOS. Preserve drafts, handover and
  current plan. Switch owners on a shared Mac. Require zero cross-owner reads.
- Use a controlled clock and two server owners. Race one busy schedule, three
  further instants and a second schedule. Expect one latest pending instant
  and one independently due occurrence. Race the same trigger across restart.
- At 09:00 review all eligible work, at 10:00 review one early, at 15:00
  include it again. A reference-only list causes zero calls. Check the D1
  data boundary before either model path and exclude tools from selection.
- Share one lookup across three executions. Submit A, wait on B, omit C.
  While the shared turn waits, start zero missing-result continuations.
  Resolve B and submit its result before the shared ending. Continue only C.
  Interleave new user input. Stop after three extra turns. Replay a lost result response and a lost Chat receipt.
- Race approval at 179 and 180 seconds on different devices, a delayed expiry
  worker, an ordinary question, and a simultaneous turn ending. Test ordinary
  and delegated work. Keep one outcome, at most one continuation and no stale grant.
- Disconnect for 71 hours 59 minutes plus two minutes of approval wait. Check
  the separate clocks. Repeat with 72 actual waiting hours, server restart,
  ineffective reconnect, delayed results and a potentially completed GitHub write.
- Verify no wake on a manual stop or personal Mac. Demonstrate positive cloud
  wake only with a real trusted sleep cause. Validate a fixed reminder while
  the Computer remains stopped. Do not claim live wake from synthetic evidence.

## Permission ownership constraint

The pinned schema for command, file and sandbox approvals includes a native
item and turn. MCP elicitation can carry a server and turn with tool metadata.
None supplies a product execution ID. The current adapter's live request
requires a matching interactive turn and an uncancelled responder. Retaining a
captured occurrence past turn termination cannot extend its lifetime.

On 2026-12-27 KST, run the pinned macOS Codex App Server in an isolated
temporary home against the [loopback model fixture](../../../testenv/chapchoo/fixtures/standalone-model.cjs)
with its approval option and synthetic credential. Start a read-only thread
with on-request approval and user review. At the command approval, query
thread/read including turns before replying. The observed sequence was:

1. The thread became active and the turn started.
2. The request identified the same turn. The thread was active with
   waitingOnApproval and the turn was inProgress at the read barrier.
3. Declining the fixture command cleared the flag. The thread became idle
   and the same turn produced turn/completed with status completed.

The [native observations](../../../rust/crates/harness/src/runtime/observations.rs)
and [continuation check](../../../rust/crates/persistence/src/conversations/continuation.rs)
require qualified terminal evidence. A new approval has no such effect.
This probe covers one native command request, with no real model, approval
grant or task implementation. It does not establish that all parallel
operations stop or that declines automatically produce a successful task.

Consequently D2 needs no execution-specific permission protocol. Preserve
the actual responder and existing approval destinations. A task stop fences
future task activity and leaves unrelated interactive work intact. Never
guess ownership by title, call ordering or most recent steering input.

## Acceptance coverage

The following cases specify observable outcomes for the test plan. These are
design checks, not recorded passing test runs.

| Cases | REQ | Checks |
| --- | --- | --- |
| 01–04 | 1, 2, 4, 7 | List-only quiet period, voice/text deduplication, exception-only reporting, one notice per observed change. |
| 05–08 | 3, 5, 6, 12 | Independent overlap, intentional pause, missed work during sleep, current plan isolation. |
| 09–12 | 2, 6, 10, 11 | Lost write response, concurrent document correction, unrelated input during approval, promised final report after all boxes are checked. |
| 13–16 | 1, 3, 4, 13 | Change one occurrence, account replacement before write, cross-device pause, unchanged six-hour anchor. |
| 17–21 | 1, 5, 6 | Positive sleep cause versus stop, fixed offline reminder, overdue goal, timed resume, evidence-based completion. |
| 22–26 | 7, 8 | Shared finding, urgent versus routine publication, repeated authentication failure, explicit reporting preference, modified skill with a same-name user file. |
| 27–32 | 4, 7, 9, 10 | Restart after selection, partial result batch, lost publication receipt, exhausted wait, three triggers sharing evidence, signal-only wake. |
| 33–37 | 9, 10, 11 | Follow-up cap, shared turn pending approval then partial submission, live turn after reconnect, obsolete action, separate clocks. |
| 38–42 | 3, 11 | Common expiry, late second-device answer, timely winner, overlap while waiting, stop before timeout. |
| 43–46 | 12, 13 | Active user priority, unresolved work after a reply, idle window, ordinary question without special controls. |

## Judge input verification after D1

[The accepted content boundary](../adr/tasks-261227-agent-responsibilities.md#d1-limit-judge-context-to-task-specific-summaries)
applies before provider selection. Exercise a single synthetic responsibility
with distinct strings for its current instruction, handover, change summary,
source message, unrelated message, voice caption and external tool output.
Inspect the actual outgoing request in a fake provider and the thread startup
and turn input in a fake App Server. Assert the first three permitted fields
and absence of all source-only strings, then repeat with an absent summary,
a prior conversation in the working Agent, early review and credential fallback.
Verify a missing summary cannot expand the request. A later execution should
still use its normal conversation and current owner instructions.

The pinned 0.171.0 schema includes thread/start with ephemeral and turn/start
with outputSchema. A resume or fork with excludeTurns only suppresses turns
in the returned response. It does not establish an empty model context.
The [current launch path](../../../rust/crates/harness/src/runtime/app_server.rs)
can supply MCP declarations for the working Agent. Guard against inherited
workspace instructions, memory, tool capabilities, history and session reuse
when testing the separate Judge. Ephemeral storage alone proves none of those
properties. No live inference or provider credential was used in the schema check.
