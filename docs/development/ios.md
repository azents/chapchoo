# iOS development and release artifacts

The SwiftUI app in `swift/apps/chapchoo-ios` launches server addition or the saved Client workspace.
`project.yml` defines the app, its XCTest target, and their scheme. Source is
organized into app composition, native design system, and features.
The generated Xcode project and build products live in ignored directories.

The native design system projects light and dark colors, spacing, and artwork
from the canonical [design tokens](../../DESIGN.md) and common asset files.
It uses semantic SwiftUI text sizes and system navigation. The app currently
connects to the published Client endpoint. The application consumes generated
Swift Protobuf definitions from the canonical repository schema. The pinned
Swift package versions and code-generation inputs are available in the Swift
workspace. UI integration uses an isolated simulator and the local transport
tests use a disposable loopback RPC fixture. Connected Chat reaches the fresh
address form before starting its first fixture listener. The second listener is
started only for the compact drawer's second-server journey.

## Toolchain and commands

Install Xcode 27.2 or a later 27.x release and the iOS 27.2 Simulator runtime, including the
iPhone 17 device type. The app's deployment target is iOS 18. The native tests run on the pinned current simulator runtime. Use Python 3.11 or later for the
asset and artifact scripts. `swift/toolchain.sh` pins XcodeGen and SwiftLint
with their official SHA-256 digests. The selected Xcode supplies `swift-format`.

Run from the repository root:

```sh
bash swift/scripts/ios.sh generate
open swift/apps/chapchoo-ios/Chapchoo.xcodeproj
bash swift/scripts/ios.sh format
bash swift/scripts/ios.sh quality
bash swift/scripts/ios.sh test
bash swift/scripts/ios.sh build
bash swift/scripts/ios.sh ci
```

`quality` runs strict formatting and SwiftLint. `test` launches the real
Release app in an isolated iPhone simulator through XCTest and captures a
screenshot. `build` packages both Release destinations. `ci` runs the same
quality, test, and packaging commands used by the GitHub iOS workflow.
On main, the complete simulator plan runs before the desktop checks on
the same Xcode runner. A manual iOS run covers only iOS. Release packaging
is on demand. The simulator uses a Release build of Chapchoo
with an unoptimized XCTest runner. The test command first compiles both
suites, then creates a simulator and waits for boot to finish before running
the resulting test plan once. Inspect `test-build.log` and `boot.log` to
distinguish compilation and device startup failures.
The compiler runs in Swift 6 mode with strict concurrency and warnings as
errors. Linux contributors can request a manual run of the iOS workflow.

The script prints a fresh `swift/.build/ios-run.*` directory for every build or
test. Set `IOS_BUILD_DIR` to put it elsewhere. Read `test.log` and
`UITests.xcresult` for launch failures. Hosted simulator tests also attempt to
capture a bounded `simulator-timeline.log` during execution, including matching
app foreground, XCTest process-state forwarding, and keyboard-service events.
Check the companion status and stderr logs for gaps. The capture starts
asynchronously. If the live log has no timestamped events at cleanup, CI
attempts a bounded read of persisted entries into
`simulator-timeline-backfill.log` before simulator teardown. The status log
distinguishes a backfill with events from an empty read or a failed command.
Neither method proves that an unrecorded event did not occur.
Hosted CI also attempts one short macOS stack sample of the app on the test
simulator if the first ConnectedChat address tap has not advanced after seven
seconds. The observer takes the foreground PID from a live timeline record
from the current test case that is already present at the tap. It checks
that the record still matches and verifies the host user and
exact installed executable before sampling. It does not enumerate host
processes or use the post-test backfill. The `first-address-tap-*.log` files
report the sample or why it was not taken. The sample contains stacks, not a
memory dump.
This capture does not determine the XCTest outcome. Use `simulator-build.log` or
`archive.log` for packaging failures. CI retains the diagnostics and screenshot
with the run. A custom Xcode location can be selected with `DEVELOPER_DIR`;
the build script checks the version range and records the actual version and build in the artifact manifest.

## Download or use artifacts

On macOS, install the [Apple pre-push hook](repository-tooling.md).
It uses the installed Xcode with the pinned simulator runtime. Run
`bash swift/scripts/ios.sh local-test all` to reproduce the full local test
selection. The `chat` and `entry` selections run the corresponding UI suite
and all unit tests. The `unit` selection runs the app-hosted unit tests.
The hosted iOS workflow uses the pinned Xcode. Packaging is separate.
Its release artifact contains:

- `Chapchoo-iOS-Simulator-arm64.app.zip` for an Apple Silicon simulator.
- `Chapchoo-iOS-Unsigned.xcarchive.zip` with the device Release build and dSYMs.
- `SHA256SUMS` and `manifest.json` with hashes, source commit, working-tree
  status, Xcode build, and signing disposition.

The packaging check verifies the bundle identifier, target platform,
architecture, asset catalog, and archive structure before publishing. To run
an extracted simulator artifact, select a simulator in Xcode, then run:

```sh
xcrun simctl install booted Chapchoo.app
xcrun simctl launch booted com.chapchoo.ios
```

The simulator app uses a local ad hoc signature with its application
identifier so it can exercise the device-local Keychain. Device distribution
requires separate Apple signing and provisioning. The CI
archive is unsigned; exporting an installable IPA or submitting it to
TestFlight requires a signed archive and the distribution team's credentials.

For push-enabled builds, pass `CHAPCHOO_PUSH_ORIGIN=https://push.example.org`
as an Xcode build setting alongside the distributor's `CHAPCHOO_APP_BUNDLE_ID`.
Use the publisher's HTTPS origin without a path, credentials, query or fragment.
Check `ChapchooPushOrigin`, `CFBundleIdentifier` and `ChapchooPushEnvironment`
in the archived app's Info.plist before export. The origin is public build
metadata. Keep all APNs signing material on the publisher. An unset origin
leaves remote push disabled. See [delivery](../chapchoo/spec/domain/ios-delivery.md).

## References

- [Swift API Design Guidelines](https://www.swift.org/documentation/api-design-guidelines/)
- [Designing for iOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-ios)
- [Xcode testing systems](https://developer.apple.com/documentation/xcode/adding-tests-to-your-xcode-project)
- [Verification-oriented coding agent workflows](https://developers.openai.com/cookbook/examples/codex/iterating-development-workflows-with-codex)

## Local compiler cache

On macOS with `zstd` installed, the default build and test commands reuse
DerivedData through the shared Chapchoo build cache. Each run retains separate
logs and release artifacts. Generation preserves modification times on
identical Swift and asset inputs so that repeat builds can reuse their outputs.
Set `IOS_BUILD_DIR` for an isolated build as in
the hosted workflow. The local cache lock serializes participating builds.
