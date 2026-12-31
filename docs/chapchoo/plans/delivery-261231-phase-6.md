---
title: "Independent Chat delivery phase 6"
created: 2026-12-31
tags: [chat, delivery]
---

# Phase Execution Plan

- Phase: 6. Client adoption and coordinated activation
- Branch/base: `feat/chat-delivery-clients` → `feat/chat-delivery-admission`
- Authority: [Design revision 1](../design/delivery-261231-independent-chat-messages.md), M7–M10 and REQ-1–8.
- Design delta: None.
- PR boundary: Use versioned owner operations in every Chat composer, recover exact per-attempt state, and enforce compatible writers at activation.
- Removal: Delete the shared pending-send exclusions, manual confirmation and Set Aside. Key committed results only by their message identity.
- Absence verification: A lost response for A permits B with identical content. A fails on its own deadline. A late result cannot consume a pending retry or B, and every verified receipt remains visible.

| Workstream | Owner | Owned paths | Validation |
| --- | --- | --- | --- |
| Owner APIs and writer compatibility | Primary agent | Hosted RPC, Web server routes, paired adapters and Standalone | Scope reads and mutations. Assert incompatible writers stop before any effect and retained legacy rows remain readable |
| Client submission and recovery | Primary agent | iOS Chat and scoped app store, Web and Desktop Chat and protected recovery | Freeze and detach forms. Persist pending payload before its request. Navigate or restart during a lost reply, then recover by exact reads |
| Retry, removal and projection | Primary agent | Shared Chat region and iOS transcript, action routing and translations | One winning retry with fresh request ID and stable lineage. Retain independent recent and paged results by message ID |
| Integrated validation | Primary agent | Browser, simulator, Standalone and paired compatibility fixtures | Hold the original acknowledgement, send independently, fail on original deadline, replay results and validate both Apple installations |

Confirm the complete paired compatibility and data recovery behaviors before
publishing this phase. Apply the existing local installation and separate
merge and deployment approval rules. Verify the final stack against the
approved requirements and update the current Spec from observed behavior.

## Integrated review

- Keep the fresh retry active in its existing iOS bubble. Restore the newest
  protected attempt in each lineage and keep drafts across ordinary workspace
  or connection changes. Purge revoked scopes and reclaim unowned file pins.
- Preserve a queued removal through retained-input reads and stale callbacks.
  Fence the displayed retry and its unadmitted parent without targeting another
  client's winning replacement.
- Recheck the original send budget and route before uploads and new transfer
  pieces. Check the current acknowledged and retained iOS operations in bounded
  closure requests even before their first retained queue page. Route obsolete client writes through a
  versioned exact legacy-parent
  mapping, with the compatible connector required for dispatch.
- Encrypt macOS recovery payloads and files using the app's Keychain key.
  Restore or discard only records in the authenticated account and Agent scope.

Both database fixtures exercise retry of a retained legacy failure and verify
the stable parent mapping, repeated acknowledgement and independent child.
The coordinated release still requires an operator-controlled restore point,
quiescence and an upgraded client and producer inventory.
