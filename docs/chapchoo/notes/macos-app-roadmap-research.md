---
title: "macOS App Roadmap Research"
created: 2026-12-06
tags: [macos, standalone, computer, roadmap, research]
---

# macOS App Roadmap Research

The recorded product direction is a Standalone app that runs the Chapchoo
backend locally and uses the Mac itself as a Computer. This note traces that
direction, its relationship to other macOS deliverables, and the work required
to verify it. Code observations use repository baseline `2a5a89ee`. The
sequencing below is research input for a future Requirements snapshot.

## Recorded product direction

| Decision area | What the repository records |
| --- | --- |
| App roles | The Mac app can host a local server, act as a UI and harness-provider client, and connect to itself in Standalone. Roles may coexist. A client may retain and switch between multiple servers. [Accounts Requirements, future context](../requirements/accounts-261029-server-team-onboarding.md#future-context-not-current-acceptance-obligations) |
| Identity | Standalone has a trusted local user and personal space. A server-mode app can locally administer its own server. For a remote server, one valid Chapchoo session grants the user's currently authorized General and Admin operations on that server. [Accounts Requirements, future context](../requirements/accounts-261029-server-team-onboarding.md#future-context-not-current-acceptance-obligations), [accounts-261029/ADR-D10](../adr/accounts-261029-server-team-onboarding.md#d10-unify-protocol-tokens-without-requiring-a-second-admin-login) |
| Local execution | The Mac is a first-class Computer. One local Mac can serve several Agents of the same owner, each with one current Computer. Removing an Agent preserves the Mac and other Agents' associations. Cloud Agent and Computer dedication remains 1:1. [computer-261102/ADR-D17](../adr/computer-261102-agent-computer-foundation.md#d17-the-mac-itself-is-a-computer-ui-and-packaging-are-out-of-scope), [D20](../adr/computer-261102-agent-computer-foundation.md#d20-permanent-cloud-dedication-and-shared-local-computer-association) |
| File exchange | Standalone Mac and Hosted have the same basic send, share, and read goals. Standalone uses app-owned filesystem storage for pending uploads and previews. Hosted uses operator-configured S3-compatible storage. Originals stay on the Computer. [attachment-261203/REQ-6](../requirements/attachment-261203-chat-file-exchange.md#req-6-preserve-private-access-and-deployment-choice), [attachment-261203/DESIGN](../design/attachment-261203-chat-file-exchange.md) |

The accounts ADR records **Linux CLI packaging first, macOS CLI packaging next**
as the order for the CLI distribution. It treats the desktop app as a separate
deliverable. The Docker snapshot separately preserves the selected Docker CLI
context for future macOS Provider compatibility. Its managed Computers remain
Linux containers. [accounts-261029/ADR-D30](../adr/accounts-261029-server-team-onboarding.md#d30-ship-linux-x86-64-and-arm64-packages-before-macos),
[docker-261103/REQ and scope correction](../requirements/docker-261103-server-computers.md#confirmation)

## Implementation evidence

- SQLite, selectable Client/Admin/Control groups, and foreground process
  ownership provide reusable foundations. The Computer schema already preserves
  room for local same-owner sharing. Published archives and current package
  validation target Linux x86-64 and ARM64.
  [Runtime process](../spec/domain/runtime-process.md),
  [Computer schema](../spec/domain/computer-storage.md),
  [Linux delivery](../spec/domain/account-delivery.md)
- Native project instructions call Linux-specific `renameat2`. Harness startup
  also checks Linux PID namespace ownership, UID/GID, effective capabilities,
  seccomp, and mount evidence through `/proc`. Managed runtime preparation
  currently selects Linux Node archives. A macOS execution path needs its own
  verified runtime supply and platform-specific authority and containment.
  [Project instruction publication](../../../rust/crates/harness/src/project.rs),
  [Harness runtime](../../../rust/crates/harness/src/runtime.rs#L87),
  [Managed runtime preparation](../../../rust/crates/harness/src/preparation.rs)
- The current attachment composition uses the Hosted S3 byte plane. Connector
  original-file identity is qualified for supported Linux Docker and Kubernetes
  storage. Standalone needs its own app-data store and evidence for the native
  filesystem's equivalent original-file checks.
  [Attachment composition](../../../rust/apps/chapchoo/src/runtime/attachments.rs),
  [Connector original source](../../../rust/apps/chapchoo/src/connector.rs#L94),
  [Hosted storage](../spec/domain/deployment.md#hosted-chat-attachment-storage)
- The [archived Agent roadmap screens](../../../typescript/packages/design-reference/snapshots/agent-roadmap/README.md)
  document the Agent creation and management journey. The archive labels them as
  concept mocks. The Computer ADR defers macOS UI technology, app packaging,
  and distribution.

## Candidate work order

1. **Qualify a native runtime.** Establish a reproducible macOS build. Prove
   one authorized Codex execution with controlled filesystem access, observable
   process ownership and termination, and retained Agent workspace state.
   Keep the supported Linux behavior covered while introducing a host boundary.
2. **Prove Standalone end to end.** Start the local service groups and SQLite,
   establish trusted local identity, enroll the Mac once, and run two Agents
   against it. Verify restart and removal of one Agent with the other Agent's
   data and association intact. Keep model authentication scoped to the Agent.
3. **Define the app delivery.** Confirm the first release's roles, UI approach,
   minimum OS and architecture support, bundled process lifetime, signing and
   distribution, and upgrades that preserve the installation key and state.
   Qualify remote server switching and app-local administration against the
   roles included in that release.
4. **Qualify file exchange for the Mac profile.** Exercise send, share,
   preview and original reads through the app using the local storage design.
   Verify original-file identity on the released filesystem and prove pending
   data cleanup and preview retention independently of Computer originals.

The first macOS app release scope, dates, UI framework, native containment,
local enrollment, and packaging are open. The
[Computer Requirements](../requirements/computer-261102-agent-computer-foundation.md#req-14-standalone-and-initial-distributed-deployment)
preserve the local product boundary. A new Requirements snapshot should capture
the chosen release scope before detailed technical design.
