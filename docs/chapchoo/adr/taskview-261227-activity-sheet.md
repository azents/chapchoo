---
title: "Agent Tasks in the Activity Sheet Decisions"
created: 2026-12-27
document_role: primary
document_type: adr
snapshot_id: taskview-261227
tags: [agents, tasks, conversation]
---

# Agent Tasks in the Activity Sheet Decisions

[Confirmed scope](../requirements/taskview-261227-activity-sheet.md).
These boundaries were settled by the requester during product design.

## D1. Keep progress with its author and result

`taskview-261227/ADR-D1` · Accepted · 2026-12-27 · Requester

`taskview-261227/REQ-2`, `taskview-261227/REQ-3`, `taskview-261227/REQ-4`

Let the Agent name each schedule and maintain a single current summary.
Use the existing task save operation during conversation and the existing
conditional result edit during execution. An independent write could arrive
after the result or overwrite newer content. A summary derived from document
structure or internal review text would misrepresent the Agent's intent.
Old records can show fewer facts until the Agent supplies them.

## D2. Inspect responsibilities inside Activity

`taskview-261227/ADR-D2` · Accepted · 2026-12-27 · Requester

`taskview-261227/REQ-1`, `taskview-261227/REQ-2`, `taskview-261227/REQ-4`,
`taskview-261227/REQ-5`, `taskview-261227/REQ-6`

Keep the current chat mounted while inspecting its Agent's tasks. Reuse the
private task owner, read-only Markdown and actual execution history.
A separate management screen, editable task references and a second activity
ledger would add workflows or records that the owner did not request. Preserve
explicit report and full-history navigation and existing action authority.
