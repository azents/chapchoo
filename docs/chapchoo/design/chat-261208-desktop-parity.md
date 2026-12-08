---
title: "General Web and Standalone Chat Design"
created: 2026-12-08
tags: [chat, desktop, standalone]
document_role: primary
document_type: design
snapshot_id: chat-261208
---

# General Web and Standalone Chat Design

- [Confirmed requirements](../requirements/chat-261208-desktop-parity.md)
- [Decisions](../adr/chat-261208-desktop-parity.md)
- [Reference Chat](../spec/domain/conversation-web.md)

## Existing behavior

General Web Chat uses a fixed viewport, a floating presence header and
composer, a receipt transcript, shared Sheet primitives, and typed
conversation readers and actions. Standalone owns the local installation,
its saved Agents and conversations, and a separate Connector for each active
Agent. Its current renderer has a separate transcript, input form, and inline
approvals. Its Tauri commands copy only a subset of the current conversation
observations and expose one selected pending input.

## Design Authority

- Design revision: `1`

| ID | Material mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Both apps render the same Chat workspace and use the same editor, focus, scroll, transition, sheet, activity, and record components. Each app supplies its existing surrounding chrome and destinations. | `chat-261208/REQ-1`, `chat-261208/ADR-D1` | derived |
| M2 | The portable Chat contract uses scoped snapshots and operations. Web keeps its initial server render and authenticated network adapter. Tauri invokes the same owner-scoped service and store behavior for the local installation. | `chat-261208/REQ-2`, `chat-261208/REQ-3`, `chat-261208/ADR-D2`, [App lifecycle](desktop-261208-app-lifecycle.md) | derived |
| M3 | Native Chat reads and actions preserve exact source, conversation, work, receipt, draft, and request identity through refreshes, older pages, concurrent events, and recovery. | `chat-261208/REQ-2`, `chat-261208/ADR-D2`, [Conversation storage](../spec/domain/conversation-storage.md) | required |
| M4 | Shared Activity, History, model, system prompt, and Codex setup render local evidence and native harness capabilities. Local approval and installation-wide runtime selection retain their authority. | `chat-261208/REQ-3`, `chat-261208/ADR-D2`, [Native execution](../spec/domain/native-harness.md), [Standalone decisions](../adr/standalone-261207-first-local-agent.md) | derived |
| M5 | The local attachment operation owns pending bytes and retained previews, binds exact uploads to input acceptance, and stages and publishes through the current Agent Connector. | `chat-261208/REQ-4`, `chat-261208/ADR-D3`, [Chat File Exchange decisions](../adr/attachment-261203-chat-file-exchange.md) | derived |
| M6 | Original access binds private message and attachment authority to the same qualified workspace file and a bounded descriptor read. Native open and save operate on that authorized reference. | `chat-261208/REQ-4`, `chat-261208/ADR-D3`, `attachment-261203/ADR-D6` | derived |

## Shared surface and platform adapters

Move the reference workspace renderer and its portable dependency closure to a
TypeScript workspace consumed by both apps. Keep the Chat layout and
interaction logic with their ownership, including the content-editable editor,
typed request forms, floating clearance, arrival, scroll and unread rules, and
Activity and History surface. Use the existing shared design-system theme and
primitives for both. Use the same copy selection at the same locale and the
same Agent appearance. The workspace consumes semantic props and callbacks for
navigation, external links, file actions, and optional platform controls.

On the web, the current page wrapper continues to own the viewport, sidebar,
hosted Computer actions, navigation, account controls, locale, and RPC hooks.
It initializes the portable surface from the current server snapshot. In
Standalone, the workspace fills the existing native content region beneath
the window controls. The native sidebar, its toggle and motion, and window
lifecycle retain their own ownership. Use the macOS locale and appearance
through the existing design tokens. The Activity Agent detail destination
uses the current local Agent. Read setup when the person opens it.
Hosted Computer and Team controls
belong to the web wrapper.

## Conversation contract and state

Keep one browser-safe Chat model and presentation state. The platform
adapters own initial loading and platform transport. The desktop invokes typed
operations from the process-owned Tauri surface and queries under `LocalOwner`.
General Web continues to use the authenticated owner and generated RPC
transport. Reuse the existing Rust projection and effect implementations
by admitting both owner types at the existing service and store boundary.
Neither front end derives local authority from an Agent ID or native status.

Expose the same authorized transcript receipts, retained input window,
native header and foreground evidence, activity records and fields, current
work summary, live questions, historical answers, and operation results.
Use distinct read cursors for receipts, retained input, and native history.
Keep exact decimal integers at the serialized boundary. Transfer bounded
fields and message bytes under the same scope, preserve finite catch-up
windows, and guard old responses against Agent, conversation, or source
changes. Reading and retrying a read are independent of dispatch.

Local submission, retry, deletion, typed answers and Stop use the current
service permissions and request/result association. Draft clearing follows
acceptance evidence only, including a lost-response lookup by the exact
request ID. Reuse the delivery, preparation, pending and failure model to
present recovery without duplicate receipts or automatic replay. Recovery
of an accepted local input remains an explicit action where the installed
host must resume it. Preserve existing saved data on upgrade and reopen.

## Activity and settings

Read current work and native activity from the authorized Connector and
persisted evidence. Populate the same Activity and History views from these
projections. Populate the same model picker with the reported model,
reasoning, and speed capabilities. Keep saved, physically applied, and
observed choices distinct. A save uses the current target and request fence.
The local permission authority remains Codex's native policy. The shared
picker only renders permission options if the current harness supplies
capability for the matching control. Live permissions and typed request forms
continue through the existing Codex question and answer authority.

The Codex setup view reads the installation-wide saved source and scoped
observed runtime evidence. Its verified save applies only to a later physical
start. The System prompt destination reads the same meaning of the latest
selected prompt as General Web. Opening Activity, History, or setup does not
change model settings, resume an input, or start a checkout.

## File actions and retained data

Share the existing file picker surface, cards, progress, preview carousel,
and original availability states. The platform adapter supplies native file
selection and destinations in Standalone. Transfer selected bytes in bounded
pieces under an app-owned upload reservation. Complete the existing checks
and preview work before binding the exact ordered uploads to Send. Reuse
terminal cleanup, retention, and exact Retry rules for staged bytes. An
interruption before durable acceptance leaves no partially accepted message.

The local Rust host owns private filesystem namespaces for pending data and
previews and stores attachment metadata with the existing owner and
conversation state. The current Connector verifies staging on that Agent's
workspace, reports exact pickup, and gives the unmodified harness the same
ordered file context. The Agent's explicit publish tool stages derivative
previews and registers the exact original scope and identity. Keep originals
in their associated workspace. Preview availability does not authorize an
original read.

For a native original, authorize the exact message and attachment, then
open relative to the saved workspace descriptor without following symlinks
or substituting a different mount or file. Use a persistent volume and file
identity from the opened descriptor. Retain the descriptor for bounded
pieces on one authorized read. A probe reads identity and availability
without handing off a file. An explicit open or save hands the authorized
bytes to a native action with a safe filename. A read with unverified access
or identity reports unavailable. Confirmed absence and replacement have
their own message state. Filesystem evidence and the use of any
descriptor-only platform binding require qualification in the installed app.

## Removal and Replacement

| Existing unit | Removal authority | Replacement or remaining authority | Boundary and verification |
| --- | --- | --- | --- |
| Standalone Chat's independent header, transcript, basic form, and conversation-only styles | M1, M3 | Shared Chat workspace | Switch the Agent selection's rendering after local adapters cover the parity scope. Remove the old renderer, styles, CSS and their isolated test expectations. Verify both apps use one component implementation. |
| Flattened desktop-only chat read and action shapes | M2, M3, M4 | Complete portable Chat state and exact owner-scoped operations | Replace commands and DTOs only when their production callers move. Preserve normal local text, stop, approval, and recovery through the existing operation authorities. Existing SQLite data must reopen from the new path. |
| Web-local copies of portable Chat presentation and hooks | M1 | Shared package exports | Move implementations and update the current web page and stories, with no production copy or app-to-app import. Run the current web component and journey checks against the shared implementation. |
| Text-only Standalone attachment composition | M5, M6 | Existing attachment authorities admitted for the Standalone owner | Enable platform file controls only where the local store and exact original path are qualified. Retain the same text admission on files being unavailable. Verify that no preview or pending upload grants an original read. |

## Test Strategy

| Verification | Primary evidence and CI policy |
| --- | --- |
| Web journey | Run the existing packaged Web Chat E2E for message, work, activity, history, requests, settings, and files using the existing deterministic model and Computer fixtures. Verify web-specific navigation and Computer controls in their ordinary placement. |
| Standalone complete journey | Start an installed build with a disposable local installation and known Agent data. Run the same user flows against a loopback model fixture, including waiting and failed input, typed permission and form answers, model save, system prompt, and source setting. Quit and reopen the same data. Exercise detached reading and exact operation recovery through the actual app. Record app revision, runtime, test result, and fixture prerequisites. |
| Shared UI parity | Compare representative equal-width, equal-theme and equal-locale fixtures for unstarted, transcript, execution, Activity, History, requests, settings, and files. Use paired component viewport and focus assertions and screenshot inspection. Run ordinary app checks for the source and shared component behavior. Cover native shortcuts and window focus in the macOS app. |
| File transfer and originals | Use disposable local files and workspace paths, an image and a general file, and test interrupted upload, retry, distinct preview loss, in-place edit, same-name replacement, rename, symlink and outside-workspace denial, retained access after reopen, and unavailable storage/identity. Use exact fixture records and descriptor observations. |
| Native readiness | Retain ordinary PR CI for the managed macOS runtime smoke and browser checks. Keep the installed app and release-profile original identity checks on Apple Silicon with the fixture prerequisites. An optional packaging or live-account check can report unavailable prerequisites. Its absence is not a pass for a required installed-app or file-identity check. |

Testenv supports disposable local storage, exact data fixtures, and loopback
model responses. A fixture for selected native files and permitted capture
records avoids uploading user data or copying a real Keychain or runtime
state. Report which results prove only UI behavior, which crossed the
installed execution boundary, and which remain conditional. Do not turn
failures already present in the reference baseline into new expected
behavior. Use the owning spec and application path to adjudicate them.

## Feasibility and rollout

- M1 is feasible. The current Chat renderer's app-specific runtime dependencies
  are the web wrapper, Computer controls, locale, model RPC, and file routes.
  They can be supplied without duplicating the Chat implementation.
- M2 through M4 are feasible. Existing local owner checks and per-Agent
  Connectors already supply part of the conversation operations and model
  evidence. Implement the missing local admission paths in their owning
  services. The current narrow Tauri projection is not parity evidence.
- M5 has reusable filesystem storage, upload receipt, Connector staging and
  preview contracts. Standalone does not yet compose those operations.
- M6 is conditional on release-profile verification. A normal read-only
  descriptor on the development Mac returned an APFS volume UUID and file
  evidence that matched after an in-place edit and differed for equal bytes
  at a replaced filename. Disposable APFS images confirmed persistence
  across a remount of the same volume and rejection at the same location on a
  different volume. These probes do not establish identifier reuse handling
  or packaged access. Verify the chosen scheme for the supported workspace
  before releasing original access. Resolve any unqualified required profile
  before calling parity complete.
  [Darwin descriptor attributes](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/man/man2/getattrlist.2)

Separate delivery into reviewable shared presentation, local conversation
operations, local attachment operations, and verified Standalone cutover.
Web retains its working entry point during extraction. The local cutover
requires the full confirmed matrix, including files. Keep rollback at the
existing app entry point and keep shared SQLite data readable.

## Design Approval

- Mode: Collaborative.
- Decision owner: requester.
- Approved on: 2026-12-08 KST.
- Approved revision: `1`.
- Approved authority IDs: `M1`, `M2`, `M3`, `M4`, `M5`, `M6`.
- Material scope: shared Chat, existing per-platform ownership, equivalent
  conversation operations and settings, and locally owned attachment exchange.
