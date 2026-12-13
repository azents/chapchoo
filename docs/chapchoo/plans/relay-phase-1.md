---
title: "Relay phase 1 transport and continuity proofs"
created: 2026-12-13
updated: 2026-12-13
tags: [relay, client]
---

## Phase Execution Plan

- Branch/base: codex/standalone-relay on main, first of five dependent PRs.
- Inputs: [approved design](../design/relay-261212-standalone-remote-access.md), relay-261212/REQ-3, REQ-6, REQ-10, ADR-D1, D2, D5 and D8.
- Approved Design mechanisms: M3, M4, M8 and M11. Design delta: None.
- Deliverables: bounded bidirectional carrier, TLS exporter and wrong-channel proof tests, observable producer gaps.
- Non-goals: public deployment, credential enrollment, changing live readers.
- Removal obligations: None in this prerequisite. Inspect the integrated diff to ensure existing readers and sign-in remain intact.

| Workstream | Owner | Paths | Depends on | Interface and validation |
| --- | --- | --- | --- | --- |
| Tunnel | Primary | proto, rust/crates, Rust build and checks | existing tonic and rustls | Two stream endpoints, bounded frames, inner TLS and Client request. Exercise closure and cross-session rejection. |
| Apple binding | Primary | swift | tunnel fixture | Pinned TLS and exporter. Compile for phone and simulator, exercise with a disposable peer. |
| Loss | Primary | Rust notifier and tests | committed operations | Explicit readiness, gap invalidation and authoritative refresh, including loss of first publication. |

Integrate from the wire through native proof and continuity checks. Primary
owns focused tests and full affected gates. Freeze the integrated diff for
/root/relay_review. Check both missing behavior and new authority, record
evidence, paths, risks and remaining dependencies before the next phase.

## Phase checkpoint

- M3 and M4. The isolated matcher connects two bounded Open streams. A
  generated ClientInstallation request crosses the same pinned Apple TLS
  channel used for the proof. The probe uses macOS Network.framework and
  tonic over anonymous pipes. Phone and simulator builds compile the Apple
  endpoint. No physical phone or production ingress participated.
- M8 and M11. Initial writer baselines gate readiness. Sequence loss, expiry
  and overflow fence readers. The disposable Redis probe kills a subprocess
  after a fixture file write. Two active subscribers detect loss while a
  replacement keeps publishing. No application store or live reader changed.
- Checks. Rust workspace, SQLite and PostgreSQL live Node interoperability,
  CI structure and metadata, iOS simulator tests and unsigned release builds.
  Run `bash scripts/check-change-loss.sh` and
  `bash swift/tools/relay-probe/check.sh` for the cross-process probes.
- Review. /root/relay_review flagged queued data on termination, missing
  late-reader baselines and the need for a live positive control in the
  producer-loss probe. Added tests and corrected all three. The two focused
  crates, lint and both probes passed after the changes.
- Design delta: None. No removals assigned. No public listener or account
  access was added. Phase 2 must integrate authorized application reads,
  Redis restart recovery, bounded consumer queues and ordinary clients
  before retiring their timers. Production routing, grant validation, Mac
  lifecycle and paired iOS use remain phases 3 through 5.
