---
title: "General Web and Standalone Share Chat"
created: 2026-12-08
tags: [chat, desktop, standalone]
document_role: primary
document_type: adr
snapshot_id: chat-261208
---

# General Web and Standalone Share Chat

- Authority: [Chat Parity Requirements](../requirements/chat-261208-desktop-parity.md)
- Decision owner: requester in Collaborative mode.

| Decision | Authority | Disposition |
| --- | --- | --- |
| D1. Move the existing Chat surface into shared ownership | `chat-261208/REQ-1`, `chat-261208/REQ-2`, `chat-261208/REQ-3`, `chat-261208/REQ-4`, TypeScript package boundaries | Derived |
| D2. Use the same conversation operations through each platform's existing owner boundary | `chat-261208/REQ-2`, `chat-261208/REQ-3`, [App-owned Standalone](desktop-261208-app-lifecycle.md), [Native execution contracts](../spec/domain/native-harness.md) | Derived |
| D3. Apply the existing local attachment contract to Standalone | `chat-261208/REQ-4`, [Chat File Exchange decisions](attachment-261203-chat-file-exchange.md) | Fixed deployment and privacy contract. Mac identity implementation is covered by the Design feasibility check. |

## ADR-D1. Share the current Chat surface

Move the current Web Chat presentation and browser-side interaction that have
the same role in both applications into a shared chat workspace. Continue
using the existing common UI package for its theme, fields, sheets, and
buttons. General Web and Standalone both render the shared surface within
their existing application chrome. Screen-level composition supplies
platform-specific navigation, destinations, and controls.

Copying the layout to a second renderer would leave two implementations for
the same role and two sets of scroll, keyboard, focus, and motion behavior
to keep aligned. The monorepo already requires shared presentation to live
outside its consumers. The portable presentation does not own browser
networking, Tauri commands, hosted account state, or SQLite state.

## ADR-D2. Keep conversation authority in each existing composition

General Web retains its server-rendered initial Chat and its authenticated
server transport. Standalone uses the existing typed Tauri boundary and
installation-scoped owner. Shared operations verify the same ownership,
source, read cursors, request identity, and native authority independently of
transport. Standalone maps its initial authorized read and subsequent
observations to the same Chat states. Only its process can own local execution.

Adding a local copy of the hosted web service would introduce a new process or
server endpoint and web-session authority where the prior Standalone decisions
already assign ownership to the application. Keeping independent operation
semantics would make native response and recovery differ from the reference.
The existing command and service boundaries determine the integration.

Mac honors the permission behavior of its installed Codex harness. Its control
surface uses the same capability-driven settings and live approval views.
The default and alternative Codex supplies retain their installation-wide
scope and apply at the next physical start.

## ADR-D3. Keep local attachment custody and original authority separate

Use the existing attachment contract's Standalone filesystem storage for
pending bytes and retained previews. Bind the same exact ordered uploads to
input acceptance. A Connector still verifies placement, reports pickup, and
publishes exact workspace originals with the existing tool and message
authority. Previews, originals, and bytes pending delivery each have their own
scoped authorization and retention.

The user's platform file picker transfers bytes to the local attachment
operation. A native file action operates on an authorized attachment
reference. Original access uses an ordinarily opened, descriptor-qualified
file inside the associated Agent workspace. The shared file viewer receives
the same available, missing, and unavailable outcomes. The prior attachment
decisions rule out arbitrary file paths, a separate archive of originals, and
using a pending upload or preview as proof of original availability.
