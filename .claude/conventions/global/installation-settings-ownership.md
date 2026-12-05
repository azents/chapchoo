---
title: "Keep ordinary installation settings in Admin and the database; keep bootstrap, trust roots, and infrastructure authority in deployment configuration."
---

# Installation settings ownership

- Manage ordinary installation-wide product settings through the live installation-admin authorization boundary. Store typed settings in the installation database; use the existing settings lifecycle rather than a parallel store for each feature.
- Keep database connectivity, encryption roots, bootstrap proof, component identity and trust, process topology, and infrastructure security deployment-owned. Admin may report safe status, not edit or disclose those inputs.
- Store Admin-managed secrets encrypted and write-only. Resolve and validate a coherent effective section at its operation boundary; a configuration change must not silently retarget work already bound to another identity or store.

**Bad:** Require a Helm edit to change an ordinary installation policy.

**Good:** Save the policy through Admin; keep the database URL and encryption root in deployment configuration.

Reference: [Azents configuration ownership and lifecycle](https://github.com/azents/azents/blob/08180c4017e4830852f7f0cbf8915f374a7f646e/docs/azents/adr/admin-260718-admin-configuration.md).
