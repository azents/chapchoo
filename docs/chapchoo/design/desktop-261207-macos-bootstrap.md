---
title: "macOS Desktop Bootstrap Design"
created: 2026-12-07
implemented: 2026-12-07
tags: [desktop, macos, delivery]
document_role: primary
document_type: design
snapshot_id: desktop-261207
---

# macOS Desktop Bootstrap Design

- Document reference: `desktop-261207/DESIGN`
- Revision: 1
- Inputs: [desktop-261207/REQ](../requirements/desktop-261207-macos-bootstrap.md)
  and [desktop-261207/ADR](../adr/desktop-261207-macos-bootstrap.md)

| Mechanism | Authority | Design and verification |
| --- | --- | --- |
| M1. Desktop window | REQ-1, ADR-D1 | The Rust host opens the shared-theme React entry point. Development loads the loopback Vite server. A packaged host embeds the production build and serves it from its local app origin. The host exposes no custom privileged commands. Verify the greeting, system appearance and bundled type through the production frontend smoke test, and verify native window rendering on macOS. |
| M2. Language-owned projects | REQ-2, ADR-D1 | The frontend joins pnpm/Turbo quality tasks and depends on the common UI package. The Rust project reuses the repository toolchain and Rust lint policy. Its dependency graph and release checks are independent of the server graph. |
| M3. CI handoff | REQ-2, ADR-D2 | Build a locked ARM64 release with the standard macOS bundler. Archive it, verify the checksum, inspect the extracted icon, bundle identifier and Mach-O architecture, then verify the code signature. Upload only after artifact and frontend checks pass. |

No API, persistence, data migration, or service deployment is needed. An
unsuccessful workflow run can be retried from the same commit. Each run uploads
its own verified output. For commands, see [Desktop development](../../../DEVELOPMENT.md#desktop-macos).
