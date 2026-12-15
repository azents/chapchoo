---
title: "Same-Chat voice implementation plan"
created: 2026-12-16
tags: [voice, chat]
---

# Same-Chat voice delivery

Authority: [Requirements](../requirements/voice-261215-same-chat-calls.md), [D1–D10](../adr/voice-261215-same-chat-calls.md), [approved revision 1, M1–M10](../design/voice-261215-same-chat-calls.md). Design delta: None.

Owner: primary implementer for all edits, integration, test runs and corrections. Independent reviewer for all frozen phase diffs: `voice-reviewer`.

1. Native ingress and qualification (M3–M5, M7). Qualify evidence for final speech, interrupted speech, recovery and capture exclusion on the pinned Codex interface before downstream wiring. No UI or entitlement claim.
2. Service and storage (M2, M3, M6, M7). On phase 1, extend both databases, owner/Connector RPCs and generated clients. Replace typed-input-only user receipt assumptions; verify migration with existing text/attachments, concurrency, revocation and stale-call fences.
3. End-to-end integration (M1–M10). On phase 2, bind exact-thread signaling/work, Web-only empty-editor replacement and volatile projection; preserve all existing native-shell, text publication and approval behavior. Validate scripted journeys, actual mobile/desktop calls and unguided publication. No silent provider fallback. Update current Specs and remove plans only after verified delivery.

Open the complete PR stack after local checks and commit hooks. Then inspect CI and reviews at each PR head and address findings across the stack. Each checkpoint records source/base, tests, outstanding gates and PR; add the review outcome after the stack-wide review. No merge/deployment or release qualification by fixture. If the native interface cannot supply required evidence, isolate and report the blocked lane; do not weaken finality or switch harnesses.
