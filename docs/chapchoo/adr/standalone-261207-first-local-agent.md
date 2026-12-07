---
title: "Standalone First Local Agent Decisions"
created: 2026-12-07
tags: [desktop, standalone, agent, macos]
document_role: primary
document_type: adr
snapshot_id: standalone-261207
---

# Standalone First Local Agent Decisions

- Snapshot: `standalone-261207`
- Requirements: [standalone-261207/REQ](../requirements/standalone-261207-first-local-agent.md)
- Mode: Collaborative.
- Material decision owner: requester.

## Fixed inputs

- One person opens the local Agent list directly. The packaged app supplies
  the local product service and uses the Mac as its default Computer.
- Several local Agents share the Mac Computer and have separate persistent
  workspaces. [computer-261102/ADR-D20](computer-261102-agent-computer-foundation.md#d20-permanent-cloud-dedication-and-shared-local-computer-association)
  supplies the common Computer association. D8 establishes Agent-scoped
  Connectors for Standalone.
- Local Agent creation preserves the owner-scoped request receipt under
  [computer-261102/ADR-D12](computer-261102-agent-computer-foundation.md#d12-minimal-creation-deduplication-survives-agent-removal).
- Control owns reconciliation under each active Connector connection under
  [computer-261102/ADR-D18](computer-261102-agent-computer-foundation.md#d18-connector-connection-owned-reconciler-recreated-from-desired-state).
- Reuse the shared domain services and typed gRPC contracts under
  [computer-261102/ADR-D4](computer-261102-agent-computer-foundation.md#d4-shared-grpc-implementation-and-deployment-supplied-addresses).
- Saving an Agent requires a Codex model connection. The harness determines
  permissions and approval behavior.
- Multiple Agents can run concurrently on the shared Mac. Each uses its own
  workspace and selected model connection under REQ-4.

## Decision map

| Status | Topic | Consequence to resolve |
| --- | --- | --- |
| Accepted | Local service composition | Process and private caller boundary for the desktop client and local product service. |
| Accepted | Local ownership | How the fixed local caller and its durable personal space fit the shared ownership model. |
| Accepted | Installation storage and key | Bootstrap and recovery of the local database and its bound credential encryption key. |
| Accepted | Agent creation and workspace lifecycle | Who finishes workspace preparation after the durable creation intent. Compare completing it during save with relaunch recovery against letting a service-owned background worker complete it independently. Both preserve the creation receipt and publish a usable Agent after workspace preparation. |
| Accepted | Native Codex supply | Default to on-demand app-managed Codex. Offer an explicit local Codex setting, and show update guidance for an incompatible local installation. |
| Accepted | Native Codex process ownership | Compose the local Connectors and runtime supervisors in the Tauri host. Codex runs as a native child. |
| Accepted | Conversation and native approvals | Read retained conversation and live approval projections on a bounded cadence while visible, and apply decisions through the exact current responder. |
| Accepted | Concurrent Agent execution authority | Give each active local Agent its own Connector, current execution, session and route on the one shared Mac Computer. |
| Pending evidence | Model connection and execution credentials | Reuse the execution-bound handoff and central refresh. Verify that each Agent's Connector route grants material and approval authority for only its execution. |

### Product questions and feasibility

The requester confirmed concurrent local Agent runs on 2026-12-07 KST and
Agent-scoped Connectors on 2026-12-08 KST. D8 specifies the execution model
within the shared Mac boundary.

Requiring the person to install Codex separately changes the first-run
journey. It requires a product decision if app-managed supply cannot meet the
platform and packaging constraints. Execution continuing after the app quits
also requires a product decision if needed by the runtime design.

Validate Keychain access across the actual bundle's restart and replacement,
native process supervision and retirement, and a real local first response
and approval round trip. These are evidence obligations. The specific local
paths, command names, module boundaries, and fixture details are implementation
choices unless they alter an approved contract.

## D1. Local Service Composition

- Status: Accepted on 2026-12-07 KST by the requester.
- Authority: REQ-1, REQ-4, REQ-6 and computer-261102/ADR-D4.
- Question: Should the desktop host own the local product service in its own
  process, or launch and supervise a bundled service process?

### Current system and options

The [Tauri host](../../../rust/apps/desktop/src/main.rs) currently starts the
window. The [server runtime](../../../rust/apps/chapchoo/src/runtime.rs)
composes shared services and includes Linux-specific harness execution. Both
options require a macOS-capable composition. Codex remains a native child
process under either option.

- **In the Tauri host.** The Rust host composes the local product service and
  calls the shared handlers through [bounded in-memory gRPC](../../../rust/crates/rpc/src/memory.rs).
  The app owns service startup and shutdown without a network listener. A
  fatal service failure shares the native app's process boundary.
- **Bundled service process.** The Rust host supervises a separate local service
  executable using a private application-owned connection. The service has a
  separate failure boundary. The app owns its process startup, readiness,
  private endpoint and restart lifecycle. See the [Tauri sidecar guide](https://v2.tauri.app/develop/sidecar/).

### Decision

Compose the local service inside the Tauri Rust host. The desktop application
owns the service lifecycle, and its native backend uses the shared typed gRPC
service over bounded in-memory transport. Codex runs as a native child process.
The local product service exposes no network listener. The desktop host and its
local service share a process failure boundary.

This preserves the shared service contract while keeping product service
startup and shutdown under a single application lifecycle.

## D2. Local Ownership

- Status: Accepted on 2026-12-07 KST by the requester.
- Authority: REQ-1, REQ-2, REQ-3, REQ-6 and standalone-261207/ADR-D1.
- Question: How should the fixed local caller own Agents, the Computer and
  model connections in the shared domain?

### Current system and options

Earlier [Standalone context](../requirements/accounts-261029-server-team-onboarding.md#future-context-not-current-acceptance-obligations)
specifies a fixed trusted local user and personal space. The server's
[account store](../spec/domain/account-storage.md#keys-and-relationships) uses
User and personal Team IDs for ownership. The
[model connection catalogue](../spec/domain/backend-authentication.md#scope-authority-and-catalogue)
resolves personal scope from its admitted caller. The current server
[RPC boundary](../spec/domain/account-rpc.md#composition-and-authority)
derives that caller from a session credential. Database preparation establishes
schema and key binding without creating a caller or workspace.

Both options use a durable identity in a separate local installation. The
native host binds the caller on the private service boundary. A WebView
payload cannot choose the owner. Neither option grants installation Admin
authority or makes the local identity available on a remote session surface.

- **Reuse the shared personal ownership model.** Represent the local person as
  one internal User with one personal space, initialized once. Give that User
  an explicit local identity with no sign-in credentials. Adapt local admission
  and identity storage while retaining shared owner IDs and ownership checks
  for Agents, Computers, model connections and related receipts.
- **Add a distinct local owner to the shared domain.** Model the local
  installation as a separate owner kind, independent of User and personal Team
  records. The shared controllers can still serve both modes, while schemas,
  ownership queries, interface projections and acceptance checks must account
  for the new owner kind.

### Decision

Reuse the shared User and personal ownership model for Standalone. The local
installation establishes one durable internal User and its personal space
without sign-in credentials. The native host supplies that local identity on
the private boundary. Agents, Computers and model connections retain the
shared owner relationships and ownership checks.

The local caller and the remote account session have separate admission paths.
Standalone grants no installation Admin authority and its local identity is
unavailable through remote sign-in.

## D3. Installation Storage and Key

- Status: Accepted on 2026-12-07 KST by the requester.
- Authority: REQ-1, REQ-3, REQ-6, standalone-261207/ADR-D1 and
  standalone-261207/ADR-D2.
- Question: Should the local installation keep its credential encryption key
  in the macOS Keychain or in a private file owned by the macOS user?

### Current system and options

Use the shared SQLite store in the desktop app's per-user data directory.
The [storage contract](../spec/domain/account-storage.md#preparation-binding-and-readiness)
verifies the original key binding before migrations. The current server
receives its root key from the operator. The desktop host must establish and
retrieve its own installation key for [shared credential encryption](../spec/domain/credential-primitives.md#common-cryptographic-capability).

- **macOS Keychain.** Keep the installation key in a local, non-synced
  Keychain item outside the app data directory. Keychain access control adds
  an OS-managed boundary for the key. Verify access on fresh launch, relaunch,
  and replacement of a bundle under the existing ad hoc signing path.
  Signing identity, keychain access denial, and restoring a database without
  the original key are recovery considerations. See [Apple's Mac keychain note](https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains)
  and [access control documentation](https://developer.apple.com/documentation/security/access-control-lists).
- **Private key file.** Acquire the key from a file restricted to the macOS
  user in the app data directory. The file works independently of bundle
  signing and can be restored together with the database. The permissions
  define a per-user boundary. A process with that user's file access can read
  the key, and a backup that contains both files contains the means to decrypt
  the stored credentials.

Both options keep model credentials encrypted in the shared SQLite store and
load the original root key before preparing a bound database. A missing,
inaccessible or mismatched key for an existing installation preserves the
database and returns an initialization failure. A fresh installation may
generate a key; an interrupted initialization must be able to reuse it.

### Decision

Keep the SQLite database in per-user application data and its installation
key in a local, non-synced macOS Keychain item. The Tauri Rust host owns key
retrieval and first-install initialization. A fresh or interrupted setup
establishes or reuses one key before binding the database. If a bound database
cannot be opened with its original key, preserve it and report the failure.

Keychain access control protects the key separately from the SQLite file,
which can retain reusable model credentials. Verify first launch, relaunch,
and replacement with the [actual desktop bundle](../../development/desktop.md)
before final Design approval.

### Validation timing clarification

The approval-stage feasibility evidence uses signed probe bundles and a
disposable Keychain on macOS. It verifies that an authorized replacement can
read the original key and reopen the existing SQLite fixture. The exact
Chapchoo package and production signature are verified at release acceptance,
when a Standalone bundle exists. This updates the timing of the packaged
feature checks above. An ad hoc build with a changed code identity requires
separate Keychain authority. The package preserves a bound database whenever
the original key is unavailable.

## D4. Agent Creation and Workspace Lifecycle

- Status: Accepted on 2026-12-07 KST by the requester.
- Authority: REQ-2, REQ-3, REQ-6, computer-261102/ADR-D12,
  computer-261102/ADR-D20 and standalone-261207/ADR-D2.
- Question: Should the save operation finish local workspace preparation,
  or should a service-owned background worker own completion?

### Current system and options

The [Computer store](../spec/domain/computer-storage.md#identities-and-relationships)
already supports same-owner local Computer sharing. The current
[creation operation](../../../rust/crates/persistence/src/computers.rs) creates
cloud Agents and recovers their assigned IDs from owner-scoped creation
receipts. The [harness storage contract](../spec/domain/native-harness.md#storage-preparation-and-applied-supply)
admits an existing saved root and prepares its private workspace classes. A
new local path must prepare the Agent's root before it can run.

Both options record the local Agent association, model selection, creation
receipt and pending workspace intent before filesystem work. An exact retry
uses the same Agent ID and workspace. A success response and usable Agent
entry follow workspace readiness. An interruption before durable admission
leaves no Agent. After durable admission, relaunch can resume pending setup
as the same Agent. Existing workspaces and files are preserved. The local
product service owns this filesystem step independently of Codex execution
and of the Computer Connector's reconciliation responsibilities.

- **Complete during save, with relaunch recovery.** The save operation
  prepares the workspace and returns after recording readiness. Retrying the
  same save or reopening the app resumes unfinished work. Normal creation
  needs no continuously running workspace worker. A filesystem delay holds
  up completion of that save.
- **Let a background worker complete setup.** The save operation admits the
  durable intent. A service-owned worker prepares and completes it
  independently of the request. The view obtains the final result separately.
  Accepted setup can continue after the caller disconnects within the same
  app run. This adds worker ownership and completion observation.

### Decision

Prepare the workspace during the save operation and report success after the
workspace is ready. Retry of the same save and app startup can finish pending
preparation using the original durable Agent and workspace identities.

The local filesystem operation is independent of model availability. The
durable intent covers interruptions without making a background worker part
of normal creation.

## D5. Native Codex Supply

- Status: Accepted on 2026-12-07 KST by the requester.
- Authority: REQ-1, REQ-4, and
  [cutover-261121/ADR-D1](cutover-261121-codex-harness.md#cutover-261121adr-d1--use-direct-app-server-for-codex).

### Current system and original options

The [native harness](../spec/domain/native-harness.md#storage-preparation-and-applied-supply)
pins Codex 0.171.0 and uses the released App Server protocol over local stdio.
Its existing managed and explicit-binary paths both enter Linux-only platform
preparation. macOS needs its own supply adapter in either option. The current
[desktop release](../../development/desktop.md) builds, archives and checks
one Apple Silicon app bundle.

The [official 0.171.0 assets](https://github.com/openai/codex/releases/expanded_assets/rust-v0.171.0)
include an Apple Silicon primary package at 168 MB as a gzip archive, with a
SHA-256 digest. That number describes the upstream archive, not the size of a
Chapchoo bundle. The [upstream package builder](https://github.com/openai/codex/blob/rust-v0.171.0/.github/scripts/build-codex-package-archive.sh)
distinguishes the primary CLI package from a dedicated App Server package and
assembles companion resources. The selected layout must launch the existing
protocol path, including the companion files needed for the first milestone.

- **Bundle at build time.** The macOS artifact pipeline verifies and includes
  the pinned runtime. The app can start that runtime from a freshly extracted
  bundle without a second runtime download. It increases artifact size and
  makes nested executable signing, resource layout, and upstream attribution
  part of bundle verification. See the [Tauri external binaries guide](https://v2.tauri.app/develop/sidecar/)
  and [upstream license](https://github.com/openai/codex/blob/rust-v0.171.0/LICENSE).
- **Acquire on first local execution.** Keep the desktop artifact smaller.
  The app verifies and retains the selected runtime in per-user storage.
  First use depends on the release host in addition to the model service.
  Download interruption, cache integrity, and version replacement belong to
  the runtime acquisition workflow.

Both options use a version compatible with the shared App Server contract and
choose artifacts by platform and architecture. The installed Agent list remains
available independently of runtime preparation.

### Decision

Persist a Standalone runtime source setting. **Chapchoo-managed Codex** is the
default. The app acquires a pinned, verified native release on demand and
retains the complete compatible runtime in per-user storage. **Local Codex**
uses a compatible executable from the person's installation. A missing local
installation reports installation guidance. An incompatible local installation
reports update guidance and waits for correction or an explicit change to the
managed setting. The requester selected these explicit modes after considering
automatic preference for an installed executable.

Apply the setting when a new Codex process starts, using the established
[saved and applied supply distinction](../spec/domain/conversation-storage.md#private-admission-and-saved-supply).
Verify acquisition and reuse of the managed runtime, local discovery and the
App Server handshake, and guidance for an unsupported local executable. The
[current compatibility check](../../../rust/crates/harness/src/preparation.rs)
accepts Codex 0.171.0. Supported versions require evidence for the desktop path.

## D6. Mac Connector and Process Ownership

- Status: Accepted on 2026-12-07 KST by the requester.
- Authority: REQ-2, REQ-4, REQ-5, REQ-6, computer-261102/ADR-D18,
  computer-261102/ADR-D20, standalone-261207/ADR-D1 and standalone-261207/ADR-D5.
- Question: Should the Tauri Rust host supervise native execution through an
  in-process Connector, or should a separate app-owned worker supervise it?

### Current system and options

The [Connector](../spec/domain/connector-process.md#computer-connector-process)
retains its native owner across Control stream replacement. Each local Agent
has separate workspace and execution ownership under D8. The existing
[physical ownership contract](../spec/domain/native-harness.md#restricted-physical-ownership)
uses Linux namespace evidence and whole-scope retirement. macOS requires a
platform-specific process supervisor in either option.

- **In-host Connector.** The Tauri Rust host composes the Mac Connector and
  owns its process supervisor and shutdown. The embedded Control and
  Connector can use bounded in-memory gRPC. Codex runs as a native child.
  Normal shutdown has one lifecycle owner. A fatal host exit also ends its
  supervisor, so relaunch must recover from lost process ownership before
  recreating an uncertain run.
- **Dedicated native worker.** The Tauri Rust host starts a separate Connector
  worker over an app-owned private connection. That worker owns its Codex
  children. The worker can remain available to detect parent loss and clean
  up after a host crash. This adds worker startup, private connection
  admission, package and shutdown handling. A worker crash still requires a
  recovery path. See [Tauri's external binary support](https://v2.tauri.app/develop/sidecar/).

Both options retain the shared Connector and App Server contracts and the
harness's permission and approval authority. Verification must exercise
normal quit, lost host or worker, and relaunch with work in progress. Evidence
for a direct child exit covers that child. Descendant cleanup and recovery
from uncertainty need their own platform evidence before approving Design.

### Decision

Compose the Mac Connector and runtime supervisor inside the Tauri Rust host.
The embedded Control and Connector communicate over private in-memory gRPC.
The host owns native Codex child processes and their retirement. The Connector
boundary and per-Agent workspace ownership follow the shared domain.

This uses one desktop lifecycle without adding a worker executable. Verify
owned process cleanup and safe relaunch on macOS for this composition.

D8 specifies the number and ownership of local Connectors within this host.

### Credential handoff evidence

The [shared execution credential service](../spec/domain/backend-authentication.md#component-credential-delivery)
already binds the saved selection to the current native Setup and consumes the
existing Connector session and Control route. The
[Connector credential client](../../../rust/apps/chapchoo/src/connector/authentication.rs)
uses that contract over its client channel. The private in-memory connection
can carry that same interface. Local composition still needs to establish
the exact Mac Computer, Connector session, current execution and Setup
identities that the existing admission checks require. Verify this with both
record selection and execution use. Keychain supplies the installation cipher
key under D3, and the shared credential service owns model credential refresh.

## D7. Conversation and Approval Updates

- Status: Accepted on 2026-12-07 KST by the requester.
- Authority: REQ-4, REQ-5, standalone-261207/ADR-D1 and standalone-261207/ADR-D6.
- Question: Should the visible conversation read current state on a bounded
  cadence or use native change notifications to schedule those reads?

### Current system and options

The [web conversation](../spec/domain/conversation-web.md#initial-rendering-and-active-reads)
reads messages and live activity independently on a one-second cadence while
visible. The [shared conversation contract](../../../proto/chapchoo/conversations.proto)
exposes message reads, live requests, explicit input submission and explicit
approval response. A historical approval entry has no answer authority. An
answer must match the [current responder](../spec/domain/conversation-storage.md#live-requests-and-original-answers),
its offered decision and the current execution. Codex applies the decision.

- **Bounded reads while visible.** The desktop initially reads the current
  conversation and updates it through the same read contracts. Coalesce requests
  and refresh on activation. This uses the shared projections and current
  recovery pattern. A new response or approval may wait for the next read.
- **Native notification triggers a read.** The local Rust service sends a
  small, view-scoped notification to the WebView after current state changes.
  The desktop rereads through the same contracts. This can reduce update
  latency and idle reads. The subscription needs lifecycle, coalescing and
  missed-notification recovery. See [Tauri channels](https://v2.tauri.app/develop/calling-frontend/#channels).

Both options read from the same retained conversation and live request
authorities. Send and approval replies use explicit application calls. A
refresh or subscription recovery cannot submit another turn or approval.

### Decision

Use bounded reads of the shared conversation projections while the conversation
is visible, with an initial read and refresh on activation. Send and approval
replies remain explicit calls under the existing execution and responder
authority. Apply the read-only catch-up pattern after revisiting a conversation.

This follows the existing web conversation control and recovery model. Verify
message and live approval display and exact answer routing on the Mac.

## D8. Agent-Scoped Standalone Connectors

- Status: Accepted on 2026-12-08 KST by the requester.
- Authority: REQ-2, REQ-4, REQ-5, computer-261102/ADR-D14,
  computer-261102/ADR-D18 and standalone-261207/ADR-D6.
- Supersedes the local Connector and reconciliation cardinality in
  computer-261102/ADR-D20 for Standalone. Retains the shared Mac Computer
  association and dedicated Cloud relationship from that decision.

### Decision

Keep one durable Mac Computer. Each active Standalone Agent has its own
current execution, its own execution-bound Connector session and live route,
and its own native Codex owner in the Tauri Rust host. Control owns
reconciliation for each active route. The Agent execution identifies the
workspace and applies the Agent's saved model connection through the existing
execution-bound credential service. The conversation and exact native target
continue to qualify input and approval within that execution.

Apply restart, revocation, credential refresh, route replacement, and native
retirement to the exact Agent execution. Other Agents can continue using their
own routes, workspaces and credentials during those operations. A managed
runtime installation can be shared by the app. The Agent-specific native
processes retain their own runtime state.

### Consequences and verification

The [current Computer schema](../spec/domain/computer-storage.md#identities-and-relationships)
holds one current execution per Computer. Its
[route store](../../../rust/crates/persistence/src/connector_keys.rs) replaces
the current Connector row on a conflict by Computer ID. Standalone needs
current execution and route lookup by Agent on the shared Mac. Route admit,
delivery, renewal and retirement must use that Agent's exact execution and
Connector session. The [credential context check](../../../rust/crates/persistence/src/external_auth/applied.rs)
must resolve the Agent-scoped current execution as well. The existing
[one current applied credential per execution](../../../rust/crates/persistence/migrations/sqlite/00000000000014_authentication_refresh/up.sql)
is compatible with this relationship. Existing conversation and launch IDs
identify work inside an execution. The execution ID already identifies the
Agent's execution and Connector session.

Verify at least two concurrent Agents with distinct model connections. Run a
turn on each, answer an approval on one, replace or retire its Connector, and
observe that the other Agent still receives messages and can perform current
credential operations. Verify that late reports from the retired execution are
rejected by exact identity checks.
