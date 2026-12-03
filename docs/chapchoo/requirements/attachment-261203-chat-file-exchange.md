---
title: "Chat File Exchange Requirements"
created: 2026-12-03
updated: 2026-12-04
document_role: primary
document_type: requirements
snapshot_id: attachment-261203
tags: [conversation, computer, attachments]
---

# Chat File Exchange Requirements

- Snapshot: `attachment-261203`
- Document reference: `attachment-261203/REQ`

## Problem

Private Agent chat accepts and publishes text, but an owner cannot hand a file to the Agent through chat or retrieve a file the Agent shares in the conversation. A stopped Computer should not prevent the owner from uploading a file. Conversely, a visible attachment or preview must not imply that its original is available.

## Primary Context

### Primary Actor

The currently authorized owner of a private Agent.

### Primary Scenario

The owner attaches files to a message while the Agent's Computer is stopped and presses Send once. The action completes any needed uploads and then submits the message with all of its attachments. After acceptance, the message waits for the Computer to be ready. Once the Computer is ready and the files are available for delivery, the Agent receives the message and can work with the attached originals. The Agent shares a result file in the same conversation, and the owner finds it on the message and opens or downloads its original from the Computer.

## Supporting Scenarios or Effects

- The owner browses both sent and received attachments in a single attachment viewer, including when a message has more than two files.
- The owner can identify an attachment when its preview, original, or both are missing, without mistaking a stopped or unreachable Computer for a missing original.
- Pending storage is a deployment concern, not a chat-user choice. Standalone Mac works without provisioning external object storage.

## Goals

- Exchange usable files in both directions through ordinary private Agent chat.
- Preserve existing text submission, delivery, authorization, and Computer power behavior.
- Keep uploading, delivery to the Agent, browsing a preview, and reading the original distinct.

## Non-Goals

- A separate chat archive of originals, or guaranteed recovery of an original or preview that no longer exists. Recovery of pending uploads before delivery is a separate, deferred policy.
- A custom original-image viewer or zoom controls inside Chapchoo.
- Automatic publication of every file on a Computer, public file sharing, or new access for Team members or administrators.
- Changes to the shipped harness, existing text behavior, or authority to control Computer power.

## Requirements

### REQ-1. Upload before Computer readiness

An owner can attach and upload supported files in ordinary chat without first making the target Computer ready.

**Acceptance criteria**

- An authorized owner can complete a supported upload with a stopped Computer. Selection and upload alone do not request startup or send a message.
- Upload completion is not presented as delivery to the Agent.
- The first release supports exchange of eligible general files, including documents and archives. A file does not need a visual preview to be attached or used as an original.
- A completed upload expires 24 hours after completion if it has not been bound to an accepted message. An expired upload cannot be sent without selecting and uploading the file again. The stale attachment is not silently dropped to send the body on its own. This expiry does not apply to an accepted message or a retained Chat preview.
- The composer identifies each attachment by filename and uses a thumbnail for an image when a preview is available; it uses a file indicator when one is not available.

### REQ-2. Deliver the message and its attachments when ready

Attachment messages use ordinary Send and follow the existing Computer startup rules. The Agent receives the files as part of the same work request; neither a filename nor a preview substitutes for the original file.

**Acceptance criteria**

- One Send action completes the uploads required by the selected attachment set and then submits the body and complete attachment set together, without a second action. If a required upload fails, the message is not accepted, including as a body-only message, and no startup is requested for it.
- Acceptance of a qualifying new message to a stopped Cloud Computer requests startup under existing lifecycle rules; Send to a Local Computer does not request automatic startup.
- An accepted message not yet delivered shows its body and attachments in the existing pending outgoing bubble, without a new waiting caption or badge.
- When the Computer is ready and the files are available for delivery, the Agent can use the original attachments from the accepted request without a second Send.
- Attachment messages use the existing Chat message presentation and do not add a generic “unconfirmed” delivery state, badge, or fallback label. Show established delivery or a concrete failure only when there is evidence for it. Missing evidence is not proof of failure, does not make the item eligible for Retry, and never authorizes replay.
- While an accepted message remains eligible and is waiting for delivery, its pending attachments do not expire solely because time has elapsed. This does not override existing terminal queue conditions or guarantee recovery from actual storage loss.
- If an accepted attachment is confirmed lost and the message is known not to have reached the Agent, show the outgoing item as failed. Recovery requires attaching the files again and explicitly sending a new message. The failed item's attachments are not replaced in place, and its body is not sent alone or automatically resent. Temporary inability to reach the store and uncertain native delivery do not meet these conditions.
- If a failed outgoing message is known not to have reached the Agent and its complete attachment set is still available, the owner can use the existing explicit Retry action to send the same body and attachments together without uploading them again. This does not authorize a retry when native delivery is uncertain.
- For a retry-eligible failure with intact files, retain its pending attachments for seven days from confirmation of known non-delivery unless the owner deletes the failed item or an accepted Retry binds them to the new attempt. After expiry the failed item and filenames remain visible, but sending the files requires a new message with newly uploaded attachments. This seven-day expiry does not apply to an eligible pending message or an uncertain native outcome.
- A text-only send still follows the existing behavior.

### REQ-3. Share and browse files in the conversation

An Agent can share a file on its Computer as an attachment to a chat message. Sent and received attachments use the same browsing behavior.

**Acceptance criteria**

- A shared file is identifiable on its message rather than appearing only as a path or as a tool record. The filename and attachment entry remain visible when the file bytes are unavailable.
- When there are more than two attachments, the composer and message show the first two and a count of the remaining attachments. The owner can open a list of all attachments. Two is a display rule, not an upload limit.
- From a sent or received message, selecting a file, directly or from the full list, opens the same preview dialog at that file. Other attachments on that message can be browsed one at a time with left/right navigation. Selecting an attachment does not itself open or download the original.

### REQ-4. Open originals from the associated Computer

The attachment dialog separates looking at a preview from using the original. The associated Computer is the source for original access.

**Acceptance criteria**

- When available, a supported image original opens directly as an image file in the browser after an explicit action in the dialog. The browser handles zoom; Chapchoo does not open a separate in-app original viewer. Other files use the dialog's explicit Download action.
- If the Computer is confirmed stopped, the dialog shows a power warning and disables original access. It offers **Power on** only where existing Computer controls authorize that action. Opening the dialog never starts the Computer.
- After the Computer is ready, the owner can explicitly request an available original without reopening the conversation. Startup does not itself open or download the file.
- If the contents of the same shared file are edited, opening or downloading it from the earlier message returns the file's current contents. Chat does not keep a copy of the original as it was when shared or maintain version history. A different file at the same name or location is not shared by the earlier message.
- An earlier attachment does not follow its original when the file is renamed or moved. If the Computer confirms the shared original is absent at its original location, the earlier attachment shows the confirmed-missing state in REQ-5. The file at the new location can be shared in a new attachment.

### REQ-5. Distinguish preview loss from original loss

The attachment remains identifiable when either representation is missing. Preview availability does not determine original availability.

**Acceptance criteria**

- The first release generates visual previews only for supported images: JPEG, PNG, WebP, and GIF. Documents, archives, and other files outside this preview scope use a file card; document previews are out of scope. Lack of preview support does not prevent download.
- If only the preview is missing, the dialog identifies that state and still offers original access when the Computer can provide it.
- If the original is confirmed missing, its original action is unavailable and the dialog explains that the file cannot be found. Any remaining preview can still be viewed.
- If both are missing, the filename and place in the attachment list and carousel remain. If the Computer is stopped or unreachable and absence has not been confirmed, the dialog does not report a missing original.
- Editing the same original does not automatically update a preview saved for the earlier attachment. While that preview remains available, Chat displays it even if the current original looks different.
- A saved preview for a retained Chat message has no separate time-based expiry. It is retained with the message and follows its removal boundary. This is a retention policy, not a guarantee of recovery if preview bytes are lost.

### REQ-6. Preserve private access and deployment choice

File exchange preserves the private Agent and conversation boundary, and has equivalent basic behavior in Standalone Mac and Distributed Hosted.

**Acceptance criteria**

- A caller outside the current private conversation authority cannot upload to it or obtain its attachment metadata, previews, or originals. A saved file reference alone does not grant access.
- Standalone Mac, where the app runs its own backend and the Mac is its Computer, and Distributed Hosted support the same basic send, share, and read scenarios.
- Standalone Mac supports filesystem-backed pending storage without external object storage. Distributed Hosted requires operator-configured S3-compatible pending storage for attachment exchange and does not offer a filesystem option. This is a prerequisite for attachments, not for existing text-only chat. Chat users do not select storage.

### REQ-7. Configure attachment limits in Admin

An authorized installation administrator can configure the attachment limits
in Admin. The same limits govern new user messages with attachments and
new Agent file publications.

**Acceptance criteria**

- With no administrator override, new messages permit up to 25 MiB for one
  file, 100 MiB in attachment bytes per message, and 10 attachments per message.
- An authorized installation administrator can view and change each limit
  in Admin. Chat users and Agents cannot change the installation policy.
  Managing the limits grants no access to private message or file content.
- A new message that exceeds an applicable limit is rejected as a whole;
  its text is not published or sent by itself. Feedback identifies the
  exceeded limit. This policy does not change text-only message limits.
- A new Send or Agent publication must satisfy the limits in effect at
  acceptance, even if uploading or preparing files started before a change.
  Changing the limits does not invalidate accepted messages or previously
  published attachments.

## Fixed Constraints

- Do not store pending attachment file bodies in the product database. Do not assume a replacement Hosted instance can read the previous instance's local disk.
- Preview data is not an original archive. The availability of a preview does not make the Computer optional for opening the original.
- Use unmodified releases of external harnesses through supported interfaces.
- Preserve existing session, private Agent, Team, conversation, and Computer lifecycle authority.

## Deferred Product Policies

Cancellation and retry details for uploads before acceptance, cancellation or restart/replacement survival for accepted messages, and exact feedback and recovery for concrete connection or access failures remain open where they affect the first implementation. A storage default or preliminary UI does not settle these policies.

## Confirmation

The requester confirmed the requirements on 2026-12-03 before ADR and design
decisions began. On the same date, the requester clarified that Distributed
Hosted cannot select filesystem-backed pending storage and confirmed that
attachment exchange in that deployment requires S3-compatible pending storage.
The requester also confirmed that an earlier attachment provides the same
file's current contents after an edit, without preserving earlier contents,
and that an attachment does not follow the file to a new name or location.
The requester confirmed that editing an original does not automatically
refresh the earlier attachment's preview and that saved previews have no
separate expiry while the message is retained.
The requester confirmed that files bound to an accepted message do not
expire solely because an eligible message has waited for delivery.
The requester confirmed that a completed upload not bound to an accepted
Send expires 24 hours after upload completion.
The requester confirmed that verified attachment loss with known non-delivery
is shown as a failed outgoing item and recovered by a new explicit Send with
newly attached files.
The requester confirmed that the existing explicit Retry action reuses the
same body and complete attachments after known non-delivery when the files
are still available.
The requester confirmed seven-day retention from confirmation of known
non-delivery for intact, retry-eligible attachments, followed by expiry of
Retry eligibility without removing the failed item's displayed metadata.
The requester reiterated that Chat must not add an “unconfirmed” delivery
state. The existing rule against deriving failure or replay authority from
missing native evidence still applies.
The requester confirmed on 2026-12-03 that a single Send action completes
the needed uploads and submits the attachment message without a second action.
On 2026-12-04, the requester confirmed image-only previews for the first
release, with other eligible files remaining attachable and downloadable.
On the same date, the requester confirmed the attachment limit defaults and
required the installation administrator to be able to change them in Admin.
The requester delegated the timing choice for new messages. The current
limits apply at acceptance; the rule is not retroactive.
Deferred product policies, ADR decisions, and implementation are not approved
by this confirmation.
