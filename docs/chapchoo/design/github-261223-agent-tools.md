---
title: "GitHub Tools for Agents Design"
created: 2026-12-23
document_role: primary
document_type: design
snapshot_id: github-261223
tags: [github, agents, tools, architecture, chat]
---

# GitHub Tools for Agents Design

This proposal targets the repository at `bae7586a`. It connects an owner's
Agent to GitHub and follows an approved comment from selection through
execution to the result visible in Chat. It covers Web, macOS and iOS.
The [Requirements](../requirements/github-261223-agent-tools.md) and
[decisions](../adr/github-261223-agent-tools.md) govern the scope. Read D4
with the single Computer switch amendment and D7 with its
[settlement correction](../adr/github-261223-agent-tools.md#correction-to-d7-settle-the-original-action-within-its-deadline).

## Design Authority

- Design revision: `1`

| ID | Material design mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Owner-only Agent Tools selection, effective access and recovery on three clients | `github-261223/REQ-1`, `github-261223/REQ-3`, `github-261223/REQ-7` | required |
| M2 | Device sign-in, separate PAT and installation entry | `github-261223/REQ-2`, `github-261223/ADR-D1` | decided |
| M3 | Separate app registrations, owner grants and Agent bindings with revision-checked renewal | `github-261223/REQ-1`, `github-261223/REQ-2`, `github-261223/ADR-D2` | decided |
| M4 | Validate access at save and resolve exact credentials on demand | `github-261223/REQ-3`, `github-261223/REQ-4`, `github-261223/ADR-D3` | decided |
| M5 | Official GitHub remote MCP through Connector and Control | `github-261223/REQ-4`, `github-261223/ADR-D4` | decided |
| M6 | One opt-in for live Computer requests and commit attribution | `github-261223/REQ-2`, `github-261223/REQ-4`, `github-261223/ADR-D5` | decided |
| M7 | Existing progress and history with occurrence-bound approval evidence | `github-261223/REQ-5`, `github-261223/REQ-6`, `github-261223/ADR-D6` | decided |
| M8 | Verify the original action from retained conversation evidence and authorized reads, fail on exhausted proof | `github-261223/REQ-7`, `github-261223/ADR-D7`, [settlement](../../../.claude/conventions/global/settle-accepted-work.md), [failure meaning](../../../.claude/conventions/rust/outcome-and-error-meaning.md) | derived |
| M9 | Preserve live owner, applied target and responder checks across credential and approval changes | [Agent ownership](../spec/domain/agent-ownership.md), [server tools](../spec/domain/server-tools.md), [conversation storage](../spec/domain/conversation-storage.md), `github-261223/ADR-D2`, `github-261223/ADR-D5`, `github-261223/ADR-D6` | derived |

## Client and service boundaries

### M1. Configure and inspect

Use the existing Agent details → Tools surface. The
[current integration contract](../../../proto/chapchoo/computers.proto)
and [list decoder](../../../typescript/packages/web-core/src/computer.ts)
require MCP endpoint data. Keep their list restricted to generic MCP.
Add typed GitHub operations to the authenticated client boundary for
registration, device start/status/poll/cancel, account selection, scope
discovery, get/save/disconnect and recovery of management receipts. Regenerate
clients from Protobuf. Keep credential release on the component route.

Return a safe summary of actor, connection method, available selections,
saved access, currently usable access and the single Computer setting.
Show a change still awaiting application separately from a connection error.
Present repository and permission choices only for grants that support
them. Surface bundled consequences at selection time. A fixed grant links
to the provider for changes and offers replacement. A failed save preserves
the prior binding and editable non-secret input. Secret entry is write-only.
Return explicit failures for a failed lookup so an outage cannot look like
an empty account or repository list.

On Web, use the URL for the selected Agent and Tools view. Push primary
selection changes, server-render the resolved selection and hydrate that
same state. Keep drafts, device codes and automatic progress out of URLs.
Fetch provider details only where needed. Failure to load them leaves
unrelated Agent and Chat surfaces usable. Invalidate affected views after
mutation, including all consumers of a renewed connection. Share client
contracts through packages. macOS uses its existing client bridge. iOS
uses actor-isolated feature state and declarative native controls. Model
exclusive operation states with typed alternatives. Use localized actionable
copy, with English service errors and safe codes at the transport boundary.

### M2–M3. Ownership, persistence and replacement

Follow the [authentication lifecycle](../spec/domain/backend-authentication.md)
and [Agent management receipts](../../../rust/crates/persistence/src/computers/integrations.rs).
Keep service registration, authorization and use distinct.

| Owner | Authoritative data | Lifetime |
| --- | --- | --- |
| Personal owner or Team registration manager | GitHub App identity and encrypted registration material, scope and revision | Members initiate their own sign-in. Use the existing Owner and Manager checks for Team registration changes. |
| Chapchoo owner | Named personal PAT or individual sign-in bound to registration and immutable GitHub user ID, encrypted credentials and revision | Shared only by that owner's eligible Agents. Detaching an Agent preserves other selections. |
| Agent owner acting on one Agent | Bot installation identity and private material for that Agent, or a reference to an eligible personal authorization | Removing that bot binding retires its private material. Reusing the app for another Agent creates independent authority. |
| Agent | Selected integration, repositories by stable ID, permission levels, Computer opt-in and revision | One current selection. A disconnect or replacement invalidates old admission for this Agent. |

Start device authorization on the server for the authenticated member and
registration revision. Show the verification destination and short code only
to that member. Retain the private device credential server-side. Honor
provider polling intervals, slowdown, cancellation and expiry. Bound the
attempt by its original expiry across retries. A stale poll cannot install a
grant. Verify the returned account before saving. For reauthentication check
the exact original grant, owner, registration, GitHub user ID and expected
versions together. Reject an account mismatch. A deliberate account switch
changes only the selected Agent. Revalidate each remaining selection on use.

Use repository-owned database transactions to admit a scoped intent, perform
SDK work outside the transaction and atomically publish the validated result
and management receipt after rechecking authority and revisions. Bind replay
to the same authenticated operation and input fingerprint. A lost response
reads the existing receipt. Keep secret values out of receipts. Use current
encryption facilities and deployment-owned keys. No installation-wide GitHub
app, public callback or additional relay is required.

On Team departure or registration withdrawal, reject new use of affected
grants and fence late results. Apply existing owner deletion and Agent
cleanup ordering. Retire dependent credential material and derived access
with its owner. Preserve shared grants that still have authority and retain
historical previews with the private conversation. Never use a historical
record to recreate a binding.

## Authorization and execution

### M4. Effective credentials

Control resolves one validated snapshot for each use. Check current
membership, Agent, binding, registration, authorization revision and
requested resource scope. Derive eligible repositories and permission
levels from GitHub. Use one owner per scoped user token and one installation
per installation token. Reject an unsupported combination before save.
For a PAT use its actual rights and identify limits on what can be inspected.
Never represent a locally filtered catalog as a narrower token.

Validate by obtaining the selected effective access before publishing the
binding. Reuse an eligible credential only for its exact source revision,
Agent selection, target and effective permissions within its own validity.
Use the provider's scope and expiry evidence. A reduced or broader grant
fails the affected selection when the requested scope cannot be honored.
Disallow substitution of a parent grant. Keep the user refresh credential,
app secret and signing key in the server trust boundary.

Serialize rotation for the exact shared authorization and revision across
Control instances, following [refresh admission](../../../rust/crates/persistence/src/external_auth/refresh.rs).
Keep ownership through completion when an individual requester leaves.
Recheck the version before committing. Concurrent consumers reread the
winner and independently validate their scope. After a lost rotation
response check committed evidence within the original budget. If no valid
replacement can be established, fail the request, fence the spent credential
and offer sign-in. PAT replacement is explicit. Renew only on demand.

Use public methods of supported SDKs for device flow, identity, scope,
installation issuance, refresh, reads and MCP transport. Inventory coverage
and the SDK retry policy for each operation before enabling it. An uncovered
operation requires a documented gap and explicit approval under the
[SDK rule](../../../.claude/conventions/global/prefer-supported-external-service-sdks.md).
A credential failure affects only its consumers. Keep separate grants,
other tools and independently authorized work available.

### M5. Remote tools

Extend [catalog preparation and admission](../../../rust/crates/persistence/src/conversations/external_mcp.rs)
to resolve the GitHub binding as a managed integration alongside generic
MCP. Preserve the Agent-local reserved server slot and carry its applied
identity through the current preparation, execution, target and settings
checks. Reuse [ServerTools](../../../proto/chapchoo/server_tools.proto)
and [native supply](../spec/domain/agent-instructions.md). Adopt catalog
changes at supported launch or exact resume boundaries. Reject obsolete
admission immediately even if a running session still advertises old tools.

Control alone supplies the M4 bearer to the official remote MCP endpoint
selected in D4. Pin the destination, prohibit redirect-based credential
forwarding and keep existing outbound checks, catalog bounds and tool
schema validation. The Connector receives declarations and call results.
Use the existing [external protocol](../spec/domain/server-tools.md#external-mcp-protocol)
and [single dispatch guard](../../../rust/crates/service/src/external_mcp/wire.rs).
Prove discovery, listing, invocation and result decoding for each credential
class. A failed handshake makes GitHub unavailable and surfaces recovery
for this integration. A different protocol, endpoint or deployment mode
requires separate authority. Keep built-in tools and other providers usable.

### M6. Optional Computer access

The default-off Agent switch enables both managed Git HTTPS and GitHub CLI
access. Explain before saving that programs run by the Agent can also use
a released credential. Use the [native private profile](../../../rust/crates/harness/src/storage.rs)
and controlled command path. Derive workspace paths from current runtime
evidence. Host Git configuration, CLI accounts, keychain, shells and other
Agents' profiles remain untouched.

Use a profile-local Git credential helper for HTTPS on github.com and a
managed gh launcher. On each lookup or authenticated launch the Connector
requests a credential over its authenticated Control route. Verify the
actual local execution, Agent, current binding, destination and opt-in
before returning M4 access. Revalidate after issuance. Restrict local
delivery to the requesting execution. Keep credentials off the command
line, out of remotes, config, shared parent environments and durable caches.
The helper declines storage. Supply gh only in its child environment.
A failed request must not fall through to a host login. Recheck on the next
request even when the previous credential is still valid.

Use verified actor metadata for author and committer defaults on new commits.
Preserve authors on existing commits. Git metadata alone cannot prove the
authenticated actor. A stale profile cannot silently switch a running action
to a new account. Disabling delivery leaves MCP intact. Already delivered
tokens remain subject to upstream expiry or revocation. Private profiles
do not isolate hostile processes running under the same OS account.

## Chat, approvals and recovery

### M7 and M9. Bind evidence to the original occurrence

Use the existing work indicator and progress slot. Resolve GitHub branding
from the authenticated Agent's applied server mapping at the occurrence.
Keep individual tools in Full History and leave the work status layout
intact. Follow the actual [Codex prompting policy](../../../rust/crates/harness/src/runtime/app_server/tools.rs)
even for reads. Show an approval only for an actual outstanding request.

Extend [request normalization](../../../rust/crates/service/src/conversation/normalize/app_server.rs)
with a typed projection of the exact request's structured `_meta.tool_params`.
Check the applied tool definition, integration, actor, target type and ID,
repository and complete proposed text. Reject conflicting, unsupported,
truncated or unsafe preview data. Tool names, rendered parameters, adjacent
events and issue numbers alone cannot establish those facts. Where proof is
insufficient, use the ordinary approval and its original options.

Persist the verified fields with the normalized occurrence under existing
private access, size and retention limits. Preserve the displayed actor,
target and body across account replacement. Keep raw metadata out of client
responses. Resolve links only to verified GitHub destinations. A historical
preview has no response authority. Retain the live responder, offered option,
occurrence and single-answer admission checks. Reject stale bindings before
dispatch. Approval alone conveys no evidence of publication.

### M8. Settle every accepted action

Separate the user request, the Codex decision, the actual dispatch and the
GitHub effect. Control owns the [external invocation](../../../rust/crates/service/src/external_mcp/invocation.rs).
The conversation owner retains the user's input and publishes the result
through existing capture and Chat paths. A tool failure does not force
unrelated work in the conversation to fail.

| Evidence at the boundary | Owned result and next action |
| --- | --- |
| Rejected before admission, declined approval or cancellation proven before dispatch | Report the specific rejection, decline or cancellation. Preserve input. Correct access or start a fresh request when appropriate. |
| Successful original result or correlated authoritative read within budget | Record success once and show the verified resource and actor where available. Recover a lost Chat delivery from the saved result. |
| Explicit provider or tool failure | Record failure with its cause. Preserve the input and offer the relevant settings, sign-in or resource. |
| Possible dispatch with no proof of success by the deadline or loss of recoverable evidence | Record failure with a verification cause. Retain possible-effect evidence, original text and safe target. Offer to open the PR or inspect the draft. |

1. Bound admission, retain an owner and apply the original deadline from
   acceptance. Include authorization, dispatch and evidence checks in that
   budget. Respect the external invocation's existing 20-second upper bound
   and any earlier caller budget. Use monotonic time within a process.
   For recovered work derive remaining time only from trusted original
   acceptance and expiry evidence in existing records. Never infer it
   from a delayed capture, a preview or the time of recovery. Never start a fresh budget on
   reconnect, retry or restart. If no reliable remaining budget or recoverable
   action exists, fail the affected accepted work immediately.
2. Stop further dispatch when cancellation wins. After dispatch the SDK
   owner keeps the permit until physical completion, including cleanup.
   A lost waiter cannot release it. Finish the observable action within the
   deadline even if cleanup continues. Report cleanup failures separately
   without reversing a proven effect.
3. Use only existing private conversation records and authorized read-only
   GitHub access. Match the original source, occurrence, action and target.
   A returned resource ID can identify the effect. Identical text, actor and
   time, an empty search or a D6 preview cannot. If capture was lost, fail
   the enclosing accepted request with its retained input and reason.
   Never invent an invocation, dispatch time or success.
4. Preserve the existing failure classifier throughout transport, storage,
   Full History and all clients. An absent acknowledgement cannot prove
   nonexecution. Never automatically replay a possible write through the
   SDK, model recovery, reconnect, restart, sign-in or settings repair.
   A later explicit read reports current facts independently. A new write
   requires fresh intent, current authorization, duplicate-effect checks and
   any live Codex approval. No write-attempt ledger or replay queue is added.
5. Release independent work as soon as it is eligible. A dependent action
   needs proof of its prerequisite within its own deadline. Never hold an
   entire Agent, conversation or shared authorization for a failed comment.
   Apply these ownership and deadline rules to sign-in, saves, refresh and
   Computer requests as well. Preserve non-secret inputs and offer the next
   safe action at each failure boundary.

## Removal and Replacement

| Obsolete unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| Generic MCP-only assumption in preparation and call admission | `github-261223/REQ-4`, `github-261223/ADR-D4` | Resolve the selected kind under M4–M5. Retain existing generic readers and settings. | Control and Store, paired migrations, generated clients | Exercise both kinds together, including an older client reading its own list. Check slot reservations and the absence of GitHub secrets in generic results. |
| Loss of structured preview evidence for recognized requests | `github-261223/REQ-6`, `github-261223/ADR-D6` | M7 captured projection, general approval for incomplete evidence | Normalizer, history contract, renderers and fixtures | Compare simultaneous approvals, original history after replacement and legacy generic rows. |
| Superseded Computer settings and response-loss examples | Amended `github-261223/REQ-4` and `github-261223/REQ-7`, `github-261223/ADR-D5` and corrected `github-261223/ADR-D7` | M6 single opt-in and M8 terminal failure with preserved evidence | Design examples only | Exercise both switch positions and the failed-write recovery actions. |

Retain existing authentication, tool prompting, native capture, general
approval and receipt ownership. No deployed GitHub-specific store, worker,
configuration or second approval path was found to retire. Regenerate affected
bindings and replace affected examples with their owning change.

## Delivery and operations

1. Prove SDK coverage, credential compatibility and capture fidelity with
   isolated fixtures. Add typed contracts, paired forward migrations for
   SQLite and PostgreSQL, validation, authorization and cleanup. Preserve
   existing data, identities, reservations and historical records.
2. Implement Control, Connector and private profile support. Check current
   component capabilities before releasing authority. Older components keep
   their supported generic paths. Reject unsupported GitHub use explicitly.
3. Deliver the client surfaces and exercise the shared journeys. Roll back
   clients before removing component support. Fence admission, drain started
   work and preserve encrypted state and history. Refuse destructive schema
   rollback with dependent rows. Never resume a failed mutation on upgrade.
4. Update the owning Living Specs in the implementation change with schema
   keys, relationships, deletion actions, shared lifetimes, rollout constraints
   and tested behavior. Record provider prerequisites for self-hosted use.

At each handling boundary report an incident once. Use bounded English
classifications for admission, authentication, scope, transport, verification
and cleanup. Exclude tokens, device codes, private keys, headers, raw SDK
errors, command environments, tool arguments and bodies from diagnostics.
Use authorized history for private details. No Redis state, deployment-specific
build values or operator procedure is required to settle a call.

## Test Strategy

Use assembled-product E2E for the primary journeys. Run the browser scenarios
in [the E2E app](../../../typescript/apps/e2e/) and exercise corresponding
desktop and iOS client flows against the same contracts. Use
[testenv](../../../testenv/chapchoo/) for isolated processes, controlled
provider responses and restart prerequisites. Drive state through supported
UI, API, device and agent paths. Use synthetic identities and repositories.

| Representative journey | Required evidence |
| --- | --- |
| Owner signs in, selects access and opens the same Agent on another client | Saved actor, effective scope, one default-off switch, protected Team member data and usable Back/Forward navigation |
| Ask for review, answer the actual comment prompt once, inspect history | Progress, original actor, target and exact body, one provider write, correlated link and unchanged historical preview |
| Lose the response after dispatch and restart | One provider write, original deadline, failed tool with cause, preserved draft and working target link, independent work completes without a fresh write |
| Enable Computer use on a shared Mac and disconnect one Agent | Authenticated Git and gh use the selected actor and scope, new commit attribution, subsequent denial and unaffected host and second Agent |

Use contract and integration tests for permission combinations, PAT limits,
bot isolation, same-account refresh races, stale saves, cancellation on both
sides of dispatch, a failed rotation, deployment restart, ambiguous matches,
late success evidence, stale responders, preview redaction, unavailable MCP
and unavailable Computer access. Verify one rotation per shared revision,
no credential delivery after revocation, no duplicate dispatch during
recovery, bounded failure and progress by independent consumers. Run the
shared invariants on both databases and relevant native adapters. Synchronize
on provider barriers, accepted receipts, controlled time and observable UI.
Check localized recovery, focus, narrow widths and keyboard access.

Require deterministic suites in affected CI. Capture revision, adapter,
provider fixture mode, non-secret prerequisite availability, sanitized
operation counts, result class, deadline evidence and redacted UI output.
Keep credentialed GitHub probes separate. Skip them only when explicitly
disabled or missing an authorized disposable repository, app, account or
credential class. Report each skip and its coverage gap. Once enabled, fail
on incompatibility, unsafe scope, disclosure, duplicate effects or failed
cleanup. Require evidence per supported identity before release. A skipped
live test cannot certify provider compatibility.

## Authority and feasibility review

| Requirement | Mechanisms | Finding at the research baseline |
| --- | --- | --- |
| `github-261223/REQ-1` | M1–M3, M9 | Feasible. The generated client and Agent receipt paths can present separate GitHub state without exposing tokens in generic MCP rows. |
| `github-261223/REQ-2` | M2–M4, M6 | Conditional. Verify stable user and bot attribution for the real registration and provider token classes. |
| `github-261223/REQ-3` | M1, M3, M4 | Conditional. Prove public SDK issuance and effective access for eligible selections, including bundled rights. |
| `github-261223/REQ-4` | M4–M6, M9 | Conditional. Control currently requires discovery at `2026-07-28`. Verify the remote handshake and the managed Git and gh paths for each supported identity. |
| `github-261223/REQ-5` | M7–M9 | Feasible. Existing progress, capture and history give separate presentation and evidence boundaries. |
| `github-261223/REQ-6` | M7, M9 | Conditional. D6 identifies structured fields in the pinned Codex source. Verify real request shapes and use ordinary approval when proof is incomplete. |
| `github-261223/REQ-7` | M1, M3, M4, M8, M9 | Feasible with bounded failure. The invocation already distinguishes failure from proven nonexecution. Lost capture limits attribution and cannot justify replay. |

Each mechanism traces back through the authority table. M8 applies the
current failure contract to the selected evidence sources. M9 applies the
existing live identity checks to shared renewal, release and historical
previews. Local type names, module boundaries, fixtures and equivalent test
helpers remain implementation details. Unsupported SDK or protocol behavior
requires resolution before shipping the affected path.

## Design Approval

- Mode: Collaborative
- Decision owner: requester
- Approved on: 2026-12-23
- Approved Design revision: `1`
- Approved authority IDs: `M1`, `M2`, `M3`, `M4`, `M5`, `M6`, `M7`, `M8`, `M9`.
- Approved scope: GitHub connection, authorization and credential lifecycle,
  MCP and optional Computer authentication, three-client Chat and approval
  presentation, and bounded write recovery.
