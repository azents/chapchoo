---
title: "iOS application and build evidence"
---

# iOS application and build evidence

The native SwiftUI application has bundle identifier `com.chapchoo.ios`.
Its asset catalog uses Chapchoo design tokens and shared artwork. The first
launch opens server addition. The app can verify a server, sign in with an
existing account, switch servers and accounts, and select an authorized
workspace. Returning launches restore the saved Client selection. Session
credentials are device-local Keychain entries scoped to the verified endpoint
and account.

The app uses the published HTTPS discovery descriptor and platform TLS. An
explicit local HTTP origin uses one eligible socket and verifies the stored
installation fingerprint before sending credentials. The address input shows a
local HTTP warning. The client preserves saved connections during outages
and requires user action to remove or replace one.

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
