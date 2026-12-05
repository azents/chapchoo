---
title: "Chat File Exchange Phase 2 Execution Plan"
created: 2026-12-04
tags: [conversation, attachments, computer]
---

## Phase Execution Plan

- Phase: 2 — Submission and Computer exchange
- Branch/base: `feat/chat-file-exchange-backend` → `feat/chat-file-exchange-foundation` (`c0d8780`)
- PR boundary: implement backend ingress/store and atomic acceptance, exact Retry, current-Connector staging and native pickup, and explicit Agent publication, without activating an incomplete product route.
- Inputs: [implementation plan](attachment-261203-implementation.md), [Phase 1](attachment-261203-phase-1.md), [approved Design Revision 1](../design/attachment-261203-chat-file-exchange.md#design-approval).
- Approved Design mechanisms: M1–M6, M9, M10, M13–M17 (backend portions).
- Authority references: `attachment-261203/REQ-1` through `REQ-3`, `REQ-5` through `REQ-7`; `attachment-261203/ADR-D1` through `ADR-D5`, `ADR-D7`, `ADR-D9` through `ADR-D11`; [current queue boundaries](../spec/domain/conversation-storage.md), [launch-bound tools](../spec/domain/server-tools.md), [route authority](../spec/domain/peer-delivery.md).
- Scope delta from Revision 1: [Distributed Hosted only for this stack](attachment-261203-implementation.md). Standalone is a future capability. Keep common contracts and ownership/authorization rules deployment-neutral; select storage, file/volume identity, and runtime at the deployment boundary. No Standalone implementation or test gate in this phase; no replacement mechanism proposed. Tracked Requirements and Design approval still name both profiles and must be reconciled before the snapshot is marked implemented.
- Removal obligations: none; retain native input and receipt ordering, exact recovery, and text-only delivery authority.
- Absence verification: no pending bodies in SQL, direct store grants or Hosted filesystem fallback; no body-only partial admission/forward, stale-execution staging or automatic retry on uncertain outcomes; no original transfer for Agent preview.
- Non-goals: browsing UI, original read HTTP surface, Admin UI, cutover/release qualification, changed error/cancellation policy or rollout before capable peers.

| Workstream | Owner | Owned paths | Fixed interface | Validation |
| --- | --- | --- | --- | --- |
| Authority and lifetime | Primary agent | `rust/crates/persistence/`, focused engine fixtures | Scope-bound write reservation and verification, current-policy commit, ordered exact-set binding, pre-forward gate, retirement and success/known-failure facts | Real SQLite and PostgreSQL transaction tests |
| Binary paths and stores | Primary agent | `rust/crates/{service,rpc,protocol}/`, `proto/chapchoo/`, generated Node client, store adapter/composition in `rust/apps/chapchoo/` | Separately bounded streams, current scope, independently confirmed write/delete, no generic file proxy | Owned adapter faults, generated contracts, Node/Rust interop |
| Computer and stock harness | Primary agent | Connector/native `rust/apps/chapchoo/` modules, `rust/crates/harness/` and product fixtures as needed | Exact claim manifest, complete staging, one start/steer, current-launch `send` with derivative-only preparation | Stale claim, native uncertainty, explicit whole-set publication, normal stock harness tool read |

- Integration order: transactional upload and admission → adapter/ingress and retry/retirement → Connector staging and forwarding fence → share preparation and publication → integrated validation and scope check.
- Independent review: `/root/chat-file-exchange-reviewer`, read-only on the integrated stable diff.
- Final validation: affected domain/store/transport/native tests, full Rust and generated RPC checks, deterministic faults; record actual S3 and stock harness prerequisites separately. Current Specs only describe verified reachable changes.
- Scope-drift check: safe transport/readiness evidence is not native acceptance; no permission by URL, no resend, no new wake lane. If an actual product/ADR conflict appears, isolate the affected lane and retain independently approved work.
- Initial checkpoint: phase 1 is open on PR #178. Do not inspect GitHub CI until all three PRs are open.

### Phase 2 verification checkpoint

- The queue classifies attachment work apart from text and uses separate opt-in staging and forwarding predicates. Only a fresh grant for the pinned execution can send one attachment command; an existing grant or uncertain response does not authorize another command. Local and database tests for this boundary do not prove native pickup.
- The local Linux/ext4 mount does not qualify a Hosted Computer volume. Qualify identity on the opened descriptor after in-place edit, equal-byte replacement, reuse where observable, rename, process restart, same-volume remount and volume replacement on the normal Hosted profile.
- On the unmodified Codex 0.171.0 Linux x86-64 distribution (`@openai/codex@0.171.0-linux-x64`, package integrity verified), a disposable stdio/loopback probe observed one `turn/start` and one `turn/steer` in the same turn. Each produced one `item/completed` user item with its exact client marker and unchanged attachment-bearing text; both text inputs also reached the loopback provider. Both shell reads failed because the local kernel/runtime denied bubblewrap user namespace creation. No actual bytes, Connector pickup, or Chapchoo receipt were demonstrated; no sandbox settings or privileges were relaxed.
- Keep the native lane disabled until an exact staged set has a durable Computer owner before possible native delivery, and actual pickup is attributable to that one authorized attempt. Verify that uncertainty preserves live bytes without replay, and that positive pickup alone closes the admitted input and records the ordinary receipt, ordered original/preview references, and exact pending retirement. Neither an RPC acknowledgement nor keeping a temporary directory establishes those facts.
- The Connector has a conditional path from a verified stage to one launch-bound Codex App Server input and a pickup report on the original route. The Docker saved-volume witness and ext4 descriptor helper qualify the originals; other executions fail closed. The paths are retained before dispatch, and a negative or missing pickup acknowledgement does not release receipt ordering. Command admission, including a lost command response, retains the exact queue claim while pickup remains possible on the original route; neither reply authorizes another dispatch. The coordination test holds through delayed body/receipt observations; the fully integrated Hosted journey is still unverified.
- The built-in Agent `send` relay exposes `files` only with both an injected original identifier and affirmative Control derivative-ingress capability. It validates ordered workspace selectors, retains descriptors, prepares previews from those descriptors, waits for the prior input receipts, then fences one commit on the current route and launch. Text-only calls use the existing invocation. A lost post-commit response is uncertain and is never replayed. The local real PNG derivative fixture still does not prove this on a deployed native Agent.
- Conditional Hosted runtime composition shares one private S3 adapter per process. Client owns upload, exact Retry, and the retirement worker; Control owns the transfer, pickup and Agent derivative endpoints. Explicit storage configuration composes these RPCs; it does not qualify a deployment profile or peer for release. The Docker Provider's saved-volume identity qualifies its daemon-side allocation, not the opened descriptor in the Connector filesystem. An exact authenticated Connector must additionally prove the opened file and mount before forwarding.
- Hosted user-upload verification reads the exact original representation, validates its size and digest, and uses the shared bounded raster decoder only on recognized image bytes. The derivative has an independent owned key and conditional PUT, then versioned readback; the repository binds both completed representations before exposing the upload receipt. Local tests keep recognized decode failure distinct from an ordinary card, and the two database fixtures exercise receipt pickup while pending bytes retire separately. This is an internal failure boundary on the disabled lane, not a new shipping preview-failure policy.
- The Retry fixture calls the existing Client `RetryInput` RPC on a local server with the real S3 SDK, scripted loopback HTTP, and SQLite. Connector credentials are rejected, and before confirmed non-delivery there is no Retry GET. After confirmation, denied reads, a different returned version, and changed bytes do not admit a Retry. The exact read admits one attempt; exact request recovery returns the same acceptance without reading S3, enqueueing, or waking again.
- Hosted retirement now expires PREVIEW reservations that never issued a PUT, separately from pending upload reservations. SQLite and PostgreSQL tests confirm that an already issued sibling preview can still settle and that an expired derivative cannot produce a partial publication. This is not reclaiming a possibly issued write. The local scripted HTTP fixture verifies a late pending PUT and exact retirement after reopening SQLite, not a process restart or real S3 behavior. Multipart, issued preview and restart settlement remain separate gates.
- Multipart Create retains capacity and records a positively observed upload ID on the exact live pending key or its retirement. The observer cannot send parts, Complete, or Abort after caller cancellation, and a retirement observation never authorizes a live waiter to continue. Scripted SDK/SQLite tests cover both cancelled and live waiters when ownership was removed. Recording the upload ID does not prove physical deletion or qualify the actual provider's multipart behavior.
- A single issued UploadPart or Abort retains its capacity through response or deadline when its caller ends. Scripted SDK/SQLite cases hold UploadPart, Abort, and Complete after caller cancellation; late part success and an ambiguous Abort leave the same unresolved upload ID without retry or retirement acknowledgement. A positive late Complete records the exact version only; it does not resume readback or finalization. Hosted shutdown closes S3 upload admission and waits for outstanding capacity within the ordinary process shutdown bound. A cancelled drain does not reopen admission. This is not crash recovery or real provider settlement evidence.
- A positively settled pending original whose upload caller disappears before finalization moves to exact metadata retirement under the original admission slot. The DB predicate protects finalized uploads and the version being retired; unsettled writes are not promoted and there is no new S3 request from this guard. For a positively settled write without a returned version, both DELETE and confirmation target the S3 null representation explicitly; an unqualified HEAD 404 can hide a retained object behind a delete marker. A failed entry no longer skips later entries in the same claimed batch. Local SDK/SQLite cases cover cancellation both before the positive PUT response and during readback. This process-local ownership does not recover a killed process.

- The Hosted worker can recover an unfinished User upload after its stored finalization window closes, but only when positive storage settlement is recorded, with either an exact version or a known null representation. The attachment lock orders this against finalization; the expiry is not a remote write fence. For Agent publication the worker retires exact unpublished batches only after the owning Control registration has irreversibly drained or expired. It leaves committed messages and their previews alone, and carries an unresolved PUT unchanged into retirement; a late positive response can settle only that exact retirement. SQLite and disposable PostgreSQL cover these ownership transitions. Provider crash and mutation-fault qualification still require separate evidence.

- Attachment Send and Retry no longer require an already Running Connector for admission. An eligible stopped Cloud Computer uses the existing queue-owned Start; a newer Stop invalidates its wake predecessor. SQLite and PostgreSQL cover the attached wake candidate and Stop precedence separately from the existing text and historical downgrade tests. Exact route, execution and whole-set original qualification remain mandatory before native forwarding.

### Remaining Hosted qualification gates

The targeted re-review found that losing a route or claim could show a sealed, possibly forwarded attachment as failed. The owner projection now keeps it pending while the queue still blocks replay and deletion without positive non-delivery. Pre-forward positive S3 loss requires a read of the exact settled representation, including the explicit null version; denied or unqualified reads cannot trigger the loss transition. Independent rollout qualification for the selected deployment and stopped targets remains a release blocker; storage configuration alone is not rollout qualification. Do not turn on production routes or reintroduce the Running prerequisite.

| Boundary | Current result | Required isolated fixture |
| --- | --- | --- |
| I1 — Distributed Hosted original identity | Not run; no selected actual Hosted volume | An isolated Hosted Computer using the existing runtime restrictions and normal saved-volume profile; use disposable resources for restart/remount and volume replacement |
| I1 — Stock Codex `start`/`steer` | Partial: stock 0.171.0 wire attribution verified; sandboxed file reads blocked in the local runtime | Exercise the same released version inside an isolated Hosted execution under its normal sandbox profile; observe file bytes and the Connector receipt, not just native input events |
| I2 — Hosted storage settlement | Partial scripted HTTP/DB evidence only | An operator-approved, isolated S3-compatible store and scoped test namespace, with its actual versioning/write/abort semantics; verify delayed writes, uncertain multipart operations and exact retirement in that fixture |

The opt-in `bash testenv/chapchoo/run-rustfs-attachments.sh` runs the actual
Chapchoo adapter against RustFS 1.0.0 over TLS verified with a disposable,
fixture-only CA. PNG original/derivative and multipart upload completed with
exact verified bytes, and the worker retired three versions after SQLite
reopen. Delayed writes, Abort ambiguity, RustFS process restart and the
production runtime entry point are not covered by this run.

The local `component_auth` integration submits finalized uploads through the
authenticated `SubmitAttachedInput` RPC and takes a normal dispatcher claim.
It passes the ordered set through the production staging client and transfer
RPC. Repeating the exact Send before and after pickup, even after lowering
limits, recovers the same acceptance. Reordered or invalid sets and changed
body-piece identities cannot enqueue or wake. The fixture confirms one
ordinary USER receipt with unchanged UTF-8 text and exact pending-byte
retirements. It uses a controlled processor claim, modeled native insertion,
and fixture-only identity; it does not cover the production command ACK/claim
handoff or prove stock Codex file reads.

The browser-free Hosted integration passed against the backend image built
from `a2e0c08`. With actual Control, Provider, Connector and private HTTPS
RustFS, uploads leave the Computer stopped, and attached Send triggers the
ordinary queue-owned Start. The modeled App Server reads the two saved-volume
originals in submit order, emits an attributed user item, and calls the real
built-in `send` tool with an image. Both original digests match; there is one
ordinary USER receipt with the exact submitted body, exact Send recovery, and
one ordinary AGENT receipt following USER in the same conversation. The test
does not independently inspect preview objects, qualify stock Codex sandbox
reads, or simulate a provider storage fault.

No production or Home resource is a substitute. Keep PR 2 in draft while
implementation, integrated validation and independent review remain
outstanding. Keep production attachment routes off; do not inspect GitHub CI
out of sequence.

**Docker and RustFS continuation.** After the user directed testing with Docker and RustFS, the existing Docker 29.8.2 daemon was used for uniquely named disposable resources. The descriptor-only ext4 helper distinguished equal-byte replacement and another mount and preserved equality across in-place edit and a new container mounting the same volume (UID 10001, capabilities dropped, no-new-privileges, default seccomp). Provider bootstrap now derives the volume witness from its exact daemon, volume name, creation identity and labels. A configured private S3 adapter enables Hosted ingress; the exact authenticated Connector must positively qualify every staged original before forwarding. No storage configuration retains text-only behavior. On isolated RustFS 1.0.0, conditional PUT, exact-version readback, replacement refusal, and version-specific DELETE plus HEAD 404 passed with a disposable versioned bucket. A full Chapchoo SDK/Connector/Codex receipt journey and provider restart/uncertain-write cases remain separate checks.
