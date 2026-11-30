---
title: "Chat Activity Indicator Design"
created: 2026-11-30
implemented: 2026-11-30
tags: [architecture, backend, frontend]
document_role: primary
document_type: design
snapshot_id: activity-261130
---

# Chat Activity Indicator Design

- Snapshot: `activity-261130`
- Document reference: `activity-261130/DESIGN`
- Scope: one focused PR.

See [activity-261130/REQ](../requirements/activity-261130-chat-activity-indicator.md) and [activity-261130/ADR](../adr/activity-261130-chat-activity-indicator.md).

## Current behavior and gaps

The owner Chat activity reader already delivers a source-fenced native foreground with separate live requests. The header uses retained foreground, even on read failure. Native capture produces the independent Activity Sheet/transcript records and persists ordered foreground. In Codex App Server, live root item ingress already sees starts and completions before filtering capture. Completion-only capture is not active-call evidence. ACP tool kind alone is not a provenance signal: the supported Codex ACP producer uses `execute` even for MCP.

## Architecture and lifecycle

- Keep activity next to the live root observation, not the durable transcript or the physical-effect registry. Only the current positively started work can add items. Match terminal items by ID in the exact work and choose the last distinct displayable start among remaining calls. Ignore completion-only, duplicate starts, unsupported types and text. Clear at work termination and stop; do not hydrate this state from replay. Bound live correlation and fail closed without failing native work.
- Classify in the provider adapter against exact protocol evidence and actual applied tool declarations. The typed result contains only a display group and, for an applied external integration, an optional exact integration ID. Share the product Send action parser and keep contents local. Exact command lifecycle is recognized; an unsupported provider event or ambiguous ACP kind cannot imply a command or unknown builtin. A first-party display producer can extend the typed group without putting a native name switch in the web layer. There are no new integration producers or file/search labels.
- Reuse the periodic Connector report and current owner read. Add an optional bounded progress sample with its own increasing order, even when the selected tool is absent. Do not change captured-position validity or its conflict semantics. Persist one replaceable short DB-time lease row per conversation, fenced to the report's current Connector connection, execution, captured source and work. Check all identities plus ongoing route authority and expiry on owner read. An older/equal sample cannot renew the row, and newer work, nonrunning foreground, or missing fresh evidence cannot replay the old label. Resolve the settings name only in the exact owner's Agent scope. Expose a presentation-safe discriminator and at most a display name, never the integration ID or raw tool data. No new service, polling loop or runtime knob.
- Project actual Work input wait even without a published work plan, and retain native approval/form precedence using live current requests. The header alone chooses localized feedback after existing Computer/startup/wait/Stop rules. On a successful current live Running observation without a selected tool use Thinking. On read failure, lost owner/Connector or non-current work withdraw running feedback. The transcript and Activity Sheet stay independent.

## Rollout and operational effects

Both existing databases get an additive migration; it does not reinterpret old rows. No historical backfill or dedicated cleanup worker. Missing positive live evidence is absence, not a replay. The existing sampling cadence remains; short calls may never render and a stalled observation expires. DB/Connector error reporting stays at its existing ownership boundary. Rollback discards display-only rows; core conversation work, permissions and capture remain authoritative.

## Test Strategy

1. Extend the existing browser journey with a fixture-held running activity when feasible; use a deterministic release barrier. A focused mounted Chat test verifies the real controller/status and status withdrawal, independently of the transcript.
2. Exercise stock-event-shaped reducer tests for start/finish, parallel calls, completion-only, duplicate start, provenance and stop/replace. Cover boundary validation, DB-time expiry, ordering and connection scope using repository persistence test fixtures. Verify web type decoding/locales and precedence against fresh, stale and waiting states.
3. Run frontend/Rust gates, generated client build, repository documentation validation and final-head GitHub CI. Synthetic harness fixtures establish behavior for exercised shapes, not that every deployed model emits those events.

## Design Authority

- Design revision: `1`

| ID | Material design mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Bounded execution-local selected activity, not reconstructed | REQ-1, REQ-2, REQ-4, ADR-D1 | derived |
| M2 | Scope-fenced and independently ordered lease on existing report/current paths | ADR-D1 | decided |
| M3 | Source-local typed classification and exact owner display name lookup | REQ-3, ADR-D2 | decided |
| M4 | Header-only precedence, withdrawal, and independence from transcript/Sheet | REQ-1, REQ-4, existing Conversation Web spec | derived |

## Removal and Replacement

| Existing behavior | Removal authority | Replacement | Boundary | Absence verification |
| --- | --- | --- | --- | --- |
| Generic or retained Working for any non-idle foreground | REQ-1, REQ-3, REQ-4 | Localized current progress or existing non-progress status | Chat header presenter | Header tests for active unknown builtin, thinking before/after tools, and stale evidence |

## Feasibility

Existing current read and Connector report already carry exact source, work and scope. The additive row is admitted by the same report transaction with independent order. Primary Codex ingress and applied declarations supply the observed command and integration evidence. Ambiguous or unavailable producer evidence limits specificity, not the state machine. No unmodified release requires a custom patch. Current product rules do not authorize labels for unclassified claims, file changes or internal web search.

## Design Approval

- Mode: `Autonomous`
- Decision owner: delegated technical design interviewee
- Approved on: `2026-11-30`
- Approved Design revision: `1`
- Approved authority IDs: `M1`, `M2`, `M3`, `M4`
- Approved scope: source-local activity, a leased current-only projection, and header-only display.
