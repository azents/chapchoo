---
title: "Desktop Server Connections Decisions"
created: 2026-12-09
tags: [desktop, client, accounts, architecture]
document_role: primary
document_type: adr
snapshot_id: client-261209
---

# Desktop Server Connections Decisions

- Decision owner: requester in Collaborative mode.
- Product authority: [Desktop Server Connections Requirements](../requirements/client-261209-desktop-server-connections.md).

## Fixed boundaries

- Use one implementation of equivalent desktop Agent creation, model
  connection, Chat, and settings workflows across Standalone and Client. The
  requester explicitly required code sharing. Local and remote operations
  retain their respective owners and capability checks.
- A separately running Chapchoo server owns remote account, workspace,
  Agent, attachment, and execution authority. The current app retains its
  local ownership under [the Standalone lifecycle ADR](desktop-261208-app-lifecycle.md).
  Connected work does not register the Mac as a provider or transfer local
  credentials or data.
- The common native Client contract remains Protobuf/gRPC under the existing
  [account transport decision](accounts-261029-server-team-onboarding.md#d7-use-grpc-and-protocol-buffers-for-general-and-admin-client-contracts).
  The user supplies one address and the app validates the destination before
  sign-in. The server's account-session and private Agent policies remain
  authoritative. Outgoing requests and observed data are scoped to their
  initiating context.
- Use the approved navigation, stationary window controls and scoped
  fade behavior. Development and acceptance use a separately running local
  server. A deployable Client surface needs independent compatibility and
  transport verification.

## Material decision map

| Decision | Scope | Disposition |
| --- | --- | --- |
| D1. Validated destination | Relationship between the entered address, validation response, and credential-bearing Client destination | Accepted |
| D2. Publication boundary | Operator ownership of combined and separated service groups and the published Client address | Accepted |
| D3. Server and account identity | Reconnecting, recognizing existing accounts, and handling a changed or replaced installation | Accepted |
| D4. Credential persistence | Desktop secret custody, session rotation, relaunch, and recovery | Accepted |
| D5. Disconnect semantics | Remote revocation, local removal, and interruption or offline recovery | Accepted |
| D6. Glass rendering | macOS material, older system compatibility, and the ownership of toolbar geometry | Accepted |

File layout, generated-client plumbing, helper boundaries, and fixture details
belong to the implementation owner within the confirmed mechanisms.

## ADR-D1. Validated destination

- References: `client-261209/REQ-2`, `client-261209/REQ-3`.
- Accepted by the requester on 2026-12-09 KST.

The app accepts one installation address. Its validation response may declare
a separately configured Client API address. The entered installation origin is
the authority for that declaration. The app validates the announced destination
and the required Client surface before sending credentials, and sign-in shows
the verified destination. A deployment may use the same origin or a separate
HTTPS origin with its own verified certificate. The intentional local
development configuration retains its loopback scope.

Requiring one origin would make a separately routed installation unavailable.
The existing chart rejects a General Web root and a catch-all gRPC route sharing
an ingress class and host. The [web deployment contract](../spec/domain/deployment.md#chart-and-controller-lifecycle)
already permits independently addressed service groups.

## ADR-D2. Publication boundary

- References: `client-261209/REQ-2`, `client-261209/REQ-3`, `client-261209/REQ-7`, `client-261209/REQ-8`.
- Accepted by the requester on 2026-12-09 KST.

The operator selects the deployment topology and publishes the Client API
address. The current validation target uses combined deployment. An operator
can deploy the Client group separately later. The desktop uses the validated
Client address and the required Client calls with the existing per-call
authority in either topology.

The chart's combined topology selects one backend deployment for General,
Admin, and Control. Service labels and ingress destinations do not filter the
RPCs registered on its listener. Published service reachability remains an
operator decision. The desktop feature introduces no topology change or
publication of Admin or Control routes.

## ADR-D3. Server and account identity

- References: `client-261209/REQ-2`, `client-261209/REQ-3`, `client-261209/REQ-4`, `client-261209/REQ-5`.
- Accepted by the requester on 2026-12-09 KST.

Key the saved server by the normalized, verified installation address,
including its application mount when present. Within that server, use the
account ID returned by Authentication as the durable account identity. Emails
and local server display names label those entries. Adding the same verified
address and account restores its entry. A separately entered alias is a
separate connection.

Record the credential-bearing API destination separately from the entered
address and never carry an old token to a changed API destination. A different
destination requires validation and fresh sign-in. A replacement installation
at the same address follows normal server-side session validation and
reauthentication. The feature does not introduce a public installation ID or
an installation schema change for connection identity.

## ADR-D4. Credential persistence

- References: `client-261209/REQ-3`, `client-261209/REQ-4`.
- Accepted by the requester on 2026-12-09 KST.

Store each saved remote account's session token in its own macOS Keychain
entry. Keep connection metadata separately and leave the Standalone
installation root in its existing entry. Passwords are transient sign-in
input. The Rust host uses session tokens and returns safe account projections
to the WebView. Use the server's existing session renewal and expiry contract,
and serialize renewal for each account so a late response cannot replace a
newer or removed session. Keychain access failure, server session rejection,
and transport failure retain distinct recovery outcomes.

## ADR-D5. Disconnect semantics

- References: `client-261209/REQ-3`, `client-261209/REQ-5`.
- Accepted by the requester on 2026-12-09 KST.

Retain saved connections when a server is unreachable or a credential is
rejected. A connection error may offer an explicit disconnect action. Only an
explicit account disconnect or confirmed server removal withdraws that local
entry, and that action remains available offline. Close the local account's
access and discard its stored credential. A bounded Logout request to the
verified destination may revoke the current backend session when reachable.
Local removal does not wait for revocation or keep the credential for deferred
retry. A failed Logout never represents confirmed remote revocation.

This follows the [existing revocation boundary](../spec/domain/web-session.md#node-transport-and-request-ownership)
while preserving the approved desktop connection list during failures. User
account, Agent, and workspace ownership remain on the server.

## ADR-D6. Glass rendering

- References: `client-261209/REQ-6`.
- Accepted by the requester on 2026-12-09 KST.

Use native AppKit Liquid Glass for the main upper region on macOS 26 and
later, with a translucent blur for earlier supported macOS versions. The app
keeps the native window controls fixed and uses the approved upper region,
opacity transitions, and rail behavior on both paths.

An all-WebView material would share its rendering across the supported range.
Native glass enables the system material in the approved region while the blur
keeps the current macOS 14 deployment floor.
