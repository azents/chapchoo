---
title: "iOS Client Parity Implementation Plan"
created: 2026-12-11
tags: [ios, client, planning]
---

# iOS Client parity implementation plan

- Authority: [Requirements](../requirements/ios-261211-client-parity.md),
  [ADR](../adr/ios-261211-client-parity.md), and approved
  [Design revision 1](../design/ios-261211-client-parity.md), M1–M12.
- Design delta: None
- Owner: Primary agent
- Independent reviewer: `/root/ios_parity_reviewer`
- Integration: Open each ready-for-review PR before beginning its successor.
  Run the repository checks and request independent review of each integrated
  diff. Promote verified behavior into the Spec Wiki and remove the execution
  plans in the cleanup PR.
- Acceptance: Verify both database adapters, native simulator workflows,
  transport and session isolation, and the iOS release artifact.

| Phase | Scope | Approved mechanisms | Dependency |
| --- | --- | --- | --- |
| 1 | Installation identity persistence and Client RPC | M1, M4, M12 | main |
| 2 | Swift contracts and transport, server and account management, scoped navigation | M1–M6, M12 | Phase 1 |
| 3 | Agent, Chat, activity, attachments, and scoped cache | M6–M12 | Phase 2 |

The iOS application uses connected server Clients. Server publication and App
Store distribution are separate from acceptance on the implementation branch.
