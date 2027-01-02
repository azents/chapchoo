---
title: "iOS application and build evidence"
---

# iOS application and build evidence

The native SwiftUI application has bundle identifier `com.chapchoo.ios`.
Its asset catalog uses Chapchoo design tokens and shared artwork. The first
launch opens server addition. The app can verify a server, sign in with an
existing account, switch servers and accounts, and select an authorized
workspace. Returning launches restore the saved Client selection and open
the last Agent Chat after the current workspace can read that Agent. A denied
or missing Agent returns the user to the list. Session credentials are
device-local Keychain entries scoped to the verified endpoint and account.

A tap on surrounding copy or empty space dismisses the keyboard in forms,
sheets and Chat. The current field and its padding remain interactive. Tapping
another field switches editors. Chat supports interactive keyboard dismissal
by dragging the transcript, while Send keeps the composer focused.
The floating navigation, portrait, status and return controls share the
[profile tint](../../../../DESIGN.md#floating-surfaces) across states.
Errors retain the danger glyph and label. Reduce Transparency uses a solid fill.

## Paired Mac

Add Server offers **Pair a Mac**. The [pairing sheet](../../../../swift/apps/chapchoo-ios/Sources/Features/Connections/PairMacView.swift)
accepts the same short-lived invitation from [Paired devices](conversation-web.md#standalone-chat)
by QR scan or pasted pairing URL. The invitation includes the relay origin.
Pasting works without camera access.
The phone verifies the installation key on an inner TLS channel, displays
the comparison digits and waits for approval. Each new channel requires
fresh proof before the app can read account data. The [relay](deployment.md#standalone-relay-processes)
only receives encrypted records and routing metadata.

The [registry](../../../../swift/apps/chapchoo-ios/Sources/Features/Connections/ConnectionRegistry.swift)
groups the Local account under the installation identity. The name and relay
origin can change. This connection has no Add Account action. Home lists the
Mac's Agents. Creation uses the Mac workspace and a model connection registered
on that Mac. Opening Chat prepares the selected Agent. Retained work that needs
an explicit restart offers Resume. Runtime installation remains on the Mac.

When a live channel closes, the phone keeps the open conversation and draft
in scope and disables sending until reconnection. A cold launch requires a
fresh proof. Only verified removal matching the saved registration clears
its credentials and scoped reads automatically.

When opening a saved Mac fails, the [connection model](../../../../swift/apps/chapchoo-ios/Sources/Features/Connections/ClientModel.swift)
schedules retries while the app is active. The delay doubles from one second
to a maximum of 30 seconds. Manual retry starts immediately and resets the
delay. Switching destinations cancels the pending retry. Missing or mismatched
pairing credentials require pairing again. The failure screen distinguishes
a timeout, a secure connection failure and a pairing verification failure.

## Chat notifications

The distributor sets one HTTPS publisher origin through `CHAPCHOO_PUSH_ORIGIN`
at build time. An empty setting disables remote enrollment. The active host
advertises compatible routes for the bundle ID and APNs environment. The app
uses direct APNs only on the publisher's own hosted installation. Otherwise
it requires an authorized forwarder matching that exact origin, including the
port. A paired Mac only supports forwarding. Notifications exposes enable
and disable controls per connection. An explicit opt-out survives reconnects.
Denied permission leaves Chat available and enabling can open system settings.

The notification service extension decrypts and verifies each preview with
per-device keys shared through a signed Keychain access group. A missing key
or invalid envelope leaves the generic system alert. A message alert opens
the original receipt in the verified connection. A permission alert opens
the existing review flow only for a live request. The extension offers an
authenticated reply on a verified message. The app stores an interrupted
reply in Keychain so the user can check delivery or explicitly retry.

When a message alert opens, the app waits for the active connection and
checks the conversation, receipt order and message ID. It retries temporary
read failures after 0.5, 1.5 and 3 seconds. A transcript behind the requested
order can catch up during these retries. The chat uses the verified page
and finishes opening when the requested row is visible. A temporary failure
after the retries offers Try Again. Retrying a read never resends a reply.

Debug device builds use development APNs. Release builds use production APNs.
The main application and its notification service extension both derive
their bundle identifiers from `CHAPCHOO_APP_BUNDLE_ID`. Beta signing must
provision `com.chapchoo.ios.beta`, its notification service extension and
their shared Keychain group.

## Direct connections

The app uses the published HTTPS discovery descriptor and platform TLS. An
explicit local HTTP origin uses one eligible socket and verifies the stored
installation fingerprint before sending credentials. The address input shows a
local HTTP warning. Tapping within the server address control, including its
padding, focuses the native text field. The client preserves saved connections
during outages and requires user action to remove or replace one.

The Agent list opens a native Chat and Agent creation wizard. The wizard
offers server-provided Cloud environments, an authorized model connection,
and a profile. Agent details offer profile edits and the Computer lifecycle
actions authorized by the current server observation. Chat also shows work,
record pages, permission requests and forms, and the current execution settings.
The Agent continues running on its assigned Computer when the app closes.

On iPhone, the Agent cards, three-step creation flow, profile editor and Chat
follow the mobile web presentation. Chat places the portrait above the
Activity chip at both compact and regular widths. Compact Chat keeps Agent
navigation and available actions beside it. Temporary connectivity and read
failures update only this indicator. The transcript and composer keep their
positions. Agent actions offer reconnection.

Chat keeps the scroll viewport behind the measured header and composer.
Rows remain mounted through both fades and the last line clears the composer. The centered
return button stays hidden during bottom overscroll. Chat follows the bottom
when sending a message and as replies arrive.
When the top of the loaded transcript is visible, Chat requests the previous
page. Each new oldest receipt renews this trigger. Short pages fill the screen
without a swipe and the first unread receipt keeps its marker.
While following latest, live messages slide up 10 pt over 320 ms with the
[same curve as web](conversation-web.md#transcript-transitions). Restored
messages, older pages and the receipt of a visible pending message enter
without replaying the slide. Reduce Motion disables it.
While the reader browses earlier messages, new receipts and new live questions
offer a jump to the latest content. Scrolling back to the bottom or using that
action resumes following. Full History tracks its own reading position and
offers New events while the reader inspects earlier records.

[Chat Markdown](../../../../swift/apps/chapchoo-ios/Sources/DesignSystem/MarkdownContent.swift)
uses a [native GFM parser](../../../../swift/apps/chapchoo-ios/Sources/DesignSystem/MarkdownDocument.swift)
for messages, retained prose, request descriptions and task documents.
Quotes use a leading rule and inset. Tables scroll horizontally. Cells wrap at 220 pt. Each row aligns cells at the top and reserves the full height of its tallest cell. Headings,
nested lists, read-only task markers, code, emphasis, links, strikethrough and
footnotes retain their structure. User bubbles preserve soft line breaks,
including while pending. Agent prose follows Markdown line breaks.
Raw HTML is skipped, images show alternative text without a network request
and only HTTP, HTTPS and email links can open. Voice captions, commands,
diffs and original tool input and output remain literal.

[Message recovery](../../../../swift/apps/chapchoo-ios/Sources/Features/Chat/MessageRecovery.swift)
keeps queued and failed bubbles dimmed. A retained failure has one compact
Delivery failed button with a 44 pt touch target. Its sheet previews the message
and offers Send Again and Remove. A possible delivery adds a warning to
check history before sending again. Dismissal leaves the message intact.
An independent draft detaches immediately and uses app-private protected
storage until the service confirms acceptance. Each attempt has its own
observation deadline and remains recoverable while later drafts can be
sent. Retry uploads share the remaining attempt deadline. On expiry, this
bubble's recovery actions become available again and its pinned files remain
recoverable. Resume remains available for eligible retained legacy input.

At compact widths, the leading navigation button opens a full-height drawer
from Home and Chat. At regular widths, a system split view places Home and
Agents in its sidebar. Folding or unfolding iPhone Duo changes the navigation
layout while preserving the current destination. Home and the current
workspace's Agents are peer destinations in the same detail column. The drawer
header shows the active server and account. Its anchored popover groups saved
accounts by server and
selects the exact verified endpoint and account pair. Switching connection
returns to Home and displays the new account's Agents in the drawer at compact
widths or the system sidebar at regular widths. Add Server, per-server Add
Account and Manage Servers reuse the existing verification, sign-in and
server-management screens. Canceling an addition returns to the previous
connection when it can be restored.

On compact iOS screens the left-edge swipe opens the same navigation drawer
as the toolbar on Home, Chat and saved connection attempts. The connection
picker remains available while connecting and after a connection failure.
The activity sheet uses shared section spacing and grouped retry notices.
The [current work summary](conversation-web.md#conversation-work-summary) above
the composer follows the published conversation plan, including during voice
calls. Expansion follows the work ID across updates.

Current native work pulses the chip unless Reduce Motion is enabled. The
[sheet containers](../../../../swift/apps/chapchoo-ios/Sources/DesignSystem/ChapchooComponents.swift)
own the 16 pt content inset across pairing, server management, Agent and chat
sheets. Shared loading indicators center the label and spinner across
the content width, including while waiting for Mac approval. The Activity
sheet shows eligible Computer controls, execution settings, a work summary and up to five recent records.
Recent records and Full History use the same row with a kind icon, a preview
from the captured content or tool input, and any recorded status. A recent row opens
Full History with the selected record expanded. Both lists keep a single line
per item, including reasoning without a summary and unfamiliar types. Expanded
commands show available timing, output and exit code. History reads oldest to newest
and opens at the latest record by default. Details expand inline. Messages
have an Agent-colored leading rule. Empty records have no disclosure control. The original attachment viewer uses native image
zoom or system preview.

The active workspace owns one [Client subscription](account-rpc.md#client-changes).
Foregrounding establishes a new registration. Each reader keeps one pending
refresh for matching changes. Retired stream attempts cannot establish
connectivity for another workspace. Chat requires current activity and an
established subscription to send. A [relay stream replacement](deployment.md#replacing-a-relay-stream)
keeps the inner connection and subscription intact. If the inner connection
ends, the app verifies
a replacement connection against the paired Mac and local workspace before
resuming the subscription in place. The selected chat and open sheets survive
this transport change. A removed pairing ends access.

The [connected Client transcript contract](conversation-web.md#connected-desktop-chat)
also applies to iOS. Eligible in-memory reads and drafts survive navigation.
An encrypted recent page is restored after the server confirms its receipt
frontier. The app clears scoped reads on sign-out or confirmed access loss.
An eligible Cloud Computer can accept waiting messages. An offline Mac or
disconnected server disables submission. The composer uses Photos and Files.
Receipt-scoped originals open with native image zoom or system preview.

The [iOS workflow](../../../../.github/workflows/ios.yaml) runs Swift quality
checks and simulator tests on manual dispatch. On main,
[CI](../../../../.github/workflows/ci.yaml) calls the same workflow and runs
the desktop checks on that runner after the simulator plan. Packaging is separate. Use **Run workflow** in [Build iOS artifacts](../../../../.github/workflows/build-ios.yaml)
or comment `/package-ios` as a repository writer on an open same-repository PR.
The optional build checks out the selected commit and uploads the simulator app
and unsigned device archive under that commit's SHA; it does not publish a release.
The [test command](../../../../swift/scripts/ios.sh) compiles the Release app
and both test suites before creating the isolated simulator. XCTest runs
the compiled plan once the device finishes booting. An artifact manifest records the checked-out commit,
working-tree status, Xcode build, signing disposition, and ZIP hashes. The
result bundle records the simulator launch and connected Chat checks. Hosted
simulator tests also attempt to capture selected lifecycle and keyboard-service
events for comparing successful and failed runs, independently of the test verdict.
If the live capture has no timestamped events at cleanup, CI attempts a bounded
read of persisted events before simulator teardown. The status log distinguishes
records recovered, an empty read, and a failed command. A stalled first
ConnectedChat address tap can also trigger one bounded host stack sample of
the app on that simulator. Sampling requires a live foreground record from
the current test case at the tap, a matching record at the sampling decision,
and confirmation of the host process owner and installed executable. Post-test
backfill cannot authorize sampling.
The archive establishes that the selected sources
build for a device. Device installation and App Store distribution require a
separate signed artifact.

## Connections

- [Acceptance evidence](acceptance.md) distinguishes checks from deployment
  claims.
- [Desktop and Web Chat](conversation-web.md) describe the existing clients
  and their execution behavior.

## References

- [iOS development and artifacts](../../../development/ios.md)
- [Native project specification](../../../../swift/apps/chapchoo-ios/project.yml)
- [Verification entry point](../../../../swift/scripts/ios.sh)
