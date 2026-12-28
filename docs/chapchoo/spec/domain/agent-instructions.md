---
title: "Agent instructions, default project and configuration refresh"
---

# Agent instructions, default project and configuration refresh

The individual Agent owner manages one saved system-prompt setting. Selected
product, function, owner and execution-only originals remain distinct from that
setting and from the native engine's internal prompt. Saving is not evidence of
native adoption or model compliance.

## Saved owner content

`Agents.GetSystemPrompt` and `SaveSystemPrompt` enforce the same current private
owner and Team membership authority as other Agent operations. Save directly
overwrites the setting; the last committed save wins. There is no stale-edit
condition, setting version, conflict workflow or restore-history interface.
Empty text clears only owner-authored content. An absent setting reads as empty;
a failed read does not. Owner content is limited to 16 KiB of UTF-8 bytes and
rejects NUL. Product/function sources cannot be edited through this setting.

The shared Agent-detail row opens a generous centered desktop modal or mobile
full-screen editor. Save is the only submission action. Close/back discards the
local draft; a pending save owns its submission and disables dismissal. A real
failure retains the draft. Confirmed save closes the editor and invalidates the
saved-value query without claiming that preparation completed.
The Agent detail editor is available in Web, the Mac app and iOS. Standalone
Mac and paired iOS calls use the locally authenticated owner for the same
saved setting. Hosted clients use the current account and Agent owner scope.

## Latest selected configuration

A preparation retains exact ordered source-role/text values, the deterministic
rendered document and the session-visible tool catalogue. Source collections are
bounded to 32 entries, the rendered document to 32 KiB, and the combined original,
rendered and catalogue wire material to 48 KiB. No truncation or current-setting
substitution repairs a failed selection.

Each new actual preparation admission reserves its operation as the conversation's
current preparation in the same authority-revalidated transaction. Reserved but
unsealed means pending, not permission to start. First seal checks that exact
current operation before inserting its exact payload. Existing recovery and late
completion never move the pointer backward. The identity is not a setting
revision or a foreign key to a consumable input row.

Component instruction reads require the exact current operation, Connector route,
execution and sealed source. The exact Ready report adds its actual native target
and application time to that operation's evidence. Final input forwarding checks
the current operation's applied evidence, exact execution, source and native
session before committing possible forwarding. A saved owner edit leaves the
current applied operation usable until replacement preparation starts. Pending, failed or null current
selection cannot borrow an older Ready bundle. Existing delivery facts recover
before this gate and never grant another effect. A rejected transaction can
reobserve preparation before its first grant; possible delivery cannot retry.

Unsealed preparation can be closed as BeforeNativeLaunch only under the exact
current route/operation when a transaction proves no sealed evidence exists.
A lost seal response with persisted evidence does not satisfy that fence.
SQLite and PostgreSQL preserve existing settings, conversations and source data.
Old null causal references require a legitimate new admission; migration does not
infer one from timestamps or operation sorting.

The latest payload survives successful input consumption independently of temporary
preparation/delivery rows. Each new preparation admission removes the Agent's
previous payload in the same transaction that reserves the current operation.
An Agent-unique index limits persistent prompt payloads to one per Agent.
Pending unsealed preparation has no payload; late reports cannot recreate
superseded content. The saved owner setting remains independently overwrite-only.

The owner reads only the current Agent conversation's causally selected payload
through `Conversations.SystemPrompt`. There is no historical-operation read,
history cursor or prompt-content archive. The Work Status sheet opens read-only
System prompt evidence in the same sheet without changing the URL. It reads on
entry under the owner's session, accepts evidence only for the displayed
conversation, and does not show cached content during a fresh read. It distinguishes
prepared from applied evidence, and an empty result from a retryable read failure.
The direct Agent chat `/system-prompt` route retains its server-rendered read-only
view and Agent and Team context.
Migration 26 deletes all payloads except the current conversation's exact selected
operation, without guessing from timestamps. Downgrade does not recreate deleted
content.
Operational credentials, endpoint bearers and authorization headers are not
instruction sources.

## Default project and publication

The existing persistent native workspace is the general-purpose default project;
there is no second project root or project-management product. Codex maps the
selected document to root `AGENTS.md` and uses standard native instruction loading.
Source role/text originals remain separate from deterministic section headings.

Before taking managed ownership, publication preserves an existing ordinary
`AGENTS.md` once outside instruction discovery. Exclusive archival creation and
verified reentry protect that original. Private no-follow descriptors, finite
blocking ownership, file/directory sync and atomic replacement protect managed
publication. Redirected, special or hard-linked targets fail instead of changing
their referents. Other workspace files are untouched. File success proves disk
bytes, not model adoption. Same-UID hostile mutation is not an isolation guarantee.
The archive directory belongs to the common
[saved-storage admission inventory](native-harness.md#storage-preparation-and-applied-supply),
so restored volume permissions are normalized before publication. Publication
does not create a separate lazily initialized private directory or relax its
own no-follow/owner checks. Reentry preserves existing archive/marker identities
and original bytes rather than reconstructing them from the current setting.

## Common refresh and continuing input

Initial startup selects the latest saved configuration. Saving while stopped
does not start a Computer. The same reconciler checks live executions without
requiring another message. Cloud eligibility uses the current running target
and excludes a retiring execution. Each local Agent uses its own live execution
and Connector route even when the shared Mac has a stopped power intent.

The execution initialization plan combines changes into one preparation.
Session instructions and the tool catalogue must match before new input.
An owner prompt edit alone can wait for idle. Queued messages and active
foreground work keep their current ready session. When free, the reconciler
selects the latest owner content, including a clear, and refreshes the same
context. Identical values reuse the existing session. Per-input external tool
supply still requires its own exact selection when applicable.

The runtime-owned connection-startup reconciler alone admits and dispatches
startup/project refresh through its reconciliation authority, recovery and drain.
The input processor observes current startup and selected evidence rather than
dispatching refresh itself. Input-owned Setup remains restricted to that input's
existing preparation fact. Queued reads, sealing and forwarding resolve the
current bound submitting session within each Store operation, so token rotation
does not lose an otherwise valid accepted input.

The native owner waits for standard ACPv2 live work evidence, outstanding response
requests, input result acknowledgement and started external tools. Every native
tool call stays owned until actual completion. A terminal command requires a
numeric physical exit; a synthetic failed call or null exit cannot prove it
stopped. Root Idle alone is insufficient. Standard child work requires a live
Running followed by a successful end-turn; idle snapshots, cancelled/error or
disconnected state do not establish completion. Unknown/unbounded observations
cannot become an empty inventory through a timeout.

Root captured originals remain a single-native-session journal. Root standard
child associations are captured unchanged; associated child updates feed only
execution-local work observations at the same serialized ingress. They are not
rewritten as root records. Child permission/form interactions are explicitly
unsupported before root occurrence registration. Unknown lineage or lost child
observations invalidate completeness. An arbitrary restored context has no empty
work proof; only genuine New/pre-work or exact safe local retirement supplies it.

After safe completion, explicit fallible retirement finishes the old physical
owner and its tools. Publication and new actual-start authentication/catalogue
provision precede exact same-context Resume. Initial native title persistence
also makes the unused context restorable. Incomplete cleanup, failed restore or
unknown work reports preparation failure while preserving original context,
source and entered input; it does not force interruption to make refresh succeed.
Once replacement starts, later inputs require its own applied evidence.

## Connections

- [Agent profiles](agent-profile.md) — Saved presentation is separate from instructions.
- [Private ownership](agent-ownership.md) — Every mutation and evidence read retains current authority.
- [Conversation storage](conversation-storage.md) — Preparation, consumed input and once-only forwarding.
- [Native lifetime](native-harness.md) — Exact context, physical effects and fallible retirement.
- [Server tools](server-tools.md) — Actual-start catalogue and external-effect ownership.
- [Conversation web](conversation-web.md) — Continuous submission and independent native controls.

## References

- [Execution initialization](../../../../rust/crates/domain/src/initialization.rs)
- [`system_prompts.rs`](../../../../rust/crates/persistence/src/conversations/system_prompts.rs)
- [`project_refresh.rs`](../../../../rust/crates/persistence/src/conversations/project_refresh.rs)
- [`setup.rs`](../../../../rust/crates/harness/src/runtime/setup.rs)
- [`activity.rs`](../../../../rust/crates/harness/src/runtime/activity.rs)
- [`project.rs`](../../../../rust/crates/harness/src/project.rs)
- [`conversations.proto`](../../../../proto/chapchoo/conversations.proto)
- [Latest-only correction](../../requirements/prompt-261116-latest-system-prompt.md)
