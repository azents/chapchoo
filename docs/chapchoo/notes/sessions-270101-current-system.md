---
title: "Delegated work sessions — current system and decision scope"
created: 2027-01-01
tags: [sessions, agents, tasks, feasibility]
---

# Delegated work sessions — current system and decision scope

This is a feasibility note for the [sessions-270101 requirements](../requirements/sessions-270101-delegated-work-sessions.md).
It records findings at `8252c7c8` and alternatives for review. It grants no
implementation or migration authority.

## What is actually singular today

| Boundary | Current evidence | Consequence for the proposed behavior |
| --- | --- | --- |
| Conversation selection | Both [SQLite](../../../rust/crates/persistence/migrations/sqlite/00000000000012_conversation_foundation/up.sql) and [PostgreSQL](../../../rust/crates/persistence/migrations/postgres/00000000000012_conversation_foundation/up.sql) allow multiple conversations per Agent. The separate `agent_conversations` association selects one. | REQ-1 and REQ-2 can preserve the selected main conversation. Switching the association when opening a worker would redirect unrelated main Chat operations. |
| Execution | [Connector composition](../../../rust/apps/chapchoo/src/connector.rs) constructs one native owner outside reconnect. [Harness state](../../../rust/crates/harness/src/runtime.rs) owns one live process, capture and request registries. [Capture synchronization](../../../rust/apps/chapchoo/src/connector/capture_sync.rs) receives one native handle. | A second conversation row alone cannot run a concurrent worker. REQ-1, REQ-6 and REQ-7 need independent execution, capture, permission routing and retirement. |
| Dispatch | [Input admission and delivery](../../../rust/crates/persistence/src/conversations/inputs.rs) and [local restart](../../../rust/crates/persistence/src/conversations/restart.rs) use the selected association. The [continuation decision](../spec/domain/conversation-storage.md#conversation-goals-and-continuation-decisions) consumes evidence of a live ending. | A report may arrive while main Chat has no current turn or eligible goal. Waiting for another main ending strands that report. REQ-3, REQ-4 and REQ-8 must cover that case separately. |
| Visibility | [Server tools](../spec/domain/server-tools.md#authority-and-publication) scope publication to a recipient. [Notification state](../../../rust/crates/persistence/src/conversations/notification_state.rs) joins the selected conversation. [Full History](../spec/domain/conversation-web.md) has its own record reader. | Sending internal messages through ordinary Chat risks publishing them. Excluding them from the visible transcript alone does not cover history, tool results, push previews or unread counts. |
| Task responsibility | [Task runs and review](../spec/domain/agent-task-storage.md#execution-reviews-and-recovery) have their own assignments and timing. A run may share an assignment with other runs. The [Task detail contract](../../../proto/chapchoo/computers.proto) has no session list. | REQ-1 and REQ-8 cannot equate a Task, a scheduled occurrence, a worker, a native turn and a main reply. Ending a worker is insufficient evidence for any other completion. |
| Client participation | [Owner task views](../spec/domain/agent-task-storage.md#owner-surfaces) are read-only. [Shared Web and macOS task views](../../../typescript/packages/chat/src/AgentTasks.tsx) and [iOS task views](../../../swift/apps/chapchoo-ios/Sources/Features/Agents/AgentTasksView.swift) read detail and activity. [Input and Stop](../../../proto/chapchoo/conversations.proto) have distinct targets. | REQ-2, REQ-3 and REQ-7 need a session action surface. Giving the owner a way to speak to a worker does not authorize arbitrary Task edits. |
| Harness availability | Both current executable choices select Codex App Server. | REQ-6 covers Codex only. Test owner instructions during a live turn and during startup. An accepted input alone cannot establish an immediate change to ongoing work. |

## Review cases that distinguish plausible approaches

1. Two work sessions share a Task and each has an approval open. The main
   conversation also has a pending prompt. Answer only the reviewer's request
   after reconnect. The other two must remain intact.
2. The owner adds a constraint while the main Agent is composing a follow-up.
   Observe the origin on both sides after resume. An ordinary message whose
   text resembles an internal report must remain an ordinary message.
3. A worker reports to an idle Agent just after the owner's main reply has
   closed. Interrupt once after saving the report and once after submitting
   the follow-up. Distinguish recovering the report from repeating an action
   whose effect is still unknown.
4. A main stop races with a report. A worker stop races with a newer turn.
   An all-stop races with a queued start. In each case check which original
   work can still run, what the owner sees and whether restart changes it.
5. A review ends normally without a report. A different worker loses its
   connection during an external action. A third is waiting on permission.
   These are three different observations, each with different recovery evidence.
6. Recover an existing installation with no delegated work. Verify its native
   thread, draft, read marker, schedule and ordinary message path, then add
   two sessions and reopen them in reverse order across clients.

## Technical questions and evidence

The [decision record](../adr/sessions-270101-delegated-work-sessions.md)
records the seven accepted decisions.

| Area | Alternatives and consequence |
| --- | --- |
| Session identity and history | D1 as amended selects a dedicated schema. Verify independent resume, ordering and transcript coverage. |
| Runtime ownership and harness integration | D2 selects a shared process for compatible Codex workers. D3 defers Claude Code to a future release using direct SDK integration. |
| Workspaces | D4 gives the main Agent responsibility for coordinating writers and integrating results. The product does not merge or remove work automatically. |
| Reports and direct owner instructions | D5 selects a dedicated durable inbox. Validate idle wake-up, sender attribution, visibility, deduplication and behavior when delivery is uncertain. |
| Stop, capacity and recovery | D6 sets a configurable default of five workers per Agent and at most one safe automatic recovery without progress. Check pending starts and interrupted follow-ups across restarts. The current three continuation admissions and six-hour review cadence have distinct purposes. |
| Compatibility | D7 enables delegation on compatible execution routes. Verify independent upgrades, scoped approvals and recovery across rollback. |

## Mixed versions and rollback

[ConnectorHello](../../../proto/chapchoo/control.proto#L154-L158) already
carries separate versions for voice continuity and independent input.
The [Connector](../../../rust/apps/chapchoo/src/connector.rs#L497-L501)
advertises them on connection. [Control](../../../rust/crates/rpc/src/control_streams.rs#L803-L820)
checks the exact live route and rejects incompatible voice offers. None of
these fields demonstrates work-session support. A paired iPhone depends on
the [Mac host](../spec/domain/ios-delivery.md) for execution. Its app version
alone cannot establish which operations that host understands.

Test an upgraded Mac with an older iPhone, an upgraded iPhone with an older
Mac, and a hosted service that reconnects to a different Connector version.
Check main Chat, previously stored history, direct instructions, targeted
approvals and pending starts separately. Disconnect just after native
submission to test that a downgrade cannot cause a second dispatch.
Existing [conversation migrations](../spec/domain/conversation-storage.md)
include examples that reject destructive downgrade when data is present.
Verify the dedicated work-session schema separately on both storage engines.

## Execution limits and cancellation

The existing [Task limits](../spec/domain/agent-task-storage.md#execution-reviews-and-recovery)
cover unresolved scheduled or assigned runs. The main conversation's
[automatic admissions](../spec/domain/conversation-storage.md#conversation-goals-and-continuation-decisions)
consume eligible endings. Neither counter bounds simultaneous work sessions
or repeated restarts of the same delegated assignment. The harness
[activity tracker](../../../rust/crates/harness/src/runtime/activity.rs)
limits observation state, not how many Codex workers a Computer can sustain.

[Native Stop](../../../rust/crates/harness/src/runtime/stops.rs) distinguishes
possible forwarding, cancellation publication and rejection. The
[shared process probe](#shared-worker-process-probe) demonstrates why a
successful stop needs terminal evidence. A queued assignment has no native
turn to interrupt. Test suppression of a queued start and interruption of
live work separately, including a restart between them.

## Concurrent work in other products

This comparison concerns simultaneous execution only. Numerical limits
count different resources. Automatic recovery is a separate decision.

| Product and scope | What is bounded | Saturation and configuration |
| --- | --- | --- |
| [Codex subagents](https://developers.openai.com/codex/config-reference/) | The public setting excludes the primary thread. The inspected [V2 default test](https://github.com/openai/codex/blob/cfbdbdcc4a6308425c91e70d30fca332f1bdd530/codex-rs/core/src/config/agent_config_tests.rs#L963-L987) gives three child threads in addition to the root. | [Execution capacity](https://github.com/openai/codex/blob/cfbdbdcc4a6308425c91e70d30fca332f1bdd530/codex-rs/core/src/agent/control/execution.rs#L34-L58) can reject an over-limit request. [Thread residency](https://github.com/openai/codex/blob/cfbdbdcc4a6308425c91e70d30fca332f1bdd530/codex-rs/core/src/agent/control/residency.rs#L183-L190) also accounts for loaded idle workers. Do not assume this internal default caps independent App Server threads. |
| [OpenClaw ordinary subagents](https://docs.openclaw.ai/tools/subagents/operations) | Per spawning session, the default active-child limit is five and the execution limit is eight. Both are configurable. | [Admission](https://github.com/openclaw/openclaw/blob/b19af36dae6ef918763a1403ec8f5eda57a4cd82/src/agents/child-admission.ts#L90-L108) can reject a sixth active child. Already admitted work waits when execution capacity is full. These two limits do not grant eight active children by default. |
| [GitHub Copilot CLI](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference) | Concurrent subagents across the session tree. Free and Education allow two, Pro and Pro+ four, Max eight, Business sixteen, Enterprise and usage-based billing thirty-two. | New requests are rejected at capacity. Only usage-based billing permits the documented override up to 32. These are plan limits. |
| [Claude Code Agent Teams](https://code.claude.com/docs/en/agent-teams) | Three to five teammates is starting guidance for collaboration. | This is not an execution limit. The [ordinary subagent limit](https://code.claude.com/docs/en/sub-agents#concurrent-subagent-limit) varies with memory and explicitly excludes teammates. |
| [OpenAI Symphony specification](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/SPEC.md#L620-L626) | Ten running agents globally by default, with optional limits by issue state. | [Dispatch](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/SPEC.md#L756-L789) requires both global and state capacity. Eligible issues are ordered by priority and then age. This is a job scheduler, not a chat session. |

**Chapchoo decision.** The owner can change the default of five concurrent
work sessions per Agent. The [existing Agent settings surface](../spec/domain/agent-instructions.md)
already supports private owner edits on Web, macOS and iOS with local and
hosted routes. The [owner services](../../../proto/chapchoo/computers.proto)
provide a precedent for saving Agent settings. They do not currently expose
this limit. Test the default alongside lower and higher settings.
Observe main reply latency, waiting time, peak memory and tool load across
multiple Agents on one host. No automatic retry policy follows from this limit.

## Private delivery to an idle main Agent

Consider a worker reporting a question after main Chat has finished the
owner's reply. There may be no live main turn and no remaining reply goal.
The [continuation admission path](../../../rust/crates/persistence/src/conversations/continuation.rs)
verifies a specific captured ending, and the [continuation schema](../../../rust/crates/persistence/migrations/sqlite/00000000000028_conversation_goals/up.sql)
requires a matching ending decision. The [Connector submission path](../../../rust/apps/chapchoo/src/connector/capture_sync/endings.rs)
also targets an ending. A worker report cannot manufacture that evidence.
[Existing tests](../../../rust/crates/persistence/tests/conversations/goals.rs)
cover pending owner input taking precedence and duplicate ending decisions.

An in-memory SQLite probe used migration 28's ending and continuation table
definitions with minimal parent fixtures and foreign keys enabled. An insert
without the matching main ending failed its foreign key. With the matching
ending present, the same insert returned the default admitted state. This
checks the storage constraint only. It does not simulate a real callback.

The ordinary [owner input path](../spec/domain/conversation-storage.md#conversation-work)
opens reply Work. The [internal continuation path](../spec/domain/conversation-storage.md#conversation-goals-and-continuation-decisions)
avoids a Chat receipt but retains native input. A private callback must also
stay out of owner-facing record and tool field reads, independent of pagination
and replay. Use authenticated origin evidence to distinguish internal traffic
from owner text that merely looks like a report. An approval remains a separate
owner action. A callback cannot answer it.

Evaluate both D5 options with a busy main Agent, an idle main Agent with no
goal, a disconnected Agent, a stopped Agent and a restart between acceptance
and forwarding. Test duplicate reports both before and after a follow-up has
been submitted. A new owner instruction in a worker is a separate event from
a worker report, even if their text matches.

## Storage probe for the history decision

An in-memory SQLite probe used the unmodified definitions of `conversations`,
`agent_conversations` and `conversation_event_pairs` from migration 12 with
foreign keys enabled and a minimal parent Agent. It selected one main
conversation and inserted two worker conversations. Both workers accepted
ordinal 1 and occurrence "e" with different synthetic payloads. Reading the
workers in reverse order returned the correct payload for each. The selected
main conversation was unchanged and had no events. A second main association
and a duplicate ordinal within one worker both failed uniqueness checks.

This checks only those SQLite constraints. The PostgreSQL definitions show
the same keys but were not executed. Runtime access checks are independent.
The existing [bound conversation test](../../../rust/crates/persistence/tests/conversations/messages.rs)
explicitly exercises publication and reading by bound conversation ID even
without a selected conversation. Any approach that reuses these identities
must account for exact-ID reads and publications as well as current-Chat reads.

## Process lifetime probe for the runtime decision

Three local Codex App Server processes used independent temporary homes,
one empty working directory and an unreachable loopback model endpoint.
Each accepted a distinct synthetic input. After verifying all three reads,
the probe terminated the first simulated worker and read the original thread
ID and input from both surviving processes. All three children were reaped.

This verifies independent process liveness and thread reads only. It does
not test Chapchoo's Mac child tracking, shared credentials, approval routing,
model completion, memory under load or end-to-end cancellation.

## Shared worker process probe

The accepted D2 option uses a shared worker process where compatible.
With one isolated Codex App Server 0.180.0-alpha.5.1 and a closed loopback
model endpoint, two threads accepted synthetic inputs. An immediate interrupt
after both start responses returned "no active turn to interrupt" even
though subsequent reads showed both turns active. In a separate run, the
probe checked both matching start events and live thread states before
interrupting the first thread by exact thread and turn IDs. Its terminal
event and read showed interrupted and idle. The sibling remained active
on its original turn at observation time.

An interrupt rejection alone cannot be treated as proof of completion.
Verify actual turn state and preserve stop intent during startup. Neither
probe exercised a real model, an outstanding approval or Chapchoo routing.

## Working directories in a shared Codex process

[The current launch path](../../../rust/crates/harness/src/runtime.rs#L2157-L2161)
passes the Agent workspace to the App Server. In a temporary home with a
closed loopback model endpoint, one Codex App Server accepted two threads
with distinct working directories beneath the same temporary root. Both
reported the expected directory and synthetic input. After server restart,
resuming the two IDs in reverse order with their assigned directories
returned the original IDs, directories and inputs. This tests a per-thread
working directory. It does not test filesystem isolation, writes, access
permissions or Git integration. The host must still enforce its authorized
workspace and [permission policy](../spec/domain/native-harness.md#codex-conversation-permission-modes).

## Claude process boundary

This section is background for a future feature. The first release uses
Codex only and has no Claude implementation or verification dependency.

[ACP v2](https://agentclientprotocol.com/protocol/v2/session-setup) allows
multiple logical sessions on a connection. The
[Claude adapter](https://github.com/agentclientprotocol/claude-agent-acp#readme)
documents v2 resume and cancellation. This does not establish how many CLI
processes serve those sessions. The
[direct Agent SDK hosting model](https://code.claude.com/docs/en/agent-sdk/hosting)
uses one CLI subprocess per concurrent session.

At the [reviewed adapter revision](https://github.com/agentclientprotocol/claude-agent-acp/blob/02127c531ec94d1bc0ee4023a7af9951a904fba5/package.json),
the v2 adapter [tracks sessions by ID](https://github.com/agentclientprotocol/claude-agent-acp/blob/02127c531ec94d1bc0ee4023a7af9951a904fba5/src/v2/agent.ts#L261-L267)
and [starts a separate SDK query for a session](https://github.com/agentclientprotocol/claude-agent-acp/blob/02127c531ec94d1bc0ee4023a7af9951a904fba5/src/v2/agent.ts#L1579-L1595).
The default local path therefore shares the adapter across compatible
sessions and still has a Claude CLI child for each concurrent query.
Two active local Claude sessions imply one shared adapter and two CLI
children, excluding additional tools and any short-lived probes. This is
a source-based expectation, not a measured process count.

[Permission requests](https://github.com/agentclientprotocol/claude-agent-acp/blob/02127c531ec94d1bc0ee4023a7af9951a904fba5/src/v2/agent.ts#L446-L457) carry a session
identity. [Cancellation](https://github.com/agentclientprotocol/claude-agent-acp/blob/02127c531ec94d1bc0ee4023a7af9951a904fba5/src/v2/agent.ts#L1126-L1132) looks up the
individual session and [interrupts its query](https://github.com/agentclientprotocol/claude-agent-acp/blob/02127c531ec94d1bc0ee4023a7af9951a904fba5/src/v2/session.ts#L831-L851).
Cancellation during attachment can return before issuing an interrupt.
Do not infer a stopped session from an RPC reply alone. A live probe still
needs to check that a pending approval in a sibling survives and that a
stop during attachment cannot result in an unintended prompt.

## Evidence limits

An isolated Codex App Server test restored two distinct stored inputs by
thread ID in the original state directory. Neither thread resolved in an
empty state directory with the same working folder. That test did not run a
model, open an external desktop client, or exercise Chapchoo routing.
Claude behavior above is documented capability only. No live cross-harness
test or production change was performed.
