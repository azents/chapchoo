---
title: "Chat Activity Indicator Requirements"
created: 2026-11-30
implemented: 2026-11-30
tags: [frontend, backend]
document_role: primary
document_type: requirements
snapshot_id: activity-261130
---

# Chat Activity Indicator Requirements

- Snapshot: `activity-261130`
- Document reference: `activity-261130/REQ`

## Problem

The Chat Activity Indicator describes an entire native turn as generic execution. While waiting, a user cannot distinguish an observed action from time without an observable tool call.

## Primary Context

A Chat user sends a request and watches the existing Activity Indicator while waiting for the reply. They can read one short status without opening the Activity Sheet.

## Goals

- Replace the generic running label with truthful localized feedback.
- Keep adding tools and integrations practical without creating case-by-case Chat presentation logic.

## Non-Goals

- Change the Activity Sheet, message transcript, composer, or the tools themselves.
- Introduce labels for distinguishable file editing or web search in this change; their classification and display text are not decided.
- Infer activity from command contents, messages, reasoning summaries, tool input/output, plan updates, or completion history. Add no time-based gap state.

## Requirements

### REQ-1. Started turn, not inferred execution

Keep existing sending/startup behavior before a turn starts. After a turn starts, show Thinking before the first observed action, during reasoning, and immediately when the last observed tool ends but the turn continues. The label does not assert that reasoning was observed.

### REQ-2. Current tool activity

Display only an observed active call. Prefer the most recently started displayable call if multiple calls are active. A completion without a start must not create progress. A later read of historical records must not resurrect past activity.

### REQ-3. Recognized capability or provenance

- Command execution uses Using computer (`컴퓨터 사용 중`), regardless of provider or command.
- While the Chapchoo Send tool handles a message-bearing action, including a question, use Writing (`작성 중`). Progress-only and silent actions have no separate label.
- For a Chapchoo-built integration use the familiar feature name, not the destination or individual action. No new integration is required.
- For an external integration use the configured display name if its association is established; otherwise use Using external tool (`외부 도구 사용 중`) if external use is confirmed. Do not expose protocol IDs, internal tool names, or transport terminology.
- Use Working (`작업 중`) only when a harness-built-in call is confirmed active and its activity is not distinguishable. This is not a fallback for arbitrary native events, identifiable file editing/search, unconfirmed calls, or the whole turn.

### REQ-4. Suppression and recovery

Actual approval or response waits override progress. A terminal turn, loss of current observation, or source replacement withdraws its progress. A reconnect can show current evidence only, not old activity. A rejected Stop does not invent a terminal state.

## Fixed Constraints and Open Assumptions

Use released unmodified harnesses. Where released protocols lack trustworthy live evidence, do not claim a specific activity. Preserve independent owner authorization and existing control behavior. Browser refresh cadence limits detection of short calls; no minimum display duration is required.

## Confirmation

The requester confirmed the display rules incrementally on 2026-11-30 and requested implementation and a merge-ready PR based on those decisions. No additional product behavior is delegated.
