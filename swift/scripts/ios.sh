#!/usr/bin/env bash
set -euo pipefail

SWIFT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REPO_ROOT="$(cd "$SWIFT_ROOT/.." && pwd)"
APP_ROOT="$SWIFT_ROOT/apps/chapchoo-ios"
TOOLS_ROOT="$SWIFT_ROOT/.tools"
APP_PACKAGES="${CHAPCHOO_IOS_APP_PACKAGES:-$TOOLS_ROOT/app-packages}"
BUILD_ROOT="${IOS_BUILD_DIR:-$SWIFT_ROOT/.build}"
source "$SWIFT_ROOT/toolchain.sh"

# Hosted runners select their own parallelism unless explicitly configured.
swift_jobs=()
xcode_jobs=()
if [[ -z "${CI:-}" || -n "${IOS_BUILD_JOBS:-}" ]]; then
  swift_jobs=(-j "${IOS_BUILD_JOBS:-2}")
  xcode_jobs=(-jobs "${IOS_BUILD_JOBS:-2}")
fi

select_xcode() {
  if [[ "$(uname -s)" != Darwin ]]; then
    printf 'iOS verification requires macOS; use the iOS workflow on GitHub.\n' >&2
    exit 1
  fi
  if [[ -z "${DEVELOPER_DIR:-}" ]]; then
    versioned="/Applications/Xcode_$XCODE_MIN_VERSION.app/Contents/Developer"
    if [[ -d "$versioned" ]]; then
      export DEVELOPER_DIR="$versioned"
    else
      export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
    fi
  fi
}

use_xcode() {
  select_xcode
  local version pattern
  version="$(xcodebuild -version)"
  pattern=$'^Xcode ([0-9]+[.][0-9]+([.][0-9]+)?)\nBuild version ([[:alnum:]]+)$'
  if [[ ! "$version" =~ $pattern ]]; then
    printf 'Cannot read the Xcode version at %s\n%s\n' "$DEVELOPER_DIR" "$version" >&2
    exit 1
  fi
  XCODE_VERSION="${BASH_REMATCH[1]}"
  XCODE_BUILD="${BASH_REMATCH[3]}"
  local minor="${XCODE_VERSION#*.}"
  if [[ "${XCODE_VERSION%%.*}" != "${XCODE_MIN_VERSION%%.*}" ]] ||
    (( 10#${minor%%.*} < 10#${XCODE_MIN_VERSION#*.} )); then
    printf 'Use Xcode %s or a later release in the same major version. Found %s at %s.\n' \
      "$XCODE_MIN_VERSION" "$XCODE_VERSION" "$DEVELOPER_DIR" >&2
    exit 1
  fi
}

install_tool() (
  name="$1"
  version="$2"
  url="$3"
  digest="$4"
  binary="$5"
  destination="$TOOLS_ROOT/$name-$version-$digest"
  if [[ -x "$destination/$binary" ]]; then
    exit 0
  fi

  mkdir -p "$TOOLS_ROOT"
  scratch="$(mktemp -d "$TOOLS_ROOT/stage.XXXXXX")"
  trap 'rm -rf "$scratch"' EXIT
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
    "$url" -o "$scratch/tool.zip"
  printf '%s  %s\n' "$digest" "$scratch/tool.zip" | shasum -a 256 --check
  mkdir "$scratch/extracted"
  unzip -q "$scratch/tool.zip" -d "$scratch/extracted"
  test -x "$scratch/extracted/$binary"
  python3 - "$scratch/extracted" "$destination" "$binary" <<'PYINSTALL'
import os
import sys
from pathlib import Path

source, destination = map(Path, sys.argv[1:3])
try:
    source.rename(destination)
except OSError:
    if not os.access(destination / sys.argv[3], os.X_OK):
        raise
PYINSTALL
)

xcodegen="$TOOLS_ROOT/xcodegen-$XCODEGEN_VERSION-$XCODEGEN_SHA256/xcodegen/bin/xcodegen"
swiftlint="$TOOLS_ROOT/swiftlint-$SWIFTLINT_VERSION-$SWIFTLINT_SHA256/swiftlint"

bootstrap() {
  install_tool xcodegen "$XCODEGEN_VERSION" \
    "https://github.com/yonaskolb/XcodeGen/releases/download/$XCODEGEN_VERSION/xcodegen.zip" \
    "$XCODEGEN_SHA256" xcodegen/bin/xcodegen
  install_tool swiftlint "$SWIFTLINT_VERSION" \
    "https://github.com/realm/SwiftLint/releases/download/$SWIFTLINT_VERSION/portable_swiftlint.zip" \
    "$SWIFTLINT_SHA256" swiftlint
}

generate_rpc() {
  local codegen="$SWIFT_ROOT/tools/rpc-codegen"
  local scratch="${IOS_CODEGEN_SCRATCH:-$TOOLS_ROOT/rpc-codegen}"
  local protoc_root="$TOOLS_ROOT/protoc-$PROTOC_VERSION-$PROTOC_SHA256"
  local generated="$APP_ROOT/Generated/RPC"
  local plugins
  install_tool protoc "$PROTOC_VERSION" \
    "https://github.com/protocolbuffers/protobuf/releases/download/v$PROTOC_VERSION/protoc-$PROTOC_VERSION-osx-universal_binary.zip" \
    "$PROTOC_SHA256" bin/protoc
  if [[ -n "${CHAPCHOO_BUILD_CACHE_ACTIVE:-}" && -n "${IOS_CODEGEN_SCRATCH:-}" ]]; then
    # SwiftPM includes the package path in its build plan. Stage only the
    # generator inputs under the shared lock and keep unchanged mtimes.
    mkdir -p "$scratch/package"
    rsync -rc --delete --include='*/' --include='*.swift' --include='Package.resolved' \
      --exclude='*' "$codegen/Package.swift" "$codegen/Package.resolved" \
      "$codegen/Sources" "$scratch/package/"
    codegen="$scratch/package"
    scratch="$scratch/out"
  fi
  swift build ${swift_jobs[@]+"${swift_jobs[@]}"} --package-path "$codegen" --scratch-path "$scratch" \
    --disable-automatic-resolution --product protoc-gen-swift
  swift build ${swift_jobs[@]+"${swift_jobs[@]}"} --package-path "$codegen" --scratch-path "$scratch" \
    --disable-automatic-resolution --product protoc-gen-grpc-swift-2
  plugins="$(swift build ${swift_jobs[@]+"${swift_jobs[@]}"} --package-path "$codegen" --scratch-path "$scratch" --show-bin-path)"
  mkdir -p "$generated"
  (
    local staging
    staging="$(mktemp -d)"
    trap 'rm -rf "$staging"' EXIT
    staging="$(cd "$staging" && pwd -P)"
    cd "$REPO_ROOT/proto/chapchoo"
    "$protoc_root/bin/protoc" -I . -I "$protoc_root/include" \
      --plugin="protoc-gen-swift=$plugins/protoc-gen-swift" \
      --plugin="protoc-gen-grpc-swift-2=$plugins/protoc-gen-grpc-swift-2" \
      --swift_out="$staging" --grpc-swift-2_out="$staging" \
      --grpc-swift-2_opt=Client=true,Server=false \
      accounts.proto authentication.proto computers.proto conversations.proto relay.proto
    # Preserve timestamps for unchanged Swift sources on incremental builds.
    rsync -rc "$staging/" "$generated/"
  )
}

generate() {
  python3 "$SWIFT_ROOT/scripts/generate-design-assets.py"
  generate_rpc
  "$xcodegen" generate --spec "$APP_ROOT/project.yml" --project "$APP_ROOT"
  local resolution="$APP_ROOT/Chapchoo.xcodeproj/project.xcworkspace/xcshareddata/swiftpm"
  mkdir -p "$resolution"
  if ! cmp -s "$APP_ROOT/Package.resolved" "$resolution/Package.resolved"; then
    cp "$APP_ROOT/Package.resolved" "$resolution/Package.resolved"
  fi
}

format() {
  xcrun swift-format "$@" --recursive --configuration "$SWIFT_ROOT/.swift-format" \
    "$APP_ROOT/Sources" "$APP_ROOT/PushShared" "$APP_ROOT/NotificationExtension" \
    "$APP_ROOT/Tests" "$APP_ROOT/UITests"
}

lint() {
  (cd "$SWIFT_ROOT" && "$swiftlint" lint --strict --config .swiftlint.yml)
}

quality() {
  format lint --strict
  lint
}

create_run_directory() {
  mkdir -p "$BUILD_ROOT"
  BUILD_ROOT="$(cd "$BUILD_ROOT" && pwd)"
  RUN_DIR="$(mktemp -d "$BUILD_ROOT/ios-run.XXXXXX")"
  DERIVED_DATA="${IOS_DERIVED_DATA_PATH:-$RUN_DIR/DerivedData}"
  printf 'iOS build and diagnostic directory: %s\n' "$RUN_DIR"
}

simulator_timeline_has_events() {
  # Compact output includes a header even when there are no event rows.
  LC_ALL=C grep -qE '^[0-9]{4}-[0-9]{2}-[0-9]{2} ' "$1"
}

backfill_simulator_timeline() (
  # Read only persisted records, with independent time and file-size bounds.
  set -o posix && ulimit -f 2048 || exit 1
  exec python3 - "$@" <<'PY'
import subprocess
import sys

device, minutes, predicate = sys.argv[1:]
try:
    result = subprocess.run(
        [
            "xcrun", "simctl", "spawn", device, "log", "show",
            "--style", "compact", "--info", "--debug", "--last", minutes,
            "--predicate", predicate,
        ],
        timeout=10,
        check=False,
    )
except subprocess.TimeoutExpired:
    sys.exit(124)
sys.exit(result.returncode)
PY
)

build_tests() (
  # Finish the compile before starting CoreSimulator on the test host.
  xcodebuild build-for-testing ${xcode_jobs[@]+"${xcode_jobs[@]}"} -project "$APP_ROOT/Chapchoo.xcodeproj" -scheme Chapchoo \
    -disableAutomaticPackageResolution -clonedSourcePackagesDirPath "$APP_PACKAGES" \
    -configuration Release -destination 'generic/platform=iOS Simulator' \
    -derivedDataPath "$DERIVED_DATA" ARCHS=arm64 \
    ENABLE_TESTABILITY=YES CODE_SIGNING_ALLOWED=YES CODE_SIGN_IDENTITY=- \
    2>&1 | tee "$RUN_DIR/test-build.log"
)

run_tests() (
  plans=("$DERIVED_DATA"/Build/Products/Chapchoo_*.xctestrun)
  if [[ ${#plans[@]} != 1 || ! -f "${plans[0]}" ]]; then
    printf 'Expected one Chapchoo test plan in %s\n' "$RUN_DIR" >&2
    exit 1
  fi
  xcrun simctl list runtimes --json > "$RUN_DIR/simulator-runtimes.json"
  python3 - "$RUN_DIR/simulator-runtimes.json" "$IOS_RUNTIME" <<'PY'
import json
import sys
from pathlib import Path

runtimes = json.loads(Path(sys.argv[1]).read_text())["runtimes"]
runtime = sys.argv[2]
if not any(entry["identifier"] == runtime and entry["isAvailable"] for entry in runtimes):
    sys.exit(f"The selected Xcode is missing the available simulator runtime {runtime}")
PY
  simulator="$(xcrun simctl create Chapchoo-CI "$IOS_SIMULATOR_MODEL" "$IOS_RUNTIME")"
  timeline_pid=""
  tap_observer_pid=""
  cleanup_test_device() {
    local timeline_status=not-started stdout_bytes stderr_bytes at_limit=no backfill=not-needed
    if [[ -n "$tap_observer_pid" ]]; then
      kill "$tap_observer_pid" 2>/dev/null || true
      wait "$tap_observer_pid" || true
    fi
    if [[ -n "$timeline_pid" ]]; then
      if kill "$timeline_pid" 2>/dev/null; then
        timeline_status=stop-requested
      else
        wait "$timeline_pid" && timeline_status=early-exit:0 || timeline_status="early-exit:$?"
      fi
      if ! simulator_timeline_has_events "$RUN_DIR/simulator-timeline.log"; then
        local minutes="$(( (SECONDS - timeline_start) / 60 + 1 ))m"
        if backfill_simulator_timeline "$simulator" "$minutes" "$timeline_predicate" \
          > "$RUN_DIR/simulator-timeline-backfill.log" \
          2> "$RUN_DIR/simulator-timeline-backfill-stderr.log"; then
          if simulator_timeline_has_events "$RUN_DIR/simulator-timeline-backfill.log"; then
            backfill=completed
          else
            backfill=empty
          fi
        else
          backfill="exit:$?"
        fi
      fi
    fi
    xcrun simctl shutdown "$simulator" >/dev/null 2>&1 || true
    xcrun simctl delete "$simulator" >/dev/null 2>&1 || true
    if [[ -n "$timeline_pid" ]]; then
      # Do not wait for a logging client that survived device teardown.
      if kill -KILL "$timeline_pid" 2>/dev/null; then
        timeline_status=forced-stop
      fi
      stdout_bytes="$(wc -c < "$RUN_DIR/simulator-timeline.log")"
      stderr_bytes="$(wc -c < "$RUN_DIR/simulator-timeline-stderr.log")"
      if (( stdout_bytes >= 1048576 || stderr_bytes >= 1048576 )); then
        at_limit=yes
      fi
      {
        printf 'stop_utc=%s collector=%s startup=asynchronous\n' \
          "$(date -u +%FT%TZ)" "$timeline_status"
        printf 'stdout_bytes=%d stderr_bytes=%d at_file_limit=%s\n' \
          "$stdout_bytes" "$stderr_bytes" "$at_limit"
        printf 'backfill=%s\n' "$backfill"
      } >> "$RUN_DIR/simulator-timeline-status.log"
    fi
  }
  trap 'test_status=$?; cleanup_test_device || true; exit "$test_status"' EXIT

  # Wait for the new device to finish setup before XCTest launches the app.
  xcrun simctl bootstatus "$simulator" -b 2>&1 | tee "$RUN_DIR/boot.log"
  if [[ "${IOS_CI_SIMULATOR_TIMELINE:-0}" == 1 ]]; then
    timeline_start=$SECONDS
    # Use the same allowlist for live and persisted data on this owned device.
    timeline_predicate='(
          process == "testmanagerd" AND subsystem == "com.apple.dt.xctest" AND
          eventMessage CONTAINS "com.chapchoo.ios" AND
          (eventMessage CONTAINS "Process monitor update handler" OR eventMessage CONTAINS "passing update")
        ) OR (
          process == "backboardd" AND subsystem == "com.apple.BackBoard" AND
          eventMessage CONTAINS "com.chapchoo.ios" AND eventMessage CONTAINS "scene host settings"
        ) OR (
          process == "InputUI" AND (subsystem == "com.apple.KeyboardArbiter" OR subsystem == "com.apple.UIKit") AND
          eventMessage CONTAINS "com.chapchoo.ios" AND
          (eventMessage CONTAINS "setWindowContextID:" OR eventMessage CONTAINS "lostConnection" OR
           eventMessage CONTAINS "assertions remaining")
        )'
    printf 'start_requested_utc=%s file_limit_bytes=1048576\n' "$(date -u +%FT%TZ)" \
      > "$RUN_DIR/simulator-timeline-status.log" || true
    (
      set -o posix # Use POSIX 512-byte blocks for the file limit.
      ulimit -f 2048
      exec xcrun simctl spawn "$simulator" log stream --style compact --level debug \
        --predicate "$timeline_predicate"
    ) > "$RUN_DIR/simulator-timeline.log" 2> "$RUN_DIR/simulator-timeline-stderr.log" &
    timeline_pid=$!
  fi
  if [[ "${IOS_CI_FIRST_ADDRESS_TAP_SAMPLE:-0}" == 1 ]] && : > "$RUN_DIR/test.log"; then
    (
      set -o posix && ulimit -f 2048 || exit 1
      exec python3 "$SWIFT_ROOT/scripts/sample-first-address-tap.py" "$simulator" "$RUN_DIR"
    ) > "$RUN_DIR/first-address-tap-observer.log" 2>&1 &
    tap_observer_pid=$!
  fi
  local filters=()
  case "${1:-all}" in
    all) ;;
    unit) filters=(-only-testing:ChapchooTests) ;;
    chat) filters=(-only-testing:ChapchooTests -only-testing:ChapchooUITests/ConnectedChatTests) ;;
    entry) filters=(-only-testing:ChapchooTests -only-testing:ChapchooUITests/ServerEntryTests) ;;
    *) echo "Unknown test selection" >&2; exit 2 ;;
  esac
  xcodebuild test-without-building ${filters[@]+"${filters[@]}"} -xctestrun "${plans[0]}" \
    -destination "platform=iOS Simulator,id=$simulator" -parallel-testing-enabled NO \
    -resultBundlePath "$RUN_DIR/UITests.xcresult" \
    2>&1 | tee "$RUN_DIR/test.log"

  python3 "$REPO_ROOT/scripts/apple_tests.py" result "${1:-all}" "$RUN_DIR/test.log"
  xcrun xcresulttool export attachments --path "$RUN_DIR/UITests.xcresult" \
    --output-path "$RUN_DIR/screenshots"
)

verify_app() {
  local app="$1" platform="$2" executable
  test -d "$app"
  test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Info.plist")" = com.chapchoo.ios
  executable="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$app/Info.plist")"
  test "$(lipo -archs "$app/$executable")" = arm64
  xcrun vtool -show-build "$app/$executable" |
    awk -v platform="$platform" '$1 == "platform" && $2 == platform { found=1 } END { exit !found }'
  test -s "$app/Assets.car"
  local extension_plist="$app/PlugIns/ChapchooNotificationService.appex/Info.plist" display_name
  if ! display_name="$(plutil -extract CFBundleDisplayName raw -expect string "$extension_plist")" ||
    [[ -z "${display_name//[[:space:]]/}" ]]; then
    printf 'Missing notification extension display name in %s\n' "$extension_plist" >&2
    return 1
  fi
}

build_release() {
  xcodebuild build ${xcode_jobs[@]+"${xcode_jobs[@]}"} -project "$APP_ROOT/Chapchoo.xcodeproj" -scheme Chapchoo \
    -disableAutomaticPackageResolution -clonedSourcePackagesDirPath "$APP_PACKAGES" \
    -configuration Release -destination 'generic/platform=iOS Simulator' \
    -derivedDataPath "$DERIVED_DATA" \
    ARCHS=arm64 CODE_SIGNING_ALLOWED=YES CODE_SIGN_IDENTITY=- \
    2>&1 | tee "$RUN_DIR/simulator-build.log"

  xcodebuild archive ${xcode_jobs[@]+"${xcode_jobs[@]}"} -project "$APP_ROOT/Chapchoo.xcodeproj" -scheme Chapchoo \
    -disableAutomaticPackageResolution -clonedSourcePackagesDirPath "$APP_PACKAGES" \
    -configuration Release -destination 'generic/platform=iOS' \
    -archivePath "$RUN_DIR/Chapchoo.xcarchive" -derivedDataPath "$DERIVED_DATA" \
    CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO \
    2>&1 | tee "$RUN_DIR/archive.log"

  sim_app="$DERIVED_DATA/Build/Products/Release-iphonesimulator/Chapchoo.app"
  device_app="$RUN_DIR/Chapchoo.xcarchive/Products/Applications/Chapchoo.app"
  verify_app "$sim_app" IOSSIMULATOR
  verify_app "$device_app" IOS
  test -f "$RUN_DIR/Chapchoo.xcarchive/Info.plist"
  test -d "$RUN_DIR/Chapchoo.xcarchive/dSYMs/Chapchoo.app.dSYM"

  stage="$RUN_DIR/packaging"
  mkdir "$stage"
  ditto -c -k --keepParent "$sim_app" "$stage/Chapchoo-iOS-Simulator-arm64.app.zip"
  ditto -c -k --keepParent "$RUN_DIR/Chapchoo.xcarchive" \
    "$stage/Chapchoo-iOS-Unsigned.xcarchive.zip"
  (
    cd "$stage"
    unzip -tq Chapchoo-iOS-Simulator-arm64.app.zip
    unzip -tq Chapchoo-iOS-Unsigned.xcarchive.zip
    shasum -a 256 ./*.zip > SHA256SUMS
    shasum -a 256 --check SHA256SUMS
  )
  python3 - "$REPO_ROOT" "$stage" "$XCODE_VERSION" "$XCODE_BUILD" <<'PY'
import json
import subprocess
import sys
from pathlib import Path

repository, output, version, build = sys.argv[1:]

def git(*args):
    return subprocess.check_output(["git", "-C", repository, *args], text=True).strip()

output = Path(output)
checksums = dict(
    reversed(line.split(maxsplit=1))
    for line in (output / "SHA256SUMS").read_text().splitlines()
)
manifest = {
    "source_commit": git("rev-parse", "HEAD"),
    "working_tree_dirty": bool(git("status", "--porcelain")),
    "xcode_version": version,
    "xcode_build": build,
    "device_signing": "unsigned",
    "artifacts": checksums,
}
(output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
PY
  mv "$stage" "$RUN_DIR/artifacts"
  printf 'Release artifacts: %s\n' "$RUN_DIR/artifacts"
}

command="${1:-help}"
if [[ -z "${CHAPCHOO_BUILD_CACHE_ACTIVE:-}" && -z "${CI:-}" && -z "${IOS_BUILD_DIR:-}" && -z "${IOS_DERIVED_DATA_PATH:-}" &&
      "$(uname -s)" == Darwin && "$command" =~ ^(generate|test|local-test|build|ci)$ ]] && command -v zstd >/dev/null; then
  exec python3 "$REPO_ROOT/scripts/build_cache.py" ios bash "$0" "$@"
fi
case "$command" in
  help|-h|--help)
    printf 'Usage: bash swift/scripts/ios.sh {bootstrap|generate|format|lint|quality|test|local-test|build|ci}\n'
    exit 0
    ;;
  hook)
    if [[ "$(uname -s)" != Darwin ]]; then
      printf 'Swift source verification runs on macOS in the iOS CI workflow.\n'
      exit 0
    fi
    # Source checks work with the installed Xcode. CI selects its SDK explicitly.
    select_xcode
    bootstrap
    quality
    exit 0
    ;;
  local-test)
    # Developers can use the installed Xcode with the pinned simulator runtime.
    select_xcode
    xcodebuild -version
    bootstrap
    quality
    generate
    create_run_directory
    build_tests
    run_tests "${2:-all}"
    exit 0
    ;;
  ci-build-tests|ci-run-tests)
    : "${GITHUB_ACTIONS:?These steps run in the iOS workflow}"
    ;;
  bootstrap|generate|format|lint|quality|test|build|ci) ;;
  *) printf 'Unknown iOS command: %s\n' "$command" >&2; exit 2 ;;
esac
use_xcode

case "$command" in
  bootstrap) bootstrap ;;
  generate) bootstrap; generate ;;
  format) format format --in-place ;;
  lint) bootstrap; lint ;;
  quality) bootstrap; quality ;;
  ci-build-tests)
    create_run_directory
    build_tests
    printf 'directory=%s\n' "$RUN_DIR" >> "$GITHUB_OUTPUT"
    ;;
  ci-run-tests)
    RUN_DIR="${IOS_TEST_RUN_DIR:?Missing simulator build directory}"
    DERIVED_DATA="${IOS_DERIVED_DATA_PATH:-$RUN_DIR/DerivedData}"
    run_tests
    ;;
  test) bootstrap; generate; create_run_directory; build_tests; run_tests ;;
  build) bootstrap; generate; create_run_directory; build_release ;;
  ci) bootstrap; quality; generate; create_run_directory; build_tests; run_tests; build_release ;;
esac
