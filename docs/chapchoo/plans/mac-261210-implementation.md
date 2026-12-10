---
title: "Mac Agent Execution Host Implementation Plan"
created: 2026-12-10
tags: [macos, execution, planning]
---

# Mac Agent Execution Host Implementation Plan

- [Requirements](../requirements/mac-261210-agent-execution-host.md)
- [ADR](../adr/mac-261210-agent-execution-host.md)
- [Approved Design revision 1](../design/mac-261210-agent-execution-host.md#design-approval)
- Scope: M1–M6. Design delta: None.
- Implementation, integration and validation owner: primary agent.
- Independent reviewer: `/root/mac_feature_reviewer`, read-only for each integrated phase.

| Phase | Base | Deliverable and interface | Approved mechanisms | Validation |
| --- | --- | --- | --- | --- |
| 1. Server assignment and Connector authority | main | Typed local environment target, stable Computer binding, exact workspace intent and account-bound execution sessions. | M1–M4 server boundary | SQLite/PostgreSQL migration and RPC contracts, exact route and session tests, generated consumers. |
| 2. Desktop creation and native execution | Phase 1 | Verified Control discovery, macOS account-scoped credentials, save and reconnect, one Connector per assigned Agent, close and Quit. | M1–M4 desktop path | Desktop browser fixtures and native local-server/managed Codex checks. |
| 3. Conversation and attachment integration | Phase 2 | Authoritative Mac Send/Retry and non-delivery, existing hosted bytes and original reads, shared status, integrated acceptance and Spec promotion. | M5–M6 and integrated M1–M4 | Browser and native acceptance, Cloud and Standalone regressions, authorization and disconnect barriers. |

Phase 1 owns replacement of the Provider-only creation target, with Cloud behavior
preserved. Phase 3 replaces the Cloud-only predicate for supported Hosted files
with an exact Mac Agent/Connector path. Update current Specs as behavior lands.
Each phase is reviewed and opened before the next phase begins. Phase boundaries
record complete fixtures, checks, changed contracts and remaining work.

Local verification uses a disposable server, two accounts, deterministic
synchronization, private test byte storage and the managed macOS runtime. Signed
installed acceptance uses the existing macOS runner or local signed app.
Server deployment and merging require separate approval. Remove the execution
plans after successful integrated verification and Spec promotion.
