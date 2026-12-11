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
  test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$plist")" = com.chapchoo.desktop
  test -s "unpacked/$app/Contents/Resources/$icon"
  test "$(lipo -archs "unpacked/$app/Contents/MacOS/$executable")" = arm64
  helper="unpacked/$app/Contents/MacOS/chapchoo-attachment-identity"
  test -x "$helper"
  test "$(lipo -archs "$helper")" = arm64
  codesign --verify --strict "$helper"
  codesign --verify --deep --strict "unpacked/$app"
)
mv "$scratch/$archive" "$scratch/$archive.sha256" "$output/"
