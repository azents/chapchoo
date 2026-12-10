---
title: "Run a Server Agent on This Mac Design"
created: 2026-12-10
tags: [macos, desktop, agent, execution, architecture]
document_role: primary
document_type: design
snapshot_id: mac-261210
---

# Run a Server Agent on This Mac Design

- [Confirmed requirements](../requirements/mac-261210-agent-execution-host.md)
- [Decisions](../adr/mac-261210-agent-execution-host.md)

## Current behavior and integration gaps

Server Agent creation selects an eligible Provider and commits a dedicated Cloud
Computer. Standalone already has one shared Local Computer, pending workspace
intents and a current execution and Connector route per Agent. Its local
authority is a private SQLite installation capability. Use the shared
relationships and native supervisor for account-owned Mac Computers, with
remote admission based on the signed-in owner and the assigned Mac.
[Cloud creation](../../../rust/crates/persistence/src/computers.rs) ·
[Local bindings and connector routes](../spec/domain/computer-storage.md#identities-and-relationships) ·
[Standalone execution owner](../../../rust/apps/desktop/src/standalone/execution.rs)

## Design Authority

- Design revision: `1`

| ID | Material mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Desktop creation offers this Mac in the selected server account and atomically associates the Agent with that account's shared Local Computer on confirmation. | REQ-1, REQ-2, ADR-D2 | decided |
| M2 | Account-authenticated Mac admission establishes device continuity and authorizes short-lived, exact Agent execution sessions. Client and Control destinations are explicitly verified. | REQ-2, REQ-3, ADR-D1, ADR-D2, ADR-D3 | decided |
| M3 | Server owns creation intent and receipt. Assigned Mac prepares and recovers the original dedicated workspace within its native installation. | REQ-1, REQ-2, REQ-3, ADR-D2, ADR-D3, D4 | derived |
| M4 | Every hosted Agent has its own execution slot, Connector and native process owner. Close keeps work alive. Normal Quit withdraws admission and retires the app's Codex processes. | REQ-2, REQ-3, ADR-D3, D4 | derived |
| M5 | Server rejects unavailable Mac sends and fences accepted messages to their original execution. Proven non-delivery after retirement is explicitly retryable. Cloud wake and waiting keep their own admission. | REQ-3, REQ-4, ADR-D5 | decided |
| M6 | Existing server Chat serves retained records and private previews. Attachments use the hosted byte plane and the current Agent's Mac original evidence. | REQ-2, REQ-4, ADR-D3, ADR-D5, D6 | derived |

References in this table use the `mac-261210` Requirements and ADR identifiers.

## Ownership and interfaces

| Boundary | Contract |
| --- | --- |
| Desktop wizard → desktop Rust host → verified Client | Render the existing setup steps with a current-Mac option. On Create, submit one stable request ID with a typed existing-Mac target, current account, selected context, profile and eligible model connection. Cloud continues to select a Provider. |
| Desktop Rust host → Client | Prove continuity and reconcile only that authenticated account's Mac assignments. Resolve original creation receipts and report exact workspace readiness. Reserve or recover the Agent's exact Connector session using current account and Mac authority. |
| Agent Connector → verified Control | Reuse the execution-bound exchange, route admission, renew, report, close and independent capture, credential and file RPCs. The route resolves the exact Agent and current execution. |
| Web and connected Desktop → Client | Read Server Agent state and retained Chat through existing owner-scoped operations. Submit and retry work through the shared conversation input owner. |
| Native supervisor → workspace and Codex | The macOS host opens product-owned directories and validates original workspace evidence, launches and watches the exact Codex process, and reports qualified effects. |

A Computer can have several assigned Agents. Each Agent has one workspace
intent and one current execution slot. The same app can keep distinct server
accounts and their runtime owners independently of the selected UI view. The
private Standalone installation retains its own owner and storage.

## M1–M2. Creation targeting and Mac authority

The entered installation origin declares the Client and, when available for
Mac hosting, the Control destination. Follow the existing address and TLS
verification policy. The operator may publish the same gRPC origin for both
groups or configure distinct origins. Validate the actual component surface
before offering the feature and before sending scoped credentials. The
account session stays on its verified Client origin. The Connector opens
outbound streams to verified Control. Established transport ownership, exact
destination binding, and internal PeerRelay isolation apply.
[Client discovery decision](../adr/client-261209-desktop-server-connections.md#adr-d1-validated-destination) ·
[Control composition](../spec/domain/computer-control-rpc.md#component-and-peer-authority)

The native app retains nonsynchronizing, installation- and account-bound
continuity material in Keychain. The server associates its verifier with a
repository-issued, owner-bound Local Computer. Current account authentication
and the matching continuity proof are both required for a create, reattach,
or session issuance. The continuity proof never exchanges on its own. Treat
the current account session and successful server validation as prerequisites
for every account-authorized mutation. Display names, Team selection and
asserted Agent IDs carry no host authority. Reject missing, replaced or
mismatched continuity evidence for an existing binding. The app leaves saved
state available for recovery and does not silently adopt another Mac's Agent.

Selecting an option and cancelling persist no server assignment or workspace.
On first confirmed creation, bind the account's Mac record if it does not yet
exist. The creation transaction checks current account, context membership,
subject ownership, the exact Mac binding and eligible authentication. It
writes the Agent assignment, creation receipt, selected model connection and
pending workspace together. Serialize new binding and receipt admission under
the owning transaction. An exact retry resolves the same Agent or its
retained removal outcome. A changed target or payload conflicts. The Cloud
branch keeps its current Provider check and dedicated Computer allocation.

Connector credentials are limited to the assigned Agent's current execution and
the verified installation. Component actions recheck current binding,
credential, session, execution and connection under their existing boundaries.
Mac-hosted grants bind the issuing account session identity. Its current
authority bounds issuance, refresh and subsequent component admission.
Session token rotation preserves the binding while revocation or expiry
withdraws it. Account disconnect immediately stops local admission. Server
revocation and expiry fences apply independently of best-effort stream
closure. An obsolete account or app attempt cannot rotate
or reattach a successor's execution. No credential material, native path,
or process identity is exposed to the WebView as authorization.

## M3–M4. Workspace and execution lifecycle

| Event | Owner and effect |
| --- | --- |
| Create accepted | The native save uses the server-issued Agent identity and exact pending intent to prepare an app-owned workspace under the installation and account scope. |
| Workspace prepared | The Mac reports qualified readiness for that intent. The server publishes creation success and executable eligibility after accepting readiness. Failure retains the same intent for exact retry. |
| Restart during setup | A bounded account-scoped recovery scan or the same save completes the original pending intent. No duplicate Agent, workspace or creation receipt is allocated. |
| Reopen a ready Agent | The app verifies the assigned Mac, original Agent workspace and app ownership before reattaching its Connector. Unavailable workspace evidence blocks start and preserves existing files and server records. |
| Window close or view change | Existing Connector routes and processes retain their app ownership. |
| Normal Quit | Withdraw local admission, close new work on each route, retire exact app-owned Codex App Servers, and publish authoritative retirement and route withdrawal when reachable. Background commands follow Codex policy. |
| Relaunch after lost authority | Reacquire local installation ownership, revalidate the saved account and same Mac, and replace only stale Agent bindings with a new exact session. Missing server acknowledgement is not process-exit evidence. |
| Agent removal | Release the exact Agent and Connector authority under existing removal rules. The shared Computer and other Agents remain independently usable. This assignment path adds no remote workspace-file deletion. |

Prepare and open the workspace using the same descriptor-relative private
directory checks as Standalone. Keep remote workspace identity scoped by
installation, account and Agent; workspace paths derive from the native
admitted runtime. A prepared workspace retains its identity across temporary
unavailability and app restarts. The trusted app reports native facts, while
the server checks that the report can change only the exact pending assignment.
Filesystem operations and network calls occur outside database transactions.

Persist the current execution using the existing Local Agent slot model.
Generalize its remote admission from Standalone's local-only installation
authority to the verified Mac and account context, preserving the private
Standalone caller. One active Agent routes to one exact current Connector
session. Qualify a connection replacement and all release callbacks by
current identifiers. An idle connected Agent can accept its first input
without an already running Codex process. The native supervisor starts Codex
only under the existing exact setup and permission controls. A discontinued
or uncertain execution does not replay automatically on relaunch.
[Current route admission](../spec/domain/computer-directory.md#registration-and-current-ownership) ·
[Native ownership](../spec/domain/native-harness.md#storage-preparation-and-applied-supply)

## M5. Send and reconnect

In the acceptance transaction, check the owned active Agent, workspace
readiness, current execution and the DB-authorized Connector route. Use
the server-observed readiness of that exact route. Connectability, native
foreground activity and historical evidence remain separate. The app checks
its local draining gate again before admitting native work. Route loss can
race the server's database check. Use existing receipt lookup for repeated
exact requests before considering a new acceptance.

- **No eligible route.** Reject a new Mac send, including a send from a stale
  client. Keep its draft and selected files editable. Existing conversation
  reads and authorized previews remain available while the server is reachable.
- **Eligible route at admission.** Record the exact execution with the
  accepted message and use the existing scoped input dispatch. Do not create
  Cloud wake authority for the Mac.
- **Transient disconnect on the same execution.** Known-unsent work can
  continue only after fresh exact authority checks on that execution.
- **Execution retired or replaced.** Record failed delivery when the
  server can establish that it never reached Codex. Retain the exact receipt,
  body and attachment set under existing retention rules. An explicit Retry
  uses the current eligible execution. Possible prior effects keep their
  existing uncertain disposition and do not gain replay authority.

Use the same server availability decision in web and connected Desktop Chat
projections. Distinguish disconnected Mac, preparation and Codex progress.
A cached connected state cannot authorize Send. Leave the existing Cloud
startup queue and Standalone composer paths on their established owners.
[Current input and receipt ownership](../spec/domain/conversation-storage.md#conversation-identity-and-product-input)

## M6. Files

User-initiated uploads and saved previews use the existing server attachment
service and configured Hosted byte storage. The exact Agent Connector pulls
admitted staging under the input claim. The Connector captures shared-file
identity using the existing APFS descriptor evidence for its authorized
Agent workspace. Resolve hosted original access by exact owned message and
Agent Connector, including when multiple Agents share the Computer.
Stream the verified original on the existing bounded data path. An unavailable
route disables original access without classifying the original as missing.
Keep the desktop original-image modal and web download/open affordances on
their existing platform paths. Existing file-store and macOS filesystem
requirements apply.
[Hosted attachment Design](attachment-261203-chat-file-exchange.md#ownership-and-logical-interfaces) ·
[Mac original identity](../../../rust/apps/chapchoo/src/connector/mac_identity.rs)

## Migration, operations and recovery

Add owner-bound Mac assignment, workspace readiness and accepted-input binding
state through the normal SQLite and PostgreSQL preparation path. Preserve
existing Computer and Agent IDs, current routes, prior receipts and standalone
files. Update the shared typed contracts and their generated consumers in
lockstep. Verify populated forward migration on both engines. If a deployed
schema has Mac assignments, use the existing stopped service and matching
backup procedure for rollback rather than discarding their state.
[Schema preparation contract](../spec/domain/computer-storage.md#preparation-and-verification-boundary)

The operator controls publishing the verified component endpoint. A server
without usable Mac component publication does not offer this Mac and remains
available as an ordinary Client server. Bound reconnect and recovery work by
account and exact Agent, use the existing directory expiry policy, and ensure
account renewal cannot restart an explicitly removed connection. Report
structured outcomes for admission, workspace preparation, reconnect, Send
rejection, known non-delivery and attachment availability. Keep private
content, tokens and native paths out of diagnostics.

## Removal and Replacement

| Existing boundary | Removal authority and replacement | Verification |
| --- | --- | --- |
| Provider-only target in the shared creation input | M1 replaces it at the Client boundary with a single typed environment target that accepts either a Cloud Provider or the existing Mac Computer. | Verify both targets use the same explicit creation UI and their owning admissions. Regenerate Client bindings and check no alternate Mac-as-Provider path exists. |
| Hosted eligibility assumes Cloud Provider resource evidence | M5 and M6 extend the shared resolver with exact Mac Agent and Connector evidence. Preserve Cloud and private Standalone authorities. | Exercise both execution modes, unknown/file-missing distinctions, and rejection of old or foreign routes. |

## Feasibility and Test Strategy

| Scope | Evidence and verification |
| --- | --- |
| REQ-1 | Existing server receipt atomicity and native save orchestration provide the two effect boundaries. A desktop end-to-end test creates two Agents on the same Mac and verifies one Computer, different Agent workspace identities, exact save recovery and zero side effects on cancel. |
| REQ-2 | Local execution slots, shared Connector code and native file identity already exist. Verify two concurrent native runs against a local server, observed both from Desktop and Web. Check denied cross-account selection, stale-route reports, file access across the two Agents, and existing model and approval paths. |
| REQ-3 | Existing AppKit lifecycle and exact App Server supervision are reusable. A packaged macOS check closes and reopens the window during work, quits and reopens the app, checks preserved files and confirms no replay. Verify a surviving background process does not control App Server exit confirmation. |
| REQ-4 | Exact input receipt and route authority exist and need a Mac execution fence. Drive a controlled disconnect before acceptance, after acceptance before native forwarding, and after possible forward. Verify draft retention, one receipt, failed known non-delivery, explicit Retry and a stopped Cloud regression. |
| M6 data | Use the existing hosted S3 fixture and the native APFS helper. Test same-file edit, replacement, lost route, retained preview, and remote original bytes through both authorized clients. |

Use an isolated local server with real Client and Control services and disposable
accounts. Extend existing [desktop acceptance](../../development/desktop.md)
and [computer runtime fixtures](../../development/computer-runtime.md) to supply
a controlled model and private attachment storage. Use testenv for exact
network/receipt barriers and database fixtures, with no live credentials or
private server data in fixtures or reports. Use authoritative state, barriers
and fake time where applicable. Fixed delays and retries that turn a test
failure into a pass are not success criteria.

Run deterministic browser and backend coverage in PR CI and put native owned
execution coverage in the macOS check. Run installed-app Keychain and AppKit
acceptance on a supported signed macOS environment before release. Record
bundle revision, fixture mode, state transitions and exit observations.
Unavailable signing or live prerequisites leave that check unverified. Fail
required CI on product assertion failures. The Design is source-verified and
conditionally feasible pending native and distributed acceptance. Current
source alone does not establish the new account-to-Connector admission,
same-Mac recovery, file streaming or exact disconnection behavior.

## Design Approval

- Mode: Collaborative.
- Decision owner: requester.
- Approved on: 2026-12-10.
- Approved Design revision: `1`.
- Approved authority IDs: `M1`, `M2`, `M3`, `M4`, `M5`, `M6`.
- Approved scope: This Mac selection in server Agent creation, account-bound
  Local Computer admission, dedicated Agent workspaces and Connectors, normal
  app shutdown and reconnect, explicit retry of proven non-delivery, and the
  shared server Chat attachment path.
