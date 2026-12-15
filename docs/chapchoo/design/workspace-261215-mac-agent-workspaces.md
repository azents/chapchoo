---
title: "Mac Agent Workspaces Design"
created: 2026-12-15
updated: 2026-12-15
tags: [macos, desktop, agent-workspace]
document_role: primary
document_type: design
snapshot_id: workspace-261215
---

# Mac Agent Workspaces Design

- Snapshot `workspace-261215/DESIGN`
- [Requirements](../requirements/workspace-261215-mac-agent-workspaces.md) · [Decisions](../adr/workspace-261215-mac-agent-workspaces.md)
- Scope is the Mac supplying execution. This document describes proposed behavior.

## Design Authority

- Design revision: `2`

| ID | Material design mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | One configurable Mac root, scoped names and Finder actions | REQ-1, REQ-2, REQ-3 | required |
| M2 | Private durable catalog, identity reservations and directory pins | ADR-D1 | decided |
| M3 | Shared verified workspace handle for all Mac consumers, distinct private state | M1, M2, REQ-3, [native harness](../spec/domain/native-harness.md), [instruction publication](../spec/domain/agent-instructions.md) | derived |
| M4 | Immutable assignment digest with local physical checks | ADR-D2 | decided |
| M5 | Stable Mac original tokens with verified generation mappings | ADR-D3 | decided |
| M6 | Per-assignment drain and execution barriers | ADR-D4 | decided |
| M7 | Status, draft and receipt continuity across clients | REQ-5, ADR-D4 | required |
| M8 | Durable participant journal, verified copying and one catalog commit | ADR-D5 | decided |
| M9 | Missing-drive recovery, retained sources and forward restoration | REQ-4, REQ-6, ADR-D5 | required |
| M10 | Single incompatible development epoch, explicit reprovisioning | ADR-D6 | decided |
| M11 | Existing ownership, Mac continuity, retirement and receipt checks, unchanged dedicated storage | [Computer storage](../spec/domain/computer-storage.md), [native harness](../spec/domain/native-harness.md), [connected Chat](../spec/domain/conversation-web.md), REQ-1 | existing |

IDs in these tables use the `workspace-261215/` prefix. Internal helper names,
source file boundaries, equivalent SQL indexes and fixture labels are local
implementation choices. The root and its changes grant no new access rights.

## System boundaries and current gaps

```mermaid
flowchart LR
    Settings[Mac settings and creation] --> Host[Desktop workspace owner]
    Host --> Catalog[(Private Mac catalog)]
    Host --> Root[Verified active APFS root]
    Host --> Local[Standalone execution]
    Host --> Connected[Connected Mac host]
    Local --> Harness[NativeStorage and Codex]
    Connected --> Harness
    Connected -->|Assignment proof and maintenance| Server[Account server]
    Server -->|Scoped status and receipts| Clients[Web, desktop and iOS]
    Phone[Paired phone] -->|Relay| Local
```

Today the standalone preparer and desktop execution opener use
`NativeStorage::open_local_agent`. Connected hosting scopes private data
under a hash of installation address and account and reopens prepared storage
through `client/mac_host.rs`. Both assume the workspace is next to native state.
`harness/src/project.rs` independently opens that nested directory.
`connector/mac_identity.rs` checks against the application data volume.
The server stores an immutable directory witness. Releasing a Mac execution
can settle its pending receipts as errors. Changing the path accessor alone
would split working directories, break original reads and strand queued work.

**Ownership.** The Mac selects physical locations. The authenticated product
store owns Agents, Computer assignments, execution IDs, sessions, work,
receipts and access. The private catalog owns placement, current generation,
directory pins and physical original references. A server can pause its own
assignments only. Neither an account profile nor a remote request can choose
a host path. Nothing changes the workspace mount of dedicated runtimes.

## M1–M3. Placement and effective runtime

### Catalog and names

Keep one SQLite database under the private macOS application data directory
for this user, separate from the selected root and the standalone product DB.
Require private ownership and permissions for the database, journal and
parent. Serialize physical mutation with a process-exclusive catalog owner
and SQLite transactions with durable commits. Reconcile unfinished operations
before ordinary prepare, attach, resume or Finder access. Never hold a SQL
transaction across network, file copying or a native process wait.

| Record | Key and critical invariants |
| --- | --- |
| Root | Singleton selected absolute path, root pin, monotonic active generation, epoch. Resolve the default using the macOS user's home. Before first use allow a selected but unmaterialized root. |
| Namespace | Parent plus stable installation or account ID. Unique normalized component per parent, retained on disconnect. |
| Binding | Local installation and Agent ID, or verified installation fingerprint, authenticated account ID and Agent ID. Bind the expected Computer ID for hosted work. Unique component under parent, preparation request, state, secret for hosted work. |
| Placement | Binding and generation, exact component chain, pinned root, parent and workspace identities. Only the selected generation may execute. |
| Original | Binding, opaque token, relative components, generation, original file pin or confirmed missing. |
| Move | Unique move ID, old and candidate generations, pinned endpoints, expected participant set, per-participant intent/ack, phase, progress, verification evidence and terminal outcome. |

The installation fingerprint from `ClientInstallation.GetFingerprint` identifies
the installation behind the current authenticated connection. It is public
and supplies no account authority. Keep the existing installation-address
and account checks in the registry and Keychain. A changed fingerprint or
unexpected Computer under the same address cannot reuse the old binding.
Two aliases must not create two active hosts for one binding. Resolve only
through the existing authenticated ownership and continuity proof. Never
copy credentials because a server label matches.

Below the root use `agents/<agent>/workspace` locally and
`servers/<server>/accounts/<account>/agents/<agent>/workspace` for hosting.
Use the first server label, short account label and Agent display name.
Normalize Unicode, trim whitespace, replace separators, control characters
and unsafe dot components, use a readable role name for empty results.
Bound encoded component and total path lengths including suffixes. Reserve
the first available base, then `-2`, `-3` and so on by Unicode-normalized,
case-folded comparison and exclusive filesystem creation. Treat unexpected
entries as occupied. Never merge. Keep names across edits. Labels are
presentation data, including team and handle when disambiguation is needed.

### Creation, retry and use

1. Local preview is read-only. A canceled wizard leaves no reservation or
   directory. Remote-only environments omit the local section. Save first
   establishes the canonical Agent through existing idempotent create and
   creation-result handling. Resolve an uncertain request before reissuing it.
2. For pending standalone intents and hosted assignments, obtain the canonical
   profile under the current owner. Extend the owner-only assignment projection
   with team, display name and handle for recovery before READY. Resolve or
   reserve the same binding once under the catalog lock. Concurrent previews
   can converge on one candidate. Show the final allocated path after save.
3. Journal creation intent and prepare a private exclusive staging directory.
   Pin its identity durably before publishing by exclusive rename under its
   verified parent. An interrupted publish resumes only with the recorded
   identity. Unknown leftovers are never adopted or deleted. Persist the
   placement before reporting READY. Retry the same report after response
   loss. An already-ready assignment with missing local evidence must stop.
4. Open every component relative to a pinned directory descriptor with
   no-follow, ownership and type checks. Compare volume UUID, inode and birth
   time against recorded evidence. Check again before launch, publication,
   original reads and Finder reveal. Refuse redirects, replaced paths and
   escaping components. Validate the workspace volume itself with the packaged
   APFS helper. File organization has no same-user sandbox guarantee.
5. Pass one verified workspace descriptor, path and generation through the Mac
   storage constructor. Retain saved native home, state, auth, temp, captures,
   installation cache and instruction archive in private storage. Consumers
   hold a generation lease until completion. The process cwd, thread/start,
   thread/resume, tool staging, AGENTS.md read and atomic replacement and both
   attachment readers all consume the same placement. Maintain the existing
   original AGENTS.md archive, private descriptors and sync checks. Do not
   recreate the old nested workspace during native state setup.
6. Settings lists current inventory and opens the verified root or workspace.
   Agent details resolve the same binding. Use typed local Tauri operations
   for inventory, preview, reveal, folder selection, move review, confirm,
   progress, retry and locate. Use native selection, short-lived selection
   and review IDs, and recheck ownership, generation and reviewed set on
   confirmation. The renderer supplies no arbitrary path to open or move.
   Never expose these operations through Relay, remote RPC or other accounts.
   Keep account-scoped views filtered. Disconnection retains the reservation
   and files. A retired binding cannot be reused by a namesake.

## M4–M5. Stable authority across moves

### Mac execution

Issue a distinct random 32-byte secret per hosted binding using existing
secret primitives. Store it privately on the Mac, redact diagnostics and
use only the authenticated confidential native channel. Keep the existing Mac
continuity proof separate. Replace the old witness fields in
`FinishMacWorkspace` and `ReserveMacExecution` with new field numbers,
reserve retired tags and require the current Mac protocol epoch including
on create, assignment listing and release. Reject absent or unknown epochs
before mutation. A failed preparation can report failure without a secret.
No client-visible inventory or Agent response contains proof material.

Compute the server digest with domain separation and unambiguous framing
over epoch, installation fingerprint, account, Computer, Agent and secret.
Require the exact current logged-in owner, live membership, session,
assignment and Mac proof. First valid readiness installs the digest. A repeat
matches that digest or conflicts. A failed retry never demotes READY. Reserve
checks the digest, current session, expected prior execution, request ID and
barrier inside the existing serialized transition. A retired session or
delayed release cannot claim a successor. The Mac must verify the current
physical pin before presenting proof and before starting work. A copied
directory lacks that proof. Normal relocation does not update server digests.

### Original files

For Mac publication persist a random opaque original token before publishing.
Reuse it for an identical publication retry. Track the relative location and
exact APFS file identity privately under the owning binding. Preserve duplicate
file detection by physical identity within one publication. The server stores
a tagged Mac reference, never an absolute Mac path. Carry the binding's public
opaque reference and file token through publication, recovery, peer and
Control reads. Keep tokens separate from the execution secret. A token
alone grants no read.

Update `server_tools.AttachmentOriginal`, `control.OriginalLocation`, the
corresponding conversation/peer projections and domain types to distinguish
Mac references from existing dedicated-runtime locations. Handle the Mac
variant in both staged publication and delivery replay. Scope-check its
Computer kind. Replace the universal absolute-path predicate in
`conversations/work/attachment_publication.rs` and the SQL constraints from
migration 41 with mutually exclusive shapes. Require all legacy location
fields for dedicated runtimes and only the binding reference and token for
Mac. Retain immutable receipt, parent, uniqueness and scope constraints in
both dialects. Reject mixed shapes and mismatched replay payloads.

On authorized read, check owner, exact message and attachment, Computer,
Agent, binding and active generation before opening a regular file beneath
the pinned workspace. Check identity on the descriptor held for the whole
read. In-place edits remain readable. Confirmed absence or replacement
returns missing. Unavailable evidence remains unavailable. Previews have
independent authority. During relocation remap a token only when its verified
source is still that original and the destination copy verifies. Mark confirmed
missing references missing. Uncertain identity blocks the switch. No historical
receipt rewrite, basename search, content-only match or old-root retry.

## M6–M9. Moving a root

### Contract and ordering

Expose owner-scoped Begin, Inspect and End maintenance operations on the Mac
assignment service. Carry authenticated Mac proof, protocol epoch, move ID,
expected Computer and exact affected assignment set with expected executions.
Each installation receives only its own account's set. Return scoped phase
and blockers. Never include a path, unrelated account, key or move manifest.
Persist the operation, request fingerprint, expected identities, barrier
membership and terminal outcome in the product database. Use the same
transition semantics in standalone. Serialize against creation, attach,
replacement and input admission using the same ownership locks or SQLite
write transaction. An exact retry returns current state. Changed parameters
conflict. End is idempotent, cannot clear another move and records a terminal
ID even if Begin was delayed. Fence stale credentials. A renewed session
must prove the same current ownership to recover a move.

1. Review the active generation, inventory, account labels, bytes, endpoints
   and interruption. Reject changes since review. Preflight active work and
   pending approvals before any stop. Missing connectivity for a live hosted
   assignment blocks confirmation. Confirmed retired bindings remain reserved
   and are copied as dormant data without reactivation. Loss of connectivity
   alone cannot classify a binding as retired.
2. At confirmation freeze local membership and journal every participant
   before contacting the first. On each server compare the full current
   eligible assignment set to the reviewed set under lock. Close creation,
   reservation, new submissions and new background work for those assignments.
   Existing receipt recovery precedes the gate. Do not cancel approvals,
   existing delivery or control actions necessary to finish admitted work.
   Reject fresh attempts as maintenance without accepting a new receipt.
3. Drain accepted inputs in order on their original execution. Wait for
   final delivery observations, foreground completion, instruction updates,
   attachment grants, original readers and local generation leases. Do not
   infer non-delivery from a timeout. Require no pending claim, unresolved
   dispatch or native action before planned retirement. If work needs fresh
   input or delivery cannot be resolved, abort before copying. A crash while
   draining reconciles the original execution and receipt evidence first.
   Neither takeover nor ordinary release may silently settle pending inputs
   as part of relocation. Independent authority revocation still wins.
4. After all barriers acknowledge a drained set, retire exact runtime owners,
   require actual process exit and durable execution release. Pause host
   reconcile, startup recovery and new local placement while gated. Verify
   clearance before copying. The Mac holds no user work open while waiting
   for a filesystem mutation.
5. Publish scoped maintenance changes on existing account/Agent change paths.
   Computer projections expose planned maintenance for the current assignment.
   Desktop, web, iOS and paired access show it in the existing indicator,
   keep drafts and queued bubbles, and refresh state after reconnect.
   Keep ordinary offline and refusal behavior outside maintenance. Other
   Computers continue. Completion invalidates status and receipt reads.

### Recover an interrupted drain

Persist the original reservation request ID, original expected predecessor
(including absence), binding, generation and account session reference
privately **before** each hosted reservation. Record the returned execution
ID before dispatch. Reconcile a lost reply against the exact persisted request.
Never generate a fresh ID on a recovery attach or substitute the currently
observed execution for the original predecessor. During a drain allow only
recovery of an already accepted, still-current execution with the same live
account session, binding proof, assignment and request tuple. Require proof
that the former native process exited before reopening a process. Preserve
the existing dispatch grant and recover its receipt before considering any
delivery. Deny the fresh-reservation branch under the barrier, including
when the reply was lost. The terminal move record must distinguish release
already completed from a still-live execution.

Consult the catalog journal and product-store barriers before
`recover_owned_storage`, startup cleanup, `start_execution`, host reconcile,
quit or disconnect can replace or release an owner. For standalone, resume
a drain only against the exact existing local execution under the same
owner, using a fenced store operation to reopen that execution without
allocating a successor. A missing receipt, uncertain process exit, stale
session or conflicting execution keeps the move blocked until resolved.
An abort can reopen admission only after safe reconciliation. Never settle
or replay an ambiguous input to make the blocker disappear. Explicit
independent revocation still follows its existing terminal policy.

### Physical preparation and one commit

```mermaid
stateDiagram-v2
    [*] --> Reviewed
    Reviewed --> Gating: confirm and persist members
    Gating --> Drained: all admitted work resolved
    Drained --> Copying: all owners retired
    Copying --> Verified: pins and contents match
    Gating --> Aborted
    Drained --> Aborted
    Copying --> Aborted
    Verified --> Aborted: evidence changed
    Verified --> Committed: one catalog transaction
    Aborted --> Releasing: old generation
    Committed --> Releasing: new generation
    Releasing --> Complete: all terminal acknowledgements
```

- Require a writable owner-controlled APFS location qualified by the actual
  helper, sufficient capacity and private, non-redirected ancestors beneath
  the selected root. Reject the same directory, aliases and either ancestor
  relationship with sources, retained copies or private state. Check by
  opened ancestry. Reject unexpected contents and concurrent mutation.
  Preflight must handle roots with spaces, Unicode, long paths, read-only
  mounts and disabled ownership. The selected folder itself is the new root.
- Stage a unique private candidate beneath the verified destination. Inventory
  all owned workspace files, including hidden entries. Preserve regular file
  bytes, directory structure, relevant permissions, timestamps and extended
  attributes. Do not follow links or write outside the candidate. Preserve
  link text and internal hard links only when representable safely. Block
  unsupported special entries, escaping references or unsupported metadata
  before activation, identifying the blocking entry locally. Never flatten,
  skip or silently broaden permissions.
- Record pins, relative names, metadata and content hashes during the copy.
  Sync files and directories. Recheck source membership, descriptor identities
  and contents, destination evidence and free space. Compare inventory again
  after final placement. Publish exclusively inside the selected directory,
  retaining a journal of owned entries for interrupted publication. The
  application never runs staging data. Ask users to stop external edits.
  Descriptor checks cannot freeze arbitrary same-user external writers.
- Confirm the same membership, authorization, drained barriers and physical
  evidence immediately before activation. An observed conflict aborts. In
  one durable SQLite transaction compare the old generation, select all new
  placements and token mappings, advance the active root and record commit.
  A failed transaction selects none of them. Independent account stores
  never vote on a physical path. If an account is revoked concurrently its
  next admission must still fail. No move can restore withdrawn privileges.
- Reopen through the selected generation, finish the matching maintenance
  operations and reacquire execution through normal current admission.
  A delayed response keeps only its participant paused. Do not claim full
  completion until all applicable acknowledgements arrive. Preserve the
  operation across hiding the progress panel, app exit and loss of responses.
  No automatic expiry allows old owners to execute during an outage.

### Live drive loss

Watch mounted volumes and active directory descriptors for unmount, rename,
replacement and access errors. Recheck identity on active-owner health ticks
and before work and file admission. Treat a notification as a reason to
verify, never as proof of identity. On failed verification immediately fence
new leases and submissions for the affected bindings, persist suspension
outside the volume, withdraw usable readiness and request shutdown of the
exact native process. Stop dispatch locally even if the server cannot be
reached. Hold accepted receipts for the same-execution recovery above.
Suppress ordinary replacement and release while unresolved. Keep unrelated
bindings running. A move in progress follows its durable commit boundary.

Require confirmed process exit, verified selected generation, root and
workspace pins, current authority and reconciled receipts before clearing
suspension. If exit or identity is unknown, the successor remains fenced
across restarts. Use existing status surfaces for unavailable storage and
local recovery actions. A remount at the same path alone proves nothing.

### Recovery and restoration

| Evidence at recovery | Required action |
| --- | --- |
| Review only or canceled | No barriers or filesystem mutation. Discard the selection. |
| Intent recorded, some Begin outcomes unknown | Inspect or issue matching terminal aborts to every journaled owner, including lost responses. Retain unresolved entries and retry on reconnect. |
| Interrupted before commit | Keep previous placement active. Validate it before resumption. Distinguish owned partial output by pins. Never adopt, recursively erase unknown files or choose a root from timestamps. |
| Commit durable, release incomplete | Retry outstanding End calls for the same move. Reopen only the new generation. A stale response cannot reverse commit. |
| Account disabled or assignment withdrawn | Respect revocation. Reconcile authoritative retirement before closing the participant. Keep files dormant. Do not unblock an unrelated or new assignment. |
| Drive absent, substituted, or identity uncertain | Suspend access to affected bindings. Locate and reopen only matching recorded identities. Reconnection can refresh a verified mount path. No creation on a bare mount point. |
| Source copies retained | Show locations and storage cost locally. Retained data is inactive. Deletion requires separate confirmation. |
| Restore default | Perform a new forward move from current files. If an old verified default remains, check against its retained manifest. After explicit confirmation preserve it under an exclusive sibling name before reuse, journaling this rename for recovery. Stop for changed or unrelated files. |
| Missing or corrupt catalog | Fail closed for existing data and recover matched private backup and files. Never infer ownership by scanning names. |

## M10–M11. Release boundary and operations

Use a coordinated stopped change for this unreleased product. There is no
upgrade screen that continues to run from Application Support. The old
deferred-upgrade concept is superseded. Keep future moves between supported
roots fully reversible as specified above.

1. Inventory old Mac assignments, private data, roots, server records and
   active sessions before enabling the new epoch. Stop old executables and
   take paired backups under operator control. Never run old and new builds
   against the same data. No automatic destructive action is part of startup.
2. Prepare fresh Mac state separately. Preflight both SQL dialects for old
   Mac binding, execution, original and receipt dependencies. Refuse to
   reinterpret an old witness, derive a new secret from it, or mark an old
   original as verified. If incompatible records exist, stop the schema
   change with scoped counts until the operator explicitly retires or
   archives affected development state and can reprovision it cleanly.
   Refuse a destructive cascade or global account reset. Preserve unrelated
   cloud, account and team data. Old test Agents and their history are not
   automatically imported into a fresh development installation.
3. Add forward SQLite and PostgreSQL migrations after the current head.
   Replace the witness invariant with READY iff binding digest present.
   Add maintenance records and epoch checks, original variants and indexes.
   Preserve foreign keys and immutable receipt triggers during SQLite table
   rebuilds. Update schema preparation and inventory validation together.
   Reject downgrade with active new state. Regenerate Rust, TypeScript
   and Swift protocol consumers from the repository's Protobuf authority.
4. Ship matching server, Mac and client builds together. Require epoch
   validation in both directions before enabling Mac hosting. Old peers
   cannot claim Mac work through old field numbers. Verify an isolated
   standalone, two hosted accounts and a dedicated control before enabling
   real work. Restore the paired offline snapshot only before new writes.
   After writes, stop and repair forward. Restoring an older snapshot over
   new work requires an independent recovery decision.

Keep local diagnostics to phase, counts, byte totals, elapsed time, retry
category and participant acknowledgement counts. Exclude paths, names,
addresses, credentials, proof values, tokens, manifests and message bodies
from telemetry. Return actionable local causes for insufficient space,
unsupported volume, active work, unavailable account and identity conflict.
Use existing localization boundaries. No new operator service is required.

## Removal and Replacement

| Existing unit | Authority | Replacement and boundary | Absence check |
| --- | --- | --- | --- |
| Mac nested workspace derivation in storage, project, standalone, connector and original opens | D1, D6, REQ-3 | M2–M3 at Mac cutover. Keep dedicated storage and private native classes. | Inspect every Mac caller. Exercise renamed paths with the former workspace absent and verify it stays absent. |
| Server physical witness and Mac app-volume equality | D2, D6 | M4 and current root pins at coordinated epoch. Keep APFS checks. | SQL invariants, reserved wire tags and negative admission tests against an old peer and copied directory. |
| Absolute Mac origin and direct file identity on wire | D3, D6 | M5 at publication and pickup through replay and read. Keep dedicated branch. | Decode generated fixtures. No Mac path, raw private pin or secret in client data. Reject mixed variants. |
| Ungated retirement, reservation and startup during moves | D4, D5 | M6–M8 in both stores. Keep actual revocation semantics. | Race submission with Begin, expire a session and verify zero double dispatch or execution. |
| Old development compatibility assumptions, stale fixtures and rollout text | D6 | M10 in release checks, desktop instructions, generated clients and test data. | Verify no old-root fallback, dual-write option or mixed-peer success. Audit old spec references at implementation. |

No deletion of retained source directories, historical documents, credentials,
dedicated mounts or unrelated deployment settings is authorized.

## Test Strategy

Start with user-visible E2E cases. Use packaged Apple Silicon desktop runs with
isolated macOS users and two disposable APFS volumes, a deterministic native
Codex fixture, two isolated installations with distinct fingerprints, two
accounts on one installation, a repeated name, an existing team, and a
dedicated control. Use the real desktop creation and settings flows. Use
testenv for isolated stores, participants and deterministic fault injection
where a browser cannot stop native owners or reorder acknowledgements.
Never use real customer data. Record build revision, OS, filesystem capability,
fixture and protocol versions, dialect, topology and credential availability
only. Inject short-lived test credentials at runtime.

| Scenario | Observable checks | Lower-level evidence |
| --- | --- | --- |
| REQ-1, REQ-2 | Default, empty custom root, local and hosted namesakes across servers, accounts and teams, simultaneous creates, Unicode equivalence, rename, disconnect and reconnect. Dedicated and Relay controls create no extra tree. | Desktop App and Client specs, registry, SQLite contention, unknown occupants, lost creation response, duplicate aliases. |
| REQ-3 | Preview, cancel, Finder, authoritative post-save path, write a marker, resume, change AGENTS.md, restart. No duplicate or former nested folder. | Harness storage, project archive tests, thread start/resume cwd, staging and client privacy checks. |
| REQ-4 | Move same-volume and cross-volume with size review, cancellation, progress hide/reopen, retained original, edit latest file then restore. Test occupied, full, overlapping and unsupported destinations. | Verify content, metadata and pins. Conflict on old edits, redirects and external changes. |
| REQ-5 | Submit before a move, race submit at a barrier, keep pending approval, recover a lost receipt, switch server accounts and read originals after two moves. Observe web, Mac, iOS and paired views. | Extend RPC Computer tests for same execution reclaim and real withdrawal. Replay both publication routes and peer reads. Test replaced files, changed bytes in place and cross-account denial. |
| REQ-6 | Disconnect each participant and unplug the disk. Inject a lost reservation reply and crash mid-drain with accepted input. Verify same execution and one delivery. Unplug during active execution and delay exit proof. Kill the app at intent, every Begin, retirement, staging, publication, commit and every End. Retry with wrong then correct media. | Restart both databases and desktop. Assert one active generation, no duplicate execution, no fabricated delivery or blank replacement and eventual matching release. |
| Cutover | Reject prior development fixtures and old peers without mutation. Provision fresh Mac state, preserve dedicated workloads and validate paired rollback before writes. | Compare schema inventories, migration guards, trigger behavior and regenerated clients on both dialects. |

Use explicit barriers and state observations. Capture sanitized phase traces,
generation counts, receipt and execution invariants and redacted screenshots.
CI must run portable store and protocol tests on both dialects, native Mac
fixture cases on macOS, desktop, web and iOS projection checks, generated
contract checks and document validation. Require a packaged multi-volume run
before release. A missing required fixture is a failure or release blocker.
Optional live model smoke tests may skip only with a documented missing
prerequisite. Fail an enabled test on timeout, missing evidence or invariant
violation. A mock run cannot establish APFS identity or real process exit.

## Feasibility and sequencing

| Requirements and mechanisms | Assessment and evidence at e16950a4 |
| --- | --- |
| REQ-1, REQ-2 · M1, M2 | Feasible. Existing registry scopes Mac identities. Installation fingerprint RPC and standalone pending intent recovery exist. Assignment projection must add profile metadata. |
| REQ-3 · M3 | Feasible. Storage descriptor checks, native publication and both thread operations exist. Replace independent path derivations together. |
| REQ-4 · M8, M9 | Conditional on qualified APFS metadata fidelity, sufficient scratch space and controlled writers. Validate two-volume restore with the packaged helper. |
| REQ-5 · M4–M7, M11 | Conditional on coordinated protocol change. Migration 50 locks READY evidence, migration 41 guards original locations and migration 51 binds inputs. Existing execution-release tests confirm the drain boundary. Verify after implementation. |
| REQ-6 · M2, M8–M10 | Conditional on private catalog durability, reachable participants for release and explicit clean development provisioning. Fault injection is a release requirement. |

No missing authority for the proposed mechanisms remains. Conditions are
implementation and acceptance obligations. No live disk, server or user
account has been changed by this design.

Implementation order within one coordinated release:

1. Establish the incompatible contracts, schema checks, catalog and deterministic
   fixtures. Verify negative old-peer and retained-state cases.
2. Route creation, recovery, all workspace consumers, execution and originals
   through the new model. Verify local, hosted and dedicated E2E cases.
3. Integrate admission barriers, copy, recovery, Finder, settings and remote
   status. Exercise interruption and adversarial identity cases.
4. Remove obsolete Mac paths and fixtures. Qualify packaged cutover and
   restoration. Update current Specs for native harness, storage, Computer
   admission, instructions, profile, original reads, Chat and acceptance at
   implementation. Keep historical snapshots immutable.

## Design Approval

- Mode: Autonomous
- Decision owner: delegated technical interviewee
- Approved on: 2026-12-15
- Approved Design revision: 2
- Approved authority IDs: M1, M2, M3, M4, M5, M6, M7, M8, M9, M10, M11
- Approved scope: Mac placement, hosted proof, original references, admission,
  relocation, interrupted drain and live drive recovery, and the breaking
  development cutover. Implementation and release remain separate.
