---
title: "Chat Notifications and Unread Messages Design"
created: 2026-12-29
updated: 2026-12-29
document_role: primary
document_type: design
snapshot_id: push-261229
tags: [chat, notifications, ios, desktop, web]
---

# Chat Notifications and Unread Messages

[push-261229/REQ](../requirements/push-261229-chat-notifications.md) ·
[push-261229/ADR](../adr/push-261229-chat-notifications.md) ·
[Reviewed visual states](../../../typescript/packages/design-reference/snapshots/chat-notifications/README.md)

The conversation host records each incoming publication once. It can alert the
owner even if no Chat view is open. Each client can reconstruct the owner's
unread state from the host regardless of notification delivery.

## Design Authority

- Design revision: 1
- The requester settled D1–D5 during product design and selected D6 and D7
  during technical design. All seven decisions are accepted.

| ID | Material mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Host publication and first actionable permission as independent event sources | push-261229/REQ-1, push-261229/REQ-6, push-261229/ADR-D1 | decided |
| M2 | Shared monotonic read position, per-Agent mute and joined counts | push-261229/REQ-2, push-261229/REQ-3, push-261229/REQ-4, push-261229/ADR-D3 | decided |
| M3 | Five-second interaction window and immediate permission path | push-261229/REQ-2, push-261229/REQ-6, push-261229/ADR-D2 | decided |
| M4 | Short-lived durable pending deliveries scoped to recipient and original time | push-261229/REQ-1, push-261229/REQ-7, push-261229/ADR-D6 | decided |
| M5 | Direct, embedded and approved external delivery routes with device-specific encrypted previews | push-261229/REQ-7, push-261229/ADR-D5, push-261229/ADR-D7 | decided |
| M6 | Scope registration and invalidation to an authenticated session or pairing and original host | push-261229/REQ-4, push-261229/REQ-7, push-261229/ADR-D4, push-261229/ADR-D7, [private admission](../spec/domain/conversation-storage.md#private-admission-and-saved-supply), [paired Mac](../spec/domain/ios-delivery.md#paired-mac) | derived |
| M7 | Native permission, message presentation, authenticated reply and manual recovery | push-261229/REQ-4, push-261229/REQ-5, push-261229/ADR-D4, push-261229/ADR-D5 | decided |
| M8 | Retain in-app live responder and original permission deadline | push-261229/REQ-6, push-261229/ADR-D4, [live requests](../spec/domain/conversation-storage.md#live-requests-and-original-answers) | existing |
| M9 | Unread navigation, badges, visual alignment and cross-client updates | push-261229/REQ-2, push-261229/REQ-3, push-261229/REQ-4, push-261229/ADR-D3 | required |
| M10 | Upgrade with no historical alerts, isolate unsupported routes and reconcile on reconnect | push-261229/REQ-1, push-261229/REQ-3, push-261229/REQ-7, push-261229/ADR-D6, [receipt order](../spec/domain/conversation-storage.md#independent-chat-receipts) | derived |

## Current boundaries and data flow

[Store operations](../../../rust/crates/persistence/src/store.rs) publish scoped change
hints after commit. [Client changes](../spec/domain/deployment.md#client-change-delivery)
can be coalesced or lost. The stream contains neither a recipient log nor proof
of reading. Retain it for refresh. Store delivery references beside the original
transaction and use the database for recovery, including on a single-process
installation with no Redis.

```mermaid
flowchart LR
  P[Agent message or live permission] --> H[Hosted Control or Standalone Mac]
  H --> DB[(Original records and pending references)]
  C[Web, Mac, iOS] -->|Read position and mute| H
  DB --> W[Host delivery worker]
  W -->|Recheck current eligibility| DB
  W -->|Local presentation| M[Running Mac]
  W -->|Direct provider authority| A[APNs]
  W -->|Sealed preview| F[Approved push service]
  F --> A
  A --> I[iPhone]
  I -->|Open, reply or review| H
  M -->|Open, reply or review| H
```

Hosted workers run under the Control lifecycle in
[runtime.rs](../../../rust/apps/chapchoo/src/runtime.rs). The Standalone host
uses the same domain operations under its
[execution lifecycle](../../../rust/apps/desktop/src/standalone/execution.rs).
Use the existing cancellation and admission boundaries. Keep notification I/O
off the task clock, Connector paths and publication transaction. The pairing
relay continues to carry encrypted sessions. Neither the relay nor an open
Chat tab decides that a message was published.

### M1 · Event identity

| Trigger | Stable source | Admission rule |
| --- | --- | --- |
| Agent Chat message | Host, conversation, immutable message ID | At the common [append operation](../../../rust/crates/persistence/src/conversations/messages.rs), take only the Agent role. Use the same rule for progress, attachments, reminders and task reports. |
| Action permission | Host, conversation, exact live request occurrence and source | At the [first request insert](../../../rust/crates/persistence/src/conversations/answers.rs), require an open Permission with its original deadline. Repeated reports do not enqueue. |

Use the publication identity even if two messages contain identical text.
The [speech store](../../../rust/crates/persistence/src/conversations/voice_calls.rs)
shares the order sequence but records mutable call captions separately. Caption
segments, corrections, tools, plan changes, user sends and partial stream frames
are outside message publication. A question published in Chat qualifies through
its receipt. A live form alone creates no additional message. Never derive
deliveries from loading history or from an Agent becoming idle.

### M2–M3 · Reading and attention

Persist these records in the host's SQLite and PostgreSQL schemas under
existing private owner admission. All identifiers below are scoped to the
installation. Keep int64 values lossless across the web boundary.

| State | Key and invariant | Lifetime |
| --- | --- | --- |
| Read position | Owner and product conversation, greatest accepted receipt order | Survives a native session change. A different product conversation has its own position. |
| Mute | Owner and Agent, explicit Boolean with default off | Independent of permission on a particular device. Removed with the Agent or owner. |
| Registration | Owner, authorized connection, app installation and route generation | Revoked on loss of access. Replacing an endpoint invalidates the old generation. |
| Pending delivery | One source occurrence and registration generation, unique while pending | Contains source references, due time, expiry and bounded claim metadata. No copy of message text, prompt, action details or device token. |

Compute the count and earliest unread receipt from the same authorized database
snapshot using Agent rows in `conversation_messages` above the read position.
Use an indexed conversation, role and receipt-order lookup. Subtracting two
order values overcounts user messages and speech. Return zero for an empty
eligible conversation. Read advancement validates the matching receipt ID and
order in that conversation, then takes the maximum atomically. Reject future
orders, scope mismatches and invalid targets. Ignore stale advances. Mute
changes set an explicit desired value so a repeated save cannot invert it.

An explicit visit, tap, user scroll or keyboard interaction in the foreground
conversation can acknowledge visible content. Require the actual readable
viewport after header, keyboard and composer occlusion. Only advance through
content the user has reached. An explicit jump to latest counts through the
rendered destination once it is visible. A deep link to an isolated later
message must not silently clear an unseen gap. Loading, programmatic movement,
window focus alone, notification dismissal and auto-follow provide no input
evidence. A new message arriving after a gesture needs fresh evidence.

For each ordinary publication, set the earliest dispatch to the host receipt
time plus five seconds. A qualifying interaction reports the visible receipt
range in the same owner call as read advancement. Cancel covered pending alerts
within that window. Use host time and serialize cancellation with delivery
admission. Do not trust a client timestamp. At the boundary a claim that has
already left the host may still deliver. Locally suppress redundant presentation
when the user is actively viewing that message. Remove matching delivered
notifications upon read reconciliation where supported. Never reset the
five-second timer when a second message arrives. Requests bypass this wait.

### M4 · Short restart recovery

Enroll only current eligible registration generations in the original Store
transaction. Filter muted Agents before enqueue and again before dispatch.
Use a set-based insert with source foreign keys and a unique key per source and
recipient. Keep separate source references for messages and requests with an
exactly-one constraint. Use a separate unique index for each non-null source
and generation so SQL null handling cannot admit duplicates. Index due work
and expiry. Publish the wake-up hint
after commit. A rollback leaves no notification. No provider, forwarder,
registration network lookup or OS call participates in commit.

Use a short fixed recovery horizon for ordinary messages. Revision 1 proposes
**60 seconds from original publication** as the implementation budget, including
the initial five seconds. It is independent for every message. For permissions
use the existing absolute approval deadline and stop earlier on resolution.
These are dispatch cutoffs. They do not limit reading the conversation.

1. A bounded due scan runs at startup and while the host accepts work. A wake-up
   can expedite a scan, especially for permissions. Claim eligible rows with an
   atomic conditional update, short lease capped at expiry and unique claim ID.
   Database time governs competing workers. Do not hold locks across I/O.
2. Before handing off, recheck owner, membership, source, mute, registration
   generation, route authorization and remaining time. Check read coverage
   only for messages and responder liveness only for permissions. Discard
   ineligible work. Do not redirect a stale job to a new device. Conditionally
   mark the current claim as handing off before calling the provider. An
   abandoned handoff is ambiguous and cannot be reclaimed as a waiting job.
3. Release a known transient rejection with bounded backoff within the original
   deadline. Respect a longer provider retry delay by expiring the job. Retire
   success, terminal failure and known ambiguous handoff without blind replay.
   An expired pre-handoff claim can be reclaimed. A crash after handoff can
   still cause loss or duplication. Use stable per-event notification identities
   for best-effort deduplication. Never collapse distinct events together.
4. Fence completion by claim ID and registration generation. Delete terminal
   and expired rows in bounded batches, including orphaned leases. Remove
   dependent work on revocation and source deletion. A late invalid-token
   response may disable only the exact version that was sent.

The five-second interval does not restart on recovery. If the host returns
at second four, wait one more second. At second eight recheck and send once
if still eligible. At second sixty discard. A device reconnect creates no
jobs. A provider outage can consume this budget but cannot hold the Chat
queue, approval response or Agent execution open.

## Interfaces and trust boundaries

### M5–M6 · Selection, registration and delivery

Use additive typed owner operations in
[conversations.proto](../../../proto/chapchoo/conversations.proto) and share
their Store admission across Hosted Client RPC, the authenticated
[Mac client routes](../../../rust/apps/desktop/src/standalone/remote/client.rs)
and local desktop commands. The names here describe contracts. Generate Rust,
Swift and Node bindings using the existing protocol build, Swift generation
and [RPC client scripts](../../../typescript/packages/rpc-client/package.json).
Keep operator policy, provider credentials and forwarding ingress outside
owner RPC. Web uses its authenticated application boundary for the first
three operations only.

| Operation | Input | Result and checks |
| --- | --- | --- |
| Read notification state | Authorized workspace or Agent scope, bounded page | Agent, conversation, read position, first unread ID and order, unread count and mute. Return scoped totals independently of the loaded page. |
| Advance read position | Exact conversation, receipt ID and order, visible range for the interaction | Current monotonic position and counts. Replay is safe. Refresh affected readers after commit. |
| Set Agent mute | Agent and desired Boolean | Current value. Muting retires outstanding deliveries for both kinds. Unmuting creates none for old events. |
| List delivery choices | Current native connection, app identity and supported routes | Compatible authorized IDs, availability, display names and verified public enrollment origins for eligible services. Exclude credentials and private infrastructure details. |
| Bind or replace destination | Chosen ID, app installation public material, current generation and provider registration proof | Host-issued registration and generation, bound to the authenticated connection. Conditional replacement prevents late writes from reviving removed destinations. |
| Remove destination | Scoped registration and generation | Idempotent retirement of that binding and pending work. Other connections remain valid. |
| Wait for local presentation | Active Mac session, current local registration generation | Bounded wait for a due item. Complete only against the original claim. No remote sender consumes the same row. |
| Resolve alert | Bound connection, authenticated event reference | Original scoped message anchor or current permission status. No authority follows from possession of a notification. |

**Destination policy.** Operators register approved origins once. Hosted
deployment owns trust roots, service identity and exact authorized HTTPS
origins. Apply ordinary enablement through the existing Admin settings
lifecycle with field-level override precedence and read-only effective source.
The personal Mac owner authorizes origins locally. A paired phone can choose
an approved service but cannot grant trust. Follow the repository's
[settings ownership](../../../.claude/conventions/global/installation-settings-ownership.md)
and [override rules](../../../.claude/conventions/global/settings-environment-overrides.md).

Resolve an opaque choice to a canonical approved origin and fixed service path.
Require authenticated TLS, exact host and port and the configured service identity.
Reject user info, fragments, query-based routing and redirects. Enforce the
deployment's egress and DNS policy at connection time. Recheck at dispatch and
on configuration replacement. Bind each generation to the specific effective
destination. Removing approval stops dispatch. A replacement requires fresh
authorization and binding. Never forward account credentials or trust a callback
URL supplied by a notification, phone or Agent.

**Delivery choices.** The native connection settings use the host's advertised
choices. Prefer direct delivery where the host has compatible credentials.
A selected external service must be eligible for that build. Keep the official
default reserved and unavailable until configured. No hardcoded public endpoint,
silent third-party fallback or public service launch. A missing route leaves
the conversation, badges on reconciliation and local Mac path usable.

| Recipient | Delivery path |
| --- | --- |
| Running Mac | Native local notification on the authorized Mac. Use the host's due work for the current connection. The Standalone process can consume directly. A connected Mac claims only its own live local presentation through authenticated Client RPC. |
| iPhone with compatible host | The host sends through its configured Apple provider adapter. |
| iPhone using a separate approved service | The host sends the device-sealed envelope to that service. Only the service holding applicable provider authority submits it to Apple. |
| Web | Read state, counts and mute only. No browser push registration. |

For a connected Mac, open a bounded authenticated wait for its next eligible
local presentation while the app runs. Reuse the claim and expiry checks.
End the wait on connection retirement and cancel remaining local presentation
work for the retired session. Start from new publications on a fresh connection.
An inactive Mac does not suppress an independent phone alert. A single
destination generation has exactly one transport. A Mac running the Connector
for Hosted work never originates a second copy. No closed-Mac delivery guarantee.

**Enrollment.** Ask the OS for a fresh device token through its normal
registration lifecycle. A host with direct provider authority can bind it
locally. With a separate push service, register the token directly with that
service and give the conversation host only the opaque destination grant.
Bind the grant to the recipient installation, the verified host sender,
the selected service, the app topic and provider environment. Authorize
registration over the existing authenticated host connection. Require proof
of sender possession on delivery through the service's authenticated interface.
Validate app compatibility against operator-configured publisher authority.
An arbitrary self-hosted sender cannot send to a publisher's build by knowing
its bundle ID.

On Hosted, derive the owner and stable login session from server admission.
[Session rotation](../../../rust/crates/persistence/src/sessions.rs) updates
the same row. Never store the bearer as a registration key. On a paired Mac
derive the exact registration from the [authenticated pairing endpoint](../../../rust/crates/relay/src/pairing.rs).
Thread that identity into the registration handler. The shared local account
alone cannot distinguish two paired phones. Recheck the live registry before
dispatch, even if the phone has no open stream. A temporary network loss
preserves the pairing. Logout, revocation, session expiry, confirmed unpairing,
workspace access loss and Agent deletion suppress affected work. Remove local
keys and stored content for retired scopes. Enforce expiry or revocation at
the host even if remote cleanup is delayed. No reliance on successful delivery
of a final unbind request.

**Forwarder contract.** Use one implementation for the optional embedded
service and a compatible approved endpoint. Keep its API to registration,
revocation and authenticated delivery of a bounded envelope. Use established
provider and security libraries. The forwarding service matches the grant,
sender, destination generation, topic, environment and expiry, enforces
per-sender and destination limits and returns accepted, rejected, invalid
destination or retryable failure. It has no access to Chat reads, approval
responses or arbitrary outgoing URLs. It needs no second persistent delivery
queue. An embedded service remains disabled without valid configuration.

Use an established authenticated encryption implementation for each recipient.
Bind the device's public key and host sender identity over the authorized
connection. Seal each event independently so lost or reordered pushes do not
invalidate later ones. Include the event reference, connection binding,
generation, expiry and permitted preview inside authenticated content. Use
opaque routing and grouping IDs outside it. The service can observe timing,
size and routing metadata. No plaintext personal names, message text, command,
attachment, responder token or repository details in forwarding metadata.
A random registration handle locates the correct key locally. The encrypted
reference carries a stable receipt ID or source-qualified permission occurrence,
never a live responder credential. Opening a delivered alert therefore still
works after the short-lived delivery row is deleted. The notification extension
needs only scoped decryption material. Keep
private keys in native protected storage and provider secrets in operator
secret storage. Rotate by replacing the matching registration. Prove
interoperability with independent Rust and Apple fixtures before enabling
previews. [CryptoKit authenticated recipient](https://developer.apple.com/documentation/cryptokit/hpke/recipient)
provides a candidate standard interface.

### M7–M8 · Native delivery, opening and actions

Request system permission after the first successful connection or pairing
on each installation. Check the current OS authorization state first. A denial
leaves Chat active. Only an explicit enable attempt after denial offers the
system settings link. Refresh authorization and token state on return to the
foreground. Do not prompt once per Agent or account.

For iOS, extend the [XcodeGen project](../../../swift/apps/chapchoo-ios/project.yml)
with the push entitlement for the actual app target, an independently signed
notification service extension and the minimal shared key access. Keep
development, Beta and release registrations separate. Reassess the existing
encryption declaration before distribution. Use a supported APNs library
through its public interface, for example the
[a2 notification options](https://docs.rs/a2/latest/a2/request/notification/struct.NotificationOptions.html).
Verify token authentication, cancellation, expiry, payload and error handling
before adopting a version.

Send an alert with a safe localized fallback, opaque thread identifier,
original expiry and `mutable-content` where needed. Bound the entire serialized
[APNs request payload](https://developer.apple.com/documentation/usernotifications/sending-notification-requests-to-apns)
to 4096 bytes. Shorten the preview on a valid text boundary before sealing
and use the generic alert if it still cannot fit. Group by conversation,
preserving distinct event identities. Do not set an app-wide badge from one
server's partial total. The [service extension](https://developer.apple.com/documentation/usernotifications/modifying-content-in-newly-delivered-notifications)
verifies and opens the envelope locally. Respect system preview policy. If a
key is unavailable, verification fails or the time budget runs out, finish
with generic content and no privileged action. Retain the sealed routing
reference so the app can retry verification after unlock. The app revalidates the target
on open. A stale or unverifiable hint cannot switch accounts or submit text.

Install native [notification delegates](https://developer.apple.com/documentation/usernotifications/handling-notifications-and-notification-related-actions)
early, including during cold launch. Use the same action identifiers in the
Mac native bridge and Swift app. Preserve the prior draft and scroll anchor.
Resolve the saved installation, account, workspace, Agent and conversation
before navigating. Reauthenticate or reconnect within that exact scope.
Load the message through an authorized bounded page around its order and
verify its ID. A lost binding or deleted object stops the action. Never use
the currently selected chat as a substitute.

- **Reply.** Register an [authenticated text action](https://developer.apple.com/documentation/usernotifications/unnotificationactionoptions/authenticationrequired)
  only for message alerts. Handle the text without requiring a foreground
  editor. Before attempting submission, retain the prepared text and request
  identity in protected local storage under the original scope. Keep it apart
  from a partially composed draft. Reuse the authenticated input target and
  ordinary text submission. End the OS callback once within its budget.
- **Recovery.** Reconcile via `InputResult`, retained inputs and receipt
  provenance. Recover a terminated callback on the next launch by querying
  only. A successful receipt replaces the outgoing bubble. If delivery failed
  before acceptance, retain a recoverable local item. On ambiguous failure,
  show the duplicate warning and recheck before an explicit resend. Use the
  existing atomic retry/delete for a server-retained failed input. For a
  local-only failure, resend with a fresh request ID only on owner action.
  Deleting a local recovery item cannot retract a published message. Clear
  protected copies after resolution, deletion or access loss. Never promote
  a read-cache entry into a background send queue.
- **Permission.** Use a generic alert with no native approval or reply action.
  Fetch `LiveRequests` and the current authorized occurrence on open. Match
  the original source, request and deadline. Use the existing in-app review
  and answer path. Report an ended request as resolved or expired using
  current evidence. Never enable an action based on a historical record.
  Opening, dismissal and retry leave the original deadline intact.

### M9 · Client presentation and synchronization

- **Open.** On normal entry, get the first unread anchor from the host.
  For an anchor outside the cached page use the existing `after` window at
  order minus one, limit 25, then continue to its finite head. Verify the
  anchor identity. Keep prior context available via `before`. Pin the divider
  to the entry anchor for that visit. A notification target takes precedence
  over normal resume. Returning to an already open view preserves its draft
  and reading anchor.
- **Read.** While viewing older content, use the existing return control
  with a localized incoming count. Retain its normal return function when
  there is no count and retain live-question affordances. At the bottom or
  during bottom overscroll hide the control. Distinguish a deliberate jump
  from automatic follow. A newer shared read position updates counts without
  scrolling a different device or moving the divider. Reopening after catch-up
  has no divider.
- **Refresh.** Scope every response to its active connection and conversation.
  Coalesce overlapping state reads with one trailing refresh. On readiness,
  connection replacement or lost hints, reconcile from an authorized snapshot.
  Handle read and mute changes through the existing scoped invalidation path.
  [Web refresh](../../../typescript/apps/web/src/shared/rpc/ClientChanges.tsx)
  and [iOS navigation](../../../swift/apps/chapchoo-ios/Sources/Features/Connections/AccountChanges.swift)
  currently skip Chat changes for broad navigation. Subscribe the summary
  separately. Preserve the narrower inventory subscriptions. Connected Mac
  and Standalone use their corresponding client watch and local event paths.
- **Counts.** Count each authorized owner scope once across workspaces.
  Sum the latest verified totals per distinct installation and account. A
  device with stale or suspended connections can lag until it reconciles.
  Remove revoked scopes immediately on detection. Never fan out an account
  list to unrelated servers. The app owns its combined icon badge where
  supported. No silent wake or exact background badge guarantee is needed.
- **Visual contract.** Use shared web and Mac Chat components and the native
  iOS design system. Put mute in the existing Agent action menu alongside
  details, execution settings and activity. Use the existing drawer and server
  switcher. Share a centered badge component per UI stack with a minimum
  circular size, symmetric horizontal growth, centered line box and tabular
  figures where available. Hide zero, retain a muted indication with subdued
  digits, and expose localized counts and state to assistive technologies.
  Measure single- and multi-digit alignment in both themes. Preserve current
  floating surfaces, arrival motion, reduced motion and keyboard behavior.
  Use existing locale catalogs and plural rules for every supported locale.

## Upgrade, operations and rollback · M10

1. Add equivalent migrations and indexes in PostgreSQL and SQLite. In the
   migration transaction seed each existing conversation's read baseline
   at its current receipt head. This excludes pre-feature history from the
   initial badge without asserting that an individual message was viewed.
   New conversations start at zero. Preserve receipts, drafts, pairing,
   sessions, task schedules and original permission deadlines. Do not enqueue
   historical messages or pre-existing open requests.
2. Deploy the additive host contracts and workers before registering clients.
   A new client seeing unsupported operations on an older host keeps existing
   Chat and does not claim remote delivery is available. Old clients can still
   send and read Chat. Their page requests give no new attention evidence.
   Account for additive RPC routes in the published Client ingress and native
   verification. Never expose forwarding or Admin authority on an owner path.
3. Enable compatible routes only after checking provider environment,
   app identity, credentials and operator policy. Deploy an optional embedded
   service only where configured. Keep topology, provider credentials and
   trust roots in deployment configuration. Expose safe readiness and override
   sources to operators. No credentials, addresses or installation-specific
   secrets baked into shared artifacts.
4. To roll back, stop route admission and workers, retire affected generations
   and let pending work expire. Keep the additive tables and existing read
   positions. Follow the repository's schema compatibility checks before
   rolling back binaries. Drain or retire registrations before any destructive
   downgrade. Never regenerate deliveries from historical receipts.

Measure enqueued, suppressed by reason, oldest due age, expired, claimed,
recovered, rejected, invalidated, ambiguous and provider-accepted outcomes
by transport and class. Provider acceptance does not prove display or reading.
Log only bounded error categories. Exclude content, account and conversation
identifiers, targets, tokens, keys and raw provider responses. Keep notification
health separate from host readiness. A database failure remains subject to
the existing Store transaction contract.

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| Latest-only initial positioning when a first unread marker exists | M2, M9 | Host anchor on a new visit, retained in-visit position | Shared Chat and native entry | Start with more than one unread page and verify the exact first ID |
| Local unseen Boolean as the only new-message label input | M2, M9 | Scoped count plus existing local follow and live-question state | [Return control](../../../typescript/packages/chat/src/containers/useReturnToLatest.ts), [Swift scroll model](../../../swift/apps/chapchoo-ios/Sources/Features/Chat/TranscriptScroll.swift) and callers | Verify clearing across devices and no changes from overscroll or history paging |
| Fixtures and expectations assuming an exclusively local unread indication | M3, M9 | Owner summaries and real interaction fixtures | Client tests and visual verification | Assert counts, permission-only events, old-server behavior and preserved inventory filtering |

No existing public RPC, persisted message, pairing, generic change stream,
configuration or approval flow is removed. Regenerate affected bindings and
replace outdated UI expectations at their owning sites. Keep frozen product
snapshots outside production and regression suites. Update the living
[storage](../spec/domain/conversation-storage.md), [Chat](../spec/domain/conversation-web.md),
[iOS](../spec/domain/ios-delivery.md), [account RPC](../spec/domain/account-rpc.md)
and [deployment](../spec/domain/deployment.md) pages with each verified behavior,
including schema relationships and cleanup. No current-system claim is made here.

## Test Strategy

Start with an end-to-end owner journey. Use an isolated Hosted installation
with two users, two independent client sessions, a second installation and a
paired Standalone Mac. Use the existing test environment for accounts, hosts,
database setup and controlled publication. Add a recording provider and a
restricted forwarder fixture with synthetic keys, deterministic rejection
and a controllable clock. Seed same-named Agents in different scopes, mixed
message roles and captions, a long transcript, a scheduled report and
separate permission occurrences. No production account state is required.

| Primary journey | Evidence and pass condition |
| --- | --- |
| Web plus native reader, Mac left open | One eligible event per publication and destination. At 4999 ms there is no ordinary dispatch. At 5000 ms it becomes eligible. Timely visible interaction suppresses it. Idle, unrelated input and auto-follow do not. Exercise both lock orderings at the boundary. |
| Cold open and reconnect | A long unread sequence resumes on the correct page. Reversed read updates never regress the cursor. Drafts and the current viewport survive a remote read. Check server totals and mute across clients. |
| Restart and concurrency | Kill the host after commit, restart before due, after due and at expiry. Race two workers, recover a pre-send lease, reject a stale completion and simulate an ambiguous handoff. No replay on enable or reconnect. |
| Authorization and selection | Reject cross-owner references, unapproved addresses, redirects, retired generations and mismatched topics. Remove one pairing, account or Team during the delay. Other scopes still deliver. |
| Native alert and quick reply | Test background, locked and foreground states, permission denial, invalid preview, callback interruption, response loss, manual resend and delete. No automatic second text submission. Verify original conversation and draft. |
| Permission | Immediate eligibility, independent simultaneous requests, resolved elsewhere, 179999 ms and 180000 ms, reopening after expiry. No sensitive action or native approval button. |
| Cross-platform UI | Capture iOS, Mac and web in both themes with 0, 1, 9, 10, 99 and 100 messages, large text, long localized labels and muted state. Check center positions, clipping, focus and VoiceOver labels. |
| Upgrade and outage | Migrate populated stores in both dialects, mix client versions and disable the forwarder. Verify baseline, continued sends, task execution and in-app approval with no historical push. |

Run deterministic Store, service, contract generation, adapter, native state,
browser E2E and available simulator suites in the applicable CI jobs. Reuse
[owner page tests](../../../rust/crates/rpc/tests/component_auth/owner_messages.rs),
[Swift read tests](../../../swift/apps/chapchoo-ios/Tests/ChatReadTests.swift)
and [connected Chat tests](../../../swift/apps/chapchoo-ios/UITests/ConnectedChatTests.swift).
Use test clocks, explicit barriers and provider observations for ordering.
Record revision, fixture IDs, platform, elapsed boundaries, redacted event
counts and screenshots. Inspect the simulated forwarder payload for cleartext
leakage and check authenticated decryption after reordering and key rotation.

A real APNs run requires an authorized sender, matching topic and environment,
signed app and extension, an enrolled physical device and a signed Mac for
local action checks. Record only availability, build and environment in the
prerequisite report. Run Beta against production APNs. Skip optional live
jobs with an explicit missing-prerequisite reason in ordinary CI. Fail a
requested live run if prerequisites are missing or any assertion fails.
Simulator injection alone cannot qualify a release for remote delivery.

## Authority and feasibility review

| Requirement | Mechanisms | Evidence and remaining condition |
| --- | --- | --- |
| push-261229/REQ-1 | M1, M4, M10 | Feasible. [Reminder publication](../../../rust/crates/persistence/src/conversations/task_schedules.rs) and [task reports](../../../rust/crates/persistence/src/conversations/task_results.rs) use the common receipt append. |
| push-261229/REQ-2 | M2, M3, M4, M9 | Feasible. Both stores serialize receipt allocation. Swift already distinguishes manual positioning. New visibility evidence and claim arbitration need boundary tests. |
| push-261229/REQ-3 | M2, M9, M10 | Feasible. The current ordered page window accepts an offset before the first unread item. System icon updates remain opportunistic. |
| push-261229/REQ-4 | M2, M5, M6, M7, M9 | Feasible. [Scoped reads and drafts](../../../swift/apps/chapchoo-ios/Sources/Features/Chat/ChatReadStore.swift) and paired registry checks exist. Add exact notification routing and revocation. |
| push-261229/REQ-5 | M6, M7 | Conditional on native execution and protected storage access. [Manual recovery](../../../swift/apps/chapchoo-ios/Sources/Features/Chat/MessageRecovery.swift) exists. Add cold-launch retention and test process termination. |
| push-261229/REQ-6 | M1, M3, M4, M8 | Feasible. Existing permission admission persists its own deadline and revalidates answers. |
| push-261229/REQ-7 | M4, M5, M6, M7, M10 | Conditional on an authorized provider for the installed build. Existing [iOS project](../../../swift/apps/chapchoo-ios/project.yml) and [Mac configuration](../../../rust/apps/desktop/tauri.conf.json) need platform integration. No public deployment is assumed. |

Every mechanism above maps to a confirmed outcome, accepted choice or retained
contract. Details such as symbol names, fixture layout and equivalent SDK
bindings belong to implementation. The 60-second ordinary horizon is a
proposed bound for D6 in this revision. The existing approval deadline takes
precedence for permissions. Explicit live validation remains necessary for
background execution, token rotation, signing and notification grouping.

## Implementation sequence

1. Host schema, read state, mute, authorized RPC and generated clients.
2. Web, Mac and iOS unread navigation, counts, interaction evidence and menu.
3. Delivery references, restart recovery, operator trust, registration,
   optional provider adapter and standalone host integration.
4. Native presentation, protected previews, quick reply, permission routing,
   cross-platform acceptance and signed-device delivery verification.

## Design Approval

- Mode: Collaborative
- Decision owner: Requester
- Approved on: 2026-12-29 KST
- Approved Design revision: 1
- Approved authority IDs: M1, M2, M3, M4, M5, M6, M7, M8, M9, M10
- Approved scope: The requester authorized implementation of revision 1 after
  reviewing the complete design and its proposed recovery and upgrade behavior.
