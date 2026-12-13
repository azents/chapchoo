---
title: "Standalone Mac Remote Access and Client Change Delivery Design"
created: 2026-12-13
tags: [relay, standalone, macos, ios, grpc, redis]
document_role: primary
document_type: design
snapshot_id: relay-261212
---

# Standalone Mac Remote Access and Client Change Delivery Design

- Snapshot: `relay-261212/DESIGN`, revision 1.
- Product authority: [relay-261212/REQ](../requirements/relay-261212-standalone-remote-access.md).
- Decision authority: [relay-261212/ADR-D1 through D8](../adr/relay-261212-standalone-remote-access.md).
- This is a proposed implementation. Current behavior remains in the [Spec Wiki](../spec/index.md).

## System boundaries

An iPhone opens the existing personal account on an awake Mac running
Standalone. One pairing covers its present and future Agents. Work runs on
the Mac. The same Client change subscription also replaces periodic reads
on direct installations, including connected desktop and General Web.

```mermaid
flowchart LR
  P[iPhone] -->|outbound gRPC| R[Selected relay]
  M[Mac Standalone] -->|outbound gRPC| R
  P -. authenticated inner Client channel .-> M
  M --> L[Local owner, SQLite and Agent workspaces]
  M --> I[In-memory change notifier]
  P -->|ordinary account| C[Hosted Client]
  D[Connected desktop] --> C
  B[Browser] --> W[General Web]
  W --> C
  C --> A[Hosted services and store]
  A --> N[In-memory or Redis Pub/Sub]
  N --> C
```

The dotted edge is the logical channel carried by both relay streams.
The relay observes connection metadata and opaque traffic. It never hosts
Client RPCs, authenticates a user, runs an Agent or buffers offline messages.
Direct installations require no relay, grant or phone pairing.

### Current implementation and gaps

| Area | Existing authority | Change |
| --- | --- | --- |
| iOS | [Registry](../../../swift/apps/chapchoo-ios/Sources/Features/Connections/ConnectionRegistry.swift) uses a URL and account. [Verification](../../../swift/apps/chapchoo-ios/Sources/Features/Connections/VerifiedConnection.swift) assumes password support and email. | Separate paired installation identity from the transport address. Extend selection and Keychain scope without inventing an email. |
| Mac | [Installation](../../../rust/apps/desktop/src/standalone/installation.rs) locks the local database. [LocalOwner](../../../rust/crates/persistence/src/standalone.rs) is admitted by that store. | Authenticate phones against that installation and reuse its live host. Opening a second database owner would violate the lock. |
| Execution | [Commands](../../../rust/apps/desktop/src/standalone/commands.rs) create local workspaces and prepare explicit input. [iOS send eligibility](../../../swift/apps/chapchoo-ios/Sources/Features/Chat/ChatAPI.swift) expects Connector readiness. | Support preparation on a newly restarted Mac before evaluating send eligibility. Keep retained-input recovery explicit. |
| Delivery | [Shared readers](../../../typescript/packages/chat/src/containers/useMessageReader.ts) and [iOS Chat](../../../swift/apps/chapchoo-ios/Sources/Features/Chat/ChatModel.swift) still poll. [Deployment](../spec/domain/deployment.md) can split Client and Control. | Add server-originated changes, cross-process fan-out and reconnect reconciliation. There is no existing Rust Redis adapter in the inspected snapshot. |
| Routing | [Peer delivery](../spec/domain/peer-delivery.md) carries trusted component commands. | Keep that listener private. Create a separate outward-facing relay protocol with no component authority. |

## Pairing and account lifecycle

### State ownership

| Owner | Durable state | Ephemeral state |
| --- | --- | --- |
| Standalone installation | Installation signing identity protected separately from the existing root key, local account, remote access preference, paired keys with current registration identifiers, removal evidence and official grant when applicable | Pending QR and approval, active channels, current placement and renewal attempts |
| Phone | Trusted Mac public key, installation and account selection, phone key in device-local Keychain, current registration and relay locator, eligible encrypted reads | Pairing proof, active session, drafts, outstanding reads and connection status |
| Relay | Operator trust configuration and placement configuration | Route bindings, grant expiry and bounded forwarding buffers |
| Hosted installation | Existing account, team, receipt, Agent and operation state | Authorized watchers, invalidations and subscription health |

Keep each installation's identity stable across restarts and relay address
changes. Use the authenticated installation and local account as the registry
key. Scope the phone key to that pairing. The display name, Agent, route
identifier and relay URL have no owner authority. A repeated pairing proves
continuity with the existing key before refreshing the registration. A name
match alone cannot replace a device. Keep the working registration until
approval succeeds. Invalidate superseded sessions and reject their delayed
results. Never silently replace a changed Mac identity.

### One-time approval

```mermaid
sequenceDiagram
  participant M as Mac
  participant R as Relay
  participant P as iPhone
  M->>R: Register opaque pairing route
  M-->>P: Scan one-use QR with Mac pin and invitation
  P->>R: Join route
  P->>M: Establish pinned inner TLS over matched streams
  P->>M: Present invitation, device name, key and proof
  M-->>P: Confirm same pending attempt
  Note over M,P: Compare six digits and approve full account on Mac
  M->>M: Commit current registration and enabled access
  M-->>P: Return authenticated account and registration
  P->>M: Subscribe and open Home
```

1. Mac Settings → Paired devices → Pair device creates a two-minute,
   single-use invitation. Its QR carries the relay locator, opaque rendezvous
   information, installation key fingerprint and one-time secret. Only the
   routing information needs to reach the relay. Keep the secret inside
   the scanned QR and the pinned channel. iPhone Add Server → Pair a Mac
   scans it. Offer Open Settings for denied camera access.
2. Before any account call, verify the inner Mac identity. Bind the invitation,
   fresh challenge, device key, presented names and current inner channel
   to the pending exchange. Both endpoints derive the six comparison digits
   from the same authenticated exchange. The digits alone cannot authorize.
   Show the phone on Mac, the target Mac on iPhone and the scope of sending,
   history, attachments and work decisions before Allow.
3. Serialize claim, replacement, denial, cancellation, expiry and approval
   at the Mac. One invitation admits at most one pending claimant. Recheck
   expiry and identity on Allow. Cancel closes the attempt and returns to
   the previous view. Denial and expiry offer fresh QR and rescan. Reject
   late approvals. None of these paths changes an existing registration.
4. Commit approval before publishing success. If the reply is lost, the
   phone can prove possession to check that same attempt's outcome before
   saving the connection. Never create a second approval as a retry. Clear
   abandoned provisional material. A successful first connection opens Home.

### Return, pause and removal

Use the existing [iOS navigation](../spec/domain/ios-delivery.md) across
compact and regular layouts. Show the Mac and Local account in the normal
switcher. Keep Add Server and omit Add Account on the single-account Mac.
Restore a previous chat only after fresh authorization. Cancel old tasks
and fence every completion against the selected account and registration.

| Event | Mac | Phone |
| --- | --- | --- |
| Reconnect | Verify a fresh phone signature bound to the inner channel, challenge and registration. Check current authorization before dispatch. | Check the pinned Mac. Resubscribe, check missed changes and resolve uncertain requests. |
| Window hidden or awake lock | Keep enabled transport and execution with the application host. | Continue with the same registration. |
| Sleep, Quit or outage | Retire affected channels. Preserve pairings and the existing Quit drain. Resume on wake or relaunch if enabled. | Preserve open content and draft within current access limits. Disable submission. On cold start show retry and switching without revealing unverified data. |
| Pause | Persist disabled access, reject new account traffic and close remote sessions. Keep local work and paired keys. | Wait for renewed availability. A transport error alone cannot establish a reason. |
| Remove one phone | Commit revocation, block new effects, stop active reads and streams, attempt removal notice. Keep other phones active. | On authenticated evidence matching the current registration, invalidate access, clear only its credentials and cache and offer fresh pairing. |

The returning revoked phone may establish a pinned channel for a restricted
proof and removal result. Match the old registration and key without
opening an account session. Preserve removal evidence across restart while
the old phone may still need it. A stale notice cannot erase a newer
registration. No relay tombstone or remote wipe guarantee is required.
A cold or disconnected phone learns of removal only on contact with the Mac.

## Transport and operation contracts

Define wire types in [the shared Protobuf tree](../../../proto/chapchoo).
Generate Rust, Swift and server-side Node bindings through the existing
build paths. Method names below describe proposed responsibilities.

| Boundary | Operations | Limits |
| --- | --- | --- |
| Outer relay | Bidirectional Open with host or join role, opaque route, current binding, admission and opaque ordered chunks | Only placement, service admission, stream health, flow control and closure. No Agent or account data in routing headers. |
| Inner pairing | Begin, observe decision, cancel, prove registration and receive scoped removal | Only invitation or registration checks before admission. Allow, pause and remove remain Mac-local controls. |
| Inner Client | Existing Agents, Conversations, settings and file operations plus local creation and explicit preparation | Resolve the local owner from the verified channel. Validate the Team, Agent and conversation on every operation. Exclude unrelated accounts, Admin, Control and raw Tauri commands. |
| Common Client | Watch changes for the authenticated account | One server-streaming subscription per active account session. Send readiness, scoped change hints and explicit resync or stream termination on a gap. |

### Carrier and official service

Both endpoints initiate TLS-protected gRPC connections to the same relay.
Use one consistent placement view for the opaque identifier across ingress
replicas. Route each Open independently of source IP or HTTP/2 connection
affinity. Scope channels to the current host binding and an individual phone
join. Reject stale placement, re-resolve and reconnect both sides after
loss. Compare binding identity on close so a retired stream cannot tear down
its successor. During relocation, drain the old binding and establish
fresh endpoint authentication. No inter-relay data forwarding is required.

Bound frame size, queued bytes per direction and pending joins. Read and
write concurrently with backpressure. Propagate cancellation and discard
obsolete buffered data on close. A stalled file transfer must not consume
another phone's capacity. Verify long-lived bidirectional gRPC, keepalive
and idle limits through the actual proxy path.

For official service, validate the issuer signature, installation proof,
intended service and expiry on host admission and replacement. Tie each
phone join to an active host grant. Renew before expiry, bound renewal
retries by validity and enforce the deadline on established streams.
A still-valid grant works during issuer outage. On expiry show recovery in
Mac Settings. Resume automatically after renewal only for enabled access.
Separate operator signing authority from device keys. Self-hosted operation
requires neither the official issuer nor its grant. Pricing and commercial
renewal terms remain outside this design.

### Local service adapter

Use the [existing host lifecycle](../../../rust/apps/desktop/src/standalone/mod.rs)
and [execution owner](../../../rust/apps/desktop/src/standalone/execution.rs).
Share local operations with desktop commands below their Tauri boundary.
Never accept an owner, filesystem path or hosted Computer proof as a
substitute for local authority.

- Extend the environment choice in [CreateAgentRequest](../../../proto/chapchoo/computers.proto)
  with a local installation option. Offer that sole environment on the paired
  account. Validate it at the Mac, use existing local model connections,
  reserve the local Agent once per creation request, prepare its dedicated
  workspace and finish the same reservation. Return the resulting Agent
  to both views. Ordinary hosted choices retain their current semantics.
- Use explicit open and preparation for an authorized Agent after restart.
  Preserve [Standalone Chat](../spec/domain/conversation-web.md#standalone-chat)
  behavior for retained inputs requiring Resume or explicit Send. A read or
  change hint cannot start work. Publish current capability and enforce
  eligibility again at submission. Preserve the hosted Cloud waiting rule.
- Reuse [conversation contracts](../../../proto/chapchoo/conversations.proto)
  for full message bodies, work history, questions, Stop and settings.
  Stage uploads under the current scope, validate ownership at acceptance
  and stream originals by authorized receipt. Retire partial transfers on
  scope loss. Never tunnel an arbitrary local file request.
- Associate an interrupted mutation with its original scope and request or
  work identity. Check existing result operations and authoritative records.
  Close any missing result coverage for creation, uploads and live controls
  before cutover. If no outcome can be proved, show uncertainty and require
  a deliberate new submission. Connection retry never invokes the mutation.

## Change propagation and migration

### One subscription per account

1. Authenticate the current account, register the receiver, confirm the
   notifier is active and signal readiness. Start initial reads immediately.
   If a read started before readiness, reconcile its scope after registration.
   Preserve the SSR transcript and already verified content while refreshing.
2. Publish only visible changes. Persistent changes follow commit. Live
   observations follow their owning service's transition. Route hints by
   affected account and resource, with only the identifiers needed for
   invalidation. Recheck membership, Agent access and current session on
   delivery and on each read. Access loss withdraws stale data even when
   there is no further message. Do not broadcast private identifiers to
   unauthorized subscribers.
3. Refresh visible affected resources and mark inactive views stale. Merge
   repeated hints per resource. If a hint arrives during a read, schedule
   one more pass after it settles. A change of conversation discards the old
   frontier. For unchanged conversations fetch full bodies after the last
   complete receipt up to a finite head, then cover newer arrivals. An
   unchanged head never suppresses work, input or approval updates.
4. On foreground return, reconnect, queue overflow or lost notifier
   continuity, invalidate the affected subscription and reconcile current
   scopes after new readiness. Drop completions from previous owners. Check
   unsettled outcomes separately. Reconnect while active with capped backoff
   and one attempt in flight. Preserve manual retry and clear connectivity
   status when the connection recovers.

| Trigger | Reads to refresh |
| --- | --- |
| Agent created, profile changed, eligibility or membership changed | Relevant Home, drawer, details and creation choices |
| New receipt or conversation replacement | Current transcript window and outstanding input acceptance |
| Work, approval, question or Computer change | Activity, current controls, pending inputs, open work and history views |
| Model, permission or supply changed | Open settings and affected Agent capabilities |

Direct iOS and connected desktop use the authenticated Client path. General
Web owns its upstream subscription in the Node backend. Forward the bounded
change hints through a same-origin authenticated streaming response and
cancel upstream on browser disconnect, logout or session loss. Keep cookie
handling and SSR under the [web session rules](../spec/domain/web-session.md).
No backend credentials enter browser JavaScript. Local desktop use of the
shared reader remains independent of a remote connection.

### Notification adapters and loss

| Runtime | Adapter | Required behavior |
| --- | --- | --- |
| Mac Standalone or combined single-process ordinary server | InMemory | Share one notifier across service producers and Client watchers in that process. Dispose on host replacement. |
| Split processes or replicas of an ordinary installation | Redis Pub/Sub | Explicit deployment selection with installation isolation and protected connection configuration. Subscribe before readiness. Every serving process must use the same deployment scope. |

Implement the same subscribe, publish, invalidate and close contract.
Reject a configured split deployment with isolated memory. Redis is optional
for the product and required for distributed live delivery in this mode.
Keep it separate from Computer ownership, authorization, receipt persistence
and D6 placement. Redis stores no application history. A newly empty Redis
must suffice for recovery.

[Redis Pub/Sub](https://redis.io/docs/latest/develop/pubsub/) offers at-most-once
delivery. A successful publish is not evidence of a consumer read. Fence
watchers on subscription loss or overflow. A publisher can also disappear
after commit but before publication while subscribers stay connected.
Include producer continuity in delivery health. Establish the producer's
live presence before reporting healthy delivery. Invalidate affected
watchers on a failed publish or lost producer and reconcile all active
scopes if the affected set is unknown. Exercise abrupt process loss with
no final publication. A healthy subscriber socket alone cannot prove
producer health. The E7 probe must include writer startup, replacement
and loss of the first change from a new writer. Verify detection within
a bounded health interval without requiring the crashed writer to send
a final callback. An uncertain notification never rolls back a committed
write or authorizes a retry.
An unproven continuity interval requires a resync, even with an open phone
stream. Do not solve this with periodic transcript reads, a durable event
log or a second notification backend. This is a distributed acceptance gate.

## Operations, rollout and rollback

- Configure relay origin, trust roots, placement and topology at deployment.
  Bind the paired connection to its approved installation. Keep official
  grant checks independent of ordinary servers. Expose only safe reason
  categories and aggregate counts for rejection, expiry, placement mismatch,
  disconnect, subscription loss, resync, queued bytes, latency and idle reads.
  Never log invitation material, comparison digits, signatures, keys, raw
  account identifiers, grants, message bodies or file names.
- Prepare additive local registration storage under the existing installation
  lock. Upgrade saved server selections to distinguish ordinary and paired
  identities while preserving ordinary credentials, account scopes and
  verified read policy. Interrupt and resume migration safely. Never infer
  authorization from an existing cached page or recreate revoked registration
  state from a backup of derived data.
- Ship notifier producers, Client service and regenerated bindings before
  cutting over consumers. Coordinate the participating versions. Unsupported
  service versions report incompatibility. Do not keep a legacy polling
  branch. Deploy the relay independently of ordinary Client ingress. Check
  both single-instance and multi-instance routes before enabling real grants.
- Roll back to a tested matching set of client and server artifacts. Drain
  streams first. Preserve additive data and revocations. A build unable to
  honor current registration state must leave remote admission closed.
  Local work and direct accounts stay independent of official service.
  Disabling the relay cannot undo an accepted action or roll back storage.

## Design Authority

- Design revision: `1`
- All REQ and ADR references in this table are scoped to `relay-261212`.

| ID | Material design mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Installation and local account selection, whole-account Agent scope, isolated saved state | relay-261212/REQ-1, REQ-4, ADR-D2, ADR-D4 | derived |
| M2 | Single-use invitation, comparison and explicit Mac approval | relay-261212/REQ-2, REQ-3, ADR-D2 | required |
| M3 | Outbound gRPC streams and encrypted endpoint channel | relay-261212/REQ-9, ADR-D1, ADR-D2 | decided |
| M4 | Registered device key and fresh channel-bound proof | relay-261212/REQ-1, REQ-3, ADR-D2 | decided |
| M5 | Immediate revocation, restricted removal confirmation and scoped cleanup | relay-261212/REQ-8, ADR-D2, ADR-D3 | decided |
| M6 | Shared Client contracts with Mac local service and preparation | relay-261212/REQ-5, ADR-D4 | decided |
| M7 | Pause, lifecycle, navigation and uncertain action reconciliation | relay-261212/REQ-4, REQ-5, REQ-6, REQ-7, REQ-8, ADR-D3, ADR-D4, [Chat](../spec/domain/conversation-web.md) | derived |
| M8 | Client account change stream and read reconciliation on paired and ordinary accounts | relay-261212/REQ-6, REQ-10, ADR-D5 | decided |
| M9 | Matched relay placement, replacement and recovery | relay-261212/REQ-6, REQ-7, ADR-D1, ADR-D6 | decided |
| M10 | Official signed installation grant and independent self-hosted operation | relay-261212/REQ-9, ADR-D7 | decided |
| M11 | InMemory and Redis Pub/Sub implementations with loss recovery | relay-261212/REQ-10, ADR-D5, ADR-D8 | decided |
| M12 | Authenticated browser delivery through General Web retaining SSR and session boundaries | relay-261212/REQ-10, ADR-D5, [Web runtime](../spec/domain/web-runtime.md), [RPC ownership](../../development/rpc.md) | derived |

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| iOS two-second message and status loops | D5, REQ-10 | M8 and explicit outcome reads | Both paired and direct Chat | Count idle RPCs and test pending actions across reconnect |
| Shared message and work refresh timers in connected views | D5, REQ-10 | M8 and M12, preserve local desktop readers and expiry | Connected Mac and General Web | Exercise both consumers and local desktop separately |
| Navigation, Agent list, details, Computer and settings live refetch timers | D5, REQ-10 | Scoped invalidations | Relevant active views, including provider choices | Inspect timer owners and assert no periodic unchanged reads |
| URL-only selection and universal email assumption | REQ-1, REQ-4, D2, D4 | M1 with existing direct login checks retained | iOS registry, restoration, caches and tests | Upgrade populated stores and switch between same-name installations |
| Hosted-only creation choice in paired views | REQ-5, D4 | M6 plus retained hosted choices | Canonical Protobuf, generated consumers and forms | Regenerate, check tree and exercise all valid target kinds |
| Poll-cadence fixtures, test expectations and living guidance | D5, D8 | Subscription barriers, idle request counts, recovery evidence | Update with each implementation slice | Audit affected tests and connected Spec pages against actual behavior |

Keep authentication challenges, read expiry, explicit receipt lookup, cloud
waiting and Computer coordination. No legacy relay service, Redis event
archive or PostgreSQL notification deployment exists to retire in this tree.

## Test Strategy

### E2E first

Run real release clients against isolated processes. Start with one full
journey from QR display to a matching original attachment and reply on
both devices. Demonstrate the ordinary server migration on the same
Client contract independently. The following are planned acceptance
checks, not claims of completed product tests.

| Scenario | Setup and action | Required evidence |
| --- | --- | --- |
| E1. Pairing and isolation | Two same-name installations, two phones, an existing direct account, concurrent scan, wrong key, denied camera, cancel, expiry and repeat pairing | Matching comparison, one successful claim, no cross-account read, stable drawer entries and one renewed registration |
| E2. Execution | Restart Mac, enter from iPhone, create an Agent, send a file, answer a question, stop work, close phone | Distinct workspaces, correct model and permissions, matching original digest and receipt, no execution from history reads |
| E3. Access | Hide window, lock awake Mac, sleep, wake, Quit, reopen, pause, remove one offline phone, re-pair, deliver old notice | Active phone isolation, prompt cutoff, correct cold-start screen, cache cleared only on confirmed removal, stale notice rejected |
| E4. Tunnel | Route via real HTTP/2 proxy, replace instance during large transfer, retire late stream, drop mutation response | Matched placement, bounded buffers, fresh proof, correct read frontier, exactly one accepted effect or visible uncertainty |
| E5. Grants | Exercise valid, expired, wrong-installation and renewed grants with issuer down, then independent self-hosted service | Enforced deadlines even on open streams, no lost pairing, local Agent continues, no official call from self-hosted path |
| E6. Ordinary clients | Use direct iOS, connected desktop and Playwright General Web on a single process and split deployment | Cross-client Agent, Computer, approval and message changes without idle data calls, unchanged SSR hydration and correct workspace isolation |
| E7. Delivery gaps | Force a change during subscription setup and during a read, overflow a slow consumer, kill producer after commit, restart empty Redis, reconnect | Fresh state without duplicate content, no in-memory failover, no replayed writes, no retained Redis data required |

Use [testenv](../../../testenv/chapchoo/README.md) only for prerequisites
and fault control. Extend its disposable installations, deterministic model
and attachment fixtures with two relay instances, a test grant signer,
disposable PostgreSQL and Redis, local SQLite, isolated key stores, distinct
teams and clock-controlled expiry. Use [iOS UI tests](../../../swift/apps/chapchoo-ios/UITests),
the packaged desktop app and [browser E2E](../../../typescript/apps/e2e/README.md).
Use generated test keys, camera fixtures and a normal client build. Never
use a development-only authentication shortcut. A fixture may present QR
input to the scanner boundary. Physical camera and awake-lock behavior still
require device evidence.

Synchronize faults with explicit subscription-ready, committed, forwarded,
revoked and stream-closed signals. Observe idle reads over simulated clock
advancement. Add contract tests for both adapters, response ordering, cursor
reset, cancellation, duplicate hint coalescing and stale callbacks. Preserve
the first failure. A pass on rerun alone fails acceptance.

### Evidence and CI

Record commit, platform, OS, client and service builds, toolchain versions,
topology, sanitized fixture IDs, prerequisite availability and credential
source classes. Never capture credential values or a live QR. Keep redacted
screens, XCTest results, Playwright traces, operation counts, file digests,
fault timeline and memory bounds with the run. Separate generated fixture
results from device, deployment and live-service evidence.

Require deterministic contract and E2E lanes in relevant CI. Missing
required prerequisites, timeouts or skipped core journeys fail the lane.
Use [RPC generation and checks](../../development/rpc.md), [iOS CI](../../development/ios.md),
[desktop builds](../../development/desktop.md), Rust checks, frontend
format, lint, typecheck, tests and builds, plus chart and packaging checks
for affected surfaces. Run optional live checks only with an explicit
isolated target and credentials. Record missing prerequisites as skipped.
Once selected, failures fail the run. Require device and real ingress
evidence before claiming production readiness.

## Feasibility and authority audit

Static review against `8a87b7ad` supports the design. Runtime status is
conditional on the following integration proofs. None of the eight decisions
is a claim that the corresponding feature is already deployed.

| Requirements | Mechanisms | Repository evidence and required proof |
| --- | --- | --- |
| REQ-1, REQ-4 | M1, M4, M7 | Existing saved selection, Keychain and drawer are reusable. Verify registry upgrade and authorization before restoration in E1 and E3. |
| REQ-2, REQ-3 | M2, M3, M4 | [Swift transport](../../../swift/apps/chapchoo-ios/Sources/Features/Connections/ClientTransport.swift) accepts a wrapped channel. Verify pinning, channel proof and camera flow before production pairing in E1 and E4. |
| REQ-5 | M6, M7 | Local reservation and execution paths exist. Verify local creation, full bodies, cold preparation and uncertain outcomes in E2 and E4. |
| REQ-6, REQ-7 | M3, M7, M8, M9 | Existing host lifecycle and receipt windows support recovery. Verify channel replacement and loss boundaries in E3, E4 and E7. |
| REQ-8 | M4, M5, M7 | New registration persistence must survive restart. E3 verifies denial before cleanup and delayed evidence. |
| REQ-9 | M3, M9, M10 | New relay and issuer integration are required. Verify proxy placement, expiration and self-hosted isolation in E4 and E5. |
| REQ-10 | M8, M11, M12 | Existing authenticated Node and native clients expose bounded reads. Add common notifications and verify split delivery, session loss and idle behavior in E6 and E7. |

**Transport proof.** The [Swift lockfile](../../../swift/apps/chapchoo-ios/Package.resolved)
pins grpc-swift-nio-transport 2.12.0 and swift-nio-ssl 2.38.1. The former
has a public wrapped-channel entry point. Inspection of the latter's
NIOSSL sources found no public exporter wrapper. The underlying C symbol
alone is insufficient. Rustls 0.23.46 offers an exporter. Verify that a
supported iOS TLS integration over the virtual byte stream can produce
the same [channel binding](https://www.rfc-editor.org/rfc/rfc9266.html#section-2)
as the Mac. Public [memory BIO](https://docs.openssl.org/3.5/man3/BIO_s_mem/)
and [key exporter](https://docs.openssl.org/3.5/man3/SSL_export_keying_material/)
interfaces illustrate a feasibility probe. No new TLS dependency is selected
here. Require device and simulator builds, matching endpoint output, rejection
of stale proofs and a real Client RPC over the bound channel. A public API
on an outer connection cannot meet D2. If the proof fails, return to the
decision owner before changing trust or transport boundaries.

**Other gates.** Validate continuous producer health across split processes
and E7 before retiring readers. Check grant issuance, ingress idle behavior,
placement convergence and simultaneous connection memory under E4 and E5.
Grant durations, queue sizes and retry budgets require measured operating
limits. Do not invent commercial terms or a second delivery authority.
The implementation owner chooses equivalent helper boundaries, file layout,
typed names and fixture organization. Material changes require renewed review.

## Implementation sequence

1. Establish E1, E4 and E7 failure fixtures and prove inner TLS, full-duplex
   gRPC and producer-loss detection before expanding dependent changes.
2. Implement D5 and D8 on ordinary installations, then migrate direct iOS,
   desktop and General Web together with removal of their timer-based reads.
3. Build the D1 and D6 relay and D7 admission lifecycle, including a
   single-instance self-hosted run and failover through real ingress.
4. Add D2 and D3 device management and D4 local service binding, with
   registration persistence, authorization and Mac lifecycle coverage.
5. Connect the iPhone scanner, switcher, Agent workflow and recovery views.
   Verify all journeys, release packaging and operational controls.

Update the connected [iOS](../spec/domain/ios-delivery.md),
[Chat](../spec/domain/conversation-web.md), [web session](../spec/domain/web-session.md)
and [deployment](../spec/domain/deployment.md) pages with verified behavior
as each change ships. Follow [Spec maintenance](../spec/AGENTS.md). Set
implementation dates only after the complete snapshot is verified.

## Design Approval

- Mode: Collaborative
- Decision owner: requester
- Approved on: 2026-12-13 KST
- Approved Design revision: 1
- Approved authority IDs: M1, M2, M3, M4, M5, M6, M7, M8, M9, M10, M11, M12
- Approved scope: paired Mac access, ordinary Client migration and both
  notifier implementations.
