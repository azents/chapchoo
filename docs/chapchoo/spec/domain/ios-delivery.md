---
title: "iOS application and build evidence"
---

# iOS application and build evidence

The native SwiftUI application has bundle identifier `com.chapchoo.ios` and
launches to a welcome screen. Its asset catalog uses the Chapchoo design tokens
and shared artwork. The prototype has no account
or server connection, and supplies no Computer execution environment.

The iOS workflow runs Swift format and lint checks, launches the Release app
through XCTest on an isolated simulator, and packages a simulator app and an
unsigned device archive. An artifact manifest records the checked-out commit,
working-tree status, Xcode build, signing disposition, and ZIP hashes. The
screenshot and result bundle establish the simulator launch, while the archive
establishes that the selected sources build for a device. Device installation
and App Store distribution require a separate signed artifact.

## Connections

- [Acceptance evidence](acceptance.md) distinguishes checks from deployment
  claims.
- [Desktop and Web Chat](conversation-web.md) describe the existing clients
  and their execution behavior.

## References

- [iOS development and artifacts](../../../development/ios.md)
- [Native project specification](../../../../swift/apps/chapchoo-ios/project.yml)
- [Verification entry point](../../../../swift/scripts/ios.sh)
