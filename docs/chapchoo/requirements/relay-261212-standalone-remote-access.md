---
title: "Standalone Mac Remote Access Requirements"
created: 2026-12-12
updated: 2026-12-12
tags: [relay, standalone, macos, ios]
document_role: primary
document_type: requirements
snapshot_id: relay-261212
---

# Standalone Mac Remote Access Requirements

- Snapshot: `relay-261212`
- Document reference: `relay-261212/REQ`

## Problem

A person who works with Agents in Mac Standalone cannot continue the same work
from their iPhone away from the Mac. Their Agents, history and files belong to
the local account. Adding a separate hosted account does not bring that work
with them.

## Primary Context

### Primary Actor

The owner of a Mac Standalone installation and an iPhone they control.

### Primary Scenario

The owner opens Paired devices on the Mac, scans a one-time code from Add
Server on the iPhone, checks the devices and matching numbers, and approves
on the Mac. The iPhone opens Home for that local account. Later, on a different
network, the owner opens an existing Agent, reads the conversation, sends a
message with an attachment and sees the result of the work on the same Mac.

## Supporting Scenarios or Effects

- Switch between paired Macs and ordinary server accounts in the same drawer.
- Add a second phone, pause all remote access or remove just one phone.
- Recover from interrupted pairing, a sleeping Mac or unavailable relay service.
- Keep ordinary server connections current using the same user-visible
  refresh behavior as paired Macs.

## Goals

- Make a paired Mac feel like a saved server and account throughout iOS.
- Keep the owner in control of access from each device.
- Preserve local work and avoid duplicate actions during interruptions.

## Non-Goals

- Per-Agent pairing, sharing with other users or general remote desktop access.
- Granting access to other server accounts saved in the Mac app.
- Turning the iPhone into an execution host or changing how hosted accounts
  assign a Mac as their Computer.
- Defining price plans, checkout or a new membership system.

## Requirements

### REQ-1. Pair the whole local account

A connection represents one Mac Standalone installation and its local account.

**Acceptance criteria**

- A paired phone can reach all current Agents and Agents added later to that
  account without further pairing. It cannot enter the Mac's other accounts.
- Two Macs with the same display name remain separate. Pairing another phone
  leaves the first phone connected and individually manageable.
- Repeating pairing on the same phone for the same installation and account
  refreshes its access without duplicating the saved connection or device.

### REQ-2. Start pairing from familiar places

The owner can pair without a relay login, typed server address, VPN or router
configuration.

**Acceptance criteria**

- Mac Settings → Paired devices → Pair device shows a one-time QR code.
  iPhone Connections → Add Server → Pair a Mac opens the scanner. Ordinary
  server address entry and sign-in remain available.
- If camera access is denied, the phone offers Open Settings. Cancelling
  returns to the previous screen and ends the attempt.
- The code expires two minutes after issue. An expired, replaced or used code
  cannot grant access. New QR code and Scan Again allow a fresh attempt.
  Existing paired devices remain usable.

### REQ-3. Authorize a specific phone on the Mac

Scanning alone grants no access. The owner must explicitly approve the
request on the target Mac.

**Acceptance criteria**

- The phone identifies the target Mac, the Mac identifies the requesting
  phone and both show the same six-digit comparison code for that request.
- Before Allow, the Mac explains that approval covers the entire local
  account, including conversations, attachments, sending and work decisions.
- Allow enables remote access for the approved pairing. A different request
  cannot inherit that approval.
- Denial, cancellation or expiry ends the pending request. A late approval
  cannot revive it. No new connection appears on either device. The phone
  can start over with a fresh code.

### REQ-4. Use normal iPhone navigation

The paired account participates in the existing iPhone navigation and
restoration experience.

**Acceptance criteria**

- First connection opens Home. The drawer shows the Mac name and Local
  account, Home and the Agent list. The connection switcher includes the
  Mac alongside ordinary server accounts and retains Add Server.
- A single-account Mac has no Add Account action. Switching connections
  keeps conversations, drafts and attachments scoped to their owner.
- Relaunch restores the last selected connection. If the last screen was
  an Agent chat, the phone reopens it after confirming continued access.
  An inaccessible chat never appears under a different account.

### REQ-5. Continue work on the same Mac

The phone provides the applicable Agent features for the local account.
The Mac owns its data, execution and Agent workspaces.

**Acceptance criteria**

- The owner can open existing conversations and work history, view original
  attachments, upload files, send messages and see updates from either device.
- The owner can answer questions, approve or decline requests, stop work,
  inspect Agent details and change applicable local Agent settings.
- The owner can create an Agent on this Mac from the paired account. Each
  Agent keeps its own workspace. New Agents appear on both devices.
- With the Mac available, the owner can start work from the phone after a
  Mac app restart without opening the Agent on the Mac first. Closing the
  phone app does not stop work already running on the Mac.

### REQ-6. Recover without losing context or repeating work

A temporary interruption preserves the active conversation while preventing
actions that require a live connection.

**Acceptance criteria**

- When connectivity drops, an open conversation and unsent draft remain
  visible. Sending is disabled. No offline submission is queued for delivery.
- On a fresh launch without a reachable Mac, the phone shows the connection
  state, retry and server switching. It does not expose unverified saved
  content or claim the device was removed based on a network failure.
- On network change, return to the foreground or restored availability, the
  phone reconnects automatically and catches up on missed updates without
  duplicate messages or actions.
- If a response was lost, the phone checks the original outcome. An uncertain
  result is visible to the owner. The app never repeats the action silently.
  A new submission requires an explicit user action.

### REQ-7. Respect the Mac app lifecycle

Remote availability follows the running Mac app and the owner's access
setting.

**Acceptance criteria**

- Closing the window or locking an awake Mac leaves enabled access available.
  Sleeping the Mac or quitting the app makes it unavailable.
- On wake or app relaunch, enabled access resumes for authorized devices
  without a new scan. A paused Mac remains paused.
- Loss of relay service leaves local conversations and execution usable.
  The phone distinguishes a known service interruption from a confirmed
  access removal and does not assert a cause it cannot establish.

### REQ-8. Pause access or remove one device

The Mac owner can suspend all remote connections or withdraw authorization
from a single device.

**Acceptance criteria**

- Turning remote access off interrupts current remote sessions and blocks
  reconnection while retaining paired devices. Turning it back on allows
  automatic reconnection. Local work continues in both states.
- After the owner confirms removal, the selected phone immediately loses
  access at the Mac, including any active session. Other phones and local
  work remain unaffected.
- When the phone learns of removal it clears that connection's credentials
  and cached account content, indicates removal and offers fresh pairing.
  A disconnected phone cannot regain access with its old authorization.
  Other saved accounts remain intact.

### REQ-9. Keep relay service separate from account ownership

The owner can use the default official relay or a self-hosted relay. The
relay carries private traffic between the paired endpoints.

**Acceptance criteria**

- The official service requires no separate user registration. The Mac
  shows the installation's relay entitlement and provides a recovery path
  in Settings when it expires.
- Expiry interrupts official relay access without deleting pairings, local
  data or work. Restoring entitlement allows authorized devices to reconnect
  without pairing again.
- A self-hosted relay supports the same account scope, Mac approval,
  reconnection and removal behavior.

### REQ-10. Keep ordinary server connections and paired Macs current

Migrate the live Agent experience on ordinary server connections together
with paired Mac connections. A person viewing an active screen sees changes
from other devices without a manual refresh or recurring idle data reads.

**Acceptance criteria**

- Verify ordinary server accounts on iOS, connected Mac and General Web,
  and paired Mac accounts on iOS. A new Agent, message, work update,
  computer state change or approval request appears in the relevant active
  view. A change to an Agent outside the selected chat can update Home or
  the Agent list without opening that chat.
- A settled, unchanged view stops periodically fetching its data. Opening
  a screen still obtains its initial state immediately.
- After reconnection or foreground restoration, missed changes appear once,
  including changes made while the viewer was away. Previously submitted
  actions are never replayed by refresh.
- Switching accounts or losing access prevents incoming updates for the
  old selection from entering the new view. Ordinary server connections
  retain their existing sign-in and work independently of relay availability.

## Fixed Constraints

- Conversations, work content and files are protected end to end between
  phone and Mac. The relay cannot read them, retain them as history or
  deliver them later while the Mac is offline.
- Remote access does not require publishing a directly reachable Mac service.
- The Mac remains the authority for device access. Removal takes effect at
  the Mac even if the phone cannot yet learn of it or clear its local copy.

## Open Assumptions

- Official service pricing, usage allowances and renewal terms remain open.
  Pairing and local account ownership are independent of these commercial terms.

## Confirmation

The requester confirmed REQ-1 through REQ-9 on 2026-12-12 before technical
decisions began.

On 2026-12-12 the requester explicitly extended the live update migration
to ordinary server connections (REQ-10).
