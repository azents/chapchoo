---
title: "Chat File Exchange Architecture Decisions"
created: 2026-12-03
document_role: primary
document_type: adr
snapshot_id: attachment-261203
tags: [conversation, computer, attachments, architecture]
---

# Chat File Exchange Architecture Decisions

- Snapshot: `attachment-261203`
- Document reference: `attachment-261203/ADR`
- Authority: [Chat File Exchange Requirements](../requirements/attachment-261203-chat-file-exchange.md) (`attachment-261203/REQ`).
- Decision process: collaborative; the requester owns unresolved material decisions. Discussion entries are not accepted decisions.

## Existing and Fixed Boundaries

- [Conversation storage](../spec/domain/conversation-storage.md) owns text admission, the durable text queue, exact delivery claims, and Chat receipts. Cloud-only automatic Start, later Stop precedence, and the prohibition on replaying uncertain native delivery remain unchanged. Text ingress and capture chunking are not attachment APIs or attachment limits.
- [Server tools](../spec/domain/server-tools.md) intentionally publish text through an authenticated current native owner. Captured native output does not by itself publish a Chat attachment. The supported external harness is unmodified.
- [REQ-6](../requirements/attachment-261203-chat-file-exchange.md#req-6-preserve-private-access-and-deployment-choice) fixes the storage boundary: Standalone Mac supports filesystem-backed pending storage without external object storage. Distributed Hosted requires operator-configured S3-compatible pending storage for attachment exchange and excludes filesystem-backed pending storage. Pending bytes are not stored in the product database. Pending storage is not the permanent source for viewing message originals.
- [Deployment](../spec/domain/deployment.md) supports consolidated and split roles but has no pending file storage contract. [Peer delivery](../spec/domain/peer-delivery.md) provides bounded routing and call delivery, not a durable byte store or a file streaming contract.

## Material Decision Map

| Topic | State | Consequence |
| --- | --- | --- |
| Hosted filesystem ownership and routing | Closed — not applicable | The requester excluded this deployment option before either proposal was accepted. |
| Hosted pending-storage prerequisite | Fixed by `attachment-261203/REQ-6` | The prerequisite applies to Hosted attachment exchange, not existing text-only chat. |
| Binding completed uploads to an accepted message | Accepted — `attachment-261203/ADR-D1` | The existing durable queue admission commits the body and exact ordered attachment references together. |
| Browser upload byte path and completion authority | Accepted — `attachment-261203/ADR-D2` | Chapchoo receives and finalizes uploads in both deployment forms; browsers do not write directly to S3. |
| User Send action and upload sequencing | Fixed by `attachment-261203/REQ-2` | One Send completes any needed uploads and proceeds to D1 admission of the complete body and attachment set; upload alone does not enqueue or wake the Computer. |
| Browser exit during Send | Derived from `attachment-261203/REQ-2`, D1, and existing Chat admission | Required uploads interrupted before submission cannot become an accepted message. Once accepted, delivery is server-owned. Recover an interrupted admission response by reading existing evidence, not by resubmitting. |
| Computer handoff | Accepted — `attachment-261203/ADR-D3` | The current Connector pulls the accepted set through Chapchoo; verified placement on that execution gates native forwarding. |
| Agent access to input files | Accepted — `attachment-261203/ADR-D4` | The same native input carries the ordered names and harness-readable paths of the verified originals alongside the unchanged body. |
| Explicit Agent publication | Accepted — `attachment-261203/ADR-D5` | A single `send` validates the selected files and publishes the message and attachment references together. |
| Original file delivery to the browser | Accepted — `attachment-261203/ADR-D6` | The existing Chat web service streams authorized originals from the associated Computer. |
| Original contents after an edit | Fixed by `attachment-261203/REQ-4` | An earlier attachment reads the current contents of the same file; it does not grant access to a different file at the same location. |
| Original identity after rename or move | Fixed by `attachment-261203/REQ-4` | An earlier attachment does not follow a renamed or moved original. A confirmed absence at the shared location uses the existing missing-original behavior. |
| Evidence of original file identity | Conditional; release-profile verification pending | A read-only ext4 candidate also distinguishes numeric inode reuse. Docker's default filter may reject the earlier probe; Mac and actual Hosted remounts still need evidence. |
| Preview byte storage | Accepted — `attachment-261203/ADR-D7` | Previews reuse deployment storage infrastructure with a dedicated namespace and independent cleanup. |
| Preview refresh after an original edit | Fixed by `attachment-261203/REQ-5` | Editing the original does not automatically replace an earlier attachment's saved preview. |
| Preview retention | Fixed by `attachment-261203/REQ-5` | Saved previews follow the message's retention without a separate expiry. |
| First-release file and preview coverage | Fixed by `attachment-261203/REQ-1`, `REQ-4`, and `REQ-5` | Generate previews for supported images only. Eligible documents, archives, and other files remain attachable and downloadable. |
| First-release attachment limits and Admin control | Fixed by `attachment-261203/REQ-7` | Installation administrators can change defaults of 25 MiB per file, 100 MiB per message, and 10 attachments per message. This grants no access to Chat files. |
| Changed limits during unaccepted Send or Agent publication | Accepted by scoped delegation — `attachment-261203/ADR-D9` | Final acceptance checks the current installation policy. Accepted messages and published attachments are not revalidated against a later setting. |
| Agent preview generation boundary | Accepted — `attachment-261203/ADR-D11` | Generate Agent previews on the associated Computer and send only the derivative to preview storage. |
| Attachment metadata and preview access | Derived from `attachment-261203/REQ-3`, `REQ-5`, `REQ-6`, and D7 | The message retains its attachment identity and name when bytes are gone. Serving a stored preview requires current private Chat authority, not a current Computer session. |
| Retention while an accepted attachment message waits for delivery | Fixed by `attachment-261203/REQ-2` | Attachments of an eligible accepted message do not expire solely because of time spent waiting. |
| Retention of completed uploads before message acceptance | Fixed by `attachment-261203/REQ-1` | An upload not bound to an accepted message expires 24 hours after completion; the body is not sent with the expired attachment omitted. |
| User recovery from confirmed loss before native forwarding | Fixed by `attachment-261203/REQ-2` | Show the failed item; the owner reattaches and sends a new message. No in-place attachment replacement. |
| Retry after known non-delivery with intact attachments | Fixed by `attachment-261203/REQ-2` | The existing explicit Retry reuses the same body and complete ordered attachment set without another upload. |
| Retry retention after known non-delivery | Fixed by `attachment-261203/REQ-2` | Intact retryable files expire seven days after known non-delivery is confirmed, unless deleted or bound to a new accepted attempt first. |
| Chat delivery presentation and Retry eligibility | Fixed by `attachment-261203/REQ-2` | Do not expose a generic unconfirmed delivery state. Missing native evidence neither proves failure nor grants Retry or replay authority. |
| Hosted object-store cutover | Accepted — `attachment-261203/ADR-D8` | One active store, switched during planned attachment maintenance after copying and verifying retained objects. |
| Pending and preview byte cleanup authority | Accepted — `attachment-261203/ADR-D10` | Record exact cleanup work with the ownership change; resume physical cleanup from that work after restart. |
| Deployment verification | Pending | Verify both supported deployment shapes, including the real object-store crash and retirement boundaries. |

Deferred product policies remain with the requester. Resolve cancellation, retry before message acceptance, restart/replacement survival, and recovery from concrete connection or access failures where they affect behavior. Verify that recovery and cleanup preserve the existing native no-replay boundary without exposing internal evidence as a product state. Repository names, equivalent internal helpers, and fixture layout do not require decisions.

For browser exit, follow [existing admission and recovery](../spec/domain/conversation-storage.md#conversation-identity-and-product-input).
An incomplete upload cannot admit any part of the message. There is no
background browser continuation after the page is gone. Closing the browser
does not cancel an admission that reached the server or roll back accepted
work. If an admission reply is lost, read the existing request result and
use actual acceptance evidence. Neither browser exit nor a missing reply
establishes non-delivery, authorizes replay, or creates a new Chat status.
This boundary requires verification, not a separate product choice.

## Closed Discussion: Hosted Filesystem Ownership and Routing

Related authority: `attachment-261203/REQ-1`, `REQ-2`, and `REQ-6`.

The two proposals were a designated filesystem owner per Hosted deployment and
a filesystem owner per upload-serving Hosted instance. The requester clarified
that Distributed Hosted cannot select filesystem-backed pending storage. Both
proposals are out of scope; neither was accepted and no decision ID was issued.
The requester confirmed S3-compatible pending storage for Hosted attachment
exchange in `attachment-261203/REQ-6`; there is no remaining choice between
Hosted filesystem topologies.

## D1. Bind Completed Uploads at Queue Admission

- Decision reference: `attachment-261203/ADR-D1`
- Accepted by the requester on 2026-12-03.

Related authority: `attachment-261203/REQ-1`, `REQ-2`, and `REQ-6`.

**Current boundary.** [`SubmitInput`](../../../rust/crates/rpc/src/conversations/input.rs)
admits complete UTF-8 text only. [Store admission](../../../rust/crates/persistence/src/conversations/inputs.rs)
admits the outgoing item and, if needed, its initial conversation in the same
database operation. A retained request recovers the same item only for the same
target and body. The dispatcher handles readiness and qualifying Cloud wake
after acceptance; admission itself is not native pickup.

**Question.** For uploads already finalized in pending storage, should Send
bind the complete, ordered attachment set in the existing queue admission, or
should a separate durable preparation record reserve that set before enqueue?

- **A — Bind on queue admission.** One database operation revalidates the
  submitting authority, checks the upload records against expiry and concurrent
  deletion, and commits the outgoing body and ordered attachment references
  together. Exact recovery of a retained request also compares the ordered
  attachment set. A failed admission leaves no queued input or new wake
  authority and does not convert staged uploads into sent ones. Pending bytes
  remain in their designated store; the admission operation does not perform
  storage I/O.
- **B — Reserve the set in a durable preparation record first.** An
  authenticated preparation step freezes the same ordered set and reserves it
  under a request identity. The subsequent Send admission revalidates and
  consumes that record when it enqueues. The separate intended set can be looked
  up after an interruption before queue admission, but is neither an accepted
  message nor wake authority. It adds state transitions, recovery evidence, and
  cleanup for reservations that never enter the queue. It does not authorize
  automatically submitting a saved preparation record.

**Recommendation.** Choose A for the first version. Existing durable admission
already provides an all-or-nothing boundary and exact request recovery while
the input is retained. A separate preparation record is worthwhile only if
there is a need to retain a separately recoverable pre-enqueue send intent.
With either option, a failed byte transfer before any possible native effect is
distinct from an unresolved native call after possible forwarding, which
cannot be automatically replayed. This question does not decide the composer
affordance for incomplete uploads, pending expiry, or loss recovery.

**Decision:** A. Queue admission commits the body and exact ordered list of
references to eligible, finalized uploads as one database operation. The
operation revalidates private submission authority and upload eligibility under
the same admission boundary, including coordination with concurrent cleanup.
Recovering the same retained request requires an unchanged target, body, and
ordered attachment set; recovery creates no new queue item or wake authority.
Rejected admission commits neither a partial message nor a new wake. Uploaded
file bodies remain in pending storage and the admission transaction performs
no storage I/O. There is no separately durable pre-enqueue Send reservation.

This keeps one durable point of acceptance while leaving upload ingress,
Computer-side readiness, and product recovery policies to their own decisions.

## D2. Receive Browser Uploads Through Chapchoo

- Decision reference: `attachment-261203/ADR-D2`
- Accepted by the requester on 2026-12-03.

Related authority: `attachment-261203/REQ-1`, `REQ-6`, and
`attachment-261203/ADR-D1`.

**Current boundary.** [Chat web](../spec/domain/conversation-web.md) sends
bounded text pieces through the owner client, not binary uploads.
[The public web boundary](../spec/domain/deployment.md) can reach private
backend services; the chart has no browser-facing object storage contract.
Nothing in the current path establishes binary streaming throughput or limits.

**Fixed completion boundary.** A browser indication of success is not admission
evidence. A trusted Chapchoo write or verification must establish a complete,
size- and integrity-checked byte identity that cannot be changed by further
browser writes. Only after the current private authority is revalidated may the
upload be marked finalized for D1. This creates no Chat message and requests no
Computer startup. Storage I/O does not run in the database transaction.

**Question.** Should the Hosted browser send file bodies through Chapchoo as
Standalone Mac does, or write directly to the configured S3 service?

- **A — Chapchoo receives and streams the bytes in both deployment forms.**
  The existing authenticated browser/backend boundary is extended with a
  bounded binary upload path, separate from text ingress. The backend writes
  to S3 in Hosted and to the local filesystem on Mac and owns completion
  evidence. S3 can remain reachable only to the backend; the browser does not
  hold storage grants. Hosted upload traffic and active connections traverse
  Chapchoo, so streaming, limits, backpressure, and ingress behavior need
  verification. This does not require a separate relay deployment.
- **B — The Hosted browser writes directly to S3; Mac still uploads to
  Chapchoo.** Chapchoo authorizes a short-lived write for one reserved upload
  and subsequently verifies and finalizes the stored bytes. Hosted moves bulk
  upload traffic off its backend, but browsers must reach the S3 endpoint with
  the required origin policy. The supported provider must enforce an
  appropriate write-size bound, and verification must pin the bytes against
  later writes, for example by sealing them under a backend-only key with
  source identity verified. An ordinary
  [S3 presigned URL](https://docs.aws.amazon.com/AmazonS3/latest/userguide/using-presigned-url.html)
  may be reused until expiry, and an ordinary PUT can overwrite the key. URL
  issuance, browser success, or a metadata check of a still-writable key alone
  does not establish completion. These conditions need testing against the
  supported S3-compatible implementation.

**Recommendation.** Choose A for the first version unless expected upload
traffic justifies B's additional exposure and storage compatibility contract.
A uses one browser-side authorization and upload path while allowing private
S3. It does not reuse the text transfer limits, fix attachment limits or retry
policy, or select the later path from pending storage to the Computer.

**Decision:** A. In both deployment forms, Chapchoo receives authenticated,
bounded binary uploads and streams them to the deployment's pending store:
filesystem on Standalone Mac and S3-compatible storage on Distributed Hosted.
Chapchoo owns completion verification and finalization; the browser receives
no direct storage write grant. The upload path is separate from text ingress
and does not need a separately deployed relay. Upload finalization alone
admits no message and grants no startup authority.

This choice keeps one browser upload path without requiring browser access to
S3. The trade-off is that Chapchoo owns upload bandwidth, backpressure, and
connection bounds. Exact product limits, upload recovery, the backend-to-
Computer byte path, and retention are outside this decision.

## D3. Let the Current Connector Pull the Accepted Originals

- Decision reference: `attachment-261203/ADR-D3`
- Accepted by the requester on 2026-12-03.

Related authority: `attachment-261203/REQ-2`, `REQ-4`, `REQ-6`,
`attachment-261203/ADR-D1`, and `attachment-261203/ADR-D2`.

**Current boundary.** The execution-local [Connector](../spec/domain/connector-process.md)
opens and authenticates its own connection. Its
[`PullInput`](../../../rust/apps/chapchoo/src/connector/operations.rs) calls
retrieve bounded text after possible forwarding has been recorded; they are
not a pre-forwarding attachment API. The
[Control stream](../spec/domain/computer-control-rpc.md#stream-and-call-lifetime)
has bounded transient commands and a frame cap, not a bulk byte path or
durable transport log.

**Question.** For an accepted attachment message, should the current
Connector request its files from Chapchoo, or should a server worker
initiate delivery over a separate Connector data channel?

- **A — Connector pulls from Chapchoo.** The server selects the eligible
  input and exact current execution under the existing queued-input authority.
  The Connector requests only the files in that accepted input over an
  authenticated, bounded data RPC. Chapchoo reads from S3 in Hosted and
  authorizes the transfer without issuing storage credentials or read URLs
  to the Computer. On Mac, a local path can perform the same verified
  handoff without a network copy where appropriate. The receiver controls
  demand and local capacity; Chapchoo still carries the Hosted bytes and must
  separately qualify transfer and staging, rather than reusing `PullInput`.
- **B — Chapchoo pushes via a dedicated Connector data channel.** The
  Connector opens a bounded bulk receiver channel to Chapchoo, so it need
  not expose an inbound listener. A server worker schedules and streams
  the accepted files to the exact current receiver. This allows server-side
  bulk scheduling and proactive sending, at the cost of a separate channel
  registry, cross-instance routing, reconnect and backpressure handling,
  and coordination between channel, claim, and local staging capacity.
  It does not use the existing Control command stream for bulk bytes.

**Shared boundary.** Byte transfer authorizes only staging for the exact
accepted input and execution, not starting a harness turn. In both options,
the receiver verifies the full ordered manifest's file identities and reports
verified placement on that execution. The final native-forwarding gate
revalidates the still-current claim, private scope, lifecycle/route, native
target, and matching staging evidence. Files on a replaced execution or
partially written files do not satisfy that gate. Neither a byte-transfer ACK
nor a staging report means the Agent accepted the message. A transfer-only
failure before any possible native effect is distinct from an uncertain
native forwarding or setup effect; it cannot clear a preexisting possible
native fact or permit replay. Product retry, pending-byte retention and
cleanup timing remain open.

**Recommendation.** Choose A for the first version. The Connector already
initiates authenticated pulls; a distinct pre-forwarding file transfer can
follow that direction without a separately routed bulk receiver or widening
who can read S3.

**Decision:** A. The current Connector pulls only the accepted input's
attachment set under an authenticated, bounded, pre-forwarding byte
contract with Chapchoo. Chapchoo owns S3 reads in Distributed Hosted and
issues no storage credentials or read URLs to the Connector. A same-Mac
handoff may avoid a network copy but must satisfy the same staging boundary.
The full set must be verified on the exact current execution before granting
native input forwarding; that verification is not native acceptance. A
partial transfer or evidence from a superseded execution cannot authorize
forwarding. Transfer-only failure does not erase a possible native effect
or authorize replay. The existing Control command stream remains separate
from file bytes.

This follows the Connector's existing pull direction without adding a
separately routed receiver. Pending-byte retention, product retry behavior,
and presentation of the staged files to the stock harness remain separate.

## D4. Include Original File References in the Same Native Input

- Decision reference: `attachment-261203/ADR-D4`
- Accepted by the requester on 2026-12-03.

Related authority: `attachment-261203/REQ-2`, `REQ-6`, and
`attachment-261203/ADR-D3`.

**Current boundary.** The [Chapchoo Codex adapter](../../../rust/crates/harness/src/runtime/app_server.rs)
currently sends one text item to `turn/start` or `turn/steer`. The pinned
[Codex 0.171.0 input schema](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/app-server-protocol/schema/typescript/v2/UserInput.ts)
has specialized inputs such as `localImage`, but no general file input.
`localImage` resolves a file on the App Server host; it does not deliver the
original to the execution. File-byte staging and model input are distinct.

**Question.** Should the same native input carry a bounded list of the staged
originals, or should it point to a separate index file on the Computer?

- **A — Include the file references in the same native input.** Alongside
  the unchanged user body, Chapchoo renders bounded attachment context for
  the exact input, with the accepted file order, display names, and
  harness-readable managed paths. The Agent can address each original using
  its existing file tools without a separate discovery step. Native input
  size and native history now include that context, so its representation
  must fit the verified budget even at the supported product limits, without
  trimming the user body or silently dropping attachments.
- **B — Include only a reference to a per-input local index.** The Connector
  stages a bounded index identifying the ordered original files and the
  native input tells the Agent where to read that index. This keeps
  attachment metadata compact in the initial native input even for larger
  sets. It introduces another file whose identity, placement, current
  readability and lifecycle must match the exact set. The Agent must read
  the index before it can address an original.

**Shared boundary.** Both use the original files placed by D3 under normal
harness tool and filesystem authority. The paths are scoped to verified files
on the current execution; browser filenames are data, not executable text,
path authority, or instructions. Keep the user body and browser Chat receipt
unchanged. Attachment context is associated with the same native start or
steer, not a separate message or inference. Neither option grants wider
sandbox permissions, promises automatic visual understanding, nor requires
inline file bytes, provider file IDs, a new file tool, or a harness patch.
Verify actual read access in the target harness sandbox on both deployment
forms; host-side placement alone does not prove it.

**Recommendation.** Choose A for the first version if the complete
representation fits the supported input budget. It makes the original files
discoverable in the same work request without a second file or read step.
Exact format coverage, limits, and whether to add richer media inputs have
not been decided here.

**Decision:** A. Chapchoo delivers the accepted user body and bounded
attachment context in one native input, whether starting or steering a
turn. The context describes the exact ordered attachment set by display
name and harness-readable managed path on the current execution verified
under D3. The Agent opens the staged originals with its existing tools
and permissions. Browser Chat continues to display the original user
body and separate attachment metadata. There is no separate index file,
turn, or requirement to inject file bytes into the model input.

The complete body and attachment context must fit the verified input
budget without truncation or omission. The text-only path stays unchanged.
Verification must show that the unmodified harness can read the originals
under normal sandbox permissions in each deployment form. Format limits
and additional native media inputs are outside this decision.

## D5. Publish Agent Files in the Same Explicit Chat Send

- Decision reference: `attachment-261203/ADR-D5`
- Accepted by the requester on 2026-12-03.

Related authority: `attachment-261203/REQ-3`, `REQ-4`, `REQ-6`, and
`attachment-261203/ADR-D4`.

**Current boundary.** The [built-in `send`](../spec/domain/server-tools.md#authority-and-publication)
publishes text to the fixed private conversation of the authenticated native
launch. It applies the Work action and Chat receipt together. It has no
file arguments or file transport. The
[user receipt publication fence](../spec/domain/server-tools.md#user-receipt-publication-order)
prevents a dependent Agent publication from outrunning its user receipt.
An uncertain tool outcome is not authority to publish again.

**Question.** Should the Agent specify eligible local files in the existing
`send` invocation, or prepare attachment references in a separate call and
then pass them to `send`?

- **A — Name the files in the same `send` invocation.** For actions that
  publish a Chat message, the Agent specifies the files with the message.
  Chapchoo's Computer-side boundary resolves and validates the selected
  eligible files under the exact current launch's authorized scope as a
  bounded pre-commit step. The publication transaction revalidates the
  current authority and commits the Work action, Chat receipt, and validated
  attachment references together. The Agent has one explicit publication
  call, but that call must own an additional prepare/validate dependency
  before its commit. If validation fails, it publishes neither a partial
  message nor a Work transition for that invocation.
- **B — Prepare scoped references first, then publish with `send`.** A
  separate Agent-facing operation validates local files and returns scoped
  attachment handles. Preparation publishes nothing and has no Work effect.
  The Agent can check the prepared set before posting. The final `send`
  validates and binds the eligible handles to its receipt. This separates
  preparation latency from publication but adds a tool call, handle
  lifecycle, and cleanup for abandoned preparations, plus exact scope and
  freshness checks between the two calls.

**Shared boundary.** Neither tool call carries original file bytes as
arguments. A caller-supplied path is a selector, not authority to open an
arbitrary host file. File resolution must enforce the actual Agent/Computer
scope and must not borrow broader Connector or host privileges. Publication
targets the launch's fixed private conversation and retains its existing
user-receipt ordering. Ordinary model output and path text do not publish
attachments. The posted original remains on its associated Computer; a
published reference alone authorizes no browser read. Preview generation,
the eligible source locations, and how to treat later edits or moves are
separate decisions.

**Recommendation.** Choose A. It keeps the Agent's intentional text and file
publication in one call and avoids a separately managed preparation handle.
File validation belongs before commit, without file I/O inside the database
operation; uncertain publication remains subject to the existing no-replay
boundary.

**Decision:** A. An Agent specifies eligible local files in the same explicit
`send` invocation that publishes its Chat message. Chapchoo resolves and
validates those files under the current launch's authorized Computer scope
before commit. The database operation revalidates publication authority and
commits the Work transition, message, and ordered attachment references
together. Failed file validation publishes no partial message or related
Work transition. Original bytes do not travel as tool arguments or become a
Chat archive. There is no separate Agent-facing preparation action.

The fixed recipient, user-receipt ordering, and prohibition on replaying
uncertain publication remain. The existing text-only tool behavior is
unchanged. Eligible file scope, reference behavior after changes, and
authorized browser byte paths are separate decisions.

## D6. Stream Computer Originals Through the Existing Chat Web Service

- Decision reference: `attachment-261203/ADR-D6`
- Accepted by the requester on 2026-12-03.

Related authority: `attachment-261203/REQ-4`, `REQ-5`, `REQ-6`, and
`attachment-261203/ADR-D5`.

**Current boundary.** [Chat](../spec/domain/conversation-web.md) uses the
existing request-owned web session, and
[Chat receipt reads](../spec/domain/conversation-storage.md#independent-chat-receipts)
revalidate the current private Agent, Team, and exact conversation.
Those reads retrieve receipt metadata and bounded text, not Computer file
bytes. The [deployment chart](../spec/domain/deployment.md) exposes the
web front door separately from private backend RPC; it has no browser
route for original Computer files.

**Question.** Which public HTTP component should serve original bytes
after the owner asks to open or download an attachment?

- **A — Stream through the existing Chat web service.** A same-origin
  binary HTTP route uses current Chat request authentication and streams
  the authorized bytes from the associated Computer via the Chapchoo
  backend. The browser can navigate to the image response or use its
  normal download handling; the web service need not assemble a full
  file in memory. There is one existing web ingress to operate and one
  session boundary to extend, but Chat web replicas also bear concurrent
  transfer bandwidth and connection capacity.
- **B — Route a dedicated file transfer path to a separate HTTP edge.**
  Keep the same browser origin and Chat session, but route that path to a
  separately scalable transfer component in Hosted. That component
  validates the current session and calls the same authoritative backend
  read admission; it does not treat a file URL or a trusted proxy header
  as authority. This isolates long-transfer load from Chat web replicas
  at the cost of another HTTP component, routing and session-boundary
  integration. Standalone Mac would host the equivalent path inside
  the app's own backend.

**Shared boundary.** Each original read is authorized for the current
session, private Agent, Team, conversation and selected attachment,
then routed to the associated Computer's current authorized execution.
The browser never opens an arbitrary Computer path or uses S3 as an
original source. There is no bearer-only file link or read-triggered
startup. A stopped or unreachable Computer is not independent evidence
of a missing original. Use a bounded, backpressured byte response and
prevent shared caching. Only supported, verified image types may render
inline; other originals download with safe response metadata. The scope of
the first supported format list, reference semantics after an edit or move,
and preview storage are not decided here.

**Recommendation.** Choose A for the first version. It uses the current
Chat session boundary without another public service. Verify binary
streaming, cancellation, response headers, and current-authority checks
under the real ingress. Consider B only if measured traffic or isolation
needs justify a second independently deployed HTTP component.

**Decision:** A. The existing Chat web service owns the same-origin HTTP
response for an explicit original open or download. The backend revalidates
the current session, private Agent, Team, exact conversation, and selected
attachment and resolves the file on the associated Computer under current
execution authority. The bytes stream through Chapchoo under bounded
capacity without whole-file buffering in the web service. The route grants
no authority by URL alone, writes no permanent Chat copy, and does not
request startup. There is no separate transfer edge for this version.

The original remains independent of the preview. The serving path does not
choose the file identity policy after an edit, move, or replacement; that
policy is a product decision.

## D7. Store Chat Preview Bytes Separately From Pending Uploads

- Decision reference: `attachment-261203/ADR-D7`
- Accepted by the requester on 2026-12-03.

Related authority: `attachment-261203/REQ-4`, `REQ-5`, and `REQ-6`.

**Current boundary.** [Chat receipts](../spec/domain/conversation-storage.md#independent-chat-receipts)
can be read without a current native session. The feature has no accepted
preview byte store. The deployment storage prerequisite in REQ-6 specifies
pending attachment bytes; it does not set preview retention or location.

**Question.** Where should independently readable, generated preview
bytes live after the original has been delivered or shared?

- **A — Reuse the deployment's storage infrastructure with a separate
  preview namespace.** Store previews in a separate app-managed directory
  on Standalone Mac and a dedicated preview prefix in the configured S3
  storage on Distributed Hosted. The pending upload cleanup rules never
  select previews. Chapchoo can read an existing preview without reading
  the associated Computer. This adds no second storage service, but
  previews and pending uploads share the storage service's failure domain.
- **B — Give previews a separately configured store.** Use an independent
  preview store in Hosted and keep a local app-managed preview directory on
  Standalone Mac. This can isolate retention, capacity, and provider failure
  from pending uploads if the stores are actually independent. It adds
  configuration, permissions, rollout and recovery checks; a second bucket
  on the same service alone does not isolate service outages.

**Recommendation.** Choose A for the first version. Reuse physical
infrastructure while giving previews their own lifecycle and access
checks. Neither option changes the source of originals, makes a storage
locator sufficient authority, or decides preview generation, refresh
after edits, retention duration, or supported formats.

**Decision:** A. Store generated preview bytes in a dedicated app-data
directory on Standalone Mac and a dedicated prefix in the configured
S3-compatible store on Distributed Hosted. A preview can be served from that
namespace without the associated Computer, subject to current private Chat
authority. Pending-upload cleanup does not select preview bytes. The stores
share the deployment's underlying storage failure domain but not their
lifecycle rules. This decision does not archive originals or select preview
generation, refresh, or retention policy.

## Feasibility Note: Original Identity Is Not Content Equality

`attachment-261203/REQ-4` requires reading the current contents of the same
file at the shared location and forbids granting access to a replacement. A
local Linux ext4 probe observed the same device and inode after an in-place
edit, despite a changed digest. Renaming a distinct file with identical bytes
over that path changed the inode without changing the digest. A path or digest
alone therefore cannot implement both requirements. An editor that saves by
replacing the file may present the same filename even though the filesystem
object changed.

The [existing local project-file checks](../../../rust/crates/harness/src/project.rs)
compare file descriptors and metadata within an operation; this is not evidence
of durable identity across close, restart, or remount. The
[Hosted chart](../../../infra/charts/chapchoo/README.md) allows the cluster's
default StorageClass. Verify the candidate identity evidence on Standalone Mac
and on the actual supported Hosted volume profiles, including replacement and
remount. Do not treat an unqualified inode match or a reused path as authority
to stream a file. No new identity mechanism has been accepted here.

A follow-up Linux ext4 probe obtained an opaque comparison token from an
ordinarily opened descriptor using
[`name_to_handle_at`](https://man7.org/linux/man-pages/man2/open_by_handle_at.2.html).
Without `CAP_DAC_READ_SEARCH`, it survived process reopen and in-place editing
and rejected a distinct replacement with identical bytes and copied user
extended attributes. The latter also rules out a copyable attribute alone.
The probe did not open files by handle, test a remount, or use the production
seccomp profile. The supported
[Docker](../spec/domain/computer-docker.md) and
[Kubernetes](../spec/domain/computer-kubernetes.md) profiles drop capabilities;
a candidate may compare identity on the normally opened file, not bypass
the authorized path or use a privileged open-by-handle fallback.
[Apple's persistent object ID capability](https://developer.apple.com/forums/thread/100525)
is volume-dependent, and
[its file resource identifier is not persistent across restart](https://developer.apple.com/forums/thread/656787).
Qualification must establish volume identity and replacement discrimination
on the actual release profiles. No Mac execution or Hosted remount was tested.

The reviewed [Moby default filter](https://github.com/moby/moby/blob/3c06ebd876687555fdf030a3307a66908c4fa57c/profiles/seccomp/default_linux.go#L547-L577)
places `name_to_handle_at` behind `CAP_SYS_ADMIN`, unlike the reviewed
[containerd filter](https://github.com/containerd/containerd/blob/v2.2.0/contrib/seccomp/seccomp_default.go).
The probe therefore does not qualify the default Docker deployment. Do not
raise capabilities or relax the supported security profiles to make it pass.

A second local ext4 probe read the inode generation from an already authorized,
normally opened read-only descriptor with `FS_IOC_GETVERSION`. The inode and its
generation matched on reopen after an in-place edit, differed after equal-byte
replacement, and distinguished an observed reuse of the numeric inode. This
generation describes file-object identity, not content revision. This is an
ext4 candidate, not a cross-filesystem guarantee; the actual release runtime,
volume identity, remount behavior, and Mac access still require verification.

**Verification disposition.** `attachment-261203/REQ-4` and `REQ-6` remain
the product authority. Check original-file identity in the existing Standalone
Mac and Distributed Hosted deployment forms under their normal permissions,
including in-place edits, same-path replacement, and reopen after restart
or remount. If an existing deployment fails these checks, record the exact
profile, failed check, and effect on the requirement before proposing a
change. Missing evidence is a verification gap, not a decision to exclude
a deployment or volume from attachment support.

## D8. Change the Hosted Attachment Store During Planned Maintenance

- Decision reference: `attachment-261203/ADR-D8`
- Accepted by the requester on 2026-12-04 (KST).

Related authority: `attachment-261203/REQ-2`, `REQ-5`, `REQ-6`, and
`attachment-261203/ADR-D7`.

**Current boundary.** The [deployment chart](../spec/domain/deployment.md)
does not provide an attachment store or relocation protocol. Changing the
physical object namespace is different from rotating credentials for the same
store. Eligible accepted uploads have no age expiry, and saved previews
follow their messages; waiting for the 24-hour draft expiry cannot clear
the old store. Computer originals do not participate in this cutover.

**Question.** Does the first release require a live store migration, or is
an operator-run cutover during planned attachment maintenance sufficient?

- **A — One active storage location, changed during planned maintenance.**
  Quiesce attachment admission and background object mutations, including
  in-flight finalization and cleanup. Copy and verify the referenced pending
  files and retained previews at the destination while preserving their
  logical keys and namespace separation. Switch all affected workers to
  the destination before resuming. Do not treat an empty destination as a
  valid replacement, or resume on the old store after writes on the new one
  without reconciling them. This avoids a persistent multi-store runtime
  but requires an attachment maintenance window and a verified procedure.
- **B — Keep old and new storage locations readable during live migration.**
  New writes select the destination, while existing references continue
  to use their exact store until a verified copy and reference change.
  This avoids a deliberately scheduled attachment pause, but adds
  multi-store location state and credentials, per-object read and cleanup
  coordination, migration recovery, and a positive retirement check.
  Previews cannot be expected to age out while their messages remain.

**Recommendation.** Choose A for the first release unless keeping the
attachment feature available during a physical store move is required.
In either case, verify bytes and references, not just object counts or
ETags: [S3 ETags are not always whole-object digests](https://docs.aws.amazon.com/AmazonS3/latest/API/API_Object.html).
Do not claim tested migration on an S3-compatible service before verifying
its actual behavior. Neither option changes ordinary text-only chat behavior
or authorizes deployment work.

**Decision:** A. Distributed Hosted uses one active object storage location.
An operator changes the physical namespace during planned attachment
maintenance. Quiesce affected writes and cleanup, copy and verify the
referenced pending attachments and saved previews without changing their
logical keys, and switch all affected workers before resuming. An unverified
destination cannot take over. After destination writes resume, reverting
configuration alone is not a safe rollback. There is no live multi-store
migration in the first release.

The scope is a change of storage location, not ordinary credential rotation
on that location. Existing text-only chat is not an attachment maintenance
dependency, and Computer originals are not copied as part of the cutover.

## Feasibility Note: Preview Coverage Is Separate From File Delivery

`attachment-261203/REQ-1`, `REQ-3`, `REQ-4`, and `REQ-5` distinguish
visual previews from using the original. The
[current web capture renderer](../../../typescript/apps/web/src/features/computers/chat/components/ConversationBody.tsx)
displays captured PNG, JPEG, GIF, and WebP media. That does not establish a
Chat upload, thumbnail generation, or original-read contract.

The confirmed first-release format scope is in the Requirements. File card
presentation and download do not require rendering or extracting documents
or archives in Chat. Only verified supported raster originals can open
inline. Thumbnail decoding needs a separate resource budget from the
original byte budget; the decoder's input and output resource limits and
the limits for accepted attachments are not established by the existing
capture renderer.

## D9. Check Current Attachment Limits at Message Acceptance

- Decision reference: `attachment-261203/ADR-D9`
- Selected on 2026-12-04 (KST) under the requester's delegation of this decision.

Related authority: `attachment-261203/REQ-2`, `REQ-3`, and `REQ-7`
(`attachment-261203/ADR-D1`, `ADR-D2`, and `ADR-D5`).

The existing [text input limits](../spec/domain/conversation-storage.md#internal-input-owner-and-setup-facts)
cover buffered UTF-8 and RPC frames, not original files. In the accepted
Hosted path, Chapchoo handles both upload into pending storage and staging
from that storage to the Computer. Byte budgets bound transfer, storage,
and retry costs; a separate count bound constrains metadata and the file
references sent to the harness. The first-two preview layout is not a
count limit.

The defaults and Admin configurability are confirmed in `REQ-7`.
[Admin's display settings](../spec/domain/display-settings.md#display-settings)
provide an existing protected installation-settings pattern, not an
attachment policy implementation. Admin changes policy, not private
attachment authority. Chapchoo needs one authoritative policy for both
new outgoing admission and Agent message publication; client guidance is
not the final decision. Independently validated streaming and decoding bounds
remain necessary even when an administrator raises the message limits.

If the administrator lowers the limit while a new Send is uploading
files or while an Agent publication is preparing files, two outcomes are
possible:

- **A — Use the current setting at acceptance.** A new message that has
  not committed yet must fit the new limit. An in-progress transfer may
  already have spent bandwidth; show the limit that prevented the new
  message rather than accepting only its text. There is no separate
  reservation of a former setting.
- **B — Honor the setting when the operation started.** An eligible
  upload or preparation can still finish above a newly lowered limit.
  Reserve the earlier policy for an exact, bounded operation and carry
  that authority across split roles until acceptance. Admin must be able
  to distinguish the new default from work still allowed under the old
  setting.

**Decision:** A. The authoritative acceptance operation checks the current
installation policy as part of admitting a new Send or committing an Agent
publication. A completed Admin policy edit that wins before acceptance
governs that acceptance. Upload-time resource bounds or UI guidance do not
reserve a prior policy, so there is no policy history or grace window.
If an unaccepted message no longer fits, reject the whole message with the
applicable limit. Never apply a later policy to existing acceptance evidence,
deliveries already admitted, or reads of published attachments.

This chooses one policy boundary without changing the REQ-2 Retry contract
for a retained failed item. It does not define the operational maxima a
release profile can sustain.

## D10. Record Exact Cleanup Work With Object Retirement

- Decision reference: `attachment-261203/ADR-D10`
- Accepted by the requester on 2026-12-04 (KST).

Related authority: `attachment-261203/REQ-1`, `REQ-2`, `REQ-5`, and `REQ-6`;
`attachment-261203/ADR-D1`, `ADR-D3`, `ADR-D7`, and `ADR-D8`.

**Current boundary.** [Chat admission and recovery](../spec/domain/conversation-storage.md#conversation-identity-and-product-input)
own the accepted input and native pickup facts. The current
[Chat schema](../../../rust/crates/persistence/migrations/postgres/00000000000023_chat_messages/up.sql)
cascades message rows on conversation removal; a relational cascade does not
delete external bytes. A disconnected waiter or missing native result is
not evidence of non-delivery and cannot start the known-failure expiry clock.

**Question.** Should Chapchoo record exact cleanup work when it ends file
ownership, or discover cleanup candidates by inventorying storage?

- **A — Record exact cleanup work with the ownership change.** The same
  database operation that retires a reference records the exact generated
  storage key as cleanup work before losing that reference, including
  conversation removal. A bounded existing backend worker processes those
  keys outside the transaction, without listing the entire store on a normal
  pass. An uncompleted cleanup remains discoverable after restart. This adds
  durable operational metadata and requires each ownership-ending path to
  preserve that work before cascading. It requires no new service.
- **B — Discover cleanup from stored object inventories.** A bounded sweep
  lists the private namespaces and reconciles each candidate with the
  authoritative database and any still-live write ownership. This can discover
  files missing from deletion work, including abandoned writes. It adds
  inventory permissions and recurring listing/reconciliation cost. An object
  missing from a database snapshot must not be deleted based on that
  observation alone; retirement still has to exclude later adoption or write.

**Shared boundary.** The exact ownership check serializes retirement with
Send and explicit Retry. Admitted files stay live; once retirement wins, the
old object cannot be newly bound. For in-progress writes, physical cleanup
also requires settlement or a storage-specific fence against late completion;
an expired claim or a lost write response does not suffice. Never delete a
Computer original or apply a blanket age rule to admitted pending files or
retained previews. Do not count an unconfirmed external deletion as completed.
Under D8, quiesce object mutations before switching stores.

**Recommendation:** A for routine retirement. It follows committed changes
and avoids a recurring full-store inventory. Repair of an orphan that lacks
ownership evidence is not authority for a broad automatic delete.

**Feasibility evidence:** A disposable SQLite and local-files model exercised
both admission/retirement transition orders, Retry rebinding, removal of an
owning row, and reopen before and after physical deletion. This exercised
serialized outcomes, not concurrent Chapchoo operations, PostgreSQL, a real
S3-compatible store, or Mac. Those remain verification obligations.

**Decision:** A. Record the exact retired pending or preview object as durable
cleanup work in the same database operation that ends its ownership, before
losing the reference. A bounded backend worker processes that record outside the
transaction, and unfinished work remains discoverable after restart. Routine
cleanup does not depend on scanning the storage inventory. Serialization against
Send and Retry protects an object that has acquired a live owner. Physical deletion
requires evidence that any write to the retired object cannot complete later and
that the deletion has completed for that exact object. Cleanup never targets a
Computer original or a preview still owned by a retained message. No retention
period or native retry rule changes.

## D11. Generate Agent Image Previews on the Associated Computer

- Decision reference: `attachment-261203/ADR-D11`
- Accepted by the requester on 2026-12-04 (KST).

Related authority: `attachment-261203/REQ-3`, `REQ-4`, `REQ-5`, and `REQ-6`;
`attachment-261203/ADR-D2`, `ADR-D5`, `ADR-D7`, and `ADR-D10`.

**Current boundary.** [Server tools](../spec/domain/server-tools.md)
authorize the exact native launch and fixed conversation. Tool arguments
and results are bounded metadata, not a byte path. For user uploads the
backend already receives the original under D2. For Agent shares the
original is on the Computer; D5 validates the share and D7 stores only
the preview independently. There is no attachment preview generator in
this path today.

**Question.** For an image shared by the Agent, should Chapchoo generate
the preview on the Computer or transfer the original to the backend for
preview generation?

- **A — Generate near the original.** Chapchoo's Computer-side component
  derives a bounded raster preview from the exact authorized file selected
  during share preparation. Only the derivative crosses to backend
  preview storage in Hosted; the `send` invocation carries references,
  not image bytes. User-upload previews can use the same processing rules
  at the backend, which already has their bytes. The Computer profile
  must have a verified decoder and resource envelope for untrusted data.
- **B — Generate at the backend for both directions.** The Computer
  streams the exact authorized Agent original into a bounded backend
  decoder during share preparation; the backend retains only the
  derivative, not an archive of the original. This concentrates decoder
  dependencies and workload in the backend but adds an original-sized
  transfer and a publication-time data path even if no browser ever
  requests the original.

**Shared boundary.** Both derive from the file selected for sharing; a
later replacement or edit at the path cannot silently substitute newer
bytes for that preview. The derivative has independent verification,
read authorization, and retention under D7. Unbound derivative bytes
are subject to D10. This decision chooses the byte and processing
boundary, not the decoder library or the exact behavior on a preview
generation failure. Profile throughput and tool observation budgets
remain verification obligations.

**Recommendation:** A. Avoid sending a Computer original to the backend
just to generate a thumbnail. Reuse a common bounded decoder contract
without requiring a separate preview service.

**Decision:** A. During Agent share preparation, the Chapchoo component on
the associated Computer generates a bounded derivative from the exact image
authorized for that share. Only preview bytes travel to the backend for
preview storage, on a bounded data path separate from the `send` tool
arguments. For a user attachment, the backend can derive the preview from
the bytes it already receives under D2, applying the same supported-format
and resource rules. No separate preview service or transfer of the Agent's
original for preview generation is required.

Preview persistence and reads remain independently authorized by D7.
Retirement of an unbound derivative follows D10. The Computer's decoder
budget and the overall publication budget need verification in the target
profiles. This decision does not establish a new preview failure policy or
alter the original-read contract.
