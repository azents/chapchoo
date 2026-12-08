#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 ]] || [[ "$(uname -s):$(uname -m)" != Darwin:arm64 ]]; then
  printf 'Usage on Apple Silicon macOS: %s OUTPUT_DIRECTORY\n' "$0" >&2
  exit 2
fi

mkdir -p "$1"
output="$(cd "$1" && pwd)"
cd "$(dirname "$0")/.."

target="aarch64-apple-darwin"
CARGO_TARGET_DIR="$PWD/rust/apps/desktop/target" \
  pnpm --filter @chapchoo/desktop run tauri build --target "$target" --bundles app -- --locked

app="Chapchoo.app"
archive="chapchoo-macos-arm64.zip"
bundle="rust/apps/desktop/target/$target/release/bundle/macos/$app"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

ditto -c -k --keepParent "$bundle" "$scratch/$archive"
(
  cd "$scratch"
  shasum -a 256 "$archive" > "$archive.sha256"
  shasum -a 256 -c "$archive.sha256"
  ditto -x -k "$archive" unpacked
  plist="unpacked/$app/Contents/Info.plist"
  executable="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$plist")"
  icon="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIconFile' "$plist")"
  launch_agent="unpacked/$app/Contents/Library/LaunchAgents/io.chapchoo.desktop.runtime.plist"
  test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$plist")" = io.chapchoo.desktop
  test "$(/usr/libexec/PlistBuddy -c 'Print :Label' "$launch_agent")" = io.chapchoo.desktop.runtime
  test "$(/usr/libexec/PlistBuddy -c 'Print :BundleProgram' "$launch_agent")" = "Contents/MacOS/$executable"
  test "$(/usr/libexec/PlistBuddy -c 'Print :ProgramArguments:1' "$launch_agent")" = --standalone-worker
  test -s "unpacked/$app/Contents/Resources/$icon"
  test "$(lipo -archs "unpacked/$app/Contents/MacOS/$executable")" = arm64
  codesign --verify --deep --strict "unpacked/$app"
)
mv "$scratch/$archive" "$scratch/$archive.sha256" "$output/"
