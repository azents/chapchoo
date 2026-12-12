#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
binding=swift/apps/chapchoo-ios/Sources/Features/Connections/RelayBinding.swift
for sdk in iphoneos iphonesimulator; do
  target=arm64-apple-ios18.0
  if [[ "$sdk" == iphonesimulator ]]; then target+=-simulator; fi
  xcrun --sdk "$sdk" swiftc -swift-version 6 -warnings-as-errors -parse-as-library \
    -target "$target" -sdk "$(xcrun --sdk "$sdk" --show-sdk-path)" \
    -emit-object "$binding" -o "$scratch/$sdk.o"
done
xcrun swiftc -swift-version 6 -warnings-as-errors -parse-as-library \
  -target arm64-apple-macosx14.0 "$binding" swift/tools/relay-probe/Probe.swift -o "$scratch/peer"
cd rust
cargo run --locked -p chapchoo-relay --example apple_binding -- "$scratch/peer"
