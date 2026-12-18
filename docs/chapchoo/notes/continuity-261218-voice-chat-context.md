---
title: "Voice continuity across text, calls and devices"
created: 2026-12-18
tags: [voice, conversation, architecture]
document_role: supporting
document_type: supporting-proposal
---

# Voice continuity across text, calls and devices

The [confirmed requirements](../requirements/continuity-261218-voice-chat-context.md) and [decision log](../adr/continuity-261218-voice-chat-context.md) supersede the original proposal. The [primary design](../design/continuity-261218-voice-chat-context.md) contains the implementation contract and verification matrix.

## Decision map

All five internal decisions were delegated to the technical decision owner after requirements confirmation.

- [x] D1. Return context on the first authorized check.
- [x] D2. Project the applied sources for speech.
- [x] D3. Select bounded, ordered Chat receipts.
- [x] D4. Serialize post-End delivery behind qualified native retirement.
- [x] D5. Require versioned support across the authenticated route.

No product question remains open. Runtime qualification is required before release.
