---
title: "Desktop Host and Artifact Boundary"
created: 2026-12-07
tags: [desktop, macos, delivery]
document_role: primary
document_type: adr
snapshot_id: desktop-261207
---

# Desktop Host and Artifact Boundary

- Document reference: `desktop-261207/ADR`
- Authority: [desktop-261207/REQ](../requirements/desktop-261207-macos-bootstrap.md)

## D1. Use Tauri and the existing React design system

Tauri hosts the React/Vite frontend in the system WebView. The TypeScript app
uses the existing pnpm workspace and shared theme. The Rust host is an
independent Cargo project under the Rust app root. Tauri's explicit frontend
and host paths connect them. A standalone Rust manifest and lockfile keep
WebView dependencies out of server Cargo builds and Linux image verification.
Electron could also consume the shared React UI and would ship Chromium with
each desktop artifact. SwiftUI would require a native presentation adapter for
the shared React theme and controls.

## D2. Verify an Apple Silicon CI artifact

Use a native macOS ARM64 runner and Tauri's standard macOS application bundle.
The release build carries an ad hoc signature for technical verification. CI
publishes the ZIP and its SHA-256 file as run artifacts. This requires no Apple
credentials or GitHub release permissions.
