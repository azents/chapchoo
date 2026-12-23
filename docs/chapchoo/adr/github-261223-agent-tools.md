---
title: "GitHub Tools for Agents Decisions"
created: 2026-12-23
document_role: primary
document_type: adr
snapshot_id: github-261223
tags: [github, agents, tools, architecture]
---

# GitHub Tools for Agents Decisions

Authority is [github-261223/REQ](../requirements/github-261223-agent-tools.md),
confirmed on 2026-12-23. The research baseline is `bae7586a`. The requester
owns material decisions in collaborative mode. The entries below identify
questions for review. Accepted decisions will be recorded separately.

## Fixed boundaries

- Preserve [private Agent ownership](../spec/domain/agent-ownership.md).
  Team app registration supports separate member authorizations. A personal
  connection is reusable by its owner. Each bot connection belongs to one
  Agent even if the same GitHub App is used elsewhere.
- Use GitHub's effective token grant. Keep the optional Git and GitHub CLI
  settings independent and off by default. Preserve unrelated host settings.
- Keep existing [managed tool approval](../spec/domain/server-tools.md#authority-and-publication)
  semantics and the existing work status panel. Only show verified request
  details. An uncertain write cannot be retried automatically.
- Support the three clients and self-hosted installations without a
  Chapchoo-operated GitHub App or a new authentication relay.

## Material decision map

| Candidate | Question | Requirements | Initial state |
| --- | --- | --- | --- |
| D1 | How does a member complete GitHub App sign-in across deployments? | 1, 2, 3 | Current |
| D2 | How are shared app registrations, individual grants and Agent selections related, replaced and invalidated? | 1, 2, 3 | Pending |
| D3 | When are narrowed credentials issued, renewed and retired across consumers? | 1, 3, 4, 7 | Pending |
| D4 | Where does GitHub MCP run and which provider contract works for each identity? | 2, 3, 4 | Pending |
| D5 | How do Git and GitHub CLI receive effective access and commit identity on shared and dedicated Computers? | 2, 3, 4 | Pending |
| D6 | What evidence ties service, actor, action and preview to a live approval and its history? | 2, 5, 6 | Pending |
| D7 | What survives an interrupted write and what evidence can settle it without replay? | 5, 7 | Pending |

Cross-client contracts, migrations, failure handling and verification belong
to the affected decisions. Local naming, file layout and fixture organization
remain implementation details.

## Sign-in evidence for D1

This choice affects personal and Team GitHub App user authorization. PAT
registration and installation authentication have separate entry points.

- **Device authorization across clients.** The user enters a one-time code
  on GitHub. The registrant enables device flow on the GitHub App. No return
  route to the installation is required. Existing [device authorization](../spec/domain/backend-authentication.md#explicit-device-acquisition)
  and the [Web](../../../typescript/apps/web/src/shared/server/authentications.ts),
  [desktop](../../../typescript/apps/desktop/src/clientAgents.ts) and
  [iOS](../../../swift/apps/chapchoo-ios/Sources/Features/Agents/AgentAPI.swift)
  clients demonstrate pending, cancellation and expiry handling for a different provider.
- **Browser return where supported, device authorization elsewhere.**
  A hosted installation with a registered callback can return the browser
  directly after consent. This removes code entry there and requires a
  second flow with its own session binding, callback registration and recovery.
  Standalone and paired devices can retain device authorization.

GitHub documents [user authorization](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-a-user-access-token-for-a-github-app)
and [callback registration](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/about-the-user-authorization-callback-url).
Choosing device authorization does not eliminate the app secret required to
[create a scoped user token](https://docs.github.com/en/rest/apps/apps#create-a-scoped-access-token).

## Implementation evidence for the remaining questions

These are baseline observations and proof obligations. They do not select an option.

- **D2.** The [current client contract](../../../proto/chapchoo/computers.proto)
  supports only generic MCP settings. The [Web list reader](../../../typescript/packages/web-core/src/computer.ts)
  rejects an item with no MCP endpoint. Introducing a second kind in the same
  list requires compatibility coverage. [Saved integration changes](../../../rust/crates/persistence/src/computers/integrations.rs)
  already bind a request to an owner and an Agent. A personal grant used by
  two Agents must survive removal of one selection. Test Team departure
  separately from deleting an Agent, rotating an app secret and replacing a grant.
- **D3.** [GitHub installation tokens](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-an-installation-access-token-for-a-github-app)
  expire after an hour. A [scoped user token](https://docs.github.com/en/rest/apps/apps#create-a-scoped-access-token)
  targets one owner. Keep owner boundaries explicit when comparing grants.
  Test concurrent consumers, stale refresh completion after disconnect,
  and renewal after the upstream grant shrinks. A renewal must never restore
  removed access or use a broader credential as a fallback.
- **D4.** The [current outbound client](../../../rust/crates/service/src/external_mcp.rs)
  requests discovery for revision `2026-07-28`. The
  [earlier negotiation decision](mcp-261127-remote-tool-compatibility.md)
  alone is insufficient evidence of runtime compatibility.
  [GitHub's host integration guidance](https://github.com/github/github-mcp-server/blob/main/docs/host-integration.md)
  describes authorization. A working PAT does not establish compatibility
  with narrowed user credentials or installation tokens. Verify discovery,
  tool listing, invocation and readable results for each identity.
- **D5.** [Native launch](../../../rust/crates/harness/src/storage.rs) clears
  inherited environment variables and sets private home and configuration
  paths. [Git credential helpers](https://git-scm.com/docs/gitcredentials),
  [commit identity](https://git-scm.com/docs/git-commit) and
  [GitHub CLI environment](https://cli.github.com/manual/gh_help_environment)
  are separate concerns. Verify all four opt-in combinations on the same
  host, including two concurrent Agents and an unchanged host profile.
  Private configuration paths alone do not establish same-user process isolation.
- **D6.** [Managed tool names](../spec/domain/server-tools.md#authority-and-publication)
  are Agent-local. Current [approval normalization](../../../rust/crates/service/src/conversation/normalize/app_server.rs)
  publishes a tool title, optional message and decisions. An account, PR and
  exact comment body require stronger evidence. Exercise two simultaneous
  same-tool requests, stale responses and connection replacement during a prompt.
- **D7.** [External invocation](../../../rust/crates/service/src/external_mcp/invocation.rs)
  distinguishes a rejection before dispatch from a possible dispatch with
  an unverified result. Simulate a lost response after GitHub accepts a
  comment, cancellation after dispatch and two similar existing comments.
  Verify that checking makes zero additional writes and that ambiguous
  matches remain unconfirmed.

## Accepted decisions

### D1. Use GitHub device authorization across clients

Accepted by the requester on 2026-12-23. Reference `github-261223/ADR-D1`
covers `github-261223/REQ-1`, `github-261223/REQ-2` and `github-261223/REQ-3`.

Web, macOS and iOS use the same device authorization flow for personal and
Team GitHub App user sign-in. The member opens GitHub, enters the one-time
code and authorizes their own account. The app registration must have device
flow enabled. This works for standalone and hosted installations without a
per-installation browser callback or separate relay. We accept code entry on
Web to keep one flow across deployment modes. The alternative browser return
would save that step on configured installations but require a second callback
and recovery path.

This decision covers sign-in only. PAT and bot registration remain separate.
Successful sign-in does not grant an Agent access on its own. The effective
repository and permission selection still applies before use.

Decision progress after D1: D1 accepted, D2 current, D3–D7 pending.

### Reauthorization options for D2 (pending)

Consider a member who used one saved GitHub App sign-in for two Agents.
An expired sign-in needs a new device authorization. Both options keep
repository scope, permissions, Git and GitHub CLI selections on each Agent.
The Team shares only its app registration. Neither option changes PAT
replacement or installation authentication.

- **Keep the saved sign-in and renew it once.** Revalidate the same Chapchoo
  owner, registration and GitHub account before publishing the replacement.
  Referencing Agents can recover without individual confirmations. This
  centralizes recovery and requires checking each Agent's original grant
  against the new authorization before it can resume use.
- **Pin each selection to its authorized revision.** A new sign-in becomes
  available for explicit adoption per Agent. This permits staged recovery
  and requires an extra action for each Agent still on the expired revision.

The [existing device authorization store](../../../rust/crates/persistence/src/external_auth/device.rs)
tracks both a target and its expected revision. The
[Agent integration tests](../../../rust/crates/persistence/src/computers/integrations/tests.rs)
cover owner checks and request replay. Neither implements GitHub account
matching. Exercise account mismatch, loss of one repository and a disconnect
that races with sign-in. A completed sign-in must never reconnect a detached
Agent, widen access or resubmit a write.

### D2. Renew one saved user authorization for all its current selections

Accepted by the requester on 2026-12-23. Reference `github-261223/ADR-D2`
covers `github-261223/REQ-1`, `github-261223/REQ-2`, `github-261223/REQ-3`
and the reauthentication portion of `github-261223/REQ-7`.

Keep the saved GitHub App sign-in identity across reauthorization. Verify
the initiating Chapchoo owner, the same app registration and the stable
GitHub user identity against that exact saved connection. Recheck current
authority and the expected version at completion. A different account,
missing proof, failed attempt or stale completion cannot replace the grant.
Separate saved connections remain distinct even if their account names match.

One successful sign-in restores eligibility for all Agents still referencing
that connection. This avoids requiring the owner to adopt the renewed sign-in
on every Agent. Each Agent keeps its existing repositories, permission levels
and Computer options. Revalidate them against current upstream access before
use. If one selection can no longer be satisfied, keep that selection blocked
without preventing independent eligible selections from recovering. No
automatic resubmission of interrupted writes follows reauthorization.

An explicit account switch or disconnect changes only the selected Agent's
binding. A late renewal cannot resurrect it. Sharing an app registration
does not share a member's sign-in with other members. PAT replacement and
Agent-owned bot connections remain outside this shared renewal decision.

Decision progress after D2: D1–D2 accepted, D3 current, D4–D7 pending.

## Renewal evidence and alternatives for D3

GitHub distinguishes [rotating a user's authorization](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/refreshing-user-access-tokens)
from issuing an Agent's restricted user token or an installation token.
Using a refresh token invalidates the previous user access and refresh
tokens. Two Agents sharing a sign-in must coordinate rotation of that
authorization. Their effective credentials must still respect their own
repositories and permissions. Never infer a restricted token's lifetime
from the parent. A PAT offers no automatic OAuth refresh.

[Existing refresh admission](../../../rust/crates/persistence/src/external_auth/refresh.rs)
and [concurrency tests](../../../rust/crates/service/src/authentication/tests/refresh.rs)
show how Chapchoo handles a lost response and a cancelled waiter for a
different provider. GitHub needs its own proof for concurrent use, a lost
rotation response and publication after disconnect. A failed or ambiguous
rotation must not trigger a write retry or broader credential substitution.

After initial scope validation, two timing choices remain:

- **On demand.** Check eligibility before use, reuse a valid credential
  when appropriate and renew if needed. The first operation after an idle
  period can wait for issuance. There is no idle renewal work.
- **In advance while active.** Renew expiring credentials during active
  work, retaining a check on use. This can reduce latency on a later call.
  It adds scheduled work, requires a definition of activity and may rotate
  credentials even if the next operation never happens.

### D3. Renew eligible credentials on demand before use

Accepted by the requester on 2026-12-23. Reference `github-261223/ADR-D3`
covers `github-261223/REQ-1`, `github-261223/REQ-3`, `github-261223/REQ-4`
and `github-261223/REQ-7`.

Validate the selected access when saving the connection. Before a consumer
uses it, recheck the current binding and access. Reuse a valid credential
within that exact scope. Renew or issue a replacement only when needed for
use. Concurrent consumers share one renewal for the same authorization
and revision. Agent-specific issuance retains the selected permissions and
repositories. Discard stale results after replacement or disconnect.

Accept possible latency on first use after an idle period. No scheduled
renewal runs while idle or merely because an Agent has active work. PATs
remain outside automatic renewal. If renewal requires a new sign-in, D2
governs recovery. Renewal never resubmits an earlier write.

Decision progress after D3: D1–D3 accepted, D4 current, D5–D7 pending.

## Deployment options and compatibility evidence for D4

The reference implementation resolves PAT, GitHub App user and installation
credentials separately and addresses the same GitHub-operated remote MCP
endpoint at `https://api.githubcopilot.com/mcp/` with a bearer credential.
Its Streamable HTTP client initializes a session and requests a tool list.
This establishes a precedent for routing. It does not certify Chapchoo's
credentials, handshake or end-to-end behavior.

- **Recommended, GitHub-operated MCP.** Reuse Chapchoo's authenticated
  Connector and Control path. Control connects to the fixed remote service
  using the Agent's effective grant. This avoids packaging an MCP executable
  or having the operator deploy an additional service. Availability and
  protocol compatibility depend on the remote service.
- **Locally managed official MCP executable.** Running the official server
  alongside the Chapchoo backend gives the installation control of its
  version, at the cost of packaging, process supervision, credential
  isolation and upgrades for each supported deployment.

The [current client](../../../rust/crates/service/src/external_mcp.rs) uses
`server/discover`. Check discovery and initialization interoperability
before choosing any protocol change. Separately verify PAT, scoped user and
installation credentials by listing tools and exercising representative
calls. Never change destination, widen a grant or repeat a possibly dispatched
write to compensate for a failure. Keep Git and CLI delivery in D5.

### D4. Use GitHub's official remote MCP service through Chapchoo Control

Accepted by the requester on 2026-12-23. Reference `github-261223/ADR-D4`
covers `github-261223/REQ-2`, `github-261223/REQ-3` and `github-261223/REQ-4`.

Reuse the managed MCP path from the Agent through the Connector to Control.
Control addresses `https://api.githubcopilot.com/mcp/` and authenticates
with the effective bearer credential for that Agent under D3. PAT, GitHub
App user and installation identities use the same endpoint. This keeps
upstream MCP credentials on the server and avoids packaging and operating
a separate GitHub MCP executable. Git and GitHub CLI opt-ins remain separate.

Remote availability is a dependency. Verify the protocol handshake, tool
listing and invocation for each credential type before claiming compatibility.
If negotiation fails, report the integration failure without changing the
endpoint or grant, replaying a write or disrupting independent Chat work.

Decision progress after D4: D1–D4 accepted, D5 current, D6–D7 pending.

## Scope amendment before D5. One Computer opt-in

On 2026-12-23 the requester amended
[github-261223/REQ-4](../requirements/github-261223-agent-tools.md#req-4-use-connected-tools-on-the-computer).
This supersedes the initial independent-switch assumption, the four-combination
test plan, and references to separate Git and GitHub CLI selections in D2 and
D4. Their reauthorization and remote MCP decisions continue unchanged.

One default-off setting controls Computer authentication for an Agent. In the
off state only the managed MCP path receives the connection's authority. In
the on state Git and GitHub CLI use the same effective grant. Other programs
executed by the Agent may also use that credential. Make this visible before
saving. Test both states, concurrent Agents, preservation of the host profile
and changes while work is running. D5 still determines delivery and attribution.

## Computer delivery options for D5

The confirmed switch controls whether Chapchoo provides the Agent's GitHub
credential to its Computer. The reference runtime sets both `GH_TOKEN` and
`GITHUB_TOKEN`, and its Git helper reads the same environment. This couples
the tools and exposes the value to programs inheriting that environment.
A one-time export at native startup also cannot renew an expired token for
later commands under D3.

For the managed command path, consider a Git HTTPS credential helper for
GitHub and a launcher that supplies the effective credential to GitHub CLI
when invoked. The existing private profile permits Agent-local configuration.
New commit identity needs author and committer settings distinct from HTTPS
authentication. Preserve original authors on existing commits. Protect the
owner's machine-wide configuration and keep the raw credential out of URLs,
arguments and durable Git configuration.

- **Ask Control at each credential request.** The Computer keeps no reusable
  credential cache. Control can reuse a valid effective token under D3.
  A hosted Computer pays a round trip per request and cannot obtain the
  credential while disconnected. The next request observes a disconnect
  or account change without waiting for cache eviction.
- **Also cache in execution memory under a bounded authorization lease.**
  Repeated lookups can stay local while the grant and execution remain
  current. This requires expiry, invalidation on disconnect or replacement,
  separate keys per Agent and grant, and coordination with Control to
  satisfy D3 before use. A stale lease cannot justify continued access.

Neither option can recover a token already handed to a running process.
Test that disabling the switch stops new delivery and preserves MCP use.

### D5. Obtain each Computer credential from Control without a Computer cache

Accepted by the requester on 2026-12-23. Reference `github-261223/ADR-D5`
covers `github-261223/REQ-2`, `github-261223/REQ-3` and amended
`github-261223/REQ-4`.

When the single Computer option is enabled, each managed Git HTTPS
credential request for GitHub and authenticated GitHub CLI launch obtains
the effective credential from Chapchoo Control. Control rechecks the
current Agent, execution, binding and opt-in before releasing the credential.
Control may reuse or renew a valid grant under D3. The Computer does not
retain a reusable token cache or put tokens in durable Git or CLI settings.
This costs a round trip per credential request and requires a live route.
If Control is unavailable, no saved host credential may substitute for the
selected identity on the managed path.

Use the Agent's own execution profile for Git credential lookup, CLI launch
and the author and committer defaults for newly authored commits. Preserve
existing authorship and host configuration. A changed binding, revoked grant
or disabled option applies to the next credential request. Disabling Computer
delivery preserves D4. Processes that already received a credential might
retain it until it expires or is revoked upstream.

Decision progress after D5: D1–D5 accepted, D6 current, D7 pending.

## Approval evidence and alternatives for D6

The [pinned Codex version](../../../rust/crates/harness/src/preparation.rs)
is 0.171.0. Its [approval construction](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/core/src/mcp_tool_call.rs#L1911-L1971)
uses template parameters when available and otherwise the call arguments.
It [adds parameters to request metadata](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/core/src/mcp_tool_call.rs#L2487-L2501)
under [separate structured and display keys](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/protocol/src/mcp_approval_meta.rs#L37-L42).
The [app-server form conversion](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/app-server-protocol/src/protocol/v2/mcp.rs#L883-L891)
forwards the metadata. This is source evidence, not a live GitHub trace.
[Current normalization](../../../rust/crates/service/src/conversation/normalize/app_server.rs)
omits the structured parameters from the permission projection.

For a recognized GitHub action, validate only the expected fields of the
specific approval's `_meta.tool_params` against the applied tool definition.
Resolve the service and actor from the same Agent's applied server mapping
and binding at that occurrence. A display label, adjacent event or current
profile cannot identify the original actor or body. A generic issue comment
may address an issue or a pull request. Show a PR label only with evidence
of the resource type. Preserve generic approval for insufficient preview
evidence. A stale responder or superseded binding cannot authorize a new
action. Existing [answer admission](../spec/domain/conversation-storage.md)
still binds the offered option to a live request.

Two ways to present consistent evidence across clients remain:

- **Persist a bounded, approved set of preview fields with the normalized
  request.** Capture the account, verified target and proposed content once.
  Readers and Full History can reproduce what the user saw after an account
  switch or renderer upgrade. This retains another copy of selected content
  alongside the existing protected capture.
- **Derive preview fields on authorized reads.** Retain a binding snapshot
  and the exact protected occurrence reference. Reconstruct the preview
  server-side from original evidence on each read. This avoids copying the
  body into another record and needs stable decoder versions and continued
  access to the original event. Missing evidence yields generic presentation.

Neither approach sends arbitrary raw metadata to clients. Verify parallel
comments on different targets, replaced connections, unrecognized parameter
shapes, incomplete bodies and replies from a second client. A preview is
never proof of publication.

### D6. Preserve the verified approval preview with its request

Accepted by the requester on 2026-12-23. Reference `github-261223/ADR-D6`
covers `github-261223/REQ-2`, `github-261223/REQ-5` and `github-261223/REQ-6`.

Store the verified fields shown to the owner with the normalized approval
request at its original occurrence. For comment previews this includes
the acting account, target and proposed body. Resolve service identity
from the applied Agent integration and validate the structured parameters
for that exact request. Omit unverified details and retain the general
approval when the preview cannot be supported. Do not copy arbitrary
provider metadata or credentials into the preview.

The live view and Full History use the same saved content across Web,
macOS and iOS, including after an account change or disconnection.
This accepts a second bounded copy of the displayed content under the
existing private conversation's access and retention rules. Rebuilding
from current settings or decoding the original event on every read could
change what a later reader sees. A saved preview neither reopens an old
request nor proves that an approved action was performed.

Decision progress after D6: D1–D6 accepted, D7 current.

## Write verification options for D7

The [external invocation contract](../../../proto/chapchoo/server_tools.proto)
has no persistent per-call identity or result lookup. The
[dispatch guard](../../../rust/crates/service/src/external_mcp/wire.rs)
protects one live call. The [current outcome classifier](../../../rust/crates/service/src/external_mcp/invocation.rs)
can distinguish a timeout before dispatch from a timeout after a possible
dispatch. Neither the in-memory guard nor a D6 approval proves an effect.

- **Record the attempt before dispatch, then settle it.** Control records
  a minimal identity and target for an authorized GitHub mutation before
  sending it. Record the verified outcome and resource reference when known.
  Recovery can find open attempts after a crash even without a delivered
  Chat result. This adds a storage dependency before the write. If admission
  cannot be recorded, do not send. A crash between recording and sending
  can leave an unconfirmed attempt even if nothing was sent.
- **Use existing Chat evidence and verify on demand.** Retain the existing
  dispatch guard and inspect captured inputs, results and permitted GitHub
  reads on request. Fewer synchronous writes are needed. Lost results can
  leave no durable evidence that a particular invocation was sent.

Both options prohibit automatic replay. Distinguish a saved, correlated
GitHub success that failed to reach Chat from a response that never reached
Control. A [comment identifier](https://docs.github.com/en/rest/issues/comments#get-an-issue-comment)
from the original successful result can support a direct verification read.
A [list of comments](https://docs.github.com/en/rest/issues/comments#list-issue-comments)
may contain identical text from the same account, including activity outside
Chapchoo. Content, actor and timing alone do not prove which invocation
created a comment. No matching result does not establish nonexecution.
Respect current access on every check, show uncertainty when evidence is
inconclusive and never alter the approved body to insert a tracking marker.

### D7. Verify uncertain writes from existing Chat evidence and GitHub reads

Accepted by the requester on 2026-12-23. Reference `github-261223/ADR-D7`
covers `github-261223/REQ-5` and `github-261223/REQ-7`.

Use only existing conversation records, including D6 previews, and authorized
read-only GitHub lookups for recovery. Keep the live dispatch guard. Do not
introduce a separate durable write-attempt record, result ledger or replay
queue. This avoids a new pre-dispatch storage dependency. The trade-off is
that a lost response or process crash can leave no evidence of which request
left the server. Do not infer dispatch or success from approval alone.

Show a confirmed result only when the captured outcome or a correlated
GitHub read identifies the effect of the original action. Link to the
verified resource where available. If evidence is missing, ambiguous or
inaccessible, keep the outcome unconfirmed. Verification and recovery
must never resubmit the action, including after reauthentication or restart.

Decision progress after D7: D1–D7 accepted by the requester. The single
Computer opt-in amendment applies. Approval of the complete Design is separate.

## Correction to D7. Settle the original action within its deadline

The requester selected the evidence sources in `github-261223/ADR-D7`.
This correction supersedes the earlier D7 outcome wording and its ambiguous
match test expectation. It implements the corrected
[github-261223/REQ-7](../requirements/github-261223-agent-tools.md#req-7-recover-without-duplicating-work)
under the [accepted work rule](../../../.claude/conventions/global/settle-accepted-work.md)
and [existing invocation contract](../spec/domain/server-tools.md#bounded-invocation-owner).
The decision to use existing conversation evidence and authorized GitHub
reads stands.

The owner retains started work and its capacity independently of the caller.
Within the original deadline the owner checks authoritative evidence of the
same action. Disconnect, cancellation of a waiter, recovery and restart cannot
extend that deadline. A verified effect succeeds. If the owner cannot establish
success, record failure with the verification cause and preserve the input.
A cancellation is conclusive only when it won before dispatch. Keep possible
external effects as evidence on the failure. A missing response authorizes
neither a claim of nonexecution nor another dispatch.

Offer the original target or connection repair as appropriate. A later read
is independent work. It can report what exists without rewriting the failed
invocation. Release independent work immediately. Keep authorization and
duplicate-effect checks for any further mutation. The same settlement rule
applies to connection changes, token renewal and Computer credential requests.
