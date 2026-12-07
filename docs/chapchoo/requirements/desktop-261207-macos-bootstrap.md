---
title: "macOS Desktop Bootstrap Requirements"
created: 2026-12-07
implemented: 2026-12-07
tags: [desktop, macos, delivery]
document_role: primary
document_type: requirements
snapshot_id: desktop-261207
---

# macOS Desktop Bootstrap Requirements

- Snapshot: `desktop-261207`
- Document reference: `desktop-261207/REQ`

## Primary system outcome

A developer can open a Chapchoo desktop window on macOS and reproduce an
installable test bundle from the monorepo. The same checkout provides an
automated build and verification path.

## Requirements

### REQ-1. Launch a themed desktop app

- Launching the bundled application displays “Hello, world!” in a Chapchoo
  window without account, network service or runtime credentials.
- The surface uses the current shared Chapchoo theme and font assets.

### REQ-2. Adopt the monorepo development and delivery workflow

- The frontend and native code live under their respective language roots.
- Development, formatting, linting, type or compiler checks, and a production
  build have runnable commands and CI coverage.
- CI assembles and verifies a downloadable macOS artifact.

## Scope

The first artifact targets Apple Silicon as a validation baseline. The layout
allows Windows and Linux builds to be added. Public distribution, Developer ID
signing, notarization, updating, and product backend integration are later work.

## Confirmation

The requester selected CI artifact verification, confirmed the language-based
layout, and directed implementation of the Hello World delivery cycle.
