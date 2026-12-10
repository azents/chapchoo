# Swift workspace

`apps/chapchoo-ios` owns the native iOS app. Put shared Swift code in `libs/`
when a second host needs it. The iOS app uses SwiftUI and the system controls
described in the repository's Swift and UI conventions.

Read the [Swift conventions](../.claude/rules/swift-conventions.md), the
[UI conventions](../.claude/rules/ui-conventions.md), and [DESIGN.md](../DESIGN.md)
for the paths you edit. Use [iOS development](../docs/development/ios.md) for
commands and outputs.

## Development loop

- Make changes to `project.yml`, `Sources/`, or `UITests/`. Regenerate the
  Xcode project through the script. Edit the canonical color and spacing tokens
  in `DESIGN.md` when the product design itself changes.
- Run `bash swift/scripts/ios.sh quality` for a fast source check. Run
  `bash swift/scripts/ios.sh ci` for the complete local and CI acceptance path.
  The same commands serve developers and coding agents.
- Add deterministic checks for changed behavior. Swift Testing fits unit tests
  for actual logic. Use XCTest for app journeys and wait for observable UI
  state. Keep test accounts and real credentials out of fixtures.
- On failure inspect the failing stage log and its `.xcresult` before changing
  code or test timing. Keep test failures reproducible and correct their cause.
  Report the checked-out commit, verification result, and artifact or diagnostic
  paths. Treat macOS compiler and simulator evidence as the iOS acceptance gate.
- Keep generated outputs and credentials outside Git. CI builds unsigned
  artifacts with read-only repository access. Signing and distribution are
  separate operations.
