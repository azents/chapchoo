---
title: "Standalone Mac Remote Access Decisions"
created: 2026-12-12
tags: [relay, standalone, macos, ios]
document_role: primary
document_type: adr
snapshot_id: relay-261212
---

# Standalone Mac Remote Access Decisions

- Decision owner: requester in Collaborative mode.
- Authority: [Standalone Mac Remote Access Requirements](../requirements/relay-261212-standalone-remote-access.md), confirmed on 2026-12-12 KST.

## Fixed boundaries

- The connection identifies a Standalone installation and its local account.
  A relay address can serve many installations. Neither that address, a
  display name nor an Agent can identify the account. The phone must scope
  selection, credentials and cached reads accordingly (`relay-261212/REQ-1`,
  `relay-261212/REQ-4`).
- The Mac authorizes each phone, retains the account and runs the work.
  The relay may admit transport connections but cannot grant local account
  access, read content or queue work. The Mac must be usable locally through
  a relay outage (`relay-261212/REQ-2`, `relay-261212/REQ-3`,
  `relay-261212/REQ-5`, `relay-261212/REQ-7`, `relay-261212/REQ-9`).
- An interrupted call can leave a committed effect behind. Recover the
  original outcome without implicit replay. Suspension preserves pairings.
  Removal cuts off that device at the Mac even when notification must wait.
  A connection failure alone cannot authorize a cache purge
  (`relay-261212/REQ-6`, `relay-261212/REQ-8`).

## Evidence and gaps

- [Standalone Chat](../spec/domain/conversation-web.md#standalone-chat),
  [local owner admission](../../../rust/crates/persistence/src/standalone.rs)
  and [desktop commands](../../../rust/apps/desktop/src/standalone/commands.rs)
  bind execution to the local installation. An identifier supplied by a
  phone cannot establish that authority. The [desktop runtime](../../../rust/apps/desktop/src/standalone/execution.rs)
  serves internal Connector work in process. Its incoming stream support is
  relevant, but those services are outside the phone's authority.
- [Control PeerRelay](../../../proto/chapchoo/control.proto) invokes Providers
  and Connectors on a trusted internal listener. It cannot serve as a public
  pairing service. The [deployment chart](../spec/domain/deployment.md)
  describes existing application routes. A standalone relay needs a distinct
  deployment and verification plan for both operators and official service.
- [iOS connections](../spec/domain/ios-delivery.md#connections) use a
  [URL-keyed registry](../../../swift/apps/chapchoo-ios/Sources/Features/Connections/ConnectionRegistry.swift)
  and [password and email checks](../../../swift/apps/chapchoo-ios/Sources/Features/Connections/VerifiedConnection.swift).
  These assumptions apply to ordinary servers. Paired Macs require a distinct
  authenticated identity without a fabricated URL or email. Existing server
  accounts, Keychain isolation and cache admission must survive that change.
- [Swift transport](../../../swift/apps/chapchoo-ios/Sources/Features/Connections/ClientTransport.swift)
  already owns an HTTP/2 channel for local HTTP. Its channel integration
  offers a starting point. The cleartext admission path cannot authenticate
  a relayed Mac. Verify an encrypted channel under large transfers, cancellation
  and connection replacement before relying on this integration.
- [iOS send eligibility](../../../swift/apps/chapchoo-ios/Sources/Features/Chat/ChatAPI.swift)
  depends on Connector readiness. Standalone prepares execution on demand.
  A reachable Mac after restart must allow explicit preparation without
  replaying retained inputs or starting work from a history read.
- [Conversation contracts](../../../proto/chapchoo/conversations.proto)
  include receipt pages and result lookups. [Foreground reads](../../../swift/apps/chapchoo-ios/Sources/Features/Chat/ChatModel.swift)
  poll messages and status separately. Verify coverage for interrupted
  creation, settings, uploads and live actions before extending result
  contracts. A page cursor alone cannot prove that an action succeeded.

## Initial material decision map

This is the opening checklist. Subsequent accepted entries record progress
in order. Candidate approaches below confer no implementation authority.

| Item | Initial state | Decision and consequence | Requirements |
| --- | --- | --- | --- |
| D1 | Current | Carry opaque encrypted traffic in binary WebSocket messages or bidirectional gRPC streams. This determines proxy support, framing and flow control. | `relay-261212/REQ-5`, `relay-261212/REQ-6`, `relay-261212/REQ-9` |
| D2 | Pending | Bind the QR and comparison to the actual endpoints. Choose device certificates or device key proofs on a Mac-authenticated channel, including renewal and repeat pairing. | `relay-261212/REQ-1` through `relay-261212/REQ-4` |
| D3 | Pending | Deliver authenticated removal evidence to disconnected devices through a restricted Mac response on reconnect or a retrievable Mac-signed removal notice. Define retention and replacement ordering. | `relay-261212/REQ-6` through `relay-261212/REQ-8` |
| D4 | Pending | Bind approved phones to local operations through shared Client contracts with local admission or a dedicated Standalone interface. Cover cold preparation, attachments and outcome queries. | `relay-261212/REQ-1`, `relay-261212/REQ-4` through `relay-261212/REQ-6` |
| D5 | Pending | Choose active reads or streamed change notifications with authoritative catch-up. Define recovery and the cost of an idle foreground chat. | `relay-261212/REQ-5` through `relay-261212/REQ-7` |
| D6 | Pending | Choose deterministic relay placement or coordinated live route ownership. Define stale connection fencing, failover and self-hosted operating requirements. | `relay-261212/REQ-6` through `relay-261212/REQ-9` |
| D7 | Pending | Decide between online entitlement checks and time-limited signed grants. Define enforcement during outages and expiry without changing Mac authority. | `relay-261212/REQ-7`, `relay-261212/REQ-9` |

## Verification and ownership

No unresolved product choice blocks the first decision. Pricing and commercial
terms remain outside the snapshot. Implementation owners handle file layout,
equivalent helper structures and fixtures. They must check generated protocol
consumers, storage upgrades, app lifecycle, operator configuration and affected
tests against the accepted decisions. Ordinary server login and internal
Control behavior remain in use.

Extend the [local store tests](../../../rust/crates/persistence/tests/standalone.rs),
[desktop runtime tests](../../../rust/apps/desktop/src/standalone/execution/tests.rs)
and [iOS connection tests](../../../swift/apps/chapchoo-ios/Tests/ClientConnectionTests.swift)
with cross-device evidence. Include two same-name Macs behind one relay, a
second phone, expiry during approval, a lost response after commit, an
offline revocation followed by re-pairing, and an interrupted original file
transfer. Existing unit tests alone cannot establish these outcomes.

## Transport references

- [RFC 6455, binary messages](https://www.rfc-editor.org/rfc/rfc6455.html#section-5.6)
- [gRPC bidirectional streaming](https://grpc.io/docs/what-is-grpc/core-concepts/#bidirectional-streaming-rpc)
  and [flow control](https://grpc.io/docs/guides/flow-control/)
- [TLS 1.3 channel properties](https://www.rfc-editor.org/rfc/rfc8446.html#section-1)

## relay-261212/ADR-D1. Use bidirectional gRPC streams for relay transport

- References: `relay-261212/REQ-5`, `relay-261212/REQ-6`, `relay-261212/REQ-9`.
- Accepted by the requester on 2026-12-12 KST.

The Mac and iPhone each initiate an outbound bidirectional gRPC stream to
the relay. The relay matches the two sides and forwards opaque, ordered
chunks of the end-to-end encrypted channel. Outer transport encryption
terminates at the relay. Account authorization and Client operations stay
inside the endpoint channel. This decision covers the carrier only. D2
defines endpoint authentication and D4 defines the local API boundary.

The [Rust workspace](../../../rust/Cargo.toml) and
[iOS app](../../../swift/apps/chapchoo-ios/project.yml) already use gRPC.
The [Control contracts](../../../proto/chapchoo/control.proto) illustrate
bidirectional streaming, and the existing ingress supports gRPC routing.
A binary WebSocket carrier would support proxies limited to HTTP/1.1
Upgrade, at the cost of a second transport stack. Use a single gRPC
carrier for official and self-hosted service.

Deployment must support long-lived bidirectional HTTP/2 calls through the
actual proxy chain. Verify concurrent reads and writes with bounded memory,
a slow peer during file transfer, cancellation, idle timeouts and network
changes. An outer stream ending invalidates its inner channel. Restoring
connectivity does not authorize replaying an interrupted user action.

Decision progress after D1: D1 accepted, D2 current, D3 through D7 pending.

## relay-261212/ADR-D2. Register phone public keys and verify a signature on each channel

- References: `relay-261212/REQ-1` through `relay-261212/REQ-4`, `relay-261212/REQ-8`.
- Accepted by the requester on 2026-12-12 KST.

The Mac installation generates its own identity key. The iPhone learns the
Mac public key fingerprint from the one-time QR and verifies the Mac against
that identity on the inner TLS channel. The phone generates its own key pair
and keeps the private key on the device. The relay cannot substitute a Mac
identity or approve a phone.

Bind the six-digit comparison and the Mac's approval to the same live pairing
attempt, endpoints and requested phone key. Register the key for the local
account only on explicit approval. A successful repeat pairing refreshes
the existing device registration and invalidates its previous authorization.
A failed or expired replacement attempt leaves the existing pairing intact.

On each new inner channel, the phone signs a fresh proof bound to that
channel and the intended registration. The Mac verifies possession and
checks the registration is still active before admitting account operations.
Removal invalidates the registration and terminates its active access
immediately. D3 covers how the phone learns of that removal.

Client certificates would move proof of possession into the TLS handshake
and introduce a certificate lifecycle for each phone. The selected approach
keeps device registration and revocation with the Mac. It requires an
explicit proof protocol. Verify [TLS exporter channel binding](https://www.rfc-editor.org/rfc/rfc9266.html#section-2)
on both inner TLS implementations, including rejection of a proof replayed
on a replacement channel. The outer gRPC connections terminate at the relay
and cannot supply the shared endpoint binding.

Decision progress after D2: D1 and D2 accepted, D3 current, D4 through D7 pending.

## relay-261212/ADR-D3. Confirm device removal directly with the Mac

- References: `relay-261212/REQ-6` through `relay-261212/REQ-8`.
- Accepted by the requester on 2026-12-12 KST.

The Mac immediately revokes the selected registration and ends its account
access. It sends an authenticated removal notice to an online phone during
session shutdown. Enforcement must never wait for delivery or acknowledgment.
Other devices and local work continue.

If the phone was offline or missed the notice, it learns of removal on its
next successful contact with the authenticated Mac. Allow a restricted
response for the old registration before admitting any account operations.
The Mac must retain enough evidence to distinguish removal from a temporary
failure. The phone verifies that the response covers its current installation,
account and registration before clearing the corresponding credentials and
cached content and offering fresh pairing. A delayed notice for a superseded
registration cannot clear a newer pairing.

An unreachable Mac, a paused connection, a relay error or an inconclusive
authentication failure does not establish removal. Cleanup on a disconnected
phone can therefore be delayed until the Mac is reachable again. A relay
holding Mac-signed notices could deliver them while the Mac was offline,
but would need durable notice storage, retention and retrieval rules.
The relay stores no removal notices under this decision.

Decision progress after D3: D1 through D3 accepted, D4 current, D5 through D7 pending.

## relay-261212/ADR-D4. Reuse Client gRPC contracts for Standalone accounts

- References: `relay-261212/REQ-1`, `relay-261212/REQ-4` through `relay-261212/REQ-6`.
- Accepted by the requester on 2026-12-12 KST.

Use the shared Client Protobuf contracts and generated Swift clients for
Agent operations, conversations, work, attachments and settings supported
by Standalone. The Mac implements those operations through a local adapter.
Ordinary server connections retain their existing sign-in and authorization.

On the Mac, bind the authenticated device registration to the installation's
local owner and personal workspace. The Mac derives that authority from its
own state. Request fields cannot select a different owner, a stored remote
account or a different installation. Keep Admin, Control, desktop management
commands and remote account credentials outside the paired Client surface.

Extend the shared Agent creation contract with an explicit local environment
for the paired installation. The Mac owns creation and preparation of each
Agent's workspace. Preserve the hosted Provider and hosted Mac Computer
semantics. Route explicit conversation preparation and execution through
the same local services used by the desktop, including after a cold start.
History reads stay free of execution effects. Share outcome lookups so
reconnecting clients can reconcile interrupted operations without replay.

A dedicated Standalone API could mirror desktop commands directly but
would require a second set of client calls and ongoing parity work.
Sharing contracts requires checking each applicable operation against
local ownership, capabilities and error semantics. Verify equivalent
client behavior for hosted and paired accounts, including isolation when
switching between them.

Decision progress after D4: D1 through D4 accepted, D5 current, D6 and D7 pending.

## relay-261212/ADR-D5. Migrate paired and ordinary Client connections to change notifications

- References: `relay-261212/REQ-1`, `relay-261212/REQ-4` through `relay-261212/REQ-7`, `relay-261212/REQ-10`.
- Accepted by the requester on 2026-12-12 KST, including ordinary server connections.

Provide a shared Client gRPC change stream per active server and account
within a client session. Screens share that subscription across Agents.
Use it through the encrypted paired channel and over the existing direct
Client path for ordinary installations. Ordinary connections do not depend
on the relay. General Web consumes the same Client stream through its
authenticated web backend, retaining browser session and cookie boundaries.

Deliver scoped change hints for authorized resources. Read actual data
through the existing Client operations. Refresh affected visible data,
coalesce repeated changes and invalidate retained views for later reads.
Updating one chat must not require fetching all Agents' message bodies.
Preserve immediate initial reads and web hydration. Cover the interval
between initial read and subscription, including changes during a read.
On foreground return, a gap or a replacement stream, reconcile against
current authoritative state and the last fully received message frontier.
Do not count a notification as a receipt or repeat a submitted operation.

Enforce current access when publishing changes and reading results. Stop
the previous subscription on account change or access loss. Discard late
notifications and read completions belonging to a retired session. Keep
access expiration independent of notification traffic.

### Migration and verification

- Replace the [iOS message and status loops](../../../swift/apps/chapchoo-ios/Sources/Features/Chat/ChatModel.swift)
  for direct servers and paired Macs, including updates to pending inputs
  and live questions.
- Replace the periodic [message](../../../typescript/packages/chat/src/containers/useMessageReader.ts)
  and [work](../../../typescript/packages/chat/src/containers/useConversationReader.ts)
  reads on connected Mac and General Web. Preserve the local desktop path
  that also uses these readers without a server connection.
- Migrate [connected Computer status](../../../typescript/apps/desktop/src/useRemoteComputer.ts),
  [web navigation](../../../typescript/apps/web/src/shared/navigation/useNavigation.ts),
  [Agent list and details](../../../typescript/apps/web/src/features/computers/containers/useAgentsContainer.ts)
  and related live Agent settings and status reads. Preserve explicit
  outcome reconciliation, authentication protocol deadlines, transport
  liveness and cache expiry. They have independent responsibilities.
- Steady polling would require fewer server changes but spends requests on
  unchanged views and delays updates. Remove superseded polling instead of
  retaining it as a parallel refresh path. Verify idle request counts,
  simultaneous viewers, changes during subscription setup, network loss,
  switch isolation and reconnect without duplicate content or side effects.

### Decision map extension for ordinary installations

The [deployment topology](../spec/domain/deployment.md#chart-and-controller-lifecycle)
allows separate Client and Control processes and multiple replicas. A change
can originate outside the process holding a subscription. Delivery between
ordinary server processes is independent of routing encrypted relay traffic.

| Item | State | Decision and consequence | Requirements |
| --- | --- | --- | --- |
| D6 | Current | Place relay sessions deterministically or coordinate their live route ownership. | `relay-261212/REQ-6` through `relay-261212/REQ-9` |
| D7 | Pending | Choose online entitlement checks or time-limited signed grants. | `relay-261212/REQ-7`, `relay-261212/REQ-9` |
| D8 | Pending | Distribute ordinary server changes across processes via transient notifications with gap recovery or a durable change log. Decide retention, recovery and failure behavior. | `relay-261212/REQ-10` |

Decision progress after D5: D1 through D5 accepted, D6 current, D7 and D8 pending.

## relay-261212/ADR-D6. Place both endpoints on the same relay instance

- References: `relay-261212/REQ-6` through `relay-261212/REQ-9`.
- Accepted by the requester on 2026-12-13 KST.

Use an opaque routing identifier to place the Mac and its connecting
iPhone on the same relay instance. Both outbound gRPC streams must reach
the designated instance even when the devices use different networks.
Placement operates on the installation and account connection independently
of the selected Agent. The relay keeps each phone's channel distinct.
Knowing the route grants no access to the account.

A single-instance installation always selects its sole relay. With multiple
instances, both endpoints must converge on the same assignment after a
failure or membership change. When the active relay is lost, both endpoints
resolve placement again and establish fresh streams. Retire obsolete bindings
so a late disconnect cannot remove the replacement or join an old channel
to a new one. Reauthenticate and catch up through D2 and D5 without
resubmitting user actions.

Forwarding traffic between relay instances would allow independent endpoint
placement but introduces another data hop and coordination of live forwarding
routes. Same-instance placement avoids that hop at the cost of reconnecting
both sides when the selected instance fails. Verify reassignment during an
active transfer, stale routing during a rollout and recovery with two phones
connected to one Mac.

Decision progress after D6: D1 through D6 accepted, D7 current, D8 pending.

## relay-261212/ADR-D7. Issue time-limited signed grants for the official relay

- References: `relay-261212/REQ-7`, `relay-261212/REQ-9`.
- Accepted by the requester on 2026-12-13 KST.

The official entitlement service issues a signed grant bound to a Mac
installation without requiring a separate user account. The Mac renews
the grant automatically before expiry. Each official relay instance
verifies the signature, installation binding and validity period locally,
including after reassignment. The grant permits use of relay capacity.
The Mac still authenticates and authorizes individual phones under D2.

If the issuer becomes unavailable, a valid grant continues to cover active
and replacement connections until expiry. A failed renewal cannot extend
the grant. Without a valid replacement at expiry, end active official
relay access and reject new connections. Preserve local work, account data
and paired devices. Show the recovery path in Mac Settings and reconnect
eligible devices after renewal while respecting pause and removal.

Online checks could enforce early withdrawal immediately but would put
issuer availability on the connection path. With local verification,
early withdrawal can take up to the remaining grant lifetime to take
effect. This delay never applies to device removal at the Mac. Self-hosted
relays operate independently of the official issuer and grant checks.

Decision progress after D7: D1 through D7 accepted, D8 current.

## relay-261212/ADR-D8. Share an in-memory or Redis Pub/Sub change notifier

- References: `relay-261212/REQ-6`, `relay-261212/REQ-10`, `relay-261212/ADR-D5`.
- Accepted by the requester on 2026-12-13 KST.

Use one change notification contract with two explicit implementations.
Standalone and ordinary servers with all producers and subscribers in one
process use in-memory fan-out. Ordinary installations spanning processes
use Redis Pub/Sub for that fan-out, including split Client and Control
deployments. The adapter choice follows the deployment topology. A Redis
failure must never switch a distributed process to isolated memory.

Publish changes to authorized resource scopes after the corresponding
state becomes visible. Hints carry no conversation content or credentials.
Application services own current state, authorization and action results.
Subscribers reconcile through D5 after any delivery gap, including Redis
restart with empty state. The transport cannot establish successful delivery
of a user action. Leave Computer coordination and relay placement unchanged.

This follows the [optional Redis convention](../../../.claude/conventions/global/redis-optional-no-ha.md).
PostgreSQL LISTEN/NOTIFY would introduce another database-specific delivery
path. A durable event log would require retention and replay semantics for
changes already recoverable from current reads. Neither is selected.

Decision progress after D8: D1 through D8 accepted by the requester.
