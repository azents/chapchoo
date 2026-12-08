---
title: "Standalone Background Runtime Design"
created: 2026-12-08
updated: 2026-12-08
tags: [standalone, macos, agent]
document_role: primary
document_type: design
snapshot_id: standalone-261208
---

# Standalone Background Runtime Design

- Snapshot: `standalone-261208`
- [Requirements](../requirements/standalone-261208-background-runtime.md)
- [Decisions](../adr/standalone-261208-background-runtime.md)

## Lifecycle

The app bundle contains a user LaunchAgent property list. The same signed
executable starts the service without a window. The worker binds a versioned
Unix socket in the private macOS runtime directory and acquires an installation
listener lock before replacing a stale socket. The first client connection opens the
existing installation using its original path and Keychain item. The worker
owns local storage, shared Control and independent per-Agent execution slots.
The GUI reconnects through the socket and reads the existing conversation.
A disconnect never repeats a write or starts a new execution.

The socket is owner-only and checks the peer's effective user. The client and
runtime derive a dedicated authenticated-encryption key from the installation
key. A fresh challenge and direction bind one typed request and response.
Framing, open connections and IO waits are bounded. Runtime termination drains
admitted work and invokes the existing shutdown policy. Same-boot uncertainty
continues to prohibit a conflicting successor. Registration refusal or an
unavailable worker surfaces a retryable, specific startup state.

Stop sends the displayed work identity, conversation snapshot and request ID.
The shared receipt validates the exact Agent, work and execution before the
Connector invokes the existing native interrupt. The interface tracks its Stop
request independently of pending Send and native permission answers.

An unbundled debug build starts the same headless worker directly for local
development. The packaged application always uses macOS Service Management.
The data schema and existing stored ownership identities require no conversion.

## Test Strategy

- Exercise reconnect through independent client connections against one worker
  and compare the original execution reservation and conversation.
- Reject an unrelated IPC key, replayed frame and a stale Stop target.
- Preserve current native two-Agent and approval fixture coverage.
- Verify the installed LaunchAgent plist, executable and signature in the
  extracted app. Verify Service Management registration and app relaunch with a
  signed bundle where macOS permits the background item.
- Keep packaged verification outside normal PR CI and run it for this snapshot.

## Design Authority

- Design revision: `1`

| ID | Material design mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | User LaunchAgent, same signed executable and independent Agent slots | REQ-1, REQ-3, ADR-D1 | decided |
| M2 | Installation-qualified typed socket and sealed attachment | REQ-1, REQ-3, ADR-D2 | decided |
| M3 | Exact local Stop receipt and native interrupt | REQ-2, ADR-D3 | decided |
| M4 | Preserve uncertain retirement recovery and original installation | REQ-3, ADR-D1, ADR-D2 | existing |

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| GUI-owned installation and runtime shutdown on Quit | ADR-D1 | LaunchAgent-owned host | Tauri startup and exit | Desktop quit and reconnect exercise |

## Design Approval

- Mode: `Collaborative`
- Decision owner: Requester
- Approved on: 2026-12-08
- Approved Design revision: `1`
- Approved authority IDs: `M1, M2, M3, M4`
- Approved scope: Keep local execution alive beyond the GUI lifetime, provide
  exact interruption and preserve conservative recovery when the worker dies.
