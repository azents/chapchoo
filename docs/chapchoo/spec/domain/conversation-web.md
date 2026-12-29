---
title: "Private conversation reader and controls"
---

# Private conversation reader and controls

The General Chat surface renders accepted user messages, intentional Agent
publications and retained voice captions from the independent
[chat receipt store](conversation-storage.md#independent-chat-receipts).
Ordinary and final native/model text remains captured full-record history, not
an automatic Chat message or a fallback when no publication exists. Actual live
permission/form requests and delivery-recovery controls remain independently
available. This is not evidence that real model credentials work.

The owner can continue composing and submitting while
[configuration refresh](agent-instructions.md#common-refresh-and-continuing-input)
waits for native work to finish. Native-action readiness does not disable server
input admission. Activity opens a separate System prompt panel for the latest
selected prompt. Its scoped read starts on opening the panel. It has no history
selection or pagination.

In Web, macOS, and iOS Chat, the waveform button starts a voice conversation
from an empty composer with a ready native conversation. The composer shows
connection status, elapsed time, mute, and end controls. The Agent's activity
indicator stays in the Chat header. Ending restores the text composer and
leaves accepted Agent work running.

All three clients negotiate WebRTC audio directly with the provider through
the existing owner call lease and Connector signaling. Hosted calls use the
current account session. Standalone Mac and paired iOS calls use the locally
authenticated owner and the exact local Agent's private Connector stream.
Only one calling client may hold the lease for a Chat at a time. Switching
windows, browser tabs, or iOS apps preserves the admitted call. macOS keeps its
WebView timers running and iOS enables background call audio. Eligibility to
start another call follows the current Chat state. Existing calls remain
bound to their original Agent, conversation, and native session. Leaving
Chat or closing its browser page releases the call, and a temporarily
disconnected media peer has up to ten seconds to recover the same connection.

The server prepares voice instructions from the current Agent profile and
applied instruction sources. It includes a bounded, chronological window of
recent messages from this Chat, including replies published by the Agent and
retained voice captions. The Connector receives this context only during
startup on the authenticated route. If the route cannot provide verified
context, the caller can retry through the existing voice feedback.

Ending a call releases the microphone and restores the composer immediately.
An owner End attempts one bounded final caption pull on the original route
before retiring the lease. An ended caption stream can provide its last observed
window while the same owner and call remain authorized.
Delivery after End waits for retirement of the original native voice session.
The Connector requests a final transcript flush so that the next text input
can use the last retained correction. Published messages and prior captions
remain available to later calls.

Both speakers' captions appear as plain-text entries in the ordinary Chat
after the server retains them. They remain after hang-up or reopening, including
the last retained part of a cut-off reply. They do not start work or imply a
completed utterance.

When the Agent invokes the argument-free [hang-up tool](server-tools.md), the
calling client observes the retired lease on its caption poll or renewal and
closes the peer. A caption-only terminal notification or a transient polling
failure does not establish lease retirement.

## Standalone Chat

On This Mac, [Paired devices](../../../../typescript/apps/desktop/src/PairedDevices.tsx)
shows a two-minute invitation as both a QR code and a copyable pairing URL.
Both carry the same relay origin, installation key and single-use invitation.
When a phone claims it, both options give way to the comparison digits.
Approval authorizes the installation's Local account, including future Agents.
Each phone must prove its key on a fresh pinned channel. The single-use invitation
channel cannot perform account operations. Pause retains registrations and closes
remote sessions. Removal targets one registration and keeps evidence for a
returning phone. Neither action stops local work.

The [Mac service](../../../../rust/apps/desktop/src/standalone/remote/client.rs)
uses the installation owner for Agent and conversation operations. A paired
creation selects the local installation and uses the same reservation and
dedicated workspace as desktop creation. Reading a creation result, listing
Agents and receiving changes cannot prepare an execution. Attachment reads
require scoped receipts. See [relay operation](deployment.md#standalone-relay-processes).

General Web and macOS Standalone use the shared Chat workspace, design-system
primitives, and transcript and record read controllers. The platform owns its
surrounding window and navigation. Standalone fills the native content area,
uses the Mac's locale and system appearance, and presents the local Agent
instead of account, Team or externally managed Computer settings.

The macOS window left-aligns the current screen title with its main content
inset. When the sidebar is hidden, the title starts next to the sidebar toggle.
The title and sidebar toggle share the vertical center of the system window
controls in the top safe area.
The sidebar and main area meet at their background color boundary.
The server switcher always shows **This Mac** and any saved server accounts.
Account icons show initials and mark accounts that need to sign in again.
Tooltips to the right of the switcher identify the server and account on hover
or keyboard focus. Client mode offers **Add server** from the switcher and
Settings using the same validation dialog. When the Agent sidebar closes,
its upper background fades away and the switcher fades to the main canvas
while its controls remain available.
The screen titles are **Agents**, the opened Agent's name, **Settings**, and
**Workspace** when the connected view needs a workspace. The window keeps
the title and the sidebar toggle above the scrolling content. The content
fades into the canvas as it reaches the top of the window. With reduced
transparency, the content begins below the top area. Dialogs use their own
titles, and their backdrop extends across the full app surface, including
the top area. The system owns the window controls.

Standalone reads its SQLite installation through Tauri under the local owner.
The visible document schedules local receipt, Activity and History reads
without requiring network reachability. Opening an Agent starts its local
Connector and prepares the Codex conversation before the first message. Codex
reports the model and tuning choices during preparation. The app keeps each
opened Agent's Connector across window close and Agent switching, and drains
it on Quit. The Mac retries transient [Control renewal](computer-directory.md)
failures, including a busy database after expiry. An expired private
registration cannot admit work. Once storage responds, the installation
[replaces it](computer-directory.md) and reconnects the same live executions
without a new Send, a synthetic continuation or replay of interrupted tools.
A deliberate drain, rejected replacement or unhealthy stream owner still
requires full recovery. In that case, a [local supervisor](../../../../rust/apps/desktop/src/standalone/recovery.rs)
and concurrent requests share one replacement on the locked installation.
The old runtime drains before a fresh registration opens. The supervisor
reopens previously occupied, unsuspended Agent slots through the normal
conversation-open checks, even when no client makes another request. It retries
failed opens with backoff and drops missing Agents. Quit ends this in-memory
recovery. The last registration loss records timer delay, renewal duration
and retry count in the local runtime cache without message or account data.
Receipt
and record reads are side-effect free. When a retained
input needs a Connector after reopening, the Agent waits for **Resume
conversation** or a new explicit Send before starting that Connector. The app delivers
explicit Send, Retry, Delete, typed answers and Stop to the same private
conversation services as the web. Each effect retains its Agent and
conversation scope, and native answers and Stop use the current session and
responder or work identity. A lost response uses a scoped receipt or record
read without replaying the effect.

Activity uses the per-Agent native observation, work summary, recent records,
and live questions. The local System prompt panel shows the latest scoped
prepared or supplied prompt. Model and Permissions use the local harness's
reported capabilities and the same launch and previous-save fences. Codex
setup shows the installation's saved managed or local runtime choice and
any applied source, version and authentication evidence. The runtime choice
applies at the next physical start. Local mode resolves the installed
executable on the Mac.

The shared attachment composer uses the macOS file chooser and transfers
bounded pieces into an exact local upload reservation before Send. Saved
previews remain private to the Agent and retained input or message. Opening
or saving an original requires a receipt-owned attachment and a qualified
workspace file. Supported original images open in an app modal with zoom and
scrolling. Saving uses the macOS save panel. The exact original can remain
available after an in-place edit; a different file at the same path cannot
inherit its authorization. A confirmed missing file and an unavailable
identity or read have different states.

## Connected desktop Chat

Client mode reads the selected Agent's Computer status from the server. It shares
the web Chat's Activity Indicator and controls for start, stop, restart, and an
eligible preparation retry. The server authorizes each lifecycle request against the
observed request ID. A connected Mac's Chat uses the selected Agent's current
Connector observation to enable Send and Retry. A disconnected Mac has an
offline status, keeps the draft editable and retains accessible history.
Completed server eligibility is checked again during submission. Startable
Cloud Computers keep their waiting message flow.

Opening a remote attachment original uses a separate receipt-scoped read.
For a shared Mac, the server routes this read to the exact message owner's
Agent and checks the retained APFS file identity. The returned original opens
in the image modal. Saved previews and upload availability have independent
authorization and storage.

Desktop preserves the last Agent view per installation, account and workspace
when switching connections. Selecting the active connection keeps that view.
Leaving Settings returns that connection to its Agent list.
Desktop starts the first transcript read immediately and retains confirmed
messages and the reading position in app memory across route changes. Loading
ends when the initial complete page is visible. The first batch does not use
live-arrival motion. Web server-renders the primary transcript and hydrates
the same result before the live reader resumes. A changed native execution
source keeps the same product-transcript presentation keys.

A message-page request authenticates the owner and scopes the Team, Agent,
current product conversation and receipt window on the server. It sends
the authorized region before complete message bodies. A stale conversation
or a receipt frontier beyond the current head resets to the latest window.
An explicit conversation scope must match the current conversation of the
authorized Agent. Only a previous-observation hint can cause a reset.
Desktop Client can restore an encrypted recent message page during this read
only after the server confirms the stored conversation and head receipt.
Account, installation and workspace boundaries bind retained data. Session
loss, access denial and explicit disconnection invalidate the affected scope.
Connection failure does not delete the saved server connection.

On Web and Mac, a failed input with possible forwarding shows a warning to
check conversation history. The user can choose Send Again or Remove.
The client never resends the message automatically.

The [native iOS Client](ios-delivery.md) uses the same owner-scoped transcript
reads and delivery receipts. Catch-up keeps the server's finite head separate
from the last fully received receipt. The composer keeps an unconfirmed
submission available for result lookup while the user can set it aside and
edit a new draft. The [iOS outbox](../../../../swift/apps/chapchoo-ios/Sources/Features/Chat/ChatOutbox.swift)
keeps the body visible in a dimmed bubble from Send until a matching user
message or failure arrives. VoiceOver announces queued status. Failed inputs
offer removal and eligible retries through the server. A native original
viewer opens a temporary copy under the
currently authorized Agent and conversation. Returns to the foreground
refresh the selected Agent's live state and available controls.

## Conversation Work summary

The [work summary](conversation-storage.md#conversation-work) appears above the
unchanged composer only for open Work with an explicitly published plan.
The default reply objective has no placeholder, checklist item or bubble; a
direct reply may finish it without a summary ever appearing. A new input does
not replace a displayed plan. The single floating surface shows the title and
completed task count, and expands into the ordered task list with a straight
divider. It is not inferred from native text or foreground state. Stop does not
clear it, and terminal work removes it without adding a synthetic message.

Initial summary content is server-rendered without an entrance. Live appearance
grows in place; exit overshoots before contracting, retaining visible content
until clipped by the departing surface. Expansion and interaction keep the
composer anchored. The whole surface provides theme-aware press feedback, and
reduced motion omits animated transitions.

## Execution feedback

The transcript ends with a short localized Thinking status (`생각 중` in Korean)
while the current authorized observation reports native work. Its decorative
spark pulses and its text shimmers on a 2.4-second cycle. This is ephemeral
execution feedback, independent of published messages and token streaming; it
contains no Agent name or progress estimate. The existing content-size observer
keeps it above the composer while preserving a detached reader's scroll intent.

Display requires a ready conversation with `working` foreground, a successful
current activity read, current owner access, and a completed running Computer
intent with running power and a connected Connector. Idle, attention requests,
loading, failed/stale observation, disconnection and stopped/retiring lifecycle
withdraw the indicator. An in-flight Stop submission, an admitted Stop, or a
published cancellation withdraws it;
an unanswered live permission/form request also withdraws it even if the native
engine still reports `working`. Historical requests without current responder
authority and already answered requests do not suppress running feedback.
A rejected Stop does not erase positively observed running work. Independent
host-management connectivity does not erase native execution evidence.
The header's retained-state/refreshing presentation remains separate.

The non-interactive status uses polite screen-reader feedback. Reduced-motion
users receive static readable text and a stationary spark; high-contrast text
does not depend on a transparent gradient.

GitHub progress uses the existing indicator and comes from the registered
managed integration. The existing approval surface can show the acting GitHub
account, canonical target, and proposed comment when Control verifies them for
the exact request. Full History keeps the original preview and exposes no
extra approval authority. A retained failed comment can link to its original
GitHub thread for inspection without repeating the write.
See [GitHub connections](server-tools.md#github-connections).

## Transcript transitions

New transcript messages, response requests, pending input and transient feedback
enter with a 320ms soft upward slide. Height, opacity and translation share
`cubic-bezier(.4,0,.4,1)` and the same duration for arrival and departure; spacing
is measured inside the animated item. Removed items remain only for visual exit,
are immediately inert and hidden from assistive technology, then unmount. Rapid
reappearance continues from the currently rendered geometry. Pending input and
its published receipt share one identity rather than producing duplicate bubbles.

Initial server-rendered content is immediately visible and hydrates unchanged.
Older receipt pages and full history do not replay arrival motion. Conversation
or native-source replacement clears retained visual exits; loss of page access
unmounts the chat. Reduced-motion and hidden-document updates settle immediately.
The existing scroll owner follows changing layout only while following latest;
explicit reading intent withdraws that pinning and preserves history anchors.

## Initial rendering and active reads

Exact-Team/private-owner route admission loads the Agent, initial receipt-message
region and actual activity controls through the request-owned server session.
The HTML renders those values and hydrates exactly that state. Reads do not create a conversation,
power on a Computer, prepare an installation or start native work.

Message and activity read owners are independent. Connected desktop and
General Web share one [change subscription](account-rpc.md#client-changes)
per active account in a window. Readers refresh on readiness and affected
hints. A hint during a read schedules a follow-up. Standalone desktop retains
its local read cadence. Unsettled operation receipts have separate checks.
Activity reads
actual live request occurrences, latest plan and input operations, without scanning
general native transcript metadata or tool fields to discover Chat messages.
Every retained outgoing item's original text is read there for its pending
bubble, with unchanged cached bodies reused on subsequent reads.
Opening the Activity Sheet starts a separate full-record read for its recent preview.
Full history mounts its own source-bound reader from an actually loaded recent
region or an explicit initial full-record fetch; an activity-only region is not
treated as complete history. Closing either consumer withdraws its read owner.
Each owner coalesces refreshes, allows at most one read in flight, and rereads on
focus/online activation. Hydration keeps the server content visible through
the first reconciliation. Hidden documents stop scheduling new reads, and withdrawn/unmounted
lifetimes discard late responses. Request authentication,
Origin/POST and cookie disposition remain owned by the existing web boundary.

Both the main Chat viewport and full history automatically request older pages
near the top, including filling an underfull viewport. Page insertion retains the
visible reading anchor. Chat pages use product-conversation receipt order, not a
native snapshot/ordinal or retained-input cursor. Newer catch-up freezes a finite
`through` head and continues each bounded page before observing a later head.
Older reads cannot advance that frontier or discard unfinished catch-up. A
latest-window selection supersedes an in-flight older response and replaces the
window rather than merging a disconnected prefix across a gap.
Full history separately preserves its native-record oldest cursor. It reads
only actual captured records, not temporary input bodies or local drafts as
synthetic user records. Current delivery/error recovery remains in Chat's
explicit operation controls.
A page admitted during an in-flight read is queued. An unchanged cursor does not
trigger repeated automatic page requests. Failed older reads yield to current-head
freshness and retain their cursor for retry. Truthful read
errors do not authorize effect replay; Chat also exposes read-only recovery.
These reads never replay Send, an answer, deletion or Stop.
Recent-record errors in Activity and full-history errors expose a compact
record-specific status with an adjacent read-only retry. Retained records stay
visible; retry refreshes that reader rather than reloading the app or issuing
an effect. An absent optional native Notice description is a valid record, not
a history-read error. Its title and other retained fields remain available.
Paging progress/errors are separate from current-head freshness: a failing older
page remains visible as a read error without withdrawing Send authority established
by successful current-head observation and the existing admission checks.

Native-history clients send bounded known-record/update hints, not a durable
cursor. Receipt order, native ordinal, paging index and accepted-time request values use canonical int64 decimal
strings so browser query keys stay JSON-safe; server ingress validates syntax and
range before restoring exact bigint values. This is not floating-point coercion. It
assembles complete message/field bytes before UTF-8 decoding and validates the empty final
suffix under the same source authority. One initial coherent field metadata view
selects each finite extent, so appends can continue without starving the observed
complete body. The returned known ordinal includes the initial field ordinals,
not later updates. New fields wait for the next poll. Replacing an unread extent
still rejects the read; a final field read rechecks owner/source authority.
Message pages contain at most 25 metadata entries; complete bodies use 32-KiB
byte chunks, including an empty final suffix check under current private
conversation authority. Missing or changed authorized bodies are explicit read
failures, not empty messages or native-output substitution. Immutable receipt
identity/order governs merging; equal text or reused request nonces never merge
distinct messages. A native-source replacement does not reset Chat receipts.
Recent/older native records and retained input pages use source-bound anchors. The
current plan has its own read even outside the recent region. Both the Chat header
portrait and **Chat Activity Indicator** open the **Activity Sheet**, titled
**Activity**. When the indicator has no foreground to display and projects
conversation startup from source loading, unresolved preparation, or input
acceptance, it shows **Codex running** (`Codex 실행 중` in Korean) with a spinner.
After a live turn starts, the indicator shows **Thinking** when there is no
classified active call. The most recently started eligible call still running
can show **Using computer**, **Writing**, or **Using external tool** (or the
Agent's configured integration name). **Working** is reserved for a positively
observed harness-built-in call whose activity is not identifiable; a producer
that cannot establish provenance does not emit it. Current permission/form
requests and actual Work input waits outrank progress. Running labels are
withdrawn on terminal or stopped work, observation failure, or loss of current
source/connection. Retained non-running status and startup remain separate.
No conversation text or historical activity is used to reconstruct the chip.
Current observed work still has its independent **Thinking** status in the
transcript. The Activity Sheet
provides a character/name identity row linking to the current Agent's canonical
Team-scoped detail page. Its top bar and close action are outside the native body
scroll viewport. The scrollbar starts below that bar, and browser-native body
edge overscroll does not move the bar. Dragging over recent-record controls pans
the body; an intentional tap still opens the selected record. Hover highlighting
is limited to fine hover pointers rather than remaining selected after touch.
Activity and full history share the design-system Sheet frame and native body
viewport. Chrome stays outside scrolling content; body padding is inside that
viewport rather than creating a second clipping inset below the header. The
mounted Sheet's CSS scope locks document overflow without a JavaScript wheel/touch
boundary canceler. Closing it removes that scope; focus trapping and nested
control dialogs retain their existing ownership. On macOS the Sheet content stops
below the window toolbar, and its backdrop covers the whole window.
The sheet previews five recent records in chronological order, with a transparent
top fade when older records exist. Preview and full history reuse the same compact
row design. Selection enters a separate full-height history view at that record and keeps
keyboard focus on the selected entry after the Activity Sheet finishes closing.
Opening history without a selection also leaves focus inside that view. Closing
the sheet back to the transcript restores focus to the Chat Activity Indicator.
Full records include user and ordinary native/model text. An internal follow-up
input appears with its role and content as captured; it does not create a user
Chat message. Each chronological record has an
independent single-line summary with a left chevron, ACP-kind icon, title, plain
opening preview and separate status. Opening a record adds its full content
below without changing the summary geometry. There is no event aggregation.
Tool icons use the native ACP kind, with a safe generic icon for missing or unknown
kinds. Recognized structured arguments and native locations provide meaningful
subjects; unspecified or malformed input remains available as exact raw JSON.
Read/search/command output, retained before/after edits, locations and other
typed content remain inspectable without inferred counts or fabricated results.
User rows have a user icon; intentional publication has a paper plane; ordinary
native/model text has a text icon and localized Output label without the Agent
name. User/publication rows omit visible sender-name labels while retaining
accessible role semantics. Both collapsed rows preview the normalized beginning
of the actual body, not a generic sent-action title. Their rail follows the
current scoped Mantine primary filled color.

Publication classification decodes the captured MCP input's exact
`server: "chapchoo"` and `tool: "send"` identity. Other tool identities remain
visible in their original captured records.
A matching display title,
generic kind or body text is insufficient. The pinned adapter supplies this
structured identity rather than a separate ACP tool name. One captured tool
item displays readable publication text and its actual result/error; nested
original tool input/output remains inspectable. Invocation intent or a missing
result does not prove physical publication. No synthetic assistant row is added.
Preview text strips Markdown through
its syntax tree; expanded text retains Markdown. Adjacent streaming text chunks
concatenate verbatim rather than inserting whitespace.
The entire expanded left gutter, including panel/viewport-edge padding, is a
native collapse button with a dashed guide. Noninteractive expanded tool content
also closes its disclosure; links, copy controls, text selection and native
scrolling remain usable. Closing restores focus to the opener.
The history reader unmounts on close and the Activity Sheet remains the return
destination. Sheet headings and close actions sit outside their scrolling content.

Product conversation identity and native source snapshot are compared independently.
A replaced native source clears source-bound activity/history and paging before
refill, without removing accepted receipt messages. A changed product conversation
replaces the receipt window too. Ordinary
loading/error feedback does not fabricate a new conversation or native context.
Same-source updates retain original record order and update the matching native
message. Viewport anchoring preserves an existing record's screen offset while
the reader is detached. Both viewports follow new events at the bottom. While
reading above it, Chat shows a localized Scroll down action. A genuinely newer
message receipt or actual live question changes it to View new messages; old pages
and updates to existing content do not create unread state. Full history
independently follows newer source-bound native records. The Chat action returns
to the latest receipt window and resumes following at the destination. User scroll
intent can interrupt that return. Reaching the bottom acknowledges unread state
and withdraws the action; an automatic backward clamp to a shrinking end does
not count as reaching latest. The last displayed label remains unchanged through exit.
Reduced motion returns immediately, and preference changes preserve detached reading.

The private notification summary supplies the Chat opening anchor, the unread
divider and Agent navigation counts. The divider stays at the visit's first
unread receipt when the shared position advances. The transcript opens a
bounded receipt window if the anchor is outside the loaded messages.
Direct interaction in the foreground reports the readable receipt range.
A deliberate jump acknowledges the latest receipt after it becomes visible.
Automatic following and background refresh carry no reading evidence.
The Agent action menu changes the owner's mute preference. An unsupported
notification summary leaves the existing Chat and message controls usable.

When the Agent is idle, the Activity Indicator shows its name without an idle
status label. The centered chip fits its current visible content in both
dimensions within the available width. It transitions to the new size when text
or controls appear, change or disappear, including when the Start button gives
way to the Starting status. Initial render and reduced motion settle without an
animated transition.

During current, positively observed work, the chip gently grows and settles in
a repeating 4.4-second pulse with a softer second beat. The glow starts at the
chip's actual border and fades outward without moving away from it, including
while the status text changes the chip's size. The pulse is absent for startup,
input waits, errors, idle and stale or unavailable work. Reduced motion leaves
the chip and glow static.

The return control uses the unchanged upper status-summary surface: translucent
profile tint, blur, border and shallow highlight/shadow. Its icon/text gap remains
fixed while measured label width transitions; outgoing and incoming labels do
not overlap. Initial server rendering adds no artificial return control.
Mobile Chat hides its scrollbar while retaining native touch/wheel/keyboard
scrolling. Desktop exposes the existing scrollbar only while hovering.

Desktop navigation is an inline sidebar when expanded and follows the
[shared balanced desktop size policy](account-web.md). On that layout the
Agent navigation rows and portrait take less space; the message reading width,
text size, and available actions do not change. A left
chevron collapses it and a menu button re-expands it, transitioning sidebar width
and contents while the chat takes the released space. Hidden navigation is inert.
Mobile retains its navigation drawer; resizing to desktop closes that drawer and
restores focus to the desktop toggle. Reduced motion removes sidebar transitions.

## User-facing execution diagnosis

A normal idle header shows only the Agent name. Meaningful work, action-required,
failure, stale and Computer states remain visible. Chat owns the viewport scroll
boundary. A short conversation rests above the composer, with internal scroll
travel above the latest position. The viewport allows edge overscroll, and the
document itself does not scroll.
The header and composer stay available while conversation content
scrolls internally. Activating Send keeps focus in the composer, including pointer
and touch activation, rather than transferring it to the button. An in-flight Send
keeps the editor focusable but noneditable until acceptance or failure,
holding the draft in memory and showing the text in the transcript. A synchronous
guard prevents repeated Enter submission. A definitive rejection restores
the editable draft and keeps focus. On mobile web, Enter inserts a plain-text
newline and sending requires the explicit Send action. On desktop web,
Enter sends and Shift+Enter inserts a plain-text newline. Enter used by an
active IME composition does not send. Viewport width does not select the
shortcut. When a desktop-site browser identifies itself as Linux but reports
both touch points and a coarse pointer, the editor favors a newline over an
accidental send. The composer uses a
`contenteditable="plaintext-only"` message editor with a localized accessible
label and unchanged localized placeholder, text input mode, sentence capitalization,
autocorrection and spellcheck. It does not disable autocomplete. Paste inserts
only clipboard plain text at the current selection, never clipboard HTML.
Unchanged text leaves the native caret/composition intact; accepted clearing and
other external draft changes synchronize through text content. The editor retains
the existing input dimensions and five-line scrolling boundary. Operating-system
keyboard predictions remain platform behavior, separate from DOM focus checks. The main transcript contains accepted user/Agent messages and
necessary questions or permission input. Tool, reasoning, plan, terminal, notice
and state records belong to the recent preview and full history, not duplicate
transcript disclosures. A successfully delivered user receipt remains the main
message after input cleanup or source replacement. Send immediately displays the text and attachment names in one dimmed user
bubble, including during upload. Web and desktop use the
[submission request ID](../../../../typescript/packages/chat/src/containers/useChatSubmissions.ts)
to match the local submission, retained input and recorded user message.
A missing queue row alone cannot remove a local submission. The same text in
two requests represents two distinct messages.
A historical receipt that still has a matching queued operation is rendered
once, with pending styling and recovery attached to that exact input ID.
The return action distinguishes reading above latest from unread arrivals through
its label. Acknowledgement occurs at latest rather than implying that clicking
has already completed a smooth return.

The Activity Indicator distinguishes a conversation that has not started,
startup in progress, and observed Codex activity. Its error variants are
missing selected Codex authentication and a current, explicit Codex launch
failure. Both show a short label and error glyph in the danger color. Activating
the Indicator opens the existing Activity Sheet with a bounded error detail
below Agent identity; Computer controls, settings and records remain available
inside the Sheet. The authentication action still leads to Agent settings.
Generic preparation and input-delivery failures are not Codex launch evidence.
Computer action errors are shown with the Computer operation, not in the
Indicator. Known Computer off/start/stop/restart states take precedence;
replacement is restart to the user. Temporary transcript and activity read
failures appear in the Activity Indicator with retry available in its sheet.
The transcript and composer retain their layout while reads recover.
During temporary read errors,
stale reads, unknown current power or Connector disconnection, running labels
are cleared; retained non-running statuses may remain with a spinner. Returning
to a visible or connected browser requires a fresh read before progress resumes.
Cold absence
has an empty label plus spinner, not an invented internal state or generic
checking caption. Retained presentation never restores account or native-control
authority. Ordinary text submission is independently admitted before native
readiness. Missing native observations alone do not prove a failed start.
Neither generic pre-launch errors nor protocol rejection establish that a
process could not start.

The read owner preserves typed setup results beside retained input operations.
Connection-startup preparation is also carried in the owner header before an
input exists. It projects preparation progress without synthesizing a user
message. A separate launch failure record belongs to the current preparation
and Computer execution, regardless of which route initiated the start. Removing
the message that initiated a launch does not remove the launch result. A newer
preparation or execution supersedes it. An observed native foreground takes
precedence over the earlier launch error.
A separate latest-input observation stays current even when the user pages older
inputs. It follows the newest non-deleted operation for the exact source, so
deleting a newer failure does not hide an earlier accepted or preparing
operation. The current native foreground observation takes precedence over past
startup failures. New queried queue items supersede older failure feedback without
replaying it. Authentication setup links to the Agent detail page; automatic read
recovery only refreshes observations. Ordinary input admission remains independent
of Codex authentication. A connection-startup source preparation failure for an
existing session is shown in the conversation. A recorded source preparation
failure owned by an input is explained beside that input's delivery result.
A retained admission without a delivery result shows only admission, not active
processing or failed delivery.

Queried outgoing text uses the same right-aligned user-bubble presentation as
ordinary user messages: a localized author label above padded Markdown.
Single line breaks within paragraphs render as visible line breaks in these
user bubbles, including pending or failed outgoing messages and accepted receipts.
Both waiting and failed outgoing bubbles have opacity 0.6; completed messages
retain normal contrast. Waiting has no lifecycle caption. Failure feedback is
below and outside the bubble, with its own ordinary contrast.
A single localized delivery failure button groups Send again and Remove.
The compact pill has a 44 CSS-pixel hit height. Narrow and touch screens
open a bottom sheet with a two-line message preview and full-width actions.
Larger pointer-only screens show an anchored menu. Opening or dismissing the
choices has no delivery effect. Each action retains its own availability rules.
Paragraph default margins do not add empty space inside the user bubble.

## Text, requests and retained operation facts

Receipt content and retained native text use Markdown without raw HTML or automatic
external-image loading. The body uses the small text token; the composer retains
the normal input size. Assistant authors include the selected Agent profile.
Links use the common theme color. Disclosure transitions respect reduced motion.
Supported media
have explicit previews and inspectable original base64. Terminal pieces are
assembled as bytes before text decoding and retain exact base64 independently
of display replacement characters. Plans, tools, reasoning, locations, notices
and terminal results remain inspectable activity rather than invented prose.
Original tool input and output are independent typed fields, including tool-only
updates without generic content. Their JSON is displayed opaquely with exact
int64 values; clearing one field does not clear or substitute the other.
Text plans render their own typed text rather than assuming generic content.

Send uploads exact UTF-8 pieces through the generated owner client. Acceptance,
preparation, possible forwarding, known failure and missing evidence remain
different pending observations. Queue acceptance clears only an unchanged
submitted draft. An upload failure or definitive enqueue rejection returns
the draft to the composer with an adjacent error notice. A lost response
keeps the outgoing bubble visible. Clients check for acceptance by request ID
without automatically resending the message. **Set aside** in Activity releases
the composer when no receipt arrives. The original bubble and request identity
remain available for reconciliation with a later server read.
Original input text survives until actual Inserted/Steered
pickup commits the ordinary user message and removes the queue item, or explicit
deletion removes a failed item. Native history is not fabricated from queue rows.
Steering does not manufacture a native message ID.
An operational consumer error or lost ownership after a possible-native grant
is an actionable failed queue item; it is not proof of physical non-delivery.
Safe pre-attempt readiness loss remains waiting rather than a failure.
A valid late native
success may still replace that retained item with its normal receipt.
Readers send at most 25 exact known-input IDs per continuation, rotating cached
IDs. A source-qualified absence removes that exact cached bubble;
page omission alone does not. Each read owner serializes reads, and applies
closures only to its admitted conversation/source without a permanent closure
ledger.

Stopped, starting, restoring and matching loading-source states do not disable
ordinary composition or substitute a queue-specific placeholder. Send retains
the normal Agent/message hint, editor behavior and acceptance-only draft clear.
The composer stays editable when conversation reads or Computer observations
fail and when Codex authentication is absent. The server verifies account,
private ownership, Team, deletion and exact conversation/source on submission.
If the initial activity read fails, the server-rendered Chat reads only the
persisted input target. This path neither reads native Work nor grants native
authority and does not guess an input target when its own read fails.
The browser does not silently retarget a draft to a conversation different from
the displayed transcript. Queue admission is not native progress. Native
answers and current-work Stop retain their own running/connected exact-target
admission; writable composition does not enable those effects. Cloud-only
automatic Start remains server-owned, not a browser poll or extra Send.

Confirmed failed outgoing inputs expose intentional retry and deletion actions.
Retry calls the atomic server delete-then-requeue contract with a new Request ID.
It does not create a browser-local substitute row or automatically retry a failed
request. Delete physically removes the failed outgoing item and its dependent
records, without requiring a running Computer. Query invalidation and the next
server queue read reconcile both actions. Successful acknowledgement removes the
source-qualified cached item, including outside the current page. The reader
discards responses from its pre-mutation snapshot and immediately queries again,
so an earlier in-flight read cannot restore that item. It retains no bodyless
deleted IDs, deletion-result verification mode or deleted-item log.

Permission/form requests render inline. Original choices, their descriptions,
schema/field titles and supported adjacent constraints remain inspectable.
Permission is not preselected. Form drafts distinguish omission, empty strings,
false, empty selections and exact int64 values. Native defaults may seed a draft;
only explicit submission accepts it. Standard format feedback is advisory; server
and native validation remain authoritative, including bounded offline string
patterns and supported formats. Native patterns are not compiled or executed as
unbounded browser regular expressions. A definitive pre-admission validation
rejection preserves an editable draft for manual correction with a new Request
ID. A communication error is shown beside the answer action. The exact request
and its draft remain local, and a failed response does not make a single-use
responder available for another effect.
Unsupported required fields cannot be answered
as an ordinary form. Password-format collection is rejected.

A historical request is not responder authority. Only the matching current live
responder enables a new answer, and native dequeue revalidates it. The retained
original typed answer remains discoverable after responder closure, bound to
source and occurrence. Original choices and selected answers stay expanded rather
than being replaced by a summary. Lost mutation responses retain their exact
operation/source and use read-only result recovery; there is no automatic effect
retry or browser offline queue.
Once the retained answer is discovered, it supersedes local request error
feedback without reopening the responder.

Current-work Stop is beside the execution summary and uses the exact native
source/session/work token. Possible forwarding, cancellation publication and
rejection remain distinct; publication does not prove termination. It neither
powers off the Computer nor retires the harness. Computer power controls retain
their existing eligibility and independent confirmation contracts.
A Stop request without a response shows a communication error, not a native
result. A receipt lookup without a recorded receipt supplies no new observation.
Stop availability is independent of input upload/sending and general conversation
reread activity. Current account/Computer admission and the exact observed target
still apply, and the native owner remains final authority over that work token.

## Chat files

The paperclip at the start of the composer's action row remains visible
independently of attachment availability. When the server reports upload
availability, it opens the file picker. Otherwise activating it shows an
inline error without opening the picker or affecting text-only Send.

In General Web, selecting files begins private upload in selection
order. The owner can edit text while bytes are uploading, but cannot send a
partially uploaded draft. A first upload can establish the Chat ID for the
remaining files and Send; this does not create an input or wake the Computer.
Explicit Send submits text and the ordered, scoped upload IDs together without
uploading again. It does not treat an old availability hint as Send admission.
The server still checks authority, storage policy and the delivery target.
Removing a file drops it from the draft, not from an accepted message. Unbound
bytes remain subject to the [storage expiry policy](conversation-storage.md).
If Send definitively rejects the pending attachment set as unusable, the
composer keeps the text and files and asks for explicit reselection. It does
not automatically upload again or retry with the old IDs. This result does
not reveal whether a particular file expired or belonged to another scope.
Desktop uses the same scoped receipts but uploads its local selection on Send.
An ambiguous attached Send is checked by its original request and conversation
IDs, not by uploading or sending again. A matching acceptance clears only the
matching draft; a missing lookup response is not evidence of rejection.
Definitive file-size, message-total-size and count rejections keep the draft
and distinguish the exceeded limit from service capacity or connectivity.

The composer shows the first two selected files as cards; the remaining
count opens a list where the owner can remove any selection. Upload progress
counts stored files, not messages. In General Web there is no outgoing bubble
until explicit Send, even when every file has finished uploading.
Outgoing text and attachment cards share one bubble, including while waiting
or failed. Both directions show at most two cards per message and open the
same viewer at the selected attachment, directly or from the full list.
The viewer moves through that message's attachments without opening originals.
Waiting and failed items can open saved previews under their exact input
and attachment scope. They have no access to Computer originals. After a
Chat receipt, saved previews and Computer originals are checked independently
with exact message and attachment scope. A stopped Computer can be started
only through an explicit, authorized action in the viewer.
An original probe does not read its body or start the Computer; opening or
downloading the original is explicit. Only confirmed absence is presented as
missing. Denied or unavailable reads do not assert that the file is gone.

## Conversation model selection

The desktop overflow, mobile character, and Chat Activity Indicator open the same
Activity Sheet, with its Agent link. Model and Permissions share the grouped
settings surface, with an outline around the group and a visible focus outline
on keyboard navigation. Its **Model** row reflects the current scoped saved
choice or the harness's observed initial model and opens **Change model**
in the same sheet. The selected candidate
determines which reasoning levels and speeds are offered on that page. When
available, the single-select speed list distinguishes Model default, Standard,
Fast and Ultrafast. Changing models clears the draft tuning. One Save accepts
the tuple; Back and Cancel discard it. A confirmed save returns to Activity. A
conflicting save does not overwrite a newer choice,
and an ambiguous response can be checked by its original request ID without
repeating the mutation.

The setting is for new conversation turns. The interface distinguishes saved
preferences from the model, effort or tier actually used for an individual
turn. A qualified failure before start can
offer **Change model** in the same conversation without preselecting an
alternative; saving never resends the affected request.

Direct Codex conversations with reported permission modes show **Permissions**
directly below **Model**. The row displays the saved choice when present. With
no saved choice, it shows only the field label and the picker starts without a
selection. The options are ordered **Approve for me**, **Full Access**, then
**Ask for approval**. The permission picker saves through the same target and
request fences as the model picker, but can save without a model catalog. It
neither changes model settings nor sends a message.
The preference applies to new turns, not work already running.
Both Standalone and hosted conversations use the first eligible preset in this
order when the choice is unset. Codex reports eligibility. A saved choice must
remain eligible before the next turn can start.

## Owner supply settings

The Activity Sheet has a separate Codex setup control. Its supplementary read is
activated when the owner opens it, so settings availability does not replace the
primary server-rendered conversation. Managed preparation is the server default;
existing mode preserves the exact absolute executable path. The owner can save a
choice with the original expected selection Request ID while a Computer is off
or native work is running. Saving changes only the retained owner selection.

The UI separately shows the saved choice and the actual-start choice reported by
the execution-local native owner under the current source. Missing applied facts
remain unobserved. A saved/applied difference names next-process-start application,
not next-message adoption, successful credentials or current process liveness.
Saving never powers a Computer, starts/stops/restarts a harness or refreshes native
authentication. A retained capture can span physical native starts; the native
owner freezes its choice for each live process while newer ordered observations
may describe a later start.

The setup view also shows the reported preparation freshness and exact Node,
adapter and Codex versions. Cached preparation after a transient lookup failure
is distinguished from a fresh selection at start. Current saved authentication
is reread through owner conversation reads, not frozen initial Agent-page data.
Its comparison with the physically applied record distinguishes a saved future
selection from the current process; historical unknowns stay unknown. Same-record
token-file updates do not change that identity, and record deletion is not proof
of immediate offline native revocation. Credentials and source fingerprints are
not exposed in this view.

Server rejection and communication errors are displayed at the save action while
the draft is retained. After a communication error, read-only reconciliation
runs automatically without issuing another save. Only an observed
matching accepted Request ID confirms that operation; a different current choice
is not proof that the earlier save never occurred. A post-save read failure does
not revoke an acknowledged save. Codex setup returns the exact save receipt;
the owner can read that receipt by Request ID even after another selection is
saved. No mutation is automatically replayed.

## Connections

- [Conversation storage and acceptance](conversation-storage.md) — backend ownership, byte bounds, original answers and source fencing.
- [Computer owner/operator web](computer-web.md) — real power observations, navigation and separate confirmation flows.
- [Primary rendering](web-rendering.md) — resolved server data and client continuation ownership.
- [Web sessions](web-session.md) — request credentials, account withdrawal and cookie authority.
- [Native lifetime](native-harness.md) — actual preparation/session ownership and whole-scope retirement.
- [Native-owner server tools](server-tools.md) — intentional publication and actual captured invocation identity.
- [Verification boundaries](acceptance.md) — component, deterministic protocol fixture and real-model evidence are distinct.

## References

- [`Chat server loader`](../../../../typescript/apps/web/src/features/computers/chat/server/loadChat.ts)
- [`Message read owner`](../../../../typescript/apps/web/src/features/computers/chat/containers/useMessageReader.ts)
- [`Activity and history read owner`](../../../../typescript/apps/web/src/features/computers/chat/containers/useConversationReader.ts)
- [`Shared Chat workspace`](../../../../typescript/packages/chat/src/components/Chat.tsx)
- [`Standalone Chat composition`](../../../../typescript/apps/desktop/src/AgentChat.tsx)
- [`Standalone conversation and file projection`](../../../../typescript/apps/desktop/src/desktopChat.ts)
- [`Generated-client boundary`](../../../../typescript/packages/web-core/src/conversation.ts)
- [`Message client boundary`](../../../../typescript/packages/web-core/src/conversation-messages.ts)
