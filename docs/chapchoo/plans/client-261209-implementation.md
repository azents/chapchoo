---
title: "Desktop Server Connections Implementation Plan"
created: 2026-12-09
tags: [desktop, client, implementation]
---

# Desktop Server Connections Implementation Plan

- Product scope: [client-261209/REQ](../requirements/client-261209-desktop-server-connections.md).
- Decisions: [client-261209/ADR](../adr/client-261209-desktop-server-connections.md).
- Approved authority: [client-261209/DESIGN](../design/client-261209-desktop-server-connections.md), revision 1, M1–M9.
- Design delta: None.
- Implementation, integration and validation: primary agent.
- Independent reviewer across all phases: `/root/client_phase_reviewer`.

| Phase | Approved mechanisms | Boundary | Verification checkpoint |
| --- | --- | --- | --- |
| Client connections [1/3]: Verify published Client destinations | M1, M2 | Explicit public discovery descriptor, native canonical addresses, and two credential-free Client checks | Verify descriptor configuration, rejected origins, Client-only routing, and local transport without account credentials. |
| Client connections [2/3]: Persist and manage scoped desktop sessions | M3–M6, M9 | Native account registry, session/Keychain and removal, shared context, shell, connection settings, native toolbar | Verify session rotation and interruption, offline removal, remote ownership boundaries, stale selection fencing, layout and hit testing. |
| Client connections [3/3]: Use remote Agents and Chat through shared workflows | M6–M8 | Both execution adapters, complete Agent creation, model connections, Chat and attachments, activation | Run parity and signed native acceptance against an independently running test server, including hosted execution, files, approval and account isolation. |

Each phase builds on the preceding verified branch. Publish code in the existing
CI lanes, preserve the on-demand packaging path, and keep the final Client
entry point gated on the complete acceptance matrix. Use disposable accounts,
runtime and storage fixtures. The product route uses only operator-supplied
public Client addresses. Live deployment remains an operator action.

Phase 2 replaces the local-only desktop context and sole WebView header ownership.
Phase 3 replaces direct Standalone singleton calls in shared desktop controllers.
Verify the replaced paths and old bare-ID state are absent, with local data and
execution still accessible. Update current specs when each behavior lands and
promote the snapshot only after final integrated validation. Remove the temporary
plans after that validation.
