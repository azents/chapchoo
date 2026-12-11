---
title: "Native iOS Client Parity Decisions"
created: 2026-12-11
tags: [ios, client, architecture, transport]
document_role: primary
document_type: adr
snapshot_id: ios-261211
---

# Native iOS Client Parity Decisions

- Decision owner: requester in Collaborative mode.
- Product authority: [Native iOS Client Parity Requirements](../requirements/ios-261211-client-parity.md).

## Fixed boundaries

- iPhone and iPad use native UI. The app acts with the current user account's
  Client authority. The installation owns the Agents, workspaces and execution
  state. The app does not host Computers or Connectors.
- A user enters one installation address. The app verifies the installation and
  its advertised Client endpoint before sign-in. The deployment operator owns
  the Client endpoint and can share it with the installation origin.
- HTTPS uses platform trust. Explicit local HTTP has an inline warning and must
  confirm the recorded installation fingerprint on the connection that will
  carry credentialed requests. Public HTTP and automatic downgrade are
  excluded. The installation identifier handles accidental substitution
  under the accepted local HTTP threat model.
- The verified address remains the saved server key. Account and workspace
  authorization remain independent. The last eligible Chat is the relaunch
  destination when Chat was last open.
- Use existing Agent, Chat, activity, attachment, and lifecycle authority.
  Resume current reads in the foreground. Cloud waiting and the Mac
  offline send gate remain server-owned.
- The product keeps the same first-page and cache admission rule as Mac
  Client. The authenticated server must confirm the exact retained
  conversation and head before a persisted message page is displayed.

## Evidence and gaps

- [iOS delivery](../spec/domain/ios-delivery.md) provides the native app target,
  design assets, simulator verification and signed-distribution boundary. The
  current app deployment target is iOS 18.
- [Client discovery](../spec/domain/deployment.md#desktop-client-discovery)
  describes the unauthenticated installation descriptor and protected Client
  service probes. It does not identify a particular backend installation.
  [The current Web URL policy](../../../typescript/apps/web/src/config/index.ts)
  allows an HTTPS discovery and Client pair or a deliberate loopback HTTP pair.
  [Public Web validation](../../../typescript/packages/web-core/src/config.ts)
  restricts non-loopback browser HTTP. The [direct Client listener](../../development/backend.md)
  can serve plaintext HTTP/2 without changing Web or browser sessions.
- [Agent and Computer operations](../spec/domain/computer-client-rpc.md)
  already express current Cloud creation, owner actions, and the per-Agent
  route of a Mac-hosted Agent.
- [Connected Chat and active readers](../spec/domain/conversation-web.md)
  define the complete transcript, cache verification and paging, current
  activity, attachment originals, the delivery and power state split,
  and current foreground read lifecycle.
- [gRPC Swift](https://github.com/grpc/grpc-swift-2) has channel and
  generated Protobuf support for the existing protocol. The
  [wrapped-channel transport](https://github.com/grpc/grpc-swift-nio-transport/blob/main/Sources/GRPCNIOTransportCore/Client/WrappedChannel/WrappedChannel.swift)
  exposes a single connection suitable for evaluating the local HTTP fence.
  Selected package versions and the reconnect path require an integration check.

## Material decision map

| Decision | Affected requirements | Consequence | Disposition |
| --- | --- | --- | --- |
| D1. iOS Client implementation boundary | REQ-1 to REQ-6 | Select direct Swift bindings generated from the shared Protobuf contracts or a shared portable Rust client core with a Swift boundary. | Accepted |
| D2. Installation fingerprint authority | REQ-1, REQ-2 | Select ownership of the durable public installation identity across replicas, restart, restore and separate installations. | Accepted |
| D3. Local HTTP capability boundary | REQ-1, REQ-2 | The app can verify an explicitly entered, reachable LAN Client origin. Publishing a LAN route is outside this scope. | Derived from requester clarification |

The requirement to check local HTTP before credential transmission fixes the
admission boundary. Within that boundary the implementation owner must use
a provable transport lifecycle and test replacement connections. The cache
uses the existing admission and scope rules. Its physical representation,
UI composition and test-fixture layout are local implementation details.

## ADR-D1. Generate the iOS Client from the shared Protobuf contracts

- References: `ios-261211/REQ-1` through `ios-261211/REQ-6`.
- Accepted by the requester on 2026-12-11 KST.

The iOS app uses a Swift Client generated from the repository's canonical
Protobuf contracts and connects directly to the installation's existing
Client gRPC services. The native UI and session orchestration stay in Swift.
Mac and iOS share the wire contracts and server authority.

A portable Rust library could reuse transport and projection code after
separating them from the Mac app host. It would also introduce an iOS Swift
interface for the Rust core and cross-platform binary packaging. The selected
Swift implementation uses the repository's iOS toolchain directly. The
Design must still verify the concrete gRPC transport and its connection
admission behavior before production implementation.

## ADR-D2. Persist one public installation fingerprint in the server database

- References: `ios-261211/REQ-1`, `ios-261211/REQ-2`.
- Accepted by the requester on 2026-12-11 KST.

The server creates one random public installation fingerprint during database
preparation. All Client replicas on the same database publish that value.
Restart, redeployment, and restoration of that installation's database keep
the value. A new installation with a fresh database receives a new value.
The fingerprint is separate from the installation root key, root-key check,
user identities, and authorization credentials.

An independently managed operator setting would let two deployments backed
by cloned databases receive distinct values. It would also add an identity
configuration that must survive operator changes and agree across replicas.
With the selected database authority, a clone that retains installation
metadata presents the same fingerprint. Treating a fork as a new installation
requires a fresh installation identity. The value stays a continuity check
under the approved local HTTP threat model.

## ADR-D3. Keep LAN HTTP as a Client capability

- References: `ios-261211/REQ-1`, `ios-261211/REQ-2`.
- Derived from the requester clarification on 2026-12-11 KST.

For HTTPS, the entered address continues to use the existing installation
discovery contract. For explicitly entered local HTTP, the app can verify an
eligible reachable local Client gRPC origin directly. A local Client transport
fixture proves the app behavior when an origin exists. The feature creates
no LAN endpoint in General Web or in any Gateway or deployment. Deployment
operators retain their existing authority over Client publication.
