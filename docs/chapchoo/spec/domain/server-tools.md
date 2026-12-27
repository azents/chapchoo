---
title: "Native-owner server tools and explicit publication"
---

# Native-owner server tools and explicit publication

Server tools connect one actual native owner's local HTTP capability to current
server authority. `send` acts on Conversation Work and optionally appends a
message to its fixed product conversation. `hang_up` acts only on the voice
call lease of that same private conversation.

## Authority and publication

The Connector seals the actual Agent and conversation before a native ID exists.
A local capability grants access only to that recipient under the current
operational Connector session, execution and Control route. Discovery, dispatch,
the publication transaction and protected final-result disclosure independently
check current authority. Private Agent ownership and current Team membership
remain server facts. Native IDs, startup readiness and the UI's selected
conversation are not publication permission.

For both new and resumed Codex threads, the launch-local `chapchoo` declaration
exempts only its built-in `send` and `hang_up` from the Codex tool approval
prompt. The declaration defaults to prompting for any other tool on that server.
This changes the Codex prompt, not the relay's authorization to publish.

An explicit `hang_up` takes an empty argument object. The local Relay adds
its declaration only for a native owner launched with authenticated support
and a current supporting route; the sealed `send` catalog does not change.
At Control admission it binds the sole active lease in the fixed Chat under
the current Connector authority and the submitting native launch, without
waiting on user receipt tickets. Dispatch
revalidates and retires only that lease. No active lease, a replaced native
source, or a delayed effect on an already-retired call cannot affect a
successor. A wholly new invocation binds to the active call when it arrives;
stock Codex does not attest which voice utterance prompted the invocation.
It does not publish a message, stop work, or treat speech as a tool call.

For managed external MCP, Control reserves a short Codex server name such as
`cx4` for that integration when preparing its first catalogue. Each name is
unique within its Agent. Allocation starts with one digit and grows only when
shorter slots have all been reserved. Names do not express creation or display
order, do not change on edit, and are not recycled on integration deletion.
Codex groups original tool names under `mcp__cx…` on the model wire. New actual
Codex starts and exact resumes can adopt these names; live reuse leaves the
existing declarations untouched. ACP still receives only the built-in tools.

The short name is not a routing key or credential. The authenticated loopback
path and Control calls still use the full integration ID, exact settings and
current target. The live approval path checks the actual declared server name.
The thread configuration pins prompting for the selected external raw tool names,
including any external `send`. The `cx` followed by a positive decimal slot
is reserved for managed external MCP in the Chapchoo Codex profile; other Codex
configuration must use different server names. Ordinary lower-priority
tool-specific settings do not override the managed prompt policy.
Schema rollback refuses to discard a nonempty reservation table.

`send` requires an explicit `action`. User messages open one reply Work without
a visible plan. A direct `finish` can publish the answer without `continue`.
The first `continue` publishes a plan and requires a title and the complete
ordered task list; later updates replace the list and may change the title.
A task contains text and `pending`,
`in_progress` or `completed` status. An empty list removes all tasks without
closing the work. `continue` may include a message. `request_input` and `finish`
require a message; without active work they only publish it. `ignore` is silent
and disallows a message. The tool description directs the Agent to use the
same explicit completion when ending Work due to failure or cancellation:
`finish` to send a message or `ignore` to close silently. Unknown fields,
recipient changes, retry keys and actionless publication are rejected.

The model-facing input schema declares the field types in one object and
requires only `action` unconditionally. The descriptions guide field selection;
the server validates required and forbidden fields for each action. The Work
transaction also requires a title when `continue` publishes the first plan.

The completed transaction applies the
[work transition](conversation-storage.md#conversation-work) and any immutable
[chat receipt](conversation-storage.md#independent-chat-receipts) together.
Supplied text is bounded, nonblank UTF-8 and accepted bytes are preserved.
The tool returns an acceptance text result and a structured `message_id` only
if the call published a message; it does not echo the message body.
There is no recall promise after dispatch. Ordinary commentary/final model output
stays in captured records and does not invoke this operation.

## Ongoing Agent responsibilities

The sealed Chapchoo tool catalogue can expose `list_tasks`, `read_task`,
`save_task`, `change_task`, `schedule_task` and `submit_task_results` under
the current native owner. Reads and edits stay within the Agent's private
scope. Saves and schedule changes carry exact request identities. The result
tool acts on explicitly assigned run IDs under their native grant and can
publish a task report without settling the user's independent reply Work.

See [task storage and execution](agent-task-storage.md#execution-reviews-and-recovery)
for assignment, review, evidence and recovery.

## User receipt publication order

Before native input dispatch, Connector installs a bounded memory-only ticket
under that actual native launch. The serialized actor rechecks the launch's
Agent, conversation, setup operation, execution and applied authentication
identity; credential-source refresh alone does not replace the launch.
A tool call snapshots already-pending input tickets and waits before server
Submit within its existing fifty-second local observation bound. Future inputs
cannot extend that dependency snapshot. Catalog/initialization, native input
acceptance and report publication are not gated.

Only Inserted/Steered ReportInput acknowledgement confirming an existing
[ordinary user receipt](conversation-storage.md#independent-chat-receipts)
opens its ticket. A lost ACK keeps waiting through report recovery. An absent
queue row after explicit deletion can be closed without a receipt and does not
open dependent calls. Input failure rejects those existing dependent calls,
not later Send/manual Retry or the lifetime's fixed-recipient authority.
Actual native retirement closes old calls; an old launch's ACK cannot release
its successor. This is dispatch/publication ordering, not model completion,
input replay or persistent causal/deleted-item history.

## Bounded invocation owner

The server process owns started effects independently of stream/HTTP waiters.
Its common owner admits at most 16 executing and 128 waiting calls. Waiting
payloads are bounded by 8 MiB globally and eight calls/512 KiB per trusted Agent.
Each Agent partition is FIFO; eligible Agents dispatch round-robin. A separate
144-slot ingress/retained-response bound covers preauthorization and response
lifetime without another waiting scheduler.

Calls have a ten-second queue deadline and fifty-second total observation
deadline. Observations are only Waiting, Started and Final, with bounded
buffering. Explicit cancellation arbitrates with dispatch under the same state
lock: a waiting cancellation winner is known nonexecution; a dispatch winner
retains physical ownership and cannot promise rollback. Losing an observer or
timing out the response is not cancellation. Started effects retain capacity
until actual completion even after their response is no longer observable.

The invocation returns known nonexecution, a complete tool result, or failure.
An unverified or unsupported result fails the invocation without establishing
that a possible effect did not occur. No durable
invocation ID, result query, replay, resend or shared cancellation API exists.

Control alone registers the dedicated component `ServerTools` service.
Catalog is unary; Invoke accepts one Submit and optionally one cancellation of
that invocation. Frames are at most 64 KiB; catalog, arguments and results are
at most 48 KiB, with at most 32 catalog definitions. Initial Submit has a
ten-second deadline. Client/Admin groups do not register this service.
Shutdown closes admission and joins forwarding and effect owners; reentrant drain
retains unfinished tasks and collected failures. Unexpected worker unwind closes
admission before queue handoff.

Received RPC opening rejections carry the canonical Rejection name in
`chapchoo-tool-not-executed` metadata only before successful owner submission.
The relay preserves that explicit protocol/admission outcome. An unmarked,
unknown or duplicate marker, transport loss or post-submission stream error
fails the affected invocation; a gRPC status code alone never establishes
nonexecution.

## External MCP protocol

Control uses stateless Streamable HTTP with MCP `2026-07-28` and
`server/discover` to discover external tools. The endpoint must advertise that
version and the tools capability before Control lists the catalogue or invokes a
tool. Unsupported versions or missing discovery surface as connection failures.

## Local HTTP capability and protocol

The official released MCP SDK serves an ephemeral `127.0.0.1` HTTP `/mcp`
endpoint. A random memory-only bearer appears only in an Authorization header;
it is not a server credential, URL, environment variable or model argument.
The boundary removes that header before SDK contexts/diagnostics and separately
checks Host/Origin. Field-free Debug and sanitized operator errors do not expose
the capability, server credential, arguments or result.
The application independently excludes ACP and MCP SDK diagnostic targets even
when an operator enables TRACE; those dependencies can otherwise serialize
authentication or tool payloads.

Before HTTP parsing, capacity is reserved for at most 128 connections/requests,
16-KiB headers and 64-KiB bodies under an 8-MiB retained-byte budget. Header and
body reads expire after ten seconds. Overload refuses admission rather than
forming a local waiting queue. Arguments and possible results have additional
physical-work reservations.

Only MCP `2025-06-18` is accepted. Newer initialization/version headers,
continuations and event replay are rejected. Each owner capability has at most
four live protocol sessions; explicit session deletion releases its slot. There
is no event store, completed-result retention, SSE retry priming or keepalive.
Only the SDK's typed cancellation notification sends request-local cancellation;
HTTP disconnect and context-drop tokens do not.

The Connector uses a separate long-lived 128-capacity tool RPC channel rather
than the eight-slot Control/authentication channel. Reconnection/key refresh
replaces current server credentials without changing the endpoint capability or
fixed recipient. Route withdrawal prevents calls during disconnection. Native
retirement closes local access and explicitly joins listener, protocol sessions
and retained call tasks. Same-UID isolation is not claimed.

## Native provision and verification

The [native actor](native-harness.md#actual-start-server-tools) requires a
consumer-owned tools provider alongside authentication. On an actual launch it
acquires one provision and sends its header-only HTTP declaration through the
public strict-v2 ACP New or exact Resume request. Missing advertised HTTP MCP
capability rejects setup; another transport is not substituted.

The source/native identity is retained before effective endpoint verification.
Ready requires that native actually initialized the expected local endpoint and
requested its unchanged catalog within the remaining startup budget. A configured
name collision that causes the adapter to ignore the declaration therefore
cannot silently establish readiness. Verification does not call a tool or require
a model turn. Its failure neither erases restoration evidence nor proves that no
earlier effect occurred. An already-live lookup validates the original product
scope and reuses the existing provision without reapplication.

Legitimate catalogue changes use the common
[configuration refresh](agent-instructions.md#common-refresh-and-continuing-input)
instead of silently retaining a stale declaration. The new actual-start provision
compares the selected catalogue with discovery before native launch. Refresh
requires local invocation quiescence. A failed result observation does not
keep a completed local call in flight or prevent subsequent configuration
refresh. Control still owns started effects and enforces their original
operation and disclosure authority. A local timeout neither retires remote work
nor permits replay.

For exact live Codex reuse, Control can record the next preparation as Ready
without replacing its tool selection. A nonempty selection must match the
original settings, catalogue and applied declaration set on the same Connector
route. Its callable identity stays on the original setup operation, even across
repeated reuse. Control checks the entire saved settings set, including
individually unavailable integrations, in the transaction that records
readiness. Capacity exhaustion, incomplete selection and a superseded candidate
do not prove equivalence. Each call still checks current saved settings under
admission, and readiness records neither a new invocation grant nor an input
forwarding grant. A lost confirmation cannot by itself permit retirement; the
exact recorded outcome is recoverable without reapplying settings.

An ordinary Connector reconnection can confirm readiness for the same live
Codex thread when the retained launch has a matching startup Ready record on
the previous connection. This does not depend on optional integration
catalogue discovery. The Connector proves live reuse, and Control checks the
authenticated current route and sealed preparation. Confirmation records
readiness on the replacement connection only; it neither creates a native
launch nor grants optional tool authority.

A native identity alone does not guarantee that the engine persisted an empty
context. Initial product preparation now sets a native title before Ready; the
released-program fixed-response acceptance checks exact restoration before the
first model request and after project instruction changes. This metadata step
is not fabricated user input. Restore failure still preserves the original
source and cannot authorize a fresh context. The
[project refresh contract](agent-instructions.md) separates file publication,
actual-start catalogue verification, exact native restoration and model compliance.
A successful fixed-response request does not certify credentialed live inference
or model-side tool use.

Actual adapter launch supplies the Codex policy
`code_mode.direct_only_tool_namespaces = ["mcp__chapchoo"]` and disables strict
third-party deferral for this profile. The essential `send` capability
is in the initial model tool list, not dependent on a name or description search
or JavaScript catalog discovery. Other MCP namespaces keep their normal exposure.
The policy contains no endpoint or credential; ACP still supplies the current
owner's scoped HTTP declaration on both New and exact Resume. Endpoint/catalog
readiness verifies transport provisioning, not successful model inference.

## GitHub connections

Agent details exposes GitHub setup and disconnect on Web, macOS and iOS.
Personal access tokens act as their GitHub account with the token's existing
access. A personal or Team GitHub App registration can authorize an
individual user's access. A shared Team registration never shares another
member's user grant. A GitHub App installation acts as the app bot and its
selection belongs to the Agent. Control validates GitHub App repository and
permission scope before publishing a connection. One Agent's disconnect
preserves grants still available to other Agents.

GitHub is a managed integration with a fixed provider endpoint. Generic MCP
settings and tool names cannot establish GitHub identity. Control resolves
the current binding and the applicable GitHub grant before dispatch. A
Computer-only change preserves the already applied MCP declaration.

Computer authentication starts disabled. Git HTTPS and GitHub CLI use the
same setting and current effective credential. Selected profiles take effect
on a safe native launch before further work. The setting reports pending
application until a captured native observation verifies the selected profile.
Disabling credential release takes effect on the next credential request.
The worker uses launch-private helpers and verifies the current execution and
profile revision. It does not change the host's Git configuration, GitHub CLI
account, or keychain. A process already holding a token is subject to its
upstream expiration and revocation.

GitHub comment approval previews come from the exact outstanding Codex
request, the applied managed catalogue and a read of the canonical GitHub
target under the selected account. Incomplete evidence keeps the ordinary
approval. A verified preview is retained with the original private record.
An original, correlated comment result can link to the posted comment.
A failure keeps the input and can link to the original thread for inspection.
Resolving a failed result never resends the write.

## Connections

- [Conversation storage](conversation-storage.md) — Stable completed chat receipts and independent captured history.
- [Private conversation web](conversation-web.md) — Message-only Chat and separate actual invocation/output records.
- [Native preparation and lifetime](native-harness.md) — Exact context, actual-start provision and owned retirement.
- [Connector process](connector-process.md) — Current operational routes across reconnect and key refresh.
- [Control services](computer-control-rpc.md) — Component authorization and separate command/peer boundaries.
- [Foreground ownership](runtime-process.md) — Admission closure and combined fallible cleanup.

## References

- [`proto/chapchoo/server_tools.proto`](../../../../proto/chapchoo/server_tools.proto)
- [`rust/crates/service/src/server_tools.rs`](../../../../rust/crates/service/src/server_tools.rs)
- [`rust/crates/rpc/src/server_tools.rs`](../../../../rust/crates/rpc/src/server_tools.rs)
- [`rust/apps/chapchoo/src/connector/server_tools.rs`](../../../../rust/apps/chapchoo/src/connector/server_tools.rs)
- [Server-tools decisions](../../adr/tools-261112-server-provided-tools.md)
- [Direct sender correction](../../adr/sender-261113-direct-conversation-tool.md)
- [GitHub Agent Tools design](../../design/github-261223-agent-tools.md)
