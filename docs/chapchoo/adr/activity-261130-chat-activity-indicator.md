---
title: "Chat Activity Indicator Decisions"
created: 2026-11-30
tags: [architecture, backend, frontend]
document_role: primary
document_type: adr
snapshot_id: activity-261130
---

# Chat Activity Indicator Decisions

See [activity-261130/REQ](../requirements/activity-261130-chat-activity-indicator.md).

## activity-261130/ADR-D1. Lease a separate live projection on the existing observation path

Accepted on 2026-11-30 by the delegated technical decision owner. Applies to REQ-1, REQ-2 and REQ-4.

Send one optional typed snapshot through the Connector's existing native report path. Replace one current projection per conversation under exact source, execution, connection and work identity. Use an independent ordered sample and short database-time lease. Expose the projection through the existing owner Current response. Missing, expired and replaced evidence is absence, not a retained activity. This leaves captured position and record semantics unchanged. Transcript reconstruction would replay past work; a per-tab directed Connector request would require a new distributed admission path and add fan-out. No new endpoint, polling owner, configuration, history or version-selection mode.

## activity-261130/ADR-D2. Classify where tool provenance is established

Accepted on 2026-11-30 by the delegated technical decision owner. Applies to REQ-2 and REQ-3.

Translate exact native evidence and applied declarations into a small typed display vocabulary at the owning adapter. Share validation with the product Send boundary. Resolve a verified external integration's display name only through its own Agent settings; otherwise known external use is generic. Keep frontend formatting independent of native names, arguments and transport. Do not route distinct file/search activity, arbitrary unknown items, or ambiguous ACP Execute kinds into unknown builtin or computer use. This trades unsupported specificity for truthful feedback; additional verified providers and features can extend translation without frontend switches on internal tool IDs.
