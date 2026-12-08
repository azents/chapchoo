---
title: "Standalone Chat Parity Requirements"
created: 2026-12-08
tags: [chat, desktop, standalone]
document_role: primary
document_type: requirements
snapshot_id: chat-261208
---

# Standalone Chat Parity Requirements

- Snapshot: `chat-261208`
- Document reference: `chat-261208/REQ`
- Reference experience: [General Web Chat](../spec/domain/conversation-web.md)

## Problem

Standalone runs real Agent conversations, but its chat has different
presentation and interaction rules and leaves out workflows available in
General Web Chat.

## Primary Context

### Primary Actor

A person using an Agent on their Mac in Standalone.

### Primary Scenario

The person opens an Agent and completes the same chat workflow they know from
the web. They compose and send a message and any attachments, follow live work,
handle a request from Codex, open its activity and history, and return to the
conversation. At the same size, locale, appearance, and conversation state
they recognize the same layout, controls, content, and feedback.

## Supporting Scenarios or Effects

- The person reads an older conversation while new content arrives and can
  return to the latest without losing their reading position.
- The person changes the next turn's options or recovers a failed operation
  under the same rules as on the web.
- General Web Chat retains its existing use of accounts, workspace navigation,
  Computer controls, and server-backed conversations.

## Goals

- Match the current General Web Chat experience in layout, design-system
  components, typography, color, density, animation, accessibility, and
  functional behavior.
- Preserve Standalone's local, single-user ownership and macOS window behavior.

## Non-Goals

- Changing the reference Web Chat product design.
- Adding server connections, accounts, team administration, or Computer
  Provider mode to Standalone.

## Requirements

### REQ-1. Match the chat surface and its interaction states

- At equivalent content sizes and settings, the Agent header, transcript,
  work summary, composer, Activity, History, and nested controls use the same
  design system and present equivalent spacing, hierarchy, labels, icons,
  focus order, motion, and reduced-motion behavior.
- Unstarted, loading, working, attention-required, idle, failure, and reading
  states have their web counterparts. Reading older content preserves focus
  and scroll intent. Native window controls and the desktop sidebar keep their
  established placement and behavior.

### REQ-2. Match conversation input, work, and recovery

- Text, Markdown, keyboard and IME behavior, attachments, accepted receipts,
  older records, and reconnect/reopen behavior follow the Web Chat contracts.
- Pending input, confirmations and forms, Work summaries, live activity,
  Stop, Retry, Delete, and read-only recovery have equivalent actions and
  outcomes wherever the same conversation state and harness capability apply.
- Lost acknowledgements or read errors preserve the draft and exact operation
  identity. They do not authorize replay, invent activity, or duplicate a
  published message.

### REQ-3. Match activity inspection and chat settings

- The person can inspect the same owned conversation records and actual
  source evidence, including recent activity, full history, and the effective
  system prompt.
- Model, reasoning, speed, and permissions choices follow the same harness
  capabilities, saved-versus-applied meaning, and save and recovery behavior.
  The matching Codex setup surface explains the saved and applied Standalone
  source and version. Saving an option does not send a message or restart work.

### REQ-4. Match Chat file interactions

- Where Web Chat can send, list, preview, navigate between, open, or download
  attachments, Standalone offers the same result using the platform's file
  picker and opening or saving controls where needed.
- Retained previews and originals preserve their separate availability and
  exact conversation, message, and attachment scope. File selection and preview
  do not grant authority outside that scope.

## Fixed Constraints

- Standalone uses the current Mac and the selected Codex harness under its
  own approval behavior. Account, Team, server workspace switching, and
  external Computer lifecycle actions have no local counterpart.
- Platform differences are limited to established window and navigation
  chrome, OS input and accessibility behavior, invoking native file actions,
  and operations that require an account, Team, or external Computer.
- Preserve existing local Agents, conversations, workspaces, and settings.

## Open Assumptions

None about product scope. Resolve technical choices against the reference
experience and existing Standalone contracts.

## Confirmation

The requester confirmed this written snapshot for implementation on 2026-12-08
KST before new architecture decisions.
