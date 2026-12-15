---
title: "Voice calls in the current Agent Chat"
created: 2026-12-15
tags: [voice, chat, codex]
document_role: primary
document_type: requirements
snapshot_id: voice-261215
---

# Voice calls in the current Agent Chat

Snapshot: `voice-261215`; reference: `voice-261215/REQ`.

## Problem and primary scenario

A private Chat owner should be able to discuss ongoing work aloud without starting a second Agent conversation or restating the task. The owner starts with an existing text conversation, discusses the previous task, requests a follow-up by voice, ends the call, then continues by typing to the same Agent. The user must be able to tell what was heard without treating speculative words as accepted work.

## Requirements and acceptance criteria

1. **Same conversation.** Starting voice from Chat retains the existing Agent, workspace, conversation and work context. If that conversation is unavailable, the product must not silently create a substitute. Ending the call does not cancel the Agent's already accepted work.
2. **One composer action.** If text is blank (including whitespace) and no file is selected, the Send position becomes Call. With text or a file it remains Send. Clearing the last input restores Call. Empty-editor Enter does not dial. Outside the call, the attachment picker keeps its existing position and behavior.
3. **One transforming surface.** Starting a call changes the composer into a call box in place. The editor and its attachment/Send controls are not interactive during a call. The box identifies the Agent, exposes mute and end, and distinguishes connecting, listening and muted states. Ending restores the editor. Reduced-motion mode switches without animation. Denial or interruption leaves text Chat usable and never reopens the microphone silently.
4. **Live speech in ordinary Chat.** User and Agent words appear under the correct speaker, in the same reading flow as existing messages. An utterance grows in place as interim text arrives; final text replaces it rather than adding a second bubble. Interruption may not label an unfinished utterance final. Seeing an utterance, including a repeated update, does not itself submit an instruction.
5. **Same authority.** Voice must not broaden whose conversation, workspace, credentials or tools can be used. Existing approval requests remain actionable while the text editor is hidden. Granting microphone access does not approve an Agent action. Turning off the microphone ends input capture; ending the call releases it.

## REQ-6. Retain only finalized speech text

On reopening Chat, keep the messages already saved. For a missing utterance, use the text in its identified, completed harness record if available, even when it differs from the last live caption. If neither source has a completed record, leave Chat unchanged: no recovery error, notice, or placeholder bubble. In-progress recognition text is transient. Disconnecting or ending a call never promotes the last displayed fragment to final text. Chapchoo does not persist recorded audio or recognition fragments, including in diagnostic copies. This requirement describes Chapchoo retention, not upstream service policy.

## REQ-7. Keep the current device's call

Only one device at a time may call in the same Chat. If a second authorized device tries while a call is active, it shows that the call is on another device. It neither opens its microphone nor ends or joins the first call. After that call ends, the user can explicitly start a new call from the second device in the same Chat.

Acceptance: two simultaneous starts admit at most one caller. A late end signal from the first call cannot end its successor. An unexpected disconnect must not leave the conversation permanently busy or silently transfer it to a waiting device.

## REQ-8. Web first

For the first release, a private Chat owner can start and end calls from the General Web client in a desktop or mobile browser. Native macOS and iOS apps are outside the first release. This choice concerns the calling client, not where the Agent runs.

Acceptance: qualify the same text-to-voice-to-text journey in a desktop browser and on an actual mobile browser, including microphone denial, interrupted media and return to the same Chat. Sharing a Chat component with the macOS app does not enable a native call entry point.

## REQ-9. Closing the calling tab ends only the call

Closing the calling tab releases its microphone and ends that call even if the browser cannot send a final notification. Once the old call is retired, a new explicit start can succeed. Reopening the same Chat shows text Chat with the microphone off. Already accepted work continues; pending approvals remain pending; uncertain work is not submitted again. A late, attributable final utterance belonging to that authorized call can still be recorded once. A fragment without final evidence never becomes a message.

## REQ-10. Spoken replies appear without a publication tool call

The main Chat shows live speech and the finalized spoken messages of both participants without requiring the Agent to call `send`. Ordinary assistant text in a text conversation still requires explicit publication to appear in the main Chat. A voice call does not publish the Agent's internal text, tool output, or handoff prompts. Reading a transcript is not sending another instruction.

Acceptance: compare unpublished native text, a normally published text reply, and a spoken reply made without `send`. Only the published text reply and the authorized spoken reply appear as Agent messages. A recovered finalized utterance reconciles with its existing live bubble, not a second message; a different utterance with identical wording remains distinct. Interim text disappears on reload unless an authoritative final exists.

## REQ-11. Work can continue during a voice call

An open call does not suspend normal automatic work continuation. A pause in speech, a finalized utterance or a transcript replay does not by itself start the next work turn. Existing approval and Stop behavior still applies.

## Boundaries and open assumptions

Codex is the first supported voice harness. The meaning of a call, its transcript and its Chat messages belongs to Chapchoo. A future compatible harness should be able to supply those outcomes without redefining them. Supporting a second live harness is outside this release.

Absence of provider capability metadata does not create a third support state, a badge, or a reason to block a call. For a voice-capable adapter, attempt the current connection on the user's explicit Call action. Report a confirmed support limitation or the actual failure of that attempt. Microphone denial, account authorization failure and network failure remain distinct from provider incompatibility; text Chat remains available.

Observe the Agent's normal `send` choice in voice calls without adding call-specific publication guidance. Keep the existing tool and its ordinary text-Chat instructions available; voice transcript visibility remains independent of that choice.

No new Chat, general voice assistant, telephone service or recording player. Auth and transport qualification remain open; a responsive render does not demonstrate working microphone capture or playback.

## Confirmation

The requester confirmed final-text-only retention, retaining the current device's call without cross-device takeover, and web-first launch on 2026-12-15. Implementation and deployment are separate.

Subsequent decisions clarified recovery from completed records, normal work continuation and publication during calls, and handling of unavailable provider capability metadata. On 2026-12-16 KST the requester confirmed the complete REQ-1 through REQ-11 snapshot and its boundaries as the basis for detailed design. This confirmation does not approve the Design, implementation, or release.
