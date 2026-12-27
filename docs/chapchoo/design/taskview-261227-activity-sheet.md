---
title: "Agent Tasks in the Activity Sheet Design"
created: 2026-12-27
updated: 2026-12-27
document_role: primary
document_type: design
snapshot_id: taskview-261227
tags: [agents, tasks, conversation]
---

# Agent Tasks in the Activity Sheet Design

[Requirements](../requirements/taskview-261227-activity-sheet.md) ·
[Decisions](../adr/taskview-261227-activity-sheet.md) ·
[Task ownership and execution](../spec/domain/agent-task-storage.md)

## Design Authority

- Design revision: 1

| ID | Material mechanism | Authority | Classification |
| --- | --- | --- | --- |
| M1 | Agent-authored progress on task save and conditional execution edits, named schedules | taskview-261227/REQ-3, taskview-261227/REQ-4, taskview-261227/ADR-D1 | decided |
| M2 | Authorized ordered pages with totals and factual timing | taskview-261227/REQ-2, taskview-261227/REQ-6, [owner scope](../spec/domain/agent-task-storage.md#access-and-state) | derived |
| M3 | Activity navigation, read-only document and execution details on all clients | taskview-261227/REQ-1, taskview-261227/REQ-4, taskview-261227/REQ-5, taskview-261227/ADR-D2 | decided |
| M4 | Existing control, report, isolation and recovery boundaries | taskview-261227/REQ-5, taskview-261227/REQ-6, [owner surfaces](../spec/domain/agent-task-storage.md#owner-surfaces) | existing |

## Write path

Extend `save_task.content` and `submit_task_results.results[].edit` with
`summary`. Validate a bounded nonempty line when supplied. Preserve omitted
progress on replacement and execution. Keep `change_summary` private to
review. Extend `schedule_task.schedule` with `title`. Store it in the
existing serialized definition. Preserve existing definitions and request
fingerprints by omitting absent new fields in serialization. A moved occurrence
retains its definition. Update the managed guidance and strict tool catalog
together. Return authored fields on the existing reads.

Use the existing transaction, assignment, expected revision, result fingerprint
and report requirements. Preserve the entire newer edit on a revision conflict.
An exact replay returns the original disposition. Distinct results for a shared
turn remain independent. No second progress tool, report, schedule or run.

## Read path

Apply existing owner admission before projecting facts for a single Agent.
Return totals, running, next occurrence, actual check and completion facts
with ordered owner pages in `computers.proto`. Rank before limiting, break
ties deterministically and keep completed rows after all open rows. Restrict
continuations to the authorized scope. Keep the Agent tool's existing scan order.
Refresh from page one after invalidation. Derive times from the authoritative
schedules and lifecycle. Keep unresolved calendar data distinct from a known
occurrence. Use the existing revision-bound document chunks and execution pages.

## Client boundary

The shared React chat owns the Activity navigation for Web and macOS. SwiftUI
uses the same levels within the active sheet. Keep Chat mounted, restore focus
on return, and discard stale replies after a scope change. Web retains the
authenticated server boundary. Local and paired routes use the existing typed
client. Preserve capability checks, explicit confirmations and report links.
Render standard Markdown blocks and disabled task lists with safe links.
Never generate progress from their content. Match localized copy, semantic
tokens, accessible labels, compact and wide layouts. Keep ordinary questions,
approvals, the reply plan and connection recovery in Chat.

## Removal and Replacement

| Existing unit or behavior | Removal authority | Replacement or remaining authority | Removal boundary | Absence verification |
| --- | --- | --- | --- | --- |
| Profile entry, dedicated task page and loader | taskview-261227/REQ-1 | M3 Activity | Web routes, desktop and iOS navigation | Trace all entry points and test both return paths |
| Task change action, draft injection, related copy and fixtures | taskview-261227/REQ-5 | M4 ordinary drafts and explicit destinations | All clients and locales | Search references and exercise preserved drafts, attachments and report navigation |
| Old list and document presentation | taskview-261227/REQ-2, taskview-261227/REQ-4 | M2 and M3 | Shared UI, Swift, generated contract consumers, tests and current wiki | Compare live rows and read-only Markdown against the same fixture |

## Evolution and operation

Use preserving forward migrations on SQLite and PostgreSQL. Existing data
remains valid with absent display fields. Regenerate typed clients and update
the server before clients. Keep the new data during client rollback. Avoid
downgrading a writer that cannot read named schedule definitions. No new
configuration, jobs or credential sources. Existing errors stay local to their
action. Keep payloads out of logs. Re-read on stale revision and never retry
a mutation as a new request without user intent.

## Test Strategy

Use deterministic private Agent fixtures with an unsent draft and attachment.
Exercise Activity → preview → detail → back and View all → completed → detail
on Web Playwright, Tauri and SwiftUI, including paired routing. Check empty,
retry, device changes, stale scope, two schedules, a moved occurrence, a wide
table, disabled checkboxes, report navigation and existing controls. Record
screen evidence and test logs without private user data. Reuse existing
testenv support. No external account is required for the fixture path.

Verify both database engines across migration, stable ordering beyond page
one, owner isolation, repeated submissions and stale edits. Verify generated
bindings and managed skill guidance. Run relevant repository quality, build
and test gates. Missing mandatory tooling or fixtures block that evidence.
Live pairing requires an authorized device and is reported separately if
unavailable. Keep existing path-based CI selection.

## Feasibility

Feasible on baseline `34ddfb36`. Task result edits already check revisions,
schedule definitions already carry the rule, and activity exposes confirmed
report IDs. The existing ID-only owner cursor and inline-only Swift Markdown
are insufficient for M2 and M3. Both are in scope. Local pinned iOS build
validation depends on matching Xcode availability.

## Design Approval

- Mode: Collaborative
- Decision owner: Requester
- Approved on: 2026-12-27 (KST)
- Approved Design revision: 1
- Approved authority IDs: M1, M2, M3, M4
- Approved scope: Revision 1 with implementation and pull request delivery.
