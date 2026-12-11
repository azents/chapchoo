---
title: "Native iOS Client Parity Design"
created: 2026-12-11
tags: [ios, client, agents, chat, architecture]
document_role: primary
document_type: design
snapshot_id: ios-261211
---

# Native iOS Client Parity Design

Product authority comes from [ios-261211/REQ](../requirements/ios-261211-client-parity.md).
The [technical decisions](../adr/ios-261211-client-parity.md) select Swift
Client bindings, database-owned installation identity, and app-side local
HTTP capability.

## Existing behavior and feature boundaries

The iOS target contains a native welcome screen, generated design assets and a
Release build pipeline. Connected Mac Client already uses the installation
descriptor, account sessions, owner Client operations, bounded transcript
reads, and independent activity and Computer observations. Those server
contracts remain the authority for iOS. Cloud Computers and existing
Mac-hosted Agents execute on their assigned Computers. The iOS process
owns navigation, presentation, temporary attachment files and Client sessions.

The current Web discovery and Client verification contracts are described in
[deployment](../spec/domain/deployment.md#desktop-client-discovery). The
current Agent, Computer and Chat behavior is described in
[owner RPC](../spec/domain/computer-client-rpc.md) and
[connected Chat](../spec/domain/conversation-web.md#connected-desktop-chat).

## Swift Client and connection admission

The app uses generated Swift Protobuf messages and Swift gRPC client bindings
from the repository's canonical `proto/chapchoo/` files. Keep generated
transport types at the client boundary. Feature state consumes typed results
and user-visible error states. The SwiftUI app uses the existing generated
colors, spacing and artwork, semantic text styles and system navigation,
forms, sheets, photo and file selection. Package and generator inputs are
pinned through the repository's iOS toolchain and Swift package resolution.

### HTTPS installation address

Canonicalize the user-entered installation URL using the same observable
rules as connected Mac Client. Read the anonymous versioned
`GET /api/client/connection` beneath its mount without following redirects.
Accept the advertised Client origin only with the validated HTTPS scheme and
platform TLS trust. Check supported login methods and Client-only availability
before presenting sign-in. A distinct validated HTTPS Client origin is
supported. The Web descriptor remains unchanged.

### Explicit local HTTP

Show the small inline warning below the address while the user enters HTTP.
Use a directly entered local Client origin and the same account sign-in UI.
Resolve the network address before dialing and establish the plaintext HTTP/2
connection directly to an eligible local unicast peer. Verify the actual peer
on every new connection. Public peers, proxy substitution and automatic HTTPS
downgrade fail admission. Follow iOS Local Network permission behavior and
offer recovery when permission is denied.

First, use anonymous Client RPCs to verify the Client surface and read its
installation fingerprint. Complete that verification on the same physical
HTTP/2 connection that will carry sign-in or a saved session. Only the
connection owner can authorize creation of a credentialed request. It gates
request creation on the validated destination and current connection
generation. On closure, route change, cancellation or GOAWAY, close the
admission window. A fresh connection begins with an anonymous check. An
authenticated RPC cannot be retried transparently on a replacement
connection. Existing request-result reads support recovery after a valid
connection is reestablished.

Use a single-connection gRPC transport for the plaintext path. Its connection
owner starts the transport and owns its task lifetime. Cancellation before
successful startup ends the connection task and releases the socket.
Graceful gRPC shutdown runs only after the transport has consumed the
configured channel. Verify this lifecycle against the pinned dependency and
keep the cancellation check in CI. With local HTTP the installation ID is
a continuity check under the accepted local network threat model.

The iOS app and a disposable acceptance fixture exercise this capability.
The installation's operator continues to own reachable Client endpoints.
The feature publishes no new Web, Gateway, or deployment route.

### Installation fingerprint

Add a singleton public installation identity to paired SQLite and PostgreSQL
schema and preparation paths. Existing Prepare locks and transactions govern
first initialization. Generate the random value only once and verify its
presence as part of readiness. Existing and new installs gain the same
contract after preparation. All replicas using the same DB return one value.
Database restoration preserves that value. A DB clone that keeps installation
metadata keeps its fingerprint.

Expose the value through a small anonymous, Client-only typed RPC. It returns
only a bounded public value. It carries no account, deployment topology,
or private key material. Its method is registered in the Client service
group. The app retains account authentication and Client capability checks.
The anonymous Web descriptor neither stores nor publishes the fingerprint.

## Registry, credentials and navigation

Persist normalized installation address, user-facing name, verified boundary
and scoped view selection. Use the verified installation address as the saved
server key. Store session credentials in device-local Keychain, with entries
qualified by server, verified destination, account and installation binding
when present. Keep passwords in sign-in memory. Scope cache keys, read
ownership and active routing to the installation, account, workspace and
Agent. Account change or logout cancels or rejects effects from the old scope.

When local HTTP sees a different fingerprint, keep the old saved connection,
credentials and records isolated. Present a server-changed state and require
explicit replacement and fresh sign-in to use the new installation under the
address. A fingerprint timeout or missing value leaves the connection
unverified and allows another verification attempt. A connection failure
never removes the saved entry. Explicit removal clears the corresponding
session and read state. Attempt the normal authenticated session retirement
when the verified service is reachable.

Restore the last selected account and workspace. If Chat was last open, open
that Agent route directly while verifying current access. Show the existing
loading state until access and displayable data are known. Reauthentication
returns to the requested chat if it is still authorized. A missing or
inaccessible Agent returns to the list in the same valid workspace. Use
compact navigation on iPhone and at narrow width. A wide iPad can show the
Agent list and chat together.

## Agent, Chat and Computer behavior

| Surface | Native Client behavior and existing authority |
| --- | --- |
| Agent list and details | Use owner and workspace scoped reads. Render profile and Computer observations. Update editable profile fields through existing Agent operations. |
| Agent creation | Keep environment, model connection, profile and handle validation. Use the current Provider catalog for eligible Cloud choices. Respect existing creation result receipts and recover an ambiguous submission by its original request ID. |
| Model connection | Select an authorized personal or workspace credential through existing Client APIs. Personal key entry and device authentication follow the server's existing flows. Resume the selected creation step and the same authentication attempt after returning from the system browser. |
| Chat | Use the existing bounded message stream for complete bodies and ordered receipt windows. Load older pages without moving the visible anchor. Keep the initial loading state until the first visible page or a known empty or error state. Align short transcripts to the bottom. |
| Message writes | Use server acceptance, pending input and delivery receipts. Re-read the exact input or result after an uncertain response. User actions explicitly remove waiting inputs or retry proven eligible failures. |
| Readiness | Accept waiting input only where the server permits a Cloud start. Disable send and retry for a disconnected Mac, another Computer that cannot be started, or a disconnected Client. Preserve the draft and eligible displayed history for those states. |
| Activity and approvals | Read live requests, work summaries, progress, record pages and their details. Bind approval, question and form responses and running-work stop to the current target. Refresh on foreground without depending on push. |
| Execution settings and Computer controls | Preserve current model, reasoning, speed and permission choices, the permission fallback order, read-only applied system instructions, and the saved versus applied Codex setup view. Use current server eligibility and expected lifecycle request IDs for start, stop, restart and preparation retry. Keep work stop independent of Computer stop. |
| Attachment selection and originals | Use native Photos and Files selection. Use hosted upload, receipt, preview and original contracts as supported by the installation. Stream originals into scope-owned temporary files. Open images with zoom and pan, and system preview where supported for other content. Revalidate account scope before revealing an original and remove temporary copies when no longer needed. |

The app stops foreground readers when their scene becomes inactive and
refreshes the active scope on entry. Agent work continues under the server's
existing execution owner. Feature reads and actions use scope identities so
late completions from a dismissed route or account cannot change the
current presentation.

## Retained read policy

Keep account and workspace-scoped list and detail reads and Agent chat
presentation in memory, including the current reading anchor and draft.
Display an eligible retained result immediately on return to a route and
refresh it independently. Prevent pending approval, delivery and Computer
operations from deriving authority from cached observations.

Persist a bounded, encrypted copy of the latest complete conversation page
where available. Protect the key with Keychain and scope each copy to the
installation, verified Client destination, account, workspace, Agent and
conversation. Restore it only after the current server authorizes the stored
conversation and receipt frontier. Discard partial or inconsistent pages and
read the current server page. Clear affected persisted and in-memory scope on
sign-out, removal or confirmed authorization loss. Cache retention is
disposable and cannot be a source of truth for credentials, approvals,
attachment originals, writes or Computer state. Reuse the Mac bounds for the
initial implementation. The storage container and serialization are local
implementation details.

## Rollout and operations

Prepare and release the additive server identity before iOS local HTTP
validation depends on it. Follow the existing schema readiness and
database-aware rollback contract. The current HTTPS descriptor and HTTPS
verification procedures remain available with an unmodified Web
deployment. An eligible local endpoint that cannot supply or confirm an ID
does not accept iOS credentialed requests through that connection.

Use the existing iOS release verification cycle. App Store signing and
deployment are separate. Surface network permission, unavailable service,
changed installation, reauthentication and current product capability errors
as different recovery states. Diagnostics can identify the stage and
sanitized failure type. Passwords, bearer credentials, message bodies and
private server addresses stay out of general logs.

## Test Strategy

The primary product matrix uses the real iOS app with a disposable server
and isolated simulator, with deterministic fixture data and native UI
interactions. Coverage is driven by observed readiness, receipt, or UI state.

| Journey | Required evidence |
| --- | --- |
| Verify and switch servers | Verified HTTPS discovery and distinct Client endpoint, login and logout, server and account workspace switching, inaccessible account handling and exact relaunch route. A mismatched account receives no content or retained cache. |
| Local HTTP | Inline warning and eligible local connection, explicit deny of public HTTP, missing identity, changed identity at the same address, and local permission recovery. An instrumented peer sees no password or bearer before its own anonymous check. Force close and GOAWAY between verification and request, and cancel before or during startup. |
| Agents and execution | Cloud creation through the three-step UI, owner details and profile edits, connected existing Mac Agent, Cloud stopped with eligible waiting, and disconnected Mac with send disabled. |
| Chat and activity | Full first-page bodies, older paging, loading and retry, server-authorized cache on relaunch, exact approval or question handling, model and permission changes, running-work stop, and accurate foreground refresh. |
| Attachments | A bounded file and image, progress, preview, explicit original, unavailable original, and image zoom and pan. Verify late file completions after switching scopes do not open. |

Reuse repository-owned testenv support only for disposable process launch,
readiness, isolated database state and prerequisite setup. Seed accounts,
Agents and model and Computer states through product interfaces or existing
fixture adapters. Use generated test credentials and sample files. No
developer account or production setup is required. Native test fixtures may
use loopback endpoints and controlled peer swaps. Real hardware separately
checks the LAN permission prompt and reachable Client behavior. Configuration
snapshots contain only sanitized prerequisites, app and server source
revisions, target OS, and fixture type.

Run format, lint, native Client and focused integration tests, Release
simulator acceptance and both Release package builds on the pinned iOS
toolchain. Required fixture failures fail CI. Optional physical-device or
operator-network runs produce separate evidence with an explicit unavailable
prerequisite. Do not infer deployed LAN reachability from a loopback
fixture. Export sanitized test results, stage logs, screenshot evidence
and the existing artifact manifest.

## Design Authority

- Design revision: `1`

| ID | Material mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Native Swift Client with generated shared wire contracts | ios-261211/ADR-D1, ios-261211/REQ-1 through REQ-6 | decided |
| M2 | Existing HTTPS discovery, TLS trust and direct Client verification | ios-261211/REQ-1, [deployment](../spec/domain/deployment.md#desktop-client-discovery) | derived |
| M3 | Explicit local HTTP and inline warning with single-connection fingerprint admission | ios-261211/REQ-2, ios-261211/ADR-D3 | derived |
| M4 | DB-owned random public fingerprint and anonymous Client-only publication | ios-261211/REQ-2, ios-261211/ADR-D2 | decided |
| M5 | Account-qualified session, connection registry, and verified replacement | ios-261211/REQ-1, REQ-2, [connected Chat](../spec/domain/conversation-web.md#connected-desktop-chat) | derived |
| M6 | Adaptive navigation and last authorized Agent Chat restoration | ios-261211/REQ-3 | required |
| M7 | Owner Agent operations and server-provided Cloud creation | ios-261211/REQ-4, [owner RPC](../spec/domain/computer-client-rpc.md) | derived |
| M8 | Complete ordered chat reads, draft and current delivery fences | ios-261211/REQ-5, [connected Chat](../spec/domain/conversation-web.md#connected-desktop-chat) | derived |
| M9 | Scope-bound retained reads with server-gated encrypted recent page | ios-261211/REQ-5, [connected Chat](../spec/domain/conversation-web.md#connected-desktop-chat) | derived |
| M10 | Activity, permissions, settings and server-owned lifecycle | ios-261211/REQ-6, [owner RPC](../spec/domain/computer-client-rpc.md) | derived |
| M11 | Native file selection and receipt-scoped preview and original | ios-261211/REQ-5, [connected Chat](../spec/domain/conversation-web.md#connected-desktop-chat) | derived |
| M12 | Foreground refresh and isolated iOS integration and Release gates | ios-261211/REQ-6, [iOS delivery](../spec/domain/ios-delivery.md), repository test conventions | derived |

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| Welcome-only root route and welcome-only smoke journey | ios-261211/REQ-1, REQ-3 | Native server-add entry and workspace navigation with welcome assets | iOS composition and iOS acceptance fixture | Fresh install opens server addition and a returning install restores the expected scoped route. |
| Other current server and Mac contracts | No removal | Existing server and Mac authority | Unchanged General Web, deployment ownership and desktop routes | Existing Client, Control and Web acceptance suites exercise unchanged surfaces. |

## Feasibility and authority evidence

- REQ-1 is supported by the current discovery descriptor, anonymous login
  capabilities, and the Client's account and workspace routes. The public
  descriptor and its Mac decoder share the current version and fields.
- REQ-2 has a server preparation path for both databases and a conditional
  transport acceptance gate. A disposable Swift package built for the iOS
  Simulator using gRPC Swift 2.4.4 and NIO transport 2.12.0. The same package
  ran against isolated loopback gRPC servers on macOS. It observed a
  matching probe and synthetic credential from one peer connection, zero
  synthetic credential calls after a fingerprint mismatch, rejection of
  a credential attempt on a closed client, and cancellation before the
  probe without a credential request. This establishes the core channel
  mechanism and compile boundary. The production connection owner still
  needs controlled peer-replacement, initial SETTINGS, GOAWAY and physical
  LAN acceptance. Preserve the distinction between early task cancellation
  and graceful shutdown of an active transport. The selected version has an
  open [upstream early-shutdown report](https://github.com/grpc/grpc-swift-nio-transport/issues/202).
- REQ-3 uses the existing supported iOS target. Native navigation and
  presentation state carry the scoped route. An end-to-end relaunch case
  must confirm actual server session and Agent authorization recovery.
- REQ-4 through REQ-6 map to existing owner Agent, Computer, conversation,
  model authentication and attachment contracts. The iOS client uses the
  same account scope, result receipts, and current server observations.
  Native presentation is verified with deterministic fixture interactions
  before claiming parity.

There is a mechanism for each confirmed requirement. Every listed mechanism
traces to the confirmed requirements, accepted decisions or existing Specs.
The welcome-only entry is the sole replacement in the current client.
Route publication and production device or signing evidence remain separate
from the feature's disposable acceptance fixture.

## Design Approval

- Mode: `Collaborative`
- Decision owner: requester
- Approved on: 2026-12-11
- Approved Design revision: `1`
- Approved authority IDs: `M1, M2, M3, M4, M5, M6, M7, M8, M9, M10, M11, M12`
- Approved scope: Native iOS Client parity for connected servers, including
  Swift Protobuf transport, verified installation identity, scoped session
  restore, and Agent and Chat workflows. LAN HTTP is a client transport
  capability for reachable endpoints.
