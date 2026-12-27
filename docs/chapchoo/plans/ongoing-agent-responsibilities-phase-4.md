---
title: "Ongoing Agent Responsibilities Phase 4"
created: 2026-12-27
tags: [agents, tasks, implementation]
---

## Phase execution plan

- Branch: codex/agent-task-clients.
- Base: codex/agent-task-execution.
- Authority: M10 and coordinated acceptance of M1 through M10, especially
  tasks-261227/REQ-13.
- Design delta: None.
- Independent reviewer: tasks_reviewer.

| Workstream | Owned paths | Output | Validation |
| --- | --- | --- | --- |
| Native owner transport | Protocol, RPC, desktop local and paired transports | Shared owner admission and scoped list, details and controls | Local and hosted routing, invalid owner rejection, encoding |
| Web and macOS | Web routes, shared Chat presentation and desktop | Agent details entry, scoped activity, read-only documents and controls | SSR and Back, reconnect, draft preservation, relevant state and permissions |
| iOS | Swift native Agent detail, client transport and Chat | Native navigation with the same commitments and controls | Swift checks and simulator journeys |
| Integrated delivery | Acceptance, current Specs and local installations | Cross-device behavior and verification evidence | Complete relevant suites and replacement of existing Mac and simulator app bundles |

Use the existing Agent details and conversation surfaces. Expose only applicable
controls, durable outcomes and confirmed destinations. Preserve existing drafts
when moving between a Task and Chat. Keep approval, recovery and ordinary
questions in their existing Chat surfaces.

## Integration checkpoint

- Integrated the hosted and paired owner APIs and the per-Agent entry on all
  three clients. The list can link to Chat for an actionable approval or an
  unavailable Computer connection. The underlying experience remains the
  existing conversation.
- Closed schedule invalidation and linked-deadline gaps found during integration.
  Pending checks follow their deadline. Accepted runs keep their identity.
- Independent review covered access, revision-pinned confirmation, transport,
  draft and document safety, retry identity, and cross-device refresh. The
  final read-only review reported no remaining blocking defect.
- A local Xcode 27.3 simulator build is used on this machine. The repository's
  pinned Xcode 27.2 CI contract remains unchanged.
