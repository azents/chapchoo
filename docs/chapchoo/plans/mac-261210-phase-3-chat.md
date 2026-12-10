---
title: "Mac Agent Execution Host Phase 3 Execution Plan"
created: 2026-12-10
tags: [macos, execution, planning]
---

# Phase Execution Plan

- Phase: 3. Hosted Agent work, availability, and files.
- Branch/base: `codex/mac-agent-execution-chat` → `codex/mac-agent-execution-desktop`.
- PR boundary: connected Mac input, exact distributed Connector operations, Hosted attachments, and integrated desktop and web acceptance.
- Inputs: Phase 1 exact assignments and credentials, Phase 2 app-owned App Server and Connector paths.
- Deliverables: server-checked availability, execution-bound input admission and retry, Agent-scoped peer delivery, APFS originals, shared Chat controls, completed verification and Spec promotion.
- Non-goals: remote Mac wake, cloud Provider changes, cross-account reuse, shell or native path exposure.
- Interfaces: the owned conversation submits to the current Agent execution. Existing private PeerRelay resolves the exact Agent Connector. The existing Hosted byte service retains upload and preview ownership.
- Approved Design mechanisms: M3–M6.
- Authority references: REQ-2 through REQ-4, ADR-D3 through ADR-D6, exact delivery and Hosted attachment ownership Specs.
- Design delta: None.
- Removal obligations: replace Cloud-only Hosted eligibility with exact Cloud or Mac scope.
- Absence verification: no Mac wake, no generic Computer route with sibling Agent ambiguity, no automatic replay after execution replacement, no second Mac file transfer service.

| Workstream | Owner | Owned paths | Depends on | Output | Validation |
| --- | --- | --- | --- | --- | --- |
| Admission and processing | Primary agent | conversation persistence, exact peer delivery and RPC | current Mac execution and route | input bound to the correct Agent, acceptance and retirement evidence | controlled disconnect and dispatch regressions |
| Hosted bytes and Chat | Primary agent | Hosted attachment RPCs and shared web/Desktop Chat | exact Agent route and native APFS evidence | uploads, original files, draft and availability | file identity and shared UI tests |
| Full verification and promotion | Primary agent | testenv, macOS acceptance, connected Specs | integrated behavior | local and CI evidence, implemented snapshot and plan archive cleanup | same Mac reconnect, two Agents, signed and browser coverage |

- Integration order: scoped peer delivery, authoritative Send, visible Chat state, Hosted file eligibility, whole-feature acceptance and Spec promotion.
- Independent review: `/root/mac_feature_reviewer` reviews the stable integrated phase read-only. Primary agent owns corrections and verification.
- Final validation: run named targeted and full checks on the exact diff. Record any missing installed-app evidence instead of promoting unverified behavior.
- Scope-drift check: existing hosted and Standalone boundaries remain independently authenticated and unchanged where the design preserves them.
- Context checkpoint: record delivery and attachment paths, deterministic failure outcomes, acceptance, open PR review and CI.
