---
title: "Standalone First Local Agent Design"
created: 2026-12-08
tags: [desktop, standalone, agent, macos]
document_role: primary
document_type: design
snapshot_id: standalone-261207
---

# Standalone First Local Agent Design

- Snapshot `standalone-261207`
- [Confirmed Requirements](../requirements/standalone-261207-first-local-agent.md)
- [Accepted ADR decisions](../adr/standalone-261207-first-local-agent.md#decision-map)
- Review state: approved. Packaged acceptance remains an implementation and
  release check.

## Current behavior and integration gaps

The [desktop bundle](../../development/desktop.md) opens a React greeting in a
Tauri window. Shared Rust libraries own SQLite preparation, account and Agent
authorization, model connections, Control routes, conversation history and
Codex protocol handling. The [current Agent creation path](../../../rust/crates/persistence/src/computers.rs)
allocates a Cloud Computer. The persistence schema supports a shared Local
Computer, while admission, current execution and routing are still tied to the
Cloud composition. The existing native owner uses Linux-only preparation and
retirement in addition to its reusable App Server protocol and operation logic.

## Architecture and trust boundary

```mermaid
flowchart LR
    Ui[React WebView] -->|Typed Tauri commands| Host
    subgraph Host[Tauri Rust host]
        Client[Local client adapter] -->|Private gRPC| Service[Shared product services and Control]
        Service <-->|Private gRPC| ConnectorA[Agent A Connector]
        Service <-->|Private gRPC| ConnectorB[Agent B Connector]
    end
    Host --> Keychain[macOS Keychain]
    Service --> Db[(Local SQLite)]
    ConnectorA <-->|App Server stdio| CodexA[Codex A]
    ConnectorB <-->|App Server stdio| CodexB[Codex B]
    CodexA --> SpaceA[Agent A workspace]
    CodexB --> SpaceB[Agent B workspace]
```

The Rust host owns local admission, shared service startup and task shutdown.
It composes the required domain services over
[in-memory gRPC](../../../rust/crates/rpc/src/memory.rs). The WebView invokes
typed operations for the local list, Agent creation, model connections, runtime
source settings, conversation reads, Send and approval replies. The native
adapter derives the caller from the local installation. Agent targets from the
view are checked under that caller. The private Control connection identifies
each Connector independently of the view. The app opens the local UI without
binding a network service port.

Reuse the React shell and shared UI theme, typography and
[desktop density](../../../DESIGN.md#balanced-desktop-density). Show the local
Agent list on launch, an actionable empty state, New Agent, the selected Agent's
conversation, and the Standalone Codex source setting. Expose the workspace and
runtime state through existing component patterns where needed to complete the
journey. Agent switching is local navigation. The first install enters the same
personal space directly.

## Installation and durable storage

The app owns one SQLite installation under per-user application data. The
host acquires installation-scoped startup authority before creating or opening
durable state. First initialization creates a random installation key in a
local, nonsynchronizing Keychain item, then runs shared preparation and key
binding. On an interrupted first initialization, reuse any key already retained
for this installation. A bound database always uses its original matching key.
Missing, locked or denied Keychain access and binding mismatch leave the database
intact and surface a startup failure. The host may retry after access is restored.
Model credentials remain encrypted in SQLite. The WebView receives connection
metadata and explicitly authorized device-login progress.

First initialization creates the durable local User, the corresponding personal
space and one `LOCAL` Computer. Reopening resolves those same identities under
the installation authority. The identity representation supports a local User
with absent sign-in credentials, so the existing email/password-required store
shape needs an additive identity variant with preserved remote-account constraints.
Account sign-in, session and administration entry points continue to admit their
own existing callers. Local product calls use the shared owner checks with the
native admission context established in D2.

The installation holds the selected desktop Codex source. Agent records own
their selected model connection and durable workspace identity. Conversation
storage remains authoritative for accepted inputs, captured messages, and exact
live request state. Local preparation and runtime state directories can be
reopened by stable Agent identity. Distinct workspaces remain owned and named by
stable identity across Agent names, restarts and concurrent starts.

## Agent creation and interruption recovery

New Agent uses the shared personal model connection catalogue. The person can
select a saved connection or complete an explicit connection flow before saving.
Use the existing [catalogue acquisition and registration](../spec/domain/backend-authentication.md#explicit-device-acquisition)
and owner-scoped eligible selection. The UI enables save when the draft has an
eligible connection. The saving transaction rechecks the caller, credential,
shared Computer and creation request and binds the Agent, initial selection,
creation receipt and pending workspace intent together. Local creation uses a
typed operation for an existing Local Computer association. The required
Provider field in the current Cloud Create request belongs to the Cloud path.

The save operation prepares the Agent's application-owned workspace after the
transaction. It publishes successful creation and list visibility after durable
workspace readiness. App startup or an exact save retry can complete interrupted
preparation for the original Agent. A repeated accepted request returns that
Agent. Changed input under the same request conflicts. Pending preparation may
retry owned filesystem work and preserves preexisting contents. Failure keeps
the original identity and records the usable error state. Cancelling the draft
before Save leaves the Agent list as it was. Creation and workspace preparation
do not depend on model service reachability or a running Codex process.

## Shared Mac and Agent-scoped execution

| Scope | Authority and durable identity |
| --- | --- |
| Local installation | One SQLite store, local owner, personal space, current runtime source choice and persistent Mac Computer. |
| Local Agent | The owning User, its shared Mac association, workspace and saved model connection. The Agent's current execution binding points to one active or retiring execution. |
| Execution | Existing `Execution ID` identifies the Agent's separate runtime owner and Connector session. Control accepts one current route for that session under exact execution and connection identity. |
| Conversation | The Agent's admitted setup and retained conversation, with launch, native target and responder identity qualifying each effect. |

Reserve a Local execution from the current authorized Agent and its ready
workspace on execution demand. Establish the bound Connector session and issue
initial authority through the trusted Rust composition. The shared component
exchange activates that session and establishes its exact private Control route.
The Agent execution binding and session authority are committed before start.
There is one reconciler per active Connector route. Operations are selected from
the current Agent and exact route. Old route reports cannot advance newer
execution state. A session refresh affects only the issuing execution and a
replacement acquires separate session authority after the predecessor is
qualified for retirement.

Extend the common execution and route storage to represent the current Local
Agent-to-execution binding on the shared Computer. Enforce matching Agent,
Computer and kind, at most one current execution for each Agent, and independent
one-current-route authority under each live session. Resolve current Local
execution by Agent and its Computer; resolve Cloud execution by its Computer's
existing current reference. Route registration must preserve the Cloud path's
dedicated current route and allow both Local routes to coexist. Apply the same
scope to the [Control connection registry](../../../rust/crates/rpc/src/control_streams.rs),
the [startup dispatch scheduler](../../../rust/crates/rpc/src/connection_startup.rs)
and their in-flight work and retry keys. Both currently use Computer ID. A
shared resolver must feed route selection, component session exchange and
refresh, reconciliation, conversation setup and delivery, credential context,
capture and approvals. Lock or compare the exact target inside completed
operations. Maintain the accepted Request and connection checks during
retirement, reconnect and replacement.

An Agent's Connector acquires model credentials only for its current eligible
Setup through the [execution-bound credential service](../spec/domain/backend-authentication.md#component-credential-delivery).
Keep one current credential application per execution. Material and refresh
calls revalidate Agent, conversation, Setup, applied record, execution, session
and route as applicable. The shared broker refreshes the exact applied source.
Each native owner has its own writable home, state, temporary files, context and
workspace. A verified installation is a reusable runtime input. A control change
for Agent A retires or replaces A's native authority without mutating Agent B's
session, workspace, connection selection or in-flight work.

## Codex execution and approvals

On local execution demand, the native owner snapshots the saved runtime source
choice for the physical start. The default managed path acquires an official
compatible, version- and architecture-pinned macOS release. Verify its expected
digest, layout and actual version before publishing an immutable cache entry.
Concurrent preparations share the validated installation. Retain the version
while an execution holds its lease. A partial or invalid download never publishes
a usable entry. Local Codex resolves an absolute installed executable and checks
supported release and App Server behavior. Report install or update guidance
using D5. The next physical start sees a changed preference.

Reuse the released [App Server stdio protocol](../spec/domain/native-harness.md#session-protocol-and-operation-ownership).
The macOS adapter establishes process identity and observes its exit and owned
children separately from the Linux namespace adapter. Credentials apply to the
qualified native owner using the shared exact-source and isolated-state flow.
Retain the same workspace and native conversation identity when resuming. An
unproven prior execution or native target constrains recovery. Approval and file
access follow Codex's effective settings, with supported native decisions
rendered as the request's actions in the conversation. The exact live responder
and original offered decision qualify replies through the shared answer path.

Record Send through the shared accepted-input contract. Dispatch only under the
exact current Agent execution, operation and conversation target. Read persisted
messages and live requests at entry, on activation, and on a bounded cadence
while the conversation is visible. Coalesce reads and discard stale results
after switching Agents. Capture an actual Codex reply through the current
Connector and show it from the shared conversation projection. Query recovery
reads accepted results and never dispatches an additional input or approval.

## Failure, shutdown, migration and release behavior

- **Per-Agent failure.** Preserve intent, saved selection and workspace. Use
  current scoped errors for acquisition, compatibility, offline provider, start,
  capture and approval expiry. A failed or uncertain dispatch follows the
  existing exact-result or explicit retry protocol without creating a new send.
- **Quit and interruption.** Close local admission, withdraw Connector routes,
  request close and bounded retirement, and reap owned processes for each Agent.
  Recover known live or uncertain ownership at relaunch before admitting a
  conflicting successor. Use verified process identity before signaling any
  retained witness. An exit or timeout alone cannot establish whole-scope
  retirement. Agent list and workspace access have independent durable authority.
- **Migration.** Reuse explicit preparation before readiness checks. Preserve
  account, Cloud route, execution and conversation identities through required
  SQLite and PostgreSQL migrations. Verify populated upgrades in both engines.
  The shipped greeting has no local product data to import. Restore a previously
  prepared state only with its matching Keychain key and database/workspace state;
  an older runtime may reject an incompatible migration set without mutating it.
- **Distribution.** Reuse the Apple Silicon `.app` ZIP pipeline, including bundle
  validation, checksum and architecture checks. The managed runtime is acquired
  on demand. Keep app data outside the bundle, and prove relaunch against the
  same local installation after replacing it with an authorized release. Ad hoc
  CI builds can validate an isolated installation and same-build relaunch. Verify
  upgrade continuity for public distribution using the existing Developer ID
  signing path and the expected code identity on both release artifacts. A
  denied Keychain read preserves SQLite and reports the access failure.
  Compatibility across Windows and Linux starts with the platform adapter
  boundary. This milestone ships macOS.
- **Observability.** Report local initialization, runtime preparation, operation
  and retirement stages and typed failures with opaque correlated identities.
  Records and release evidence omit credentials, raw prompts, and filesystem
  paths that reveal user information.

## Design Authority

- Design revision `1`
- ADR references below are local to the [Standalone ADR](../adr/standalone-261207-first-local-agent.md).

| ID | Material design mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Local desktop shell and embedded Rust service, private typed calls and shared desktop presentation | REQ-1, ADR-D1, shared gRPC and desktop design system | `decided` |
| M2 | Durable personal owner, one Local Computer, SQLite and Keychain-bound installation | REQ-1, REQ-2, REQ-6, ADR-D2, ADR-D3 | `decided` |
| M3 | Connection-first, idempotent Agent creation and ready-workspace save plus recovery | REQ-2, REQ-3, REQ-6, ADR-D4, [computer-261102/ADR-D12](../adr/computer-261102-agent-computer-foundation.md#d12-minimal-creation-deduplication-survives-agent-removal) | `decided` |
| M4 | Agent current-execution binding, per-Agent Connector, and shared Mac Computer | REQ-2, REQ-4, ADR-D6, ADR-D8 | `decided` |
| M5 | Exact execution-bound credential application and shared refresh | REQ-3, REQ-4, ADR-D3, ADR-D8 and [existing handoff](../spec/domain/backend-authentication.md#internal-applied-execution-boundary) | `derived` |
| M6 | App-managed runtime default, explicit local executable, verified version and application at physical start | REQ-4, ADR-D5, shared saved/applied supply contract | `decided` |
| M7 | Mac physical owner, verified scoped retirement and safe relaunch, preserving exact Codex protocol and approval behavior | REQ-4, REQ-5, REQ-6, ADR-D6, ADR-D8 and [native ownership](../spec/domain/native-harness.md#restricted-physical-ownership) | `derived` |
| M8 | Bounded conversation reads and retained input, reply and exact live approval flow | REQ-4, REQ-5, ADR-D7, [existing conversation authority](../spec/domain/conversation-storage.md#live-requests-and-original-answers) | `decided` |
| M9 | Existing package and verification path, forward-safe local preparation and preservation of current Cloud contracts | REQ-1, REQ-6, ADR-D3, ADR-D8, [preparation contract](../spec/domain/account-storage.md#preparation-binding-and-readiness) and desktop packaging | `derived` |

| Requirement | Mechanisms | Acceptance focus |
| --- | --- | --- |
| REQ-1 | M1, M2, M9 | Fresh bundle opens the local list on a Mac with no Docker or deployed Chapchoo server. |
| REQ-2 | M2, M3, M4, M7 | Two Agents share one Mac identity and retain distinct persistent workspaces. |
| REQ-3 | M3, M5 | Connection first, save shows a usable Agent, cancel and interrupted save have exact outcomes. |
| REQ-4 | M4, M5, M6, M7, M8 | Overlapping native replies on the Mac, both runtime sources, and offline access to the list. |
| REQ-5 | M4, M5, M7, M8 | Native approval stays exact across concurrent Agents and execution replacement. |
| REQ-6 | M2, M3, M4, M7, M9 | Relaunch or bundle replacement preserves the installation, saved Agent and workspace. |

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| Desktop greeting and its greeting-only smoke assertion | REQ-1, M1 | Standalone Agent list and real empty-state assertions | Desktop React view and its test | Fresh bundle reaches the Agent list and offers New Agent. |
| Computer-only current execution and route resolution for Local Connector operations | ADR-D8, M4 | Agent-bound current Local execution and exact session route | Shared current resolver and its Local callers | Two live Local routes coexist and stale or cross-Agent reads, reports and approvals are rejected. |
| Linux-only runtime preparation and retirement as the available platform path | ADR-D5, ADR-D6, M6, M7 | macOS runtime supply and physical ownership adapter; Linux backend uses its existing adapter | Rust platform composition and artifact closure | Packaged Mac uses its macOS supply and physical ownership adapter. Linux regression tests still exercise the existing scope. |

## Test Strategy

The first acceptance path exercises the product UI and real native host in its
packaged macOS entry point. Use isolated app data and a scoped test installation
key. Mint synthetic identities and use a temporary workspace. Use a deterministic
App Server fixture for callback order, two running Agents and failure cases in
CI. It drives the actual native service, route and process paths. Keep fixture
hooks test-only and outside the release artifact. Tauri's
[macOS automation support](https://v2.tauri.app/develop/tests/webdriver/)
can drive a test build with an embedded driver. The production artifact needs
its separate exact-bundle smoke and an opt-in live run with a real Codex connection.

| E2E case | Evidence |
| --- | --- |
| Fresh packaged launch, visible local list, no model network | Bundle identity and startup result, empty state and successful offline list read. |
| Cancel draft, connect and create, interrupt after intent, retry | One accepted Agent ID and workspace; existing files survive retry and relaunch. |
| Managed first use, later cached use, local runtime and missing/incompatible local runtime | Verified version and origin, compatible handshake, actionable local mode failure and retained settings across restart. |
| Two active Agents with distinct saved connections | Overlap their in-flight requests, receive both responses and verify each workspace marker and connection binding independently. |
| Approvals and replacement during overlap | Answer A's exact native prompt, reject stale A responses after replacement, and prove B continues to reply and refresh. |
| Normal quit, forced interruption, and reopen | Verify owned process retirement or truthful unresolved recovery, no conflicting launch, and persisted Agents, files and Mac identity. |
| Fresh bundle, relaunch and replaced bundle with original key | Establish read, denied-read failure, and access recovery without reinitializing the database. |

Use authoritative stage or responder barriers for deterministic overlap and
shutdown tests. Store only redacted scenario results, architecture, OS and pinned
runtime version in evidence. Existing persistence integration suites provide
additional constraint, populated migration and exact authority tests. Testenv
can supply an isolated process/clock fixture if native initialization needs it.
Required synthetic and package checks fail on missing fixtures or an unexecuted
scenario. PR CI may report the optional live run skipped when its authorized
credential is absent. A release claiming actual first response needs a positive
live result using approved test connections. Provider rejection, timeout or no
actual reply in an opted-in run fails that run. Never copy personal credentials,
browser state, app data, or a real Keychain into the fixture.

## Feasibility review

Validation ran on Apple Silicon with macOS 27.2.1. Runtime and Keychain probes
used isolated temporary directories, synthetic credentials and the local fixture
environment. The desktop artifact in this checkout is the existing greeting
build. Its arm64 signature verifies. It precedes the Standalone implementation.

| Result | Evidence and consequence |
| --- | --- |
| Passed, released Codex protocol | Verified the SHA-256 of the [official Apple Silicon archive](https://github.com/openai/codex/releases/expanded_assets/rust-v0.171.0), confirmed the executable reports `0.171.0`, and started two App Servers with separate homes, workspaces and synthetic API keys. Against a loopback Responses fixture, A received a native command approval, B completed while A was waiting, A accepted the decline reply and completed, and B answered a local query after A exited. This covers native protocol behavior with scripted responses. |
| Passed, observed child shutdown | After `SIGKILL` of the probe owner, an idle App Server exited on stdin closure. In a separate test an approved `sleep` command was already running in a different process group from Codex. After killing the owner, both App Server and `sleep` were observed gone within eight seconds. This covers that process shape and invocation. The packaged supervisor, multiple descendant shapes and relaunched ownership remain unverified. |
| Reproduced, current route collision | Exercised the existing SQLite route constraint and production upsert with two synthetic sessions for one Mac. B replaced A's route under the Computer ID. The current applied-credential constraint accepted two records when they used distinct existing Execution IDs. This confirms the need for D8's Agent-scoped current execution and route resolver. |
| Feasible, macOS harness build boundary | The current source failed `cargo check` with `E0432` at its Linux-only `renameat2` import. A macOS filesystem probe passed exclusive publication and directory sync with `renameatx_np` and `RENAME_EXCL`. A scratch copy of the existing Rust harness compiled on Apple Silicon with `rustix::fs::renameat_with` and `NOREPLACE`, preserving `unsafe_code = "forbid"`. All seven project publication tests passed with a canonical temporary root. The default macOS temporary path alias was rejected by the existing saved-root check, so the composition must pass the canonical app-owned path. Product composition and physical runtime adaptation remain implementation work. |
| Passed, Keychain and SQLite recovery with an authorized replacement | Used two different ad hoc test bundles with the same identifier and a separate, disposable Keychain. With both exact test identities authorized for one item, the replacement installed at the same path read the original random Keychain value and reopened the same HMAC-bound SQLite canary. The fixture authorizes only these two binaries and supplies evidence for storage recovery without reinitializing. |
| Conditional, unattended ad hoc upgrades and actual release acceptance | The default ACL for the original ad hoc build allowed same-build relaunch. The changed build could open and unlock the Keychain and received `OSStatus -25293` at item read with interaction disabled. The interactive probe reached item authorization. Secure UI automation was unavailable, so interactive reauthorization remains unverified. Release acceptance uses the actual packaged app and verifies that consecutive Developer ID releases satisfy the expected application identity under [Apple's signing requirements](https://developer.apple.com/documentation/Technotes/tn3127-inside-code-signing-requirements) and [Keychain access rules](https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains). |
| Pending, packaged product acceptance | Verify Agent list and creation, both supply modes, overlapping actual Codex responses and approvals through Chapchoo, and scoped process recovery and stored-key access on relaunch and upgrade. The loopback fixture supplies deterministic replies independently of live model availability. |

The audit covers REQ-1 through REQ-6 in both directions: each requirement has
an implementation mechanism and acceptance case, and each mechanism and
replacement has an approved authority. Native runtime isolation, exact product
Connector routing, live provider replies, and signed package upgrade remain
implementation acceptance checks. Module placement, identifiers, fixture
construction and other behavior-preserving details stay with implementation.

## Design Approval

- Mode `Collaborative`
- Decision owner `requester`
- Approved on `2026-12-08` KST
- Approved Design revision `1`
- Approved authority IDs `M1, M2, M3, M4, M5, M6, M7, M8, M9`
- Approved scope: the first macOS Standalone release, including discovery and
  local creation, the two Codex supply modes, concurrent Agent-scoped
  Connectors, conversation and approval routing, and durable relaunch.
