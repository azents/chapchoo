---
title: "Mac Agent Execution Host Decisions"
created: 2026-12-10
tags: [macos, desktop, agent, execution, architecture]
document_role: primary
document_type: adr
snapshot_id: mac-261210
---

# Mac Agent Execution Host Decisions

- Decision owner: requester in Collaborative mode.
- Product authority: [Run a Server Agent on This Mac Requirements](../requirements/mac-261210-agent-execution-host.md).

## Fixed boundaries

- The connected installation owns the account, Agent, conversation and
  execution assignment. The app owns macOS processes and native workspace
  effects. The physical Mac is the account's Computer. Agents assigned to it
  each keep a dedicated workspace, execution identity and Connector. The Mac
  does not receive database access or the server's encryption root.
- Agent creation is the only new user-facing entry point. Confirmed creation
  binds one Agent to the selected environment. Draft selection is reversible.
  Existing private Agent authority and verified destination binding apply.
- Closing the window preserves work. Normal app Quit stops admission and
  app-owned Codex execution. Reconnect preserves assignments and storage
  without replaying interrupted work. LaunchAgent ownership is excluded.
- A disconnected Mac is ineligible for remote wake and message waiting. Cloud
  waiting remains available where existing authority allows remote start.
  A stale client view cannot supply admission authority.
- The deployment operator retains ownership of the combined or split service
  publication. Local development uses a separate local server and a Mac app.

## Existing evidence and gaps

- [Private Agent creation](../spec/domain/agent-ownership.md#operations-and-permission-boundary)
  atomically writes a Cloud Agent and its owner-scoped creation receipt after
  checking membership and Provider eligibility. The current offering selects
  eligible Kubernetes and Docker Providers. There is no Mac assignment path.
- The [original Provider and Connector ADR](computer-261101-agent-connection-management.md#responsibility-baseline)
  distinguishes a component that supplies or manages Computers from the
  component inside an existing Computer that connects it to the server.
  [Computer Foundation D17](computer-261102-agent-computer-foundation.md#d17-the-mac-itself-is-a-computer-ui-and-packaging-are-out-of-scope)
  establishes the Mac itself as a Computer. Account-backed admission for an
  existing Mac is outside the current [Provider authentication](../spec/domain/provider-authentication.md) path.
- [Control](../spec/domain/computer-control-rpc.md#component-and-peer-authority)
  separates Client, Control and trusted peer authority. The desktop persists
  its validated Client destination and account session under the
  [Desktop Server Connections ADR](client-261209-desktop-server-connections.md).
  That contract does not discover a separate Control destination.
- [Computer Foundation D20](computer-261102-agent-computer-foundation.md#d20-permanent-cloud-dedication-and-shared-local-computer-association)
  establishes the shared, same-owner Local Computer association.
  [Standalone D8](standalone-261207-first-local-agent.md#d8-agent-scoped-standalone-connectors)
  establishes one Connector per Agent in the existing Mac composition.
  [Current storage](../spec/domain/computer-storage.md#identities-and-relationships)
  already supports separate Local execution and route slots. The remote flow
  needs account-derived Computer admission before the first Agent's Connector
  can exist and workspace proof across app lifetimes.
- [Connector credentials](../spec/domain/connector-credentials.md) bind to an
  exact execution. Current Cloud dispatch can retain waiting input and
  [admit its wake](../spec/domain/conversation-storage.md#internal-input-owner-and-setup-facts).
  Mac work needs a current readiness predicate at the server's send boundary,
  including when a route disappears between acceptance and dispatch.
- Existing desktop and web Chat use native and hosted file paths respectively.
  Hosted original and upload admission currently qualify Kubernetes and Docker
  saved-environment evidence. REQ-2 calls for checking these shared surfaces as
  part of the proposed integration.

## Material decision map

| Decision | Affected requirements | Scope | Disposition |
| --- | --- | --- | --- |
| D1. Host authentication lifetime | REQ-1, REQ-2, REQ-3 | Account-derived exchange with short-lived component authority. | Accepted |
| D2. Mac Computer identity | REQ-1, REQ-2, REQ-3 | One account-owned Computer identity for the physical Mac, shared by the owner's assigned Agents, with independent per-Agent execution and workspace. | Accepted |
| D3. Agent-scoped Connectors | REQ-1, REQ-2, REQ-3 | Apply the Standalone Agent-scoped execution and Connector model to the connected Mac, over the installation's verified Control destination. | Accepted |
| D4. Workspace preparation and execution retirement | REQ-1, REQ-2, REQ-3 | Reuse save-time preparation, exact recovery and app-owned Codex retirement. The server owns intent and the assigned Mac owns workspace and process evidence. | Derived |
| D5. Accepted input after execution replacement | REQ-2, REQ-3, REQ-4 | Bind accepted input to the original execution. Settle proven non-delivery as failed on retirement or replacement and require explicit Retry or Send. | Accepted |
| D6. Hosted files | REQ-2, REQ-4 | Reuse Hosted upload and preview storage and serve originals through the Agent's current Connector using native Mac identity evidence. | Derived |

Implementation details such as names, helper boundaries, fixture structure and
generated transport plumbing belong to the implementation owner.

## ADR-D1. Derive Mac host authority from the account session

- References: `mac-261210/REQ-1`, `mac-261210/REQ-2`, `mac-261210/REQ-3`.
- Accepted by the requester on 2026-12-09.

The desktop Rust host acquires short-lived Mac-scoped authority using the
current owner account session at the verified installation. Component traffic
uses scoped credentials, including the existing execution-bound Connector
authority. The app can reconnect using its saved account session in Keychain.
Explicit local disconnect closes host participation for that account. Current
account authority is required for host credential issuance and renewal. The
durable identity of the Mac is distinct from these expiring credentials.

Independent device enrollment would let a Mac renew component credentials
after the account session expired and would require its own revocation and
cleanup contract. Account-derived exchange keeps the Mac within the existing
account authorization boundary. The Design will define credential withdrawal,
including exact-source fencing during concurrent reconnect and disconnect.

## ADR-D2. Represent this Mac as a Computer

- References: `mac-261210/REQ-1`, `mac-261210/REQ-2`, `mac-261210/REQ-3`.
- Confirmed by the requester on 2026-12-09.

The physical Mac is the server account's Computer. When the user confirms
**Create Agent** with **This Mac** selected, the Agent is assigned to that
Computer. Several Agents owned by that account can use the same Computer.
Each Agent has an independently identified and retained workspace and its
own execution.

[Computer Foundation D20](computer-261102-agent-computer-foundation.md#d20-permanent-cloud-dedication-and-shared-local-computer-association)
supplies the shared Local Computer association. ADR-D3 specifies the Agent
Connector cardinality.

The Mac establishes its Computer authority under ADR-D1. A reconnect
establishes continuity with the same Computer in the same installation and
account. A display name, current workspace selection or another Mac signed
into the same account cannot claim that binding. The Design will specify
the continuity proof and the admission of each Agent's execution.

The Provider role provisions or manages Computers through its substrate.
This feature adds an existing physical Computer as an execution target.
The Mac does not register in the Provider catalog or create a Computer for
each Agent. The environment selection can present both an existing Computer
and a Provider-backed Cloud option using their respective creation admission.

## ADR-D3. Use one Connector per Agent on the shared Mac

- References: `mac-261210/REQ-1`, `mac-261210/REQ-2`, `mac-261210/REQ-3`.
- Agent-scoped Connector model confirmed by the requester on 2026-12-10.

Apply [Standalone D8](standalone-261207-first-local-agent.md#d8-agent-scoped-standalone-connectors)
to a Mac connected to a server. Each assigned Agent gets its own current
execution binding, execution-bound Connector session, current Control route
and native Codex owner. Control owns reconciliation for each active route.
Replacement, disconnection and retirement affect that Agent's route and
execution. Other Agents on the same Mac keep theirs. Reuse the existing
Connector stream and execution services, preserving exact session, route,
Agent, execution and conversation checks at their respective boundaries.

Before the first Agent is created, the account and Mac establish the Computer
admission required by ADR-D1 and ADR-D2. The creation transaction does not
require a pre-existing Agent Connector. Connector admission follows the exact
Agent assignment and its execution authorization.

[Computer Foundation D2](computer-261102-agent-computer-foundation.md#d2-domain-services-and-runtime-selected-service-groups)
keeps Client and Control destinations independently configured. The operator
can publish them at the same gRPC origin or at separate origins. The
[existing discovery decision](client-261209-desktop-server-connections.md#adr-d1-validated-destination)
preserves one installation address in the app. Extend verified discovery to
declare the Connector's Control destination explicitly. Verify that destination
before sending component credentials and keep the account session on its
verified Client destination. The Mac initiates the connections. The trusted
server-peer listener stays internal under
[Computer Foundation D3](computer-261102-agent-computer-foundation.md#d3-listener-boundaries-and-internal-network-trust).

## D4. Workspace preparation and execution retirement

- References: `mac-261210/REQ-1`, `mac-261210/REQ-2`, `mac-261210/REQ-3`.
- Derived from ADR-D2, ADR-D3,
  [Standalone D4](standalone-261207-first-local-agent.md#d4-agent-creation-and-workspace-lifecycle)
  and the [macOS Quit and retirement decisions](desktop-261208-app-lifecycle.md#adr-d3-confirm-the-exit-of-codex-app-server).

Extend the Mac save flow across the existing ownership boundary. The server
atomically records the owned Agent assignment, model selection, creation
receipt and pending workspace intent. The assigned Mac finishes workspace
preparation as part of save and reports readiness for that exact intent.
The ready Agent uses the prepared workspace before its Connector can admit
execution. An exact save retry or reopening the assigned Mac can finish
pending preparation for the same Agent without creating another Agent.
Recovery of a previously ready assignment uses its original workspace.
Workspace readiness is independent of Codex startup.

The Mac owns native process supervision. On normal app Quit, withdraw
admission and retire each Agent's exact app-owned Codex App Server.
Background commands remain under Codex's policy. On relaunch, recover the
same Mac, Agent and workspace identity and replace stale execution authority
for that Agent under the existing local ownership pattern. Connection loss
or stale authority alone does not report a physical process exit. Agent
removal does not shut down the Mac or change other Agents' assignments,
workspaces or execution. This scope adds no remote deletion mechanism for
files on the Mac.

## ADR-D5. Require an explicit send after proven non-delivery

- References: `mac-261210/REQ-2`, `mac-261210/REQ-3`, `mac-261210/REQ-4`.
- Accepted by the requester on 2026-12-10.

The server admits a new Mac input only when the exact Agent can receive
it. Admission binds the input to its current execution. A reconnect of that
same execution may resume a provably unsent delivery under current
authorization. On retirement or replacement, settle a provably undelivered
input as failed, retain its original text and any eligible attachments, and
require explicit Retry or Send. A lost connection or acknowledgement alone
does not prove non-delivery. Preserve the exact receipt and current uncertainty
policy for a possible native effect. Existing Cloud waiting and wake semantics
remain in effect.

Carrying provably unsent input forward would let a successor execute an earlier
submission upon app reopen. The requester chose to let the user decide when
to send that message again.

## D6. Reuse the Hosted attachment data path with Mac identity evidence

- References: `mac-261210/REQ-2`, `mac-261210/REQ-4`.
- Derived from ADR-D2, ADR-D3, ADR-D5, and
  [the Hosted attachment decisions](attachment-261203-chat-file-exchange.md#d2-receive-browser-uploads-through-chapchoo).

The account server remains the private message, pending-byte and preview
authority. It already receives Hosted uploads for both clients, owns the
configured byte store, issues authorized pickup to the current Connector, and
serves explicit original reads. Use those contracts for an assigned Mac.
The Connector stages and shares files within that Agent's workspace. It verifies
the native APFS volume and file identity on the descriptor used for the
original stream. The same source check qualifies publication and pickup.
Shared Computer identity never authorizes another Agent's workspace.

When the Mac is offline, an authorized reader retains metadata and available
saved previews. Original reads require the current eligible Agent Connector.
The UI neither treats disconnection as confirmed file absence nor wakes the
Mac. Matching publication, retention, Retry, explicit read and frontend
presentation rules stay on the existing Chat paths.
