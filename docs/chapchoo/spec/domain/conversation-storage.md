---
title: "Private conversation storage and source-bound acceptance"
---

# Private conversation storage and source-bound acceptance

The persistence library stores private Agent supply choices, independent chat
receipts, temporary accepted text inputs and captured raw/normalized event pairs.
These are internal completed Store
operations and authenticated component transfer. The client service exposes
current observations, saved supply, text upload/acceptance/delivery observations,
typed answer upload/results, live responder references, chat metadata/body reads,
normalized record reads and exact-work Stop. The [Chat reader](conversation-web.md) consumes these owner
contracts without exposing raw captured RPC envelopes.
No model execution is established
by these storage or routing contracts. [Backend authentication](backend-authentication.md)
still owns saved credential records separately.

[Agent instructions](agent-instructions.md) owns direct-overwrite prompt settings,
the latest preparation payload and the causal current-preparation reference.
The current payload survives temporary input consumption and is replaced at new
preparation admission; historical prompt content does not accumulate. Final forwarding requires
the exact current selection's applied evidence; absence, pending preparation or
a later saved change never authorizes borrowing an older Ready bundle.

## Standalone attachment retirement

The process-owned filesystem sweep selects a bounded batch of retired object
identities and records their next eligible visit before touching the bytes.
For each candidate, the adapter acquires the same local fence used by writers.
Content and partial bytes must be absent and the directory must be synced before
the adapter acknowledges that exact retirement. A candidate whose lock stripe
is busy is deferred without halting the sweep. A deletion or acknowledgement
error fails the adapter's batch result without stopping attempts for independent
candidates; confirmed candidates are still acknowledged. The process report
does not give a deletion count for a failed batch. An error does not remove the
failed object's retirement evidence or make a live upload eligible for cleanup.

## Private admission and saved supply

Hosted owner reads and mutations authenticate the current account session, require the
individual Agent owner and current Team membership, then lock/revalidate the
Computer context. Team management or installation administration alone does not
grant access to another owner's Agent. User, Team and Computer admission remains
inside the completed database operation, including lock-wait revalidation.

Standalone uses the installation's local owner with the same private
conversation service projections. Local admission checks the Agent against
the enrolled installation and its exact Connector for native operations.
The installation owns the Codex source setting. Changing it preserves the
running process's applied observation and affects a later native start.

An absent supply row reads as managed preparation without writing a new owner
choice. Explicit existing mode retains an absolute executable path; syntax is not
file usability or publisher verification. Saving compares the expected accepted
selection Request ID and retains an exact request result. Repeating an old accepted
save returns its receipt without restoring an old selection. A save does not
change the Computer request or launch/stop/apply anything to a running process.

The current native observation separately retains an optional actual-start supply
choice. Its additive child table belongs to that execution/source-qualified
native state and is removed with source replacement. Migration 15 preserves all
existing identities and leaves old observations unknown instead of copying the
saved choice. Downgrade refuses nonempty applied-supply state. The native owner
freezes the choice for one live process; a later ordered state can describe a new
physical start even when its captured transcript is retained. Older observations
cannot overwrite newer ones, and an equal captured state cannot change a known
applied choice. An unknown existing observation may be enriched with its first
explicit applied fact without changing its work/source meaning.

## Conversation model preference

The private owner under current Team admission can save one advertised model
and its optional supported effort and speed for an already prepared
conversation. The server stores the tuple against
the retained native session and its verified applied connection. Initial model
selection belongs to the harness. An exact restore can retain the explicit
choice; a different session or applied binding does not inherit it. An
unverified or replaced launch does not project an old choice as current.

A save compares the exact target and previous accepted save request. Its
operation receipt can recover a lost response without repeating the write or
overwriting a newer choice. Saving changes no native configuration or work.
The owner transaction orders saves against an outstanding legacy
new-prompt reservation. An independent text grant binds the saved tuple
to its own operation and native launch. Its reservation permits later
independent operations to snapshot a newer saved tuple. Exact input
insertion, proven non-publication, or exact physical retirement releases the
ordering fence; none is a claim about which model executed. Unknown delivery
remains unresolved and does not grant another attempt. Force Removal hides the
Agent but does not drop unresolved submission evidence before retirement.

A qualified model-specific non-start report can expose manual recovery for
the affected choice and conversation. Generic failure, missing options and
uncertain delivery do not establish that recovery condition.

## Conversation identity and product input

Conversations and accepted inputs use [repository-issued identities](repository-identity.md)
with `CV` and `CO` DTO prefixes. A separate current-conversation association
selects one initial ongoing conversation; the schema does not impose a permanent
unique conversation on every Agent. Reading an absent current conversation
returns absence and does not create one. An enabled, eligible Hosted upload
without a conversation ID may select or create the owner's empty `NOT_STARTED`
conversation under the same lock used by first Send. The upload returns that
scope, but does not admit input, create a receipt, or wake the Computer.

If connection startup has not already selected an empty conversation, first
input admission creates the conversation and association in the same transaction
as its outgoing input. Enqueue commits no ordinary Chat message. Admission
failure rolls back the queue item and any conversation creation. Exact
retained-input recovery adds no second queued item or consumer dispatch.
A connected desired-running Computer can instead prepare
the selected empty conversation before the first input through the sealed
[startup boundary](#connection-time-preparation). The exact submitted text is preserved. Request
recovery compares its original source target and text while the pending input
exists; changed input under that request conflicts. Receipt recovery never
dispatches native work or establishes native acceptance. Missing/replaced
evidence does not prove non-delivery or authorize automatic resend.

Admission and Retry reserve the conversation-scoped request key in the
transaction that creates the outgoing row. The reservation survives
delivery, explicit removal, replacement and restart for the life of the
conversation. A reserved key whose acceptance can no longer be recovered
conflicts at admission. Deliberately repeating the same content uses a fresh
key. Migration 68 reserves keys from retained inputs and user messages. It
fences keys that name several historical operations without guessing which
one they identify. The original rows and receipt order are preserved.
Downgrade is refused if a reservation for a removed request has no surviving
input or message from which it could be reconstructed.

`NOT_STARTED`, `LOADING` and `READY` source states retain their source authority.
Matching loading-source submissions enter durable waiting. Several not-started
inputs can join the same initial input/startup binding without changing their
original submitted targets. First binding preserves those inputs; an unrelated
source replacement keeps its existing terminal boundary. Input absence never
grants a fresh native context or substitutes another snapshot.

New inputs retain readiness-waiting state, conversation-local FIFO order and
their submitting authority on the existing outgoing row. Cloud inputs retain a
nonsecret session reference and any qualified wake predecessor. Standalone
inputs retain their local User reference. A connected Mac input retains its
submitting session and the exact eligible Agent execution. Admission and explicit
Retry verify the current private Agent, ready workspace and DB-authorized
Connector route. Receipt recovery checks the prior request before new admission.

The original acceptance timestamp sets a five-minute delivery deadline.
Waiting for readiness, obtaining a claim, preparing the session, staging
attachments, authorizing forwarding and waiting for the Connector result
share this budget. Restart, a replacement claim or reconnection preserves
the timestamp. The database clock fences Start and forwarding. The periodic
sweep also expires unclaimed inputs. It closes any unsealed input preparation
without a forwarding grant in the same transaction. Sealed instructions keep
their original evidence. Admission has a separate capacity budget and receipt
observers release the submitted body and its payload reservation.

An expired outgoing item stays available for explicit recovery. Possible
forwarding adds a warning. The owner may explicitly send again with a fresh
request ID, including with a complete revalidated attachment set. This can
duplicate an earlier native effect. An exact late success consumes the same
retained item. Removing or replacing it first prevents its recreation. This
deadline does not limit generated answers or change approval timeouts.

A bounded dispatcher rediscovers eligible work after restart. Cloud claims
require the current session, private ownership and a desired-running Computer.
Standalone claims require the same installation, owned ready workspace and
current Agent execution. Connected Mac claims require the originally accepted
execution and its live route. Every earlier PENDING input blocks a later claim,
including historical NULL-order inputs.
Error rows do not block later eligible messages. Session expiry, revocation
or owner or Team withdrawal ends waiting as Error. On Mac execution release
or replacement, proven non-delivery remains visible and explicitly retryable.
An unresolved native forwarding grant retains its uncertain outcome. A
positive refusal before native admission can settle the exact grant and
attachment set as undelivered. An unresolved grant cannot follow a successor
execution.

Session rotation follows that bound session's current credential under the
canonical User lock. The queue stores neither a bearer nor a credential digest;
lookup-time token snapshots are not deferred effect authority.
The processor carries the issued input ID, actual Agent/conversation and exact
claim ID. Its Agent/current-conversation reads, setup facts, selected/sealed
instructions, startup observation, forwarding admission and pending observation
qualify that binding inside each completed Store operation. User precedes current
session lookup and Team/Computer/input locks; session and claim expiry use fresh
database time after waits. Repeated token rotation or loss of previous-token
overlap does not withdraw a still-valid bound session. Revocation, expiry and
private-scope withdrawal remain terminal. Pending observation first recognizes
consumed/absent input, so successful consumption does not become an
authentication error when its temporary binding disappears.

The same references qualify existing input-owned Setup/Input at the
[internal Peer boundary](peer-delivery.md#queued-input-authority) or on the
exact private Standalone Connector route. Connected Mac delivery identifies
the exact Agent through the same Peer boundary. These references authorize only
the recorded queued operation. The runtime's connection-startup
reconciler owns refresh admission and dispatch; the queued processor observes
its selected evidence while the final forwarding transaction remains the gate.

Native forwarding has a separate durable boundary. The Store revalidates private
owner admission and the exact resolved Connector route without requiring its
bearer secret. One transaction records possible forwarding and returns a single
execution/session-bound grant. Concurrent or later attempts recover existing
evidence rather than another grant. A lost waiter or server restart cannot turn
that committed fact into known non-delivery. Native results retain an actual
inserted message ID, steering without an invented ID, or failure. Current
authenticated source admission fences result publication. Inserted or Steered
ends the pending input: one transaction appends its ordinary user Chat message
and deletes its content, acceptance and dependent delivery/preparation rows.
An already committed user receipt from a pre-queue installation is preserved
without a second message. Actual native session/captured history remains
independent. A reported failure retains the outgoing item and its error; no
automatic retry follows. Unresolved physical delivery is not proof of rollback.

Queue PENDING/ERROR and readiness waiting are separate from native delivery
evidence. A claim owns a fresh opaque identity and database-time lease, using
the configured component validity and heartbeat. Renew/release and new native
setup/forwarding grants compare that exact identity; a stale worker cannot borrow
a successor's lease. Existing receipt reads never renew or dispatch. A safe
readiness return or expired claim before any input-owned possible-native fact
returns to waiting. A committed setup/forwarding possibility, genuine processor
failure or uncertain native result retains Error and cannot be automatically
replayed. A terminal setup failure or exhaustion of the original
delivery budget fails the claimed input rather than returning it to
readiness waiting. Startup-owned setup observations are not input-owned attempt
facts and do not imply that the failed input reached Codex.
Panic/process loss stops co-owned renewal; a bounded independent reaper applies
the same pre-attempt/possible-native distinction under input locks. Exact input
identity isolates old finalization from manual replacement.
Connector AttemptError requires authenticated current
source/target and the operation's existing forwarding fact; it records queue
error without manufacturing native nonexecution. Valid late success can still
consume a retained errored row. No model-task deadline or automatic retry is
derived from consumer liveness.

For a legacy operation, an authenticated same-source success report for an
already absent operation acknowledges closure, not reconstructed delivery success. This permits the
Connector to release a known native result after a lost report ACK; subsequent
body pulls and forwarding cannot use a removed input. Independent chat receipts
preserve successfully delivered text but are not completed-input recovery records.
ReportInput separately acknowledges whether that normal user receipt exists,
using its existing conversation/source-input provenance. A closure after explicit
deletion returns false rather than inventing a receipt. The
[native publication fence](server-tools.md#user-receipt-publication-order) uses
this distinction without adding another history table.
The durable request-key reservation survives outgoing row removal. Versioned
submission uses the admission below to recover its original identity. A
deliberate new submission uses a fresh key. Missing results never
automatically resubmit.

Migration 22 first installs a database terminal guard, then removes legacy
successful rows only when their exact native source binding independently
preserves session authority. An old connected writer completing after the
pre-upgrade sweep is consumed in its own successful write transaction too;
backend rollout timing cannot leave a new completed receipt behind. Failed,
unresolved and differently bound historical data is preserved. Downgrade removes
the guard but cannot resurrect consumed content; older preserving migration
guards still apply.

## Independent chat receipts

Chat belongs to the product conversation, not its native source, current
selection or temporary delivery operation. Immutable `USER` and `AGENT` messages
retain exact UTF-8 text, database receipt time and a positive int64 receipt order.
New messages have repository-issued `CM` identities. A locked conversation-local
allocation head serializes both roles until transaction commit; rollback restores
the head too. Receipt order, not timestamps, native event order or DTO sorting,
defines the shared stable order.

User receipts retain the original input ID, request nonce and acceptance time
as provenance without an owning input foreign key. A conversation-scoped
[request-key reservation](#conversation-identity-and-product-input) prevents
reusing the accepted key after its outgoing row is removed. A deliberate new
submission gets a fresh key and its own input.

The versioned owner admission records the original target, operation, absolute
expiry and payload fingerprint under the authenticated Agent owner. A first
Send keeps an Agent-scoped lookup to its original conversation. The key
survives removal and consumption. Closing an unadmitted key creates a spent
reservation. An accepted failed request can admit one successor, which receives
a fresh operation and retains the original lineage. Owner attempt reads return
typed state and a continuation for the independently ordered result references.

An authenticated Connector advertises the independent input version on its
exact route. The compatible dispatcher can claim a ready operation while an
older request is pending. It releases live processing after the Connector
handoff. The durable grant and the original attempt deadline govern subsequent
body reads and result settlement.

Ready operations wait for earlier ready claims on the same route at grant
admission. The Connector checks each bounded dispatch handoff on the active
route. A file transfer enters this order after its stage is verified. The
native publisher selects among already queued peers in acceptance order.
Independent attempts can share the applied input-owned preparation for the
same execution, connection, source and required configuration.

The independent Connector result interface requires a grant bound to the
authenticated execution, native source, session and publication marker. A
body read proves the matching live claim and its original deadline. The
App Server producer journals each verified insertion and drains retained
events on reconnect. The store
uses the producer event identity to append each distinct verified insertion
in receipt order. The result commit consumes the matching outgoing row
when present. A later duplicate returns the original message ID. A result can
still record a receipt after the outgoing row has been removed. The first
receipt replaces the grant's retained text with a reference to the immutable
message. Only consumption of the original outgoing row can settle the Work
that was bound at its acceptance. A failed attempt keeps its grant and
the Connector's journal available for late evidence.

Versioned file requests keep ordered references to immutable verified upload
objects. Publication retains the measured manifest, exact stage and applicable
hosted mount identity. Each result owns its authorized original references.
Original and preview reads confirm the requested message. Retry can share an
existing upload with a new stage or submit a fresh verified upload with matching
name, size and content. The retirement worker can remove temporary delivered
bytes when active requests and unresolved publications have released them.
A graceful Connector shutdown verifies native quiescence and reads the
native output through end of stream. The Connector acknowledges the retained
result journal and seals the execution and source inventory on the live route
after verifying that the journal and Store inventories agree. A bounded Store
sweep reclaims grants after persistent execution retirement. A replacement
route for the same execution invalidates the seal. Unverified journals retain
their grants for reconciliation.
The Chat composers use versioned owner submission. The hosted Client service
and Mac's paired service require versioned submission, retry and removal
methods. An upgraded Connector route is required for an independent handoff.
Retained-input reads expose the versioned attempt's original deadline, lineage
and typed failure with its existing preview and body access. An explicit retry
of a retained legacy failure verifies the exact original operation, target,
text and complete files in one transaction. The parent mapping preserves its
original admission time. The replacement enters the independent pipeline.
An explicit versioned removal can also claim and close an exact legacy failure.
Authorized legacy reads remain available.

Successful pickup creates the ordinary user receipt. If Control cannot verify
an attachment pickup within its observation budget, it fails that exact queued
input and releases its claim. It retains the accepted text, complete attachment
set, and possible delivery evidence. A later exact authoritative receipt may
resolve that evidence. Expiry alone does not authorize an automatic resend, a text-only
substitution, or deletion as confirmed undelivered. Later independent input can
proceed. Failed-item deletion and native-source replacement leave existing Chat
receipts unchanged.

Voice captions are a separate speech origin in the same receipt order.
The server accepts them only from an authenticated Connector response to the
owner's caption pull and rechecks the live call's Chat, tab, execution, route
and native source in the write transaction. Each nonempty segment retains one
receipt and its speaker. Later text can update that same entry; a missing
segment, dropped request or call end does not erase it. Reading committed
speech requires neither a completion event nor a live call. Retention neither
accepts another input nor invokes `send`.

Owner `ReadMessagePage` revalidates the current private Agent owner, Team
membership and exact product conversation on every read. No native
session or snapshot is required. Metadata pages contain at most 25 entries in
ascending receipt order: latest and before select the newest matching suffix;
after selects the oldest matching prefix. A returned `through` head bounds
newer-page traversal against concurrent appends. The server streams the
receipt region followed by every complete message body in receipt order.
Each body frame is at most 32 KiB. Consumers assemble and validate the extent
before publishing the page. The Store batches body reads for pages within its
2 MiB buffer budget and streams larger pages in pieces. The Standalone app
also delivers complete pages to the Chat view. For a recent window containing
speech, an unfrozen head refresh rereads the latest page instead of reusing
potentially stale caption bodies. The metadata query captures the bounded
caption bodies together with their lengths; the stream uses those bytes.

The Store/service performs explicit Agent message publication. It checks
the current authenticated Connector execution/route and actual Agent/conversation
ownership independently of native readiness, native IDs or the UI's selected
conversation. The component-only [server-tools boundary](server-tools.md)
exposes this operation as intentional `send` to the fixed native owner.
There is no owner-selected recipient or publication retry key. Outside the
authorized voice caption pull, ordinary native output does not append chat. The
[Chat browser](conversation-web.md) reads these messages separately from actual
native activity and full-record history.

Explicit schema preparation transfers retained original non-deleted inputs into
a deterministic prefix ordered by original acceptance time and stored input
identity. Migration 23 preserves original bytes, input identity, request nonce
and acceptance time, using the original UUID under the new `CM` projection for
the transferred message. It neither reconstructs native history nor resends
input. Already consumed or deleted text is not recreated. Forward migration 24
removes the input-time receipt guard so new enqueue and delivery are separate.
Existing messages remain immutable. Preparation is atomic
under the existing installation binding; downgrade refuses to discard nonempty
chat. Native event capture and full-record browser presentation remain separate
from message-only Chat.

Migration 24 also removes obsolete bodyless input rows left by previously
completed explicit deletions, including their dependent input facts. Existing
ordinary Chat receipts and retained outgoing bodies are preserved.

## Read position and notification preference

Migration 63 records each conversation's receipt head as the current Agent
owner's initial read baseline. New conversations default to zero until the
owner advances the position. A `conversation_read_positions` row is keyed by
conversation and owner; deletion of either removes the row. An
`agent_notification_mutes` row is keyed by Agent and owner and declares mute
while present. Its foreign keys remove it when either parent is deleted.

The owner summary reads the current product conversation for each eligible
Agent. It counts immutable incoming Agent message receipts after the position
and selects the first unread receipt in the same database snapshot. Outgoing
messages and retained speech segments do not contribute. Muted Agents keep
their counts. The total covers the entire authorized filter, including entries
outside the requested page.

Advance requires receipt identity and order from the exact current conversation
under the private owner boundary. Retained speech receipts can anchor a position
without contributing to unread counts. The operation validates either supplied
visible range endpoint in that conversation. A visible range can be reported
without advancing the position, including when an unread gap precedes it.

Notification destinations are bound to an authenticated connection and a
registration generation. Agent message publication and first open permission
requests enqueue source references in the same transaction as their storage.
An ordinary message becomes due after five seconds and expires sixty seconds
after publication. Permission requests become due immediately and retain their
original approval deadline. Evidence of timely attention withdraws only the
covered message alerts. Mute, resolution, replacement and revocation retire
eligible outstanding work.

The due worker leases pending references and revalidates the target before
handoff. An abandoned lease may be reclaimed before expiry. Recording handoff
prevents replay of an ambiguous attempt. Provider enrollment material remains
encrypted in the registration; delivery rows store source references and
claim state.
When the owner supplies an advancement the operation takes the maximum of the
stored and proposed positions. Repeated or older updates leave it unchanged.
The mute mutation stores the desired Boolean by inserting or removing its row.
Committed changes use the scoped client invalidation mechanism.

## Internal input owner and setup facts

The Store distinguishes newly accepted input from exact receipt recovery in its
completed admission transaction. `ConversationInputService` reserves a bounded
process task and byte budget before short durable admission, then releases that
reservation. Acceptance returns a small reference, not the full body or native
success. After a new admission commits, the service wakes its dispatcher.
Concurrent notifications coalesce and exact receipt recovery emits no wake.
A one-second scan remains for restart, remote admissions and readiness changes.
Each pass scans at most 32 metadata candidates with a wrapping keyset cursor and a frozen metadata-only upper
input-ID frontier per finite scan. Continuous arrivals cannot postpone revisiting
earlier readiness waiting. It reserves existing task/body capacity before claiming
and loading original text, then co-owns processing and renewal. Saturated delivery
capacity skips further body claims for that pass while every remaining metadata
candidate still receives its independent wake examination. Only an issued claim invokes the composition-supplied processor.
Receipt lookup reports local ownership without dispatching or interpreting
absence as non-delivery. Service shutdown stops rediscovery before draining owned
processing and reaper failures.

Sending to a stopped canonical Cloud Computer captures its exact lifecycle
predecessor and a stable input-owned wake identity. Wake examination is independent
of delivery FIFO, so a genuinely new message can wake older retained backlog.
The shared [lifecycle transaction](computer-lifecycle.md) revalidates the bound
input, current session and ownership after its locks, using fresh DB time before
new Start intent. A lost wake settlement recovers the same admitted request or
exact active-Stop target update. A newer explicit Stop withdraws older wake
permission; workers never replace a captured predecessor with the latest Stop.
Local never receives automatic Start authority. While a Running target still
retains the Stop's expected old execution, that retiring route cannot receive
new input claims, setup/forwarding grants or startup dispatch. The successor can
become eligible even while stored Stop provenance remains. Existing facts and
valid late results remain observable. Physical startup/restoration still belongs
to existing lifecycle reconciliation.

The owner bounds each input to 16 MiB and aggregate retained input bytes to
32 MiB, independently of task capacity. Capacity survives short acceptance and
is released through completed-task collection. Admission handoff reads wait only
for their already-existing finite batch, not later unrelated admissions. Explicit
drain reports bounded private worker diagnostics and retains them through
cancellation and reentry. For input, Stop and Answer, collecting a completed
worker releases its local capacity; previous worker failures are not returned
as the outcome of a later admission or receipt lookup. Background input sweeps
also keep their errors at the process owner rather than substituting them for
the request's own Store result. This does not change admission or permit
another dispatch of the original operation.

This service is the owner-facing text-submission entrypoint. The RPC frame cap is
64 KiB, not a text truncation limit: clients send pieces of at most 32 KiB with
the exact Agent/conversation/request/target and total byte count on every piece.
Only complete, valid UTF-8 enters product admission. Partial uploads have a
30-second lifetime, four slots and 32 MiB aggregate capacity; their completion
retains those permits through the input owner's handoff. Duplicate pieces must
match retained bytes and identity. Losing temporary upload state does not accept
partial text or grant native replay. Clients query the small acceptance reference
after uncertainty; recovery of an existing pending receipt cannot dispatch twice.

Input-result reads select acceptance metadata without loading the submitted body.
Source-bound input discovery uses accepted-time/request keyset pages, including
the exact not-started boundary. Separate bounded body reads retain complete
original bytes and revalidate the same private source on every continuation.
Separate exact-presence hints accept at most 25 operation IDs and return only
those absent under that private source. A missing item in a keyset page is not
absence evidence. A concurrent successful pickup can end a listed body before
its next read; the owner observes actual absence instead of inventing uncertainty.
First native binding preserves the initial input's original not-started target.
Local processing ownership and durable native delivery observations are separate:
absence of either is missing evidence, not proof of non-delivery.
The same result includes the frozen requested supply and separate setup
possible/session-ready/failure evidence. A known setup failure is not collapsed
into absent text-delivery evidence; session-ready still does not prove current
native liveness, completed source catch-up or text consumption.

Before versioned activation the legacy recovery path can delete a reported
failed outgoing input. Its transaction checks private owner, Team, exact conversation and current source, then physically
deletes the row and its dependent preparation/delivery records. No bodyless
deleted-item result or separate safety-history store is created. Repeated Delete
of an absent item is idempotent. It is not native cancellation and does not erase
already recorded Chat or native transcript records.

Legacy Retry names the original item and a fresh request ID. In one transaction
it verifies the original failure, reads its exact text, deletes the old item and
registers a fresh operation. A failed insertion rolls back the deletion too.
The replacement enters the same durable waiting/FIFO lifecycle at a fresh
ordering position; receipt recovery adds no claim or wake authority. Competing
replacements for one original yield at most one new item.
The optional replacement-origin ID belongs only to the new pending row and
disappears with it; it is not a retained result for the removed item.

Bounded lists query the outgoing table and expose the newest current item
independently of the page anchor. Exact absence hints close removed rows even
outside the current page. Queue text remains readable while its exact native
source is loading, independently of native history readiness. Downgrade to
admission-time Chat refuses outgoing bodies without their matching old receipts.

Migration 27 preserves existing original bytes, identities and native facts.
Historical inputs receive no submitting-session/wake/claim authority and are not
promoted to new waiting work. Both engines refuse downgrade while new live
waiting/session/wake/claim metadata would be lost.

The concrete internal Control processor uses current owner/Computer authority and
PeerDelivery, obtains setup admission once, then sends only the sealed small setup
intent. It observes actual setup results and finite source readiness before
obtaining the separate exact text-delivery grant. Preparation uses the remainder of the
original five-minute delivery budget. Expiry preserves durable uncertainty and
leaves native work running without replay. This is not a browser response deadline or a
model-completion wait. Server admission withdrawal ends observation without
inventing non-delivery. The backend composes this processor with the shared local
PeerDelivery when it owns Control, or ordinary remote delivery otherwise. Client
service shutdown closes admission and drains input/Stop tasks under the existing
backend cleanup lifetime.

## Connection-time preparation

The Client composition owns a background reconciler independently of Connector
stream admission. It reads current executions in keyset pages of 20, keeps
at most 20 execution tasks, and revalidates each current authenticated Connector
route before admission. Candidates come from desired-running Cloud Computers and
the current execution of each Local Agent. The completed transaction locks the affected Teams and
Computer, rechecks owner membership and creates the selected empty conversation
when absent. It inserts no input or prompt. Without a saved authentication
selection it retains only the empty conversation and does not grant native setup.
Owner reads never run this admission.

For a Local Agent, an input-owned preparation can have applied the current
configuration before the reconciler reaches that execution. Its selected prompt
evidence retains the application connection after input consumption. On the same
execution, connection, snapshot and native session, reconciliation considers
configuration refresh without reserving a second startup. An old or unknown
application connection does not establish readiness for a new connection.
Migration 67 preserves existing evidence and leaves unknown connections unset.
SQLite preparation also recognizes the earlier Chat delivery development
schema that used version 67 for request keys. With a verified installation
binding and matching schema and migration history, it moves the recorded Chat
versions to 68–71 before applying the input connection column. The transaction
preserves the existing installation and its records.

A startup operation seals execution, requested supply, fresh/retained permissions
and any exact retained snapshot/native target in `conversation_startups`.
Migration 21 adds this independent source-local history without rewriting existing
inputs, credentials or source bytes; downgrade refuses nonempty startup history.
It participates in the same fresh-context barrier and native-rejection fence as
input preparation. Source replacement clears startup facts with the other
source-local operation state. Retained intent cannot follow a moved source.

Delivery uses reconciliation authority with proof of the current Connector owner;
Setup is the only command. Queue admission is not native readiness. The worker
waits for an already-started peer attempt when closing, stops adding subsequent
work and drains its owned tasks. A panic releases only that task's execution slot.
An attempted execution is reconsidered after 15 seconds. Current unresolved
operations retain their identity; Connector's invocation lease and native setup
registry recover identical operation results rather than admitting another native
launch. A missing route or stopped Computer withholds dispatch without proving
that an earlier attempt had no effect. Native setup dequeue rechecks desired
running, exact execution, supply and the sealed source target.

A previous-execution unresolved startup is settled as `RETIREMENT_UNKNOWN`, not
redispatched or treated as unused fresh permission. READY records also retain the Connector connection that reported them. A new
current connection is not that witness, even within the same Computer execution:
it obtains another retained-only Setup for the exact source. An already-live
native owner can report readiness for the same session without reporting
optional tool application on the new connection; a replacement process resumes
the session. A matching
ready source may also be resumed on a new execution; missing or failed restoration
cannot create a replacement. First input processing observes the current startup until its exact
source is ready and then obtains the ordinary text-forwarding grant. It does not
send another Setup. Known non-admission/pre-launch failures may use a new ordinary
setup operation under the combined history barrier.

An explicit Codex launch failure is separately projected for the owner of the
current conversation. Evidence is limited to a missing configured executable or
a spawn failure; session initialization errors are not proof that spawning failed.
It is recorded for the current preparation and Computer execution and is not
removed with an input receipt. A subsequent preparation or Computer execution
supersedes it. Setup still reports a failure under the existing result contract,
with the launch detail in a separate field; it never includes a filesystem path
or process output.

`OwnerConversation.startup` exposes optional preparation evidence independently
of accepted input and current native foreground. Authentication absence,
preparation in progress and known failures remain distinguishable before any
input. A session-ready startup is not current liveness or text consumption.

## Observed native work and exact Stop

The actual native owner publishes foreground state with the captured occurrence
that established it and an execution-local work token. Ingestion must already
contain that occurrence. Within one execution, older observations cannot overwrite
newer state; an equal occurrence with different work/state conflicts. These
observations are not reconstructed from historical requests and do not guarantee
current physical process liveness. A new execution fences old observation targets.

Stop admission rechecks the exact source/session/work under current private owner
authority, records possible forwarding and returns a small operation receipt.
Duplicate request recovery never dispatches again. A process-owned task survives
browser waiter loss, routes the small exact-work command and rechecks its sealed
server admission at Connector dequeue. The native actor checks the real current
work immediately before cancellation and retains operation idempotence across
server-link changes. Later results distinguish `CancelPublished` from exact
`Rejected`; publishing cancellation is not work termination. There is no
confirmation step, Computer power change or harness retirement.

Client-only `chapchoo.conversations.Conversations` provides current source/native
observation, managed/existing saved supply reads/changes, complete text upload,
input-result lookup, independent message metadata/body reads, normalized record
region/field reads, Stop and Stop-result
lookup. Admin and Control-only groups do not register this owner service.
Component native/request reports are separate execution-authenticated operations.
Current reads do not start native work; supplier changes remain next-start only.
Every continuation/mutation keeps private ownership and current Team checks.

Owner record regions return at most 25 typed metadata entries, newest first,
with an explicit older-record anchor. Field metadata identifies the field update
and complete byte length; body continuations read at most 32 KiB, preserving
newline-delimited normalized values and explicitly cleared empty fields. A
continuation binds the same source snapshot, record and captured field extent.
Later appends preserve that finite body view; replacement or source changes
conflict rather than mixing two bodies. Neither the
raw captured RPC envelope nor a durable browser feed is exposed by these APIs.

Latest-plan discovery is a separate bounded metadata read under the same private
source, so the plan need not remain within the recent record page. It confers no
native authority and uses the ordinary field continuation for complete content.

Setup has separate durable possible-forwarding and outcome facts, available
before a captured source becomes ready. One setup grant binds the current route/
execution and atomically copies the saved requested supply choice. Later saved
selection changes do not alter that record. The requested choice is not proof of
an applied installation. An actual session-ready result is neither current native
liveness, source catch-up completion nor text consumption. Known failures and
changed/late outcomes remain distinct.

Fresh-context permission is sealed at setup admission, not recovered from missing
local state. An unresolved earlier setup, a known native context, uncertain
retirement or a creation-capable source failure denies a new fresh context.
Known non-admission, pre-launch failure or explicit native rejection after
successful scope retirement can allow an explicit new operation. A settled
source-lookup failure from an attempt denied fresh creation does not itself
establish a new creation barrier; any earlier unresolved attempt still does.
Any historical native rejection also seals a retained-source requirement in the
new grant, since rejection may have occurred while restoring an existing session.
The native owner may use that retained source but cannot create a replacement if
it disappears before dequeue. Both creation and preservation permissions are
persisted and revalidated against the original grant. An existing empty, unbound
capture permits a first context; a bound native session is resumed, never replaced.
The additive migration preserves old grants and refuses to downgrade while a
retained-source fence would be discarded. None of these outcomes grants another setup
dispatch for the original operation. Initial source binding must
agree with any already-known setup session/source. Source replacement clears
these setup facts with temporary accepted inputs; conversation-owned chat
receipts remain. It does not replay work.

## Live requests and original answers

Action permissions receive a single 180-second deadline when Control
first admits the native request for display. The deadline is independent
of client watches and report retry. Typed forms retain their own lifecycle.
Answer admission checks database time after the authority locks. A
previous timely accepted answer keeps its receipt and forwarding rights.
The same request's replay cannot reset the clock. A late answer receives
a failed transition even if the native responder is still open.

On a current Connector report after the deadline, persist expiry if no
answer was admitted, remove the request from live action reads and return
expiry to the exact native responder. The Connector selects an offered single-use decline when available and
otherwise cancels the request. Expiry grants no authority. At the qualified normal ending, prior expiry
on the same native turn can supply one guidance continuation through the
existing single-use slot while its work is still open. The slot releases
queued user input after handoff. A stopped or settled turn cannot admit it.
The guidance instructs fresh approval if needed or a permitted alternative.
No Agent task execution identifier participates in permission admission.


Captured request history does not make a question answerable. The current native
owner explicitly publishes a responder token, kind and captured occurrence under
its exact execution/source/session. That occurrence must already be ingested.
One occurrence cannot acquire a second responder token. Closing a token is
irreversible even if an older open observation arrives later.

Answer admission preserves original typed values independently of capture:
optional omission, false, empty text/arrays, exact integers, decline, cancel and
offered permission identity remain distinct. Non-finite numbers and oversized
payloads are rejected. The Store fences one effective answer per responder;
an identical request recovers its receipt, while changed payload or a competing
request conflicts. New admission requires complete source loading, an observed
open request and its still-current execution. The native owner must recheck the
actual responder and schema again before sending.

The internal conversation service first reads the original normalized question
under current private/source authority. It decodes the typed permission or
supported form, checks the bound native session and validates the original
offered option, required presence, property types, ranges, string lengths,
choices and the shared offline string-pattern/format rules. Pattern compilation
and backtracking are bounded. Email, URI, date and date-time formats are checked;
unknown formats remain text and password-format collection is rejected. Unsupported optional values cannot pass as validated fields. Pure
schema validation happens outside DB locks; final Store acceptance rechecks the
same immutable captured occurrence and live responder. The original question
read is internal service data, not a raw browser/debug endpoint.

Answer forwarding separately records possible forwarding before returning a
single exact-route grant. The original typed answer is not rewritten by delivery
results. A local SDK responder accepting the response is not remote consumption
or task completion. Exact closed-target rejection is retained separately; a lost
acknowledgement remains possible forwarding. Reading or recovering an answer never
grants a second native response.

The client-only owner API accepts complete Protobuf `TypedAnswer` uploads in
pieces of at most 32 KiB. Its finite upload assembly binds private caller, Agent,
conversation, request, exact native source and responder token. Missing content,
an empty object, false, empty text/arrays, exact integers and explicit
decline/cancel have separate typed representations; duplicate field names,
non-finite values and missing variants fail ingress. `ConversationAnswerService`
owns the admitted operation beyond a cancelled browser waiter and returns a
small acceptance reference before routing finishes. Existing acceptance never
invokes its processor again. Answer-result lookup reads metadata rather than
loading the large original answer.

Retained-answer content reads return complete Protobuf `TypedAnswer` bytes in
pieces of at most 32 KiB, binding both source snapshot and immutable operation
identity. They remain available after the live responder closes and preserve the
original typed values independently of delivery status. Transcoding uses one
shared reader permit and the bounded original answer; status and live-reference
reads do not perform that full-body materialization. Source replacement or an
unknown operation rejects a continuation rather than reading a different answer.

Read-only request-answer discovery binds the exact source and captured request
occurrence, including after the live responder closes. It returns the retained
acceptance reference without loading the body or reopening response authority.

Live-request lookup rechecks the exact current source and returns at most 32 open
responders belonging to the current execution. Its occurrence links to the
normalized original `REQUEST` record and `REQUEST` field, including the original
question/schema. An existing answer Request ID lets a reader recover that
answer's status without making the question answerable again. Closure removes
the live reference, not the historical question or original answer.

The concrete Control processor obtains a separate one-time answer-forwarding
grant, sends a small reference and does not wait for native task completion.
Connector pulls the complete original typed answer in bounded 32-KiB pieces,
checks consistent responder/occurrence/kind/length on every piece and performs a
final empty-suffix authority check. It converts through the supported ACP SDK
response types before the native owner rechecks the actual target. The
execution-local registry binds operation identity to source, occurrence, token,
kind and original typed values; duplicate known results recover and uncertain
operations never dispatch again. Later authenticated result publication retains
local responder acceptance or exact rejection without rewriting original values.
Production root shutdown closes and drains input, answer and Stop processing and
retains multiple cleanup failures. Real successful native responses and
authenticated model work are not established by model-free wire fixtures.

## Connector source and event publication

Source mutations admit the current Connector credential, exact Control/connection,
non-draining live Control, unrevoked session, unretired current execution and
Computer. The Agent must belong to that Computer and its owner must still have
Team membership. Row locking and fresh source reads fence mutations that completed
while admission waited; a detached earlier connection is not authority. The
Control's shared row lock remains held through commit, so a concurrent drain
cannot withdraw that authority before the source operation finishes.

Initial source binding preserves the input that initiated setup. A different
snapshot must name the expected previous snapshot and retain the same bound
native conversation identity. Replacement atomically clears the stored inputs
and event pairs, normalized records/fields, request/answer state and independent
delivery evidence before marking the new source loading. It does not remove Agent,
Computer, authentication, supply or native-context identities. Repeating the same
binding does not clear its already-ingested data.

Each ingestion stores opaque raw and service-normalized bytes together with its
explicit occurrence ID and capture ordinal, then updates the claimed source
cursor in the same transaction. Persistence does not parse those payloads or
invent normalized content. Ordinal must be the next retained capture position;
IDs are not sort order. An identical occurrence returns current progress without
a second publication; different content/order under that occurrence conflicts.
Old-source ingestion fails rather than continuing in another snapshot.

Typed record ingestion additionally requires the normalized bytes to match the
canonical record mutations. It stores the source pair, materialized fields and
cursor in that same transaction. An identical occurrence cannot append its
content twice. Record identity is source-local kind plus native entity ID;
assistant, user, thought and activity identity spaces stay separate. First-seen
capture ordinal and within-event index order records, not lexical native IDs.
Field omission preserves content, replacement clears or replaces it and append
adds only the actual new content. Original raw events remain separately retained.

App Server history gives each captured item one row keyed by turn and item ID.
Start and completion update that row. Commands retain the input, output and
available timing and exit data. Reasoning rows expose only provider summaries.
Unknown item types retain a name and status. Turn transitions have separate
notices alongside the current foreground state. An authorized page read can
fill missing rows for formerly unprojected completed items in the same snapshot.
It uses their original ordinals and preserves existing rows, raw pairs and cursors.

The internal conversation service decodes retained ACP v2 events and live App
Server events and checks the DB-bound native session. It normalizes typed utterances,
activity, formal content, foreground and request facts without inventing live
response authority from history. Unsupported required requests retain an error,
not a fabricated user refusal or browser consent URL. Credential protocol traffic
does not enter this ingestion path. Source authority is revalidated after pure
normalization and before final publication.

Completion names a finite captured boundary already fully ingested; later appends
continue without requiring a native idle period. No native replay, command retry,
outgoing dispatch journal or upstream-gap repair is performed by these operations.

## Conversation goals and continuation decisions

The conversation owns its goals and a shared automatic-admission count. Goal
identity and explicit completion are independent of any native execution.
The current projection contains the full eligible active and waiting set.
Reply Work with no successfully picked-up input left to address is not
projected. Goal writes enforce the 8 KiB UTF-8 serialization bound without
truncation, accounting also for open Work not yet ready to project. A successful
empty read returns `[]`, separately from rejection or lookup failure. Goal
mutation is server-owned; the Connector exposes no goal mutation operation.

Control admits a continuation only for an authenticated current Connector's
qualified live ending, tied to the exact native launch, work target and captured
root occurrence. The occurrence must be strictly after that launch's sealed
pre-start capture boundary, even if older retained records were uploaded later.
The retained frame corroborates the report; storage does not generate reports
from history. The transaction records one no-action decision or
one internal input and its charge. A duplicate of the same live ending can
recover its decision, not enqueue again. Pending ordinary input takes precedence
at admission. At least one eligible goal and remaining capacity are required.
The count allows three automatic admissions between resets. New goal addition,
an actual ordered Conversation Work task-list change, and fresh user input
acceptance (including an explicit failed-input replacement) reset it in
their own transactions. An existing acceptance, an
internal input, a title-only edit, and an unchanged ordered list do not reset it.

A later user input does not overtake an admitted internal slot for the current
launch. A separate one-use native forwarding grant reads the current goal
projection for that slot. Closing the exact slot relinquishes forwarding order,
not a delivery receipt. A replacement launch does not inherit the slot even
when it resumes the same source. Internal forwarding does not make a user Chat
receipt; the native record retains the role reported by the harness.

At forwarding, if no eligible goal remains or the complete retained context
exceeds the bound, the ungranted slot closes without native forwarding. The
committed decision and charge remain unchanged. A still-eligible unrelated
goal can support forwarding, using the complete current projection. If the
retained context exceeds the bound at admission, the ending records no
admission. Neither case rewrites stored Work. Closing an ungranted slot
releases ordinary input ordering, and a failed context read is not an
authoritative empty set.

## Conversation Work

A new accepted user message opens one Work and its associated reply Goal if
none is open. Further messages retain their identities and queue order while
joining the same Work. Acceptance alone creates neither a plan nor a Chat
receipt. Successful native pickup enables the reply Goal for continuation and
restoration in the same transaction that records the User receipt.

The first `send` with `continue` requires a title and complete ordered task
list. It adds a visible plan to the current Work, or opens planned Work if none
exists. Later updates retain the identity and do not clear input wait. Eligible
unplanned Work projects the reply objective; eligible planned Work projects
the title and tasks directly from Work storage. An empty list remains explicit,
and checking all tasks does not settle Work. A change exceeding the full
projection bound rolls back the plan update, reset, and optional publication.

`request_input` enters wait. A new accepted input releases the wait without
changing the plan; acceptance recovery does not. `finish` sends a reply and
completes Work, and `ignore` completes it silently. None of these actions pauses
or completes Work if an ordinary input is still pending delivery. Any requested
Chat receipt still commits; the Work remains open and only a subsequent
successful pickup makes it eligible to drive continuation again. Delivery
failure, deletion and a native turn ending are not Work settlement. Actions do
not settle unrelated Goals or cancel the native turn.

`Conversations.Current` returns the bounded summary only for open Work with a
published plan. Its title, ordered tasks and input-wait status are independent
of native observations. Completed Work and unrelated Goals have no summary.
Migration 30 preserves existing plans and defaults their readiness to true;
downgrade refuses to discard readiness or reinterpret unpublished Work.

## Bounded internal reads

The component-only `chapchoo.conversations.ConnectorCapture` service exposes
current-source discovery, exact expected-previous binding, bounded event pieces
and finite completion. Every call authenticates the exact execution/Control/
connection; the listener's client and Admin groups do not register it. Current
discovery does not create product state.

Event pieces carry snapshot, occurrence/ordinal, transfer identity, total bytes
and exact offset. A piece is at most 32 KiB, an event at most 16 MiB and incomplete
assemblies share four slots and 32 MiB per service owner. Partial assemblies have
a fixed 30-second lifetime rather than an extendable per-piece timeout. Exact
repeated bytes recover accepted offset; changed identity/bytes or gaps conflict.
Complete bytes retain their capacity through normalization and DB publication.
Incomplete, expired or lost assembly never publishes a pair or advances a cursor.
Repeating retained observations after response loss is pair-idempotent, not a
native command retry. These bounds keep the existing 64-KiB wire frame limit.

Owner metadata reads are count-bounded and ordered by capture ordinal. An optional
after-position must match a known occurrence. Raw and normalized payloads have
separate source-qualified byte-continuation reads, bounded to 32 KiB per chunk.
A source change fails continuation rather than mixing content, and complete body
assembly remains the caller's responsibility. Raw/debug data is not a normal
browser DTO. These internal reads do not claim a functioning streaming UI or
measured latency.

Normalized region reads return at most 25 metadata records using first-seen
keyset anchors. Per-record fields are separately bounded by the supported field
set. Content continuations read at most 32 KiB and bind the exact snapshot,
record/field and an existing captured ordinal. The current-body extent index
records the server-derived byte end at each append in the same ingestion
transaction. A read finishes at its observed end even while later appends arrive.
Replace/clear removes earlier extents, and source replacement cascades them;
those changed body identities fail continuation rather than mixing bytes.
Only current body bytes are retained by this projection, not an archive of
replaced bodies. Extents reuse captured ordinals, not a new revision counter,
reader token, authorization grant or durable browser event cursor. Each unary
Store read holds the existing Computer authority lock through its own coherent
query, serializing source mutations for that call without changing global
isolation. A multi-chunk caller holds no database transaction between calls.

Tool calls retain independent normalized `TOOL_INPUT` and `TOOL_OUTPUT` fields
for actual native raw arguments/results, even when the tool has no content blocks.
An omitted patch preserves the prior field; explicit null clears it; a supplied
value replaces that field alone. Ordinary owner field reads return bounded
normalized JSON values rather than raw protocol envelopes or debug traffic.

## Schema preparation and cleanup

Forward migration 12 adds saved-supply/request, conversation/current-association,
input and event-pair tables to both engines. Existing accounts, Agent/authentication
identities, protected credential bytes and creation fingerprints are not rewritten.
Migration 13 adds normalized record/field projection, independent setup/input delivery,
native state and Stop operations,
and live-request/original-answer tables without rewriting the existing identities,
source pairs or accepted inputs. Migration 16 extends the typed projection field
set for tool input/output. SQLite copies all existing identities, bytes and update
ordinals transactionally into the extended constraint; PostgreSQL changes only
the check constraint. Both downgrade paths refuse retained new tool fields.
Migration 17 adds source-qualified native preparation and applied authentication
details without rewriting earlier observations. Preparation carries freshness
and exact Node, adapter and Codex versions; authentication retains the record
identity without a catalogue foreign key or credential material. A deleted
record cannot erase an observed application or block approved catalogue deletion.
Unknown historical details are never inferred from saved settings. Within one
execution/source, stale reports are ignored; equal positions reject changed known
facts but permit the first explicit fact and preserve known details when omitted.
A newer captured position may describe a later physical start, even when the
capture snapshot is reused. Source replacement clears these child observations.
The paired downgrade refuses retained details rather than discarding them.
Migration 18 adds/backfills the derived current-body extent index from existing
field bytes and update ordinals without rewriting those values. Its downgrade
removes only that index, leaving every original field byte and ordinal intact.
Migration 28 adds conversation goals, their shared count, native launch capture
boundaries, exact live-ending decisions and internal continuation slots. Its
paired downgrade rejects loss of retained goals, nonzero counts, launch capture
boundaries or ending decisions.
[Explicit preparation/readiness](account-storage.md) includes the new migration
and product-table binding checks. Downgrades reject loss of original new facts;
derived extent metadata can be removed without discarding their underlying bytes.
Agent removal cascades its owned conversation/supply rows through foreign keys.
Source replacement is narrower and cannot erase saved supply or credentials.

## Connections

- [Delegated work sessions](delegated-work-sessions.md) own separate worker
  transcripts, scoped permission requests and the cross-session stop boundary.

- [Private Agent authority](agent-ownership.md) — ownership, membership and terminal cleanup.
- [Account storage](account-storage.md) — preserving preparation and root binding.
- [Connector credentials](connector-credentials.md) — exact execution credentials and withdrawal.
- [Control lifetime](computer-control-rpc.md) — transient calls are not native effect receipts.
- [Backend authentication](backend-authentication.md) — saved credential selection, not conversation execution.

## References

- [Domain values](../../../../rust/crates/domain/src/conversation.rs)
- [Completed conversation operations](../../../../rust/crates/persistence/src/conversations.rs)
- [Source admission](../../../../rust/crates/persistence/src/conversations/authority.rs)
- [Supply selection](../../../../rust/crates/persistence/src/conversations/supply.rs)
- [Input acceptance](../../../../rust/crates/persistence/src/conversations/inputs.rs)
- [Durable forwarding evidence](../../../../rust/crates/persistence/src/conversations/delivery.rs)
- [Live request and original answer admission](../../../../rust/crates/persistence/src/conversations/answers.rs)
- [Source ingestion and byte reads](../../../../rust/crates/persistence/src/conversations/records.rs)
- [Normalized projection and continuations](../../../../rust/crates/persistence/src/conversations/projection.rs)
- [Native event normalization](../../../../rust/crates/service/src/conversation/normalize.rs)
- [Component capture transfer](../../../../rust/crates/rpc/src/conversation_capture.rs)
- [Both-engine contracts and preserving upgrade](../../../../rust/crates/persistence/tests/conversations.rs)
