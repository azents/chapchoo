---
title: "Desktop Server Connections Design"
created: 2026-12-09
tags: [desktop, client, accounts, agents, architecture]
document_role: primary
document_type: design
snapshot_id: client-261209
---

# Desktop Server Connections Design

- Product authority: [client-261209/REQ](../requirements/client-261209-desktop-server-connections.md).
- Decision authority: [client-261209/ADR](../adr/client-261209-desktop-server-connections.md).
- Window and interaction reference: [approved desktop snapshots](../../../typescript/packages/design-reference/snapshots/desktop-client-connections/README.md).

## Existing behavior

The desktop opens a local installation, keeps a local Agent selection, and invokes
local Rust operations directly. The Chat presentation already uses the shared
design system and Chat package. The web app uses request-owned Node gRPC and
browser sessions to reach a server; it has no native desktop connection flow.
The Client services already expose account, Team, Agent, model connection and
private conversation operations. The server operator decides how those services
are deployed and which listener the desktop can reach.

## Design Authority

- Design revision: `1`

| ID | Material design mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | A credential-free installation descriptor and Client-specific reachability check precede sign-in. | `client-261209/REQ-2`, `client-261209/ADR-D1` | decided |
| M2 | Native gRPC uses the verified Client origin with system TLS trust. Publication and topology belong to the operator. | `client-261209/ADR-D1`, `client-261209/ADR-D2`, [account transport](../adr/accounts-261029-server-team-onboarding.md#d7-use-grpc-and-protocol-buffers-for-general-and-admin-client-contracts) | decided |
| M3 | A saved connection is identified by verified installation address and server account ID. A session stays bound to its verified API origin. | `client-261209/REQ-3`, `client-261209/ADR-D3` | decided |
| M4 | Rust owns account-specific Keychain sessions and scoped renewal against the existing server session contract. | `client-261209/ADR-D4`, [web session contract](../spec/domain/web-session.md#cookie-disposition) | decided |
| M5 | Failure preserves the connection. Explicit removal closes local access offline and attempts bounded backend revocation when possible. | `client-261209/REQ-3`, `client-261209/REQ-5`, `client-261209/ADR-D5` | decided |
| M6 | One desktop shell and shared workflows use context-bound data and execution adapters. This Mac stays available independently. | `client-261209/REQ-1`, `client-261209/REQ-4`, `client-261209/REQ-7`, `client-261209/REQ-8`, `client-261209/ADR-D3`, [Standalone lifecycle](../adr/desktop-261208-app-lifecycle.md) | derived |
| M7 | Common Agent creation and model connection use the server's existing eligible environment, private owner policy and operation receipts for remote work. | `client-261209/REQ-7`, `client-261209/ADR-D2`, [authentication and creation](../spec/domain/authentication-web.md) | derived |
| M8 | Shared Chat uses the exact owner-scoped conversation, attachment, permission and execution capabilities of the selected context. | `client-261209/REQ-8`, [private conversation](../spec/domain/conversation-web.md), [native execution](../spec/domain/native-harness.md), [hosted attachments](../spec/domain/deployment.md#hosted-chat-attachment-storage) | derived |
| M9 | A scoped native macOS material uses the approved top bar and rail fades under stationary window controls. | `client-261209/REQ-6`, `client-261209/ADR-D6` | decided |

## Discovery and publication

General Web serves `GET /api/client/connection` under its configured public
mount. The response is bounded, versioned, and marked `Cache-Control: no-store`.
The first version returns `product: "chapchoo"`, `version: 1`, and `clientApiUrl`.
The latter is an absolute gRPC origin from an explicit operator-supplied public
Client setting, independent of the internal Node backend URL. With no published
origin, the route returns unavailable. The descriptor contains no private
deployment addresses, installation identifier, credentials, or account state.

The app parses the entered installation URL once and makes an anonymous request
to its discovery route. It checks status, content type, body size, product and
version. The Rust host keeps this request separate from credential-bearing
channels and disables redirect following. It canonicalizes scheme, host, default
port and trailing mount slash using URL parsing, preserving distinctions between
mounts and nondefault ports. It rejects user information, query and fragment.
The Client API URL is an origin without a mount, since generated gRPC methods use
their defined absolute service paths. Both legs use HTTPS with certificate
verification and HTTP/2 for gRPC. An explicit development configuration admits
plaintext only when both verified destinations are loopback. It provides no
plaintext downgrade for deployed connections.

Before showing sign-in, the native host calls `Authentication.Methods` to confirm
password support and unauthenticated `TeamManagement.ListTeams` to confirm
Client reachability. The second call must return the service's typed
`UNAUTHENTICATED` invalid-session result. Admin also serves Authentication,
so its result alone cannot verify the destination. Unavailable, unexpected, and
unsupported results stay on address entry. A successful validation yields an
attempt-scoped result and displays the verified destinations in sign-in. Editing
the address or cancelling discards the result. Add account and sign-in recovery
validate again before sending credentials.

The Rust host dispatches only the generated Client operations needed by the
desktop. Native requests do not use the WebView network, the browser's cookies,
or the Node tRPC adapter. Operators can advertise the existing combined listener
or a separate Client listener. A combined listener registers its configured
groups. Path and listener publication remain with deployment owners. Existing
Web and Admin routes retain their own setup and behavior.

## Registry, sessions and recovery

App-private metadata records the canonical installation address, local display
name, stable account ID from login, display email, pinned Client origin and
workspace selection. Password login captures one validated destination, and
only a successful login and local save produce a visible entry. Repeat login
for the same installation and account replaces its session in the same entry.
Aliases saved under different addresses remain independent. If an updated
descriptor advertises another Client origin, the app presents the change and
requires fresh sign-in there. Each account keeps its previously verified
credential binding until it signs in again or is removed. A server replacement
at the same verified destination follows normal session rejection and recovery.

Store one account credential in Keychain alongside the native state needed to
bind it to the verified origin and session generation. The existing Standalone
Keychain service and local DB remain the installation's authority. Token values
stay in Rust. The sign-in form carries a transient password through its dedicated
native call and does not persist it or put it into cached mutations. A registry
entry grants native dispatch only when it matches the active credential record
and its verified origin. Serialize local updates per account. Record a pending
metadata generation before writing the matching Keychain item, then publish it
after the write succeeds. On restart, finalize a pending save only when the
credential matches its account, origin and generation. Otherwise retain a
still-valid committed generation or present the existing entry for recovery;
an unsuccessful first save leaves no visible account. Test interrupted saves
and duplicate logins around both storage operations.

Use `Identity` for session observation and one account-owned `Renew` operation
when required by the existing server deadline and renewal contract. Persist a
renewed token only if the current registry entry, destination and generation
still match. Observe backend expiry and previous-token overlap. Read retries
can reacquire an authenticated session. A possibly dispatched write uses its
original operation receipt, never automatic replay as a side effect of renewal.
Typed invalid-session, invalid credentials, unavailable Keychain, network
failure, and access denial have separate states. Retry uses the pinned context;
session rejection exposes **Sign in again**. Other accounts and This Mac remain
available during recovery.

Disconnect withdraws access, invalidates in-flight results and removes the
selection immediately. Server removal confirms the target and applies this
operation to its accounts. Persist the withdrawal so an in-flight renewal or
an interrupted secret deletion cannot recreate an entry. Also delete its
Keychain credential. If deletion fails locally, retain only what is necessary
to retry that deletion without granting access. A one-shot, bounded `Logout`
may use the credential already obtained for removal against the verified origin.
An unreachable server cannot delay local removal. Drop the in-memory credential
after the attempt and treat remote revocation as unconfirmed without a success
response. Never issue Agent deletion or Stop as part of account removal. If
the selected context is removed, select This Mac.

## Shared desktop workflows

One desktop React shell owns the context picker, workspace selection, Agent
list, creation, Chat and settings. Reuse the shared UI and Chat packages and the
approved visual structure. The desktop controllers receive a typed context
interface with an implementation backed by Standalone commands or native Client
calls. Capabilities describe which environment, configuration and file actions
the actual owner can perform. Core interaction and recovery logic lives in the
shared workflow. The Client implementation adds only the remote account and
workspace context and server-specific capability mapping.

Pass the originating mode, installation, account, Team and Agent identity as
applicable through every read, draft, cursor, attachment reservation, mutation
and receipt. Use a selection generation for UI effects. Clear visible scoped
data on selection changes and cancel obsolete reads. Late completions may only
affect the initiating operation under its exact identity and generation, and
cannot replace the active selection's results. A switch does not cancel a
dispatched Agent action. Returning to a scope uses its saved workspace
selection if it still has access and reacquires current owner evidence. An empty
list, revoked workspace access and a failed read are separate outcomes. The app
does not need a remote connection to open This Mac, and local startup failure
does not prevent a saved remote context from being selected.

Remote workspace and Agent entry points use `TeamManagement.ListTeams` and
`GetTeam`, then owner-scoped `Agents.List` and `GetInTeam`. The selected
account and Team context are checked by the server. The creation flow reuses
the profile, model connection and save interactions. A remote environment step
uses `ProviderCatalog.List` and the chosen environment's existing creation
authorization. Standalone has its implicit Mac environment. The remote model
connection adapter uses `Authentications` for eligible records, device
registration, and API-key registration. Credentials for the model belong to
the selected execution owner. Use `Agents.Create`, `CreationResult`, and the
authentication request or device status result under the initiating scope.
Keep an accepted save accepted if the subsequent list read fails. Reconcile an
uncertain outcome before prompting a person to initiate a different request.

Use the same Chat view, transcript and record controllers, composer, Activity,
History, settings and recovery presentation. The remote adapter maps existing
receipt-message and record reads, input and answer operations, live requests,
Stop, and model or supply changes to the owning Client services. Apply each
operation to its current conversation, responder or work identity and observe
its receipt after a delivery failure. Use the hosted owner's current readiness
and recovery capabilities to decide whether a retained input can retry or
resume. The local Resume control retains its local Connector semantics.
Opening a remote transcript is read-only. A remote context switch, window
close, transport failure or app Quit never issues remote Stop or controls a
remote Computer's lifetime. Local window and termination behavior continue
under the current Standalone lifecycle.

For settings, show the latest effective system prompt, server-saved model and
supply, and applied harness observations when available. Limit controls to the
current owner's authority. The Mac Codex source selection stays in its
installation scope. The connected context reports the remote owner's setup
and only changes settings exposed by that owner.

Use the native picker and save/open actions in both contexts. For remote send,
the host streams selected bytes to `ChatAttachmentUpload.Upload` and attaches
the exact returned reservation to `SubmitAttachedInput` under the same owner.
Download previews and originals through the authorized `ReadPreview` and
`ReadOriginal` calls; identify files using the retained message or input
evidence. Stage returned originals in a private or user-selected location for
native open or save. Never interpret a remote reference as a Mac workspace
path. Keep the selected files on failure and reconcile uncertain send by
receipt. Report unavailable attachment service or originals explicitly;
attachment capability depends on hosted storage, admission and execution
prerequisites.

## Window and toolbar

Use one upper safe-area height and vertical control center. The AppKit host
resolves the standard controls in window coordinates and uses their center as
the alignment reference. Keep the window controls and one accessible sidebar
toggle anchored to the window through layout changes. Navigation separators
start below the safe area. When expanded, the left upper background covers
the rail and Agent sidebar. When collapsed, the main upper material fills the
window width, the left cover fades away, and the rail surface fades to canvas.
The rail stays hit-testable. The main upper region has no divider, accepts an
optional compact title, and otherwise leaves the area visually empty.

On the AppKit main thread, compose the scoped main material with
`NSGlassEffectView` on macOS 26 and later and translucent
`NSVisualEffectView` on macOS 14 and 15. Place the cover and controls above that
material. Give native decoration only the upper-band footprint and keep
controls, dragging and scrolling usable. Update native and WebView geometry
from the same layout state in logical window coordinates and use the approved
timing for both fades. Observe system appearance, reduced transparency and
reduced motion. Reduced motion applies the target state immediately. Validate
the actual AppKit and WebView layering, hit testing and aligned control centers
in the installed application.

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| Local-only startup and Agent-ID-only selection and pending-send keys in the desktop shell | M6, M8 | Shared context selection and owner-scoped operation state | Replace in the desktop shell when both adapters are exercised. Preserve the local stored installation and existing lifecycle. | Desktop context-switch journeys with matching fixture IDs prove no stale list, draft or receipt crossover. Check that shared maps and effects require scope. |
| Direct Standalone singleton calls from equivalent desktop Agent and Chat controllers | M6, M7, M8 | Shared controllers with injected, context-bound operations | Move direct calls behind the Standalone adapter. Preserve native commands used by that adapter. | Run the same Agent and Chat journeys for both contexts. Confirm presentation and shared controller entry points have no local-only command calls. |
| Desktop WebView header as the sole material and control-positioning owner | M9 | Scoped AppKit material and window geometry with a synchronized WebView shell | Replace only the affected header render and geometry code. Retain the static approved snapshots as design references. | Native screenshots and layout measurements show one set of controls, no double material, and correct safe-area separation. |

There is no migration of existing Standalone data, hosted domain schemas,
browser sessions or generated wire contracts. The connection registry is new
local state. Roll out the public descriptor and Client route before connecting
the desktop. Earlier builds ignore remote metadata. A missing or incompatible
descriptor prevents adding a new connection and preserves saved entries.
Rolling back publication changes affects only the remote path; the desktop
keeps local data and separately verifies each reachable remote context.

Report typed discovery, credential, capability, storage and transport failures
at their owning boundary. Diagnostic evidence records the safe stage, status,
duration and operation identity where appropriate. Exclude passwords, tokens,
model secrets, user content and private addresses from diagnostic output.

## Test Strategy

| Requirements | Primary verification | Fixture or evidence |
| --- | --- | --- |
| REQ-1, REQ-2 | Fresh local app, successful add, unsupported/malformed descriptor, TLS or route failure, Client-only probe, cancel and retry | Actual discovery route, disposable loopback server, and controlled negative endpoints. Assert sign-in is unreachable before successful validation and that validation has no credentials. |
| REQ-3, REQ-4, REQ-5 | Two accounts on one installation and an additional installation, reopen, switch workspaces, expire/renew, rename, offline disconnect and remove | Isolated accounts and negative authorization cases; delayed selected-context results and colliding fixture IDs; native registry and Keychain failure tests. |
| REQ-6 | Expanded and collapsed snapshots and reduced motion, native resize, system appearance, keyboard access, control positioning and hit testing | Desktop Playwright plus installed macOS at both material tiers. Measure stationary centers and screenshot material over scrolled content. |
| REQ-7 | Create and reopen a remote Agent with existing eligible execution, in-place model connection, no provider and denied cases, uncertain save recovery | Real Client RPC with disposable runtime and deterministic authentication; test both device and API-key paths without real secrets. |
| REQ-8 | Same desktop Chat journey in both contexts, including reply, request, Activity, History, settings, Stop and file transfer | Separate server and Mac execution owners, deterministic harness and qualified hosted attachment storage. Verify exact file content and ownership. Confirm remote execution continues after switching and quitting. |

Use desktop Playwright for shell and shared interaction tests. Extend the
existing packaged server lane to exercise real hosted Client behavior and
use a loopback RPC fixture in the native macOS lane for desktop transport and
session behavior. Reuse `testenv/chapchoo` for isolated installations, owner
credentials, execution and storage fixture setup. Run the complete desktop
journey from an installed signed macOS build with an independently running
loopback Chapchoo server and the hosted execution and storage fixtures.
Pin runtime and fixture versions and capture safe prerequisite evidence such
as server version, topology, OS, signing state and capability outcomes. Use
synthetic accounts and model credentials; provision them through the fixture
and keep them out of screenshots and logs. A complete run records per-journey
assertions, native screenshots where relevant, and an evidence summary
identifying each environment. Missing prerequisites fail the deterministic
lane. An explicitly optional real-provider smoke may skip for missing opt-in
or unavailable secret and must identify the skipped check. Once started, it
fails on an unmet assertion.

Keep required CI on the existing reusable checks. Exercise the remote path
with the existing packaged local-server fixture instead of adding a duplicate
packaging gate. Record the user-accepted elapsed-time target of 10 minutes
and limit of 15 minutes when measuring CI impact. Use the repository's
on-demand macOS packaging job for artifact verification. Install and exercise
a signed build before release; browser evidence cannot verify AppKit or real
Keychain continuity.

## Feasibility and rollout

| Requirements | Finding | Evidence and remaining verification |
| --- | --- | --- |
| REQ-1, REQ-4 | Feasible | The desktop shell already separates local navigation and Chat presentation. Owner-scoped Agent entry points and exact Team reads already exist. The shared context boundary replaces bare local IDs and verifies stale completions. |
| REQ-2 | Feasible | The General app owns mounted HTTP routes. The Client group registers `TeamManagement` while Admin uses a distinct workspace service. An absent bearer yields the typed invalid-session result before workspace access. The new descriptor and operator route still need an integrated test. |
| REQ-3, REQ-5 | Feasible | Account RPCs provide ID, session token, deadlines, renewal and revocation. The macOS host already uses native Keychain. Storage ordering will be validated through interrupted-save and offline removal tests with isolated credentials. |
| REQ-6 | Conditional | Approved static replays cover shell geometry and fades. An AppKit typecheck targeting macOS 14 compiled the availability-gated Glass and blur views and native control coordinate conversion. Actual layered material, accessibility and input routing depend on verification in the packaged WebView host on both tiers. |
| REQ-7 | Feasible | Provider choices, private Agent creation and scoped authentication/result RPCs are already used by General Web. The integration fixture must provision an eligible environment and exercise both registration paths and lost replies. |
| REQ-8 | Conditional | Existing owner conversation, attachment and harness capabilities cover the corresponding actions. Full acceptance requires one independently running server with qualified runtime, authentication and hosted attachment prerequisites, alongside the Mac. When an owner lacks a capability, its presentation explains why. |

Deliver publication and remote session plumbing first, then the shared context
and navigation, shared Agent and Chat workflows, and native toolbar and
end-to-end verification. Enable the Client entry point only with the complete
approved functionality. Update the living deployment, account and conversation
Specs when the new paths are implemented and verified. Record actual capability
limitations and release evidence there rather than treating this Design as
current behavior.

## Design Approval

- Mode: Collaborative.
- Decision owner: requester.
- Approved on: 2026-12-09 KST.
- Approved revision: `1`.
- Approved authority IDs: `M1`, `M2`, `M3`, `M4`, `M5`, `M6`, `M7`, `M8`, `M9`.
- Material scope: verified Client destinations, operator-owned publication,
  installation and account identity, Keychain sessions, explicit offline
  removal, shared desktop Agent and Chat, and the approved native materials.
