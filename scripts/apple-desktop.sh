#!/usr/bin/env bash
# Run under the local Cargo build lock. Hosted jobs retain their own caches.
set -euo pipefail
case "$1" in desktop|relay|all) ;; *) exit 2 ;; esac
if [[ "$1" != relay ]]; then
  (
    cd rust/apps/desktop
    cargo fmt --all -- --check
    cargo clippy --timings --locked --all-targets -- -D warnings
    cargo test --timings --locked
  )
  bash scripts/check-standalone-macos.sh --managed
fi
if [[ "$1" != desktop ]]; then
  bash swift/tools/relay-probe/check.sh
fi
