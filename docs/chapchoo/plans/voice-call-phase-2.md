---
title: "Same-Chat voice: server admission and receipt boundary"
created: 2026-12-16
tags: [voice, chat, backend]
---

## Phase Execution Plan

- Branch/base: `feat/voice-call-authority` → `feat/voice-native-ingress` (#260). Inputs: [approved revision 1](../design/voice-261215-same-chat-calls.md), [requirements](../requirements/voice-261215-same-chat-calls.md), [ADR](../adr/voice-261215-same-chat-calls.md). Design delta: None.
- Mechanisms: M2/M3 for owner, device and exact execution; M6/M7 for original-call attribution and receipt isolation. Authorities: REQ-1, REQ-4–7, REQ-9–10; D1, D3, D6, D7, D10. The pinned adapter emits only provisional deltas; never convert them into a completed report.
- Deliverables: one active generation per Chat; start-attempt replay does not create another call; renewal/end compare the exact tab, call and owner authority. Orphan expiry never transfers media or starts work. Retain the original source independently from the active grant. No browser write operation for speech. No user-visible call button, media relay, native takeover, provider changes or version bump.
- Primary implementer owns both database migrations and Store operations, then service/owner and authenticated Connector boundaries, generated client contracts and tests. A service reservation is not proof of a native start, retirement or media delivery. Physical stop fencing belongs to the native integration; do not issue it from a stale owner operation.
- Removal: replace typed-input-only provenance only in the receipt lane; preserve all existing rows, attachment behavior and typed-input constraints. If the source cannot attest finality, do not activate that writer. Do not lose original-call metadata on downgrade.
- Integration/validation order: migrate populated SQLite/PostgreSQL and test exclusivity/rollback; qualify current owner, exact source, attempt replay, session revocation, expired and stale generations in real Store operations; then test RPC scope separation, regenerate bindings and run local repository checks. Use synchronized competing operations and deterministic expiry fixtures, not elapsed sleeps.
- Open the server and Web PRs before checking remote CI or requesting further review. Review the exact phase diffs with `voice-reviewer` once the full stack exists. Checkpoint records exact diff, local results, unresolved finality qualification and PR. Do not merge or deploy.
