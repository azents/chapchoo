---
title: "Standalone remote access implementation plan"
created: 2026-12-13
updated: 2026-12-13
tags: [relay, client]
---

# Standalone remote access

[Requirements](../requirements/relay-261212-standalone-remote-access.md),
[ADR](../adr/relay-261212-standalone-remote-access.md) and
[approved revision 1](../design/relay-261212-standalone-remote-access.md#design-authority)
bind M1 through M12. Design delta: None.

Primary agent owns code, integration, checks and responses. The read-only reviewer
for every integrated diff is /root/relay_review. Stack each PR on the preceding
verified branch, starting at main. At each checkpoint compare the diff and
removals with the authority table, record validation and open risks, then review.

| Phase | Interfaces and scope | Acceptance |
| --- | --- | --- |
| 1 | M3, M4, M8, M11. Prove transport and loss detection before cutover. | [Phase plan](relay-phase-1.md), E1/E4/E7 prerequisites |
| 2 | M8, M11, M12. Wire authorized changes into ordinary services, clients and Web. | E6/E7, both stores, isolated Redis, remove data polling and timer fixtures |
| 3 | M3, M9, M10. Compose routing, admission and official grants. | E4/E5, HTTP/2 ingress, issuer outage and reassignment |
| 4 | M1, M2, M4 through M7. Mac registration, local Client operations and host lifecycle. | E1 through E4, isolated storage and keys, remove hosted-only creation assumptions |
| 5 | M1 through M12. Native pairing, restoration, delivery and acceptance. | E1 through E7, replace URL-only identity, validate migration and rollback |

Use disposable data, generated credentials and release builds. Keep failures
visible and never retry into a passing result. Promote verified behavior to
iOS, Chat, Web and deployment Specs. Remove plans only after validation.
Real device and ingress evidence remain release prerequisites. No deployment
or merge is part of this stack.
