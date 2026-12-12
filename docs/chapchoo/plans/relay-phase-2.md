---
title: "Relay phase 2 ordinary installation changes"
created: 2026-12-13
updated: 2026-12-13
tags: [relay, client]
---

## Phase Execution Plan

Branch codex/relay-client-changes on codex/standalone-relay (#239).
[Approved revision 1](../design/relay-261212-standalone-remote-access.md)
covers M8, M11 and M12, REQ-6 and REQ-10, D5 and D8. Design delta: None.
Primary owns all changes and checks. /root/relay_review independently reviews
the integrated diff. The carrier is independent of ordinary Client delivery.

| Order | Paths | Inputs and interfaces | Verification |
| --- | --- | --- | --- |
| 1 | Rust changes crate, service, persistence, app and charts | Phase 1 continuity, visible writes, single-process memory or Redis transport | Validate isolation, startup, lost publisher, bounded queues, restart empty and no silent fallback |
| 2 | Protobuf, Rust RPC, Swift and Node generators | Authorize account and resource hints after readiness | Test invalid sessions, membership loss and cross-account access on SQLite and PostgreSQL |
| 3 | iOS, desktop, shared Chat and General Web | One stream per active account, server-rendered initial content and scoped reconciliation | E6 and E7, late reads, cancellation, foregrounding and idle counts |
| 4 | Fixtures, connected Spec pages and acceptance | Remove connected live timers and polling assumptions with replacement | Full affected Rust, RPC, iOS, desktop, browser and deployment checks |

Preserve direct authentication, local desktop behavior, read expiry, receipt
checks and coordination. Do not ship any paired account or official relay
dependency in this phase. Close each obsolete owner before switching accounts.

## Phase checkpoint

- M8 and M12. ClientChanges.Watch registers before readiness and checks
  visibility on delivery. Account changes drive ordinary native clients
  and the authenticated General Web response. SSR, pending receipts and
  local-only desktop reads retain separate owners. Removed connected
  steady-state polling and updated lifecycle fixtures.
- M11. Combined installations share an in-process Hub. Distributed chart
  configurations require an installation-scoped Redis transport. Verified
  isolation, producer termination, loss fences and empty Redis recovery
  with a disposable Redis 8 process. Delivery is independent of persistence.
- Base d2798e39. Apple Silicon macOS 27.2.1, Xcode 27.2, Rust 1.99.1,
  Node 24.23.0 and pnpm 11.26.0. Isolated generated fixtures and loopback
  endpoints. Rust workspace 662 passed, 5 ignored. SQLite and PostgreSQL
  live RPC checks 145 each. Desktop browser 14 passed, native 16 passed
  and one optional Codex fixture ignored. iOS 18 unit tests, two Simulator
  journeys and both unsigned release artifacts passed. Test environment
  32 passed. Chart contract checks 22 passed.
- Validation corrections. The iOS fixture now owns subscription shutdown.
  A timed-out overlapping workspace build exposed a different Apple
  toolchain fingerprint in the isolated test build. Preserve the selected
  build toolchain and numeric profile options only for build children.
  Serialize the native workspace and browser acceptance checks. The first
  browser runs exposed an obstructing time zone suggestion and a rejected
  noncanonical temporary Connector mount. Prepare the disposable server in
  English and UTC and pass the real saved path without relaxing validation.
- The two-tab browser journey passed after those fixes. A second list saw
  creation, the Connector connected and reconnected, and cleanup returned
  the owner to the empty list. Deleting the Agent removes the lookup row,
  so cleanup returns the prior owner for post-commit account invalidation.
  Seven focused execution, team and cleanup tests passed after this change.
- Independent review corrections. Gate tracked changes at the commit
  boundary on publisher liveness and a recent Redis heartbeat. Retire
  subscribers on cancellation with uncertain commit and preserve clean
  rollback before that boundary. Require a shared transport or explicit
  single-backend topology for partial service groups. The browser fixture
  starts its own loopback Redis for split service groups.
- Suppress identical native observations. Publish activity and queue
  expiration. Drain bounded message pages before probing the live head,
  serialize iOS history reads and process every batch of input statuses.
  Clear revoked workspace presentation and isolate account-selection
  generations from unrelated invalidation. Desktop tests include arrival
  during catch-up. Web 55 passed. CI structure and build contracts 22
  passed. The macOS linker reported its compact unwind size warning.
- Re-review found two narrow races. A transaction still settling after
  cancellation could finish after reconciliation. A newly started server
  could miss a disconnected writer during its last acknowledgement lease.
  Pre-commit writers now share a transaction lock. Readiness waits for
  settling commits, including across processes, and fresh Redis discovery
  processes frames for the outstanding writer lease before admission.
  Both DB fixtures hold a transaction across a forced early invalidation.
  Initial combined fixture failed its cancellation marker on both engines
  because the readiness test had already acquired another pool connection.
  Check the original marker on a fresh pool first, then hold two distinct
  connections for the barrier. Both engines and the complete workspace passed.
  The same reviewer verified the corrections with no remaining findings.
- No live ingress, physical phone or hosted deployment was exercised.
  End-to-end evidence across deployed roles and real devices remains a
  release prerequisite. Relay admission, Mac service and iPhone pairing
  remain phases 3 through 5. Design delta: None.

### Review and CI follow-up

The Client sweeper now invalidates Computer projections as database deadlines
pass, including an abrupt Control loss without withdrawal. Committed drain
also invalidates the catalog. Both stores exercised provider, key and Control
expiry. iOS retries failed foreground reads with capped backoff while the
stream is healthy. The UI test restores availability without a second hint.

The first hosted component run failed three Web Chat cases whose fixtures
still assumed polling. The fixture now drives ready and changes through a
streaming response and the application decoder. All three targeted cases
passed without increasing timeouts or enabling retries. Design delta: None.

The re-review identified two further edge cases. Recovery now remains active
through pagination and activity detail reads. Computer projections and
provider availability use the same database clock as expiry. Both stores
test a lagging reader. The old computer fixture used a 1970 lease deadline
and failed on both databases with the authoritative clock. Its directory
leases now outlive the fixture, and both cases pass. The first RPC hook
also detected edits during the run. Repeat all hooks with the diff frozen.

The split browser and container jobs exposed a shutdown ordering failure.
Keep the supervised publisher alive until producers finish their final
writes. The four runtime tests cover the last write, and the split Redis
Computer browser scenario passed through process cleanup. Desktop now
retries a failed initial Computer read without waiting for an unrelated
change. Its build and 14 browser tests passed. Connected idle reads stay
quiet. Design delta: None.
