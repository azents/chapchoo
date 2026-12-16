---
title: "Voice calls in the current Agent Chat"
created: 2026-12-15
tags: [voice, chat, architecture]
document_role: primary
document_type: adr
snapshot_id: voice-261215
---

# Voice calls in the current Agent Chat

Authority: [voice-261215/REQ](../requirements/voice-261215-same-chat-calls.md). The retention policy is a confirmed requirement.

## voice-261215/ADR-D1 — Keep the admitted call on its originating device

Accepted 2026-12-15 for `voice-261215/REQ-7`. Keep the first admitted device on the call. Moving the active call to a second device would reduce switching friction but would also allow an action on another device to interrupt the first microphone session. Switching devices instead requires ending the earlier call and explicitly starting a new one. This is per conversation, not an account-wide lock. It does not select a storage or timeout mechanism.

## voice-261215/ADR-D2 — Roll out the calling surface on General Web first

Accepted 2026-12-15 for `voice-261215/REQ-8`. Deliver desktop and mobile browser calling before native applications. The alternative of shipping all clients together would couple the first release to native audio-session, permissions and interruption handling. A native shell using shared presentation code must not advertise a call it cannot place. Existing access to Chat is unchanged. This choice does not require a particular media transport.

## Decision map

- **Decided:** competing callers follow D1. Qualification includes simultaneous admission, owner disappearance and a delayed end event arriving after a successor starts.
- **Decided:** first-release clients follow D2. Native app qualification is deferred.
- **Decided: media and signaling.** D8 selects direct WebRTC for the first web release. Real-account and mobile-browser qualification remain pending.
- **Decided: recovery source.** D3 selects the original call's committed Codex history. Publication must recheck ownership and keep live audio and partial text out of durable capture. Stable identity and coverage in a real call remain qualification gates.
- **Decided: work and publication.** D9 selects native handoff on the existing thread. D4 preserves ordinary continuation and approval rules; D5 preserves ordinary publication guidance.
- **Decided: adapter and recovery boundary.** D6 keeps native bindings in the adapter. D7 governs catch-up: an existing receipt wins, otherwise use the same utterance's identified completed record if available. The earlier fidelity notes below describe a limit on reconstructing live wording, not a requirement for verbatim recovery.
- **Decided: live message storage authority.** D10 selects Connector reporting and server-only writes. Integrated authorization and atomic replay behavior still need qualification.
- **Qualification gates:** actual two-way media, same-thread context without unrelated threads, interrupted and repeated delivery, concurrent devices, and one work effect with existing approval. Platform coverage is not established by a Web fixture. No live test or implementation is claimed here.

## Media alternatives considered for D8

Prefer browser-to-provider WebRTC negotiated through the owner's existing execution host: Chapchoo authorizes the current call and routes signaling and transcript events; it need not receive a copy of the audio. Stock Codex 0.171.0 accepts an offer for the loaded thread and returns an SDP answer. Receiving an answer is not proof of two-way audio, account entitlement, or correct context isolation.

An alternative is to carry audio through Chapchoo to the host and stream it through the App Server. This changes which services process the audio, adds bandwidth and backpressure requirements, and the stock upstream WebSocket route resolves an API key; it cannot be assumed to work with every existing login. A failed direct connection does not authorize a silent switch to a different credential, destination or billing route. Qualify supported logins, network conditions and desktop/mobile playback before declaring either lane available.

## voice-261215/ADR-D3 — Recover missing finalized utterances from the original call

Accepted 2026-12-16 KST for `voice-261215/REQ-6` and `voice-261215/REQ-9`. Use the original Codex call history as the recovery source. No second Connector-side transcript store. This decision does not assert that all account or transport combinations provide recoverable history.

For REQ-6 and REQ-9, prefer reading the original call's committed history through the Connector over a second persistent Connector-side send queue. After authenticating the current execution's right to recover that call, query stock `thread/realtime/list` with the original thread and session, bounded pages and committed-position order. Use live identified completion events for timely delivery and reconcile against history following a gap. A confirmed item from either path maps to the same scoped identity and existing Chat receipt. An identical replay returns the receipt; distinct IDs with identical utterances remain distinct. Commit the receipt and its source identity atomically before advancing recovery progress. Never restore from browser fragments or re-submit work.

`pending` means projection is not yet complete; do not advance the checkpoint past missing evidence. `unsupported` is not an empty history or a successful recovery. Validate coverage, stable IDs across a restarted Connector and real desktop/mobile calls before relying on this path. An outbox could redeliver confirmed items already observed even without native readback, but would add a second durable copy and cannot reconstruct events never received. If stock history is unavailable, do not silently promise complete recovery or introduce that second store without a decision.

## Feasibility finding — D3 does not establish final-text fidelity

On the unmodified 0.171.0 package with a local WebRTC peer, V1 and V3 emitted a final transcript notification with corrected text but sealed the preceding delta in the identified history item. After an abrupt App Server restart, `thread/realtime/list` returned the same IDs, speakers, order **and the same uncorrected text**. Final-only and matching V3 controls returned the intended text. These were scripted events and synthesized audio, not an OpenAI account or real ASR test. History item completion does not prove verbatim agreement with the live final. Under D7 the identified completed record is sufficient for catch-up when no Chat receipt exists.

## Data boundary considered for REQ-10

Keep the existing ordered Chat message reader. Distinguish text-input receipts, explicit Agent publications, and finalized voice utterances by server-assigned origin, independently of speaker. Reconcile the volatile live bubble with the stored message by scoped utterance identity, not by body text. D10 governs who can commit the message. D7 governs its source on recovery: an identified completed record from the original call qualifies; browser fragments and unbound transcript notifications do not.

## voice-261215/ADR-D4 — Retain the existing work continuation rules during calls

Accepted 2026-12-16 KST for `voice-261215/REQ-11`. Apply ordinary continuation admission to eligible work endings regardless of call state. Reject the alternative of holding automatic inputs for the full duration of a call: it would delay eligible work even while the user continues talking. Neither a speech boundary nor the display of a transcript is a work ending. Preserve pending-user-input precedence, approval requirements, Stop and existing continuation limits. This decision does not turn an internal continuation input into a spoken utterance.

## voice-261215/ADR-D5 — Observe publication without voice-specific `send` guidance

Accepted 2026-12-16 KST for `voice-261215/REQ-10`. Preserve the usual tool catalog, descriptions and ordinary publication instructions. Add no `send` guidance to either model at call start, during the call, or on return to text. The earlier prompt-delivery probe tested a capability, not this baseline or natural model behavior.

Qualify with a real model on a fresh test thread: ask a neutral spoken question, make a spoken request requiring a harmless workspace read, then ask a text follow-up after hang-up. None of the requests should mention a tool or how to reply. Observe voice transcript, actual `send` invocation, committed publication, and visible message count separately. If both paths produce the same words, report both origins without suppressing a receipt or merging by text similarity. A scripted provider or a run without the actual `send` tool cannot establish what the model chooses.

## voice-261215/ADR-D6 — Codex first, with a harness-independent Chat contract

Accepted 2026-12-16 KST. Use the existing harness boundary. Chapchoo owns the authorized conversation and active device, call lifecycle, live speaker/utterance updates and finalized Chat receipts. The Web client consumes these semantics, not Codex method names or event schemas. Scope opaque source identities to the original harness instance and call; do not assume a Codex thread ID, history cursor, or ID format in the shared message model.

Only the first adapter knows Codex App Server methods, provider authentication, native thread binding, event mapping and history readback. D3 describes this adapter's recovery source; it is not an API every future harness must imitate. Each adapter must report which capabilities it can substantiate, including final-text and recovery fidelity. Keep unknown, partial and authoritative-final evidence distinct; do not fill gaps by switching harnesses. Define only what the first integration needs; do not build a second adapter or plugin registry now.

Contract qualification: exercise the same Chat consumer and receipt path with synthetic harness-neutral events and with the Codex adapter. Unsupported voice must leave ordinary text Chat usable. The known 0.171.0 corrected-transcript limitation remains a qualification failure, not a weaker definition of final speech.

Qualification scope after D7: the limitation above concerns proof of exact live wording. A mismatch alone does not disqualify an otherwise attributable, completed record for recovery.

## voice-261215/ADR-D7 — Quiet recovery from the best completed record available

Accepted 2026-12-16 KST for `voice-261215/REQ-6`. Retain D3's original-call lookup and D6's harness boundary. For recovery, supersede the earlier requirement for verbatim agreement with the live final. Keep an existing scoped Chat receipt unchanged. Only if missing, insert the original harness's identified completed speech record once. Never use a browser fragment as that record. Missing or pending evidence does not create a user-facing error, banner or placeholder. An empty lookup is not proof of complete recovery. This rule concerns transcript catch-up, not an inability to start a call.

## voice-261215/ADR-D8 — Direct WebRTC media for the first web release

Accepted 2026-12-16 KST for `voice-261215/REQ-1`, `REQ-5` and `REQ-8`. The browser exchanges audio directly with the voice provider (OpenAI for the Codex adapter). Chapchoo authorizes the call and routes signaling to the current execution host; Codex creates the call on the existing thread with its admitted model authentication. Long-lived model credentials stay off the browser. Do not add a Chapchoo audio relay or silently switch credentials or billing routes. If direct audio cannot connect, the existing text Chat remains usable. This transport choice does not decide who initiates a delegated work turn or commits a transcript to Chat.

## voice-261215/ADR-D9 — Use native work handoff on the existing Codex thread

Accepted 2026-12-16 KST for `voice-261215/REQ-1`, `REQ-4`, `REQ-5` and `REQ-11`. Codex handles a spoken work request on the exact thread bound to the authorized Chat, using that thread's ordinary execution and approval path. Chapchoo does not convert a caption, completed message or recovery record into a new command. Client-managed delegation would give Chapchoo a second submission path to coordinate with Codex and could execute one request twice.

A transcript shows what was said, not whether work was accepted. The pinned App Server filters `TurnInputAccepted` and `SessionEndInputSaved` from streamed history-item notifications. Qualify the handoff by observing the normal approval gate where required and one resulting work effect on the intended thread, with no additional effect on replay. The scripted read-only tool probe does not establish integrated approval behavior.

## voice-261215/ADR-D10 — Let only the Chat server commit completed speech

Accepted 2026-12-16 KST for `voice-261215/REQ-4`, `REQ-5`, `REQ-6`, `REQ-9` and `REQ-10`. The trusted Connector reports an attributable completed utterance, including speaker and text. The server verifies the reporting authority, current authorization for the Chat and the utterance's binding to the original admitted call. In one transaction it creates the ordinary Chat message with its scoped source identity or returns the existing receipt unchanged. A late completion can qualify after hang-up under the original binding; a successor call does not inherit that authority. Distinct utterance IDs remain distinct even when the words match.

The browser may display live captions but cannot assign the stored origin or body. A browser-write alternative would let an interim or unverified caption become a lasting statement by either speaker. Raw assistant text, tool output, handoff prompts and foreign-call reports are not speech evidence. Receipt creation neither submits work nor replaces explicit text publication. Qualify concurrent duplicate reports, live/recovery races and rejection of unauthorized reports against the actual server transaction; a rendering fixture is not sufficient.

## voice-261215/ADR-D11 — Preserve attributable words before an interruption

Historical decision; superseded before implementation by D12 below.

Accepted 2026-12-16 KST for the revised REQ-4, REQ-6, REQ-9 and REQ-10. The product decision to retain interrupted speech supersedes the completed-utterance threshold in D3, D7 and D10. Their original-call authorization, existing-receipt precedence, and separation from work submission remain.

Commit attributable contiguous text from the original native stream to the existing Chat server as it arrives. The server allocates one message receipt per scoped speech segment and appends only the next offset. An exact retry returns that receipt; overlap with different bytes or an offset gap cannot be appended. Keep the committed prefix unchanged if authority or the native source is lost. The display window is never the storage source. Recovery may add an otherwise missing identified record from the original call, without claiming that any record is a complete utterance.

Waiting to write until hang-up or reading only the native history would avoid incremental updates, but would lose text when the native process dies without sealing the segment. Incremental commit requires bounded reporting and an explicit append contract for speech-origin receipts only; typed inputs and explicit publications remain unchanged. Verify precise role, source identity, append order, idempotency, and route revocation independently from media.

## voice-261215/ADR-D12 — Drop interrupted speech

Accepted 2026-12-16 KST. The requester explicitly withdrew partial retention and directed implementation without another approval step. Restore D3, D7 and D10's completed-speech boundary for both speakers. Discard unfinished utterances; neither a transport close nor a native history seal proves completion. Do not recover partial text. Previously completed messages and accepted work keep their ordinary lifecycle. D11 was never rolled out; there is no partial-receipt schema or stored content to migrate.
