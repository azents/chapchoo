#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
mode="${1:-}"
if [[ -n "$mode" && "$mode" != "--check" ]]; then
  printf 'Usage: %s [--check]\n' "$0" >&2
  exit 2
fi
if [[ "$(uname -s)" == Darwin && -z "${CI:-}" && -z "${CHAPCHOO_BUILD_CACHE_ACTIVE:-}" &&
      -z "${CARGO_BUILD_BUILD_DIR:-}" && -z "${CARGO_TARGET_DIR:-}" ]] && command -v zstd >/dev/null; then
  exec python3 "$(dirname "$0")/build_cache.py" web bash "$0" "$@"
fi
generated="$root/typescript/packages/rpc-client/src/generated"
temporary="$(mktemp -d)"
trap 'rm -rf "$temporary"' EXIT
cd "$root/rust"
cargo run --locked --quiet \
  --manifest-path "$root/rust/Cargo.toml" \
  --package chapchoo-generate-node -- "$temporary"
if [[ "$mode" == "--check" ]]; then
  diff --recursive --unified "$generated" "$temporary"
elif [[ ! -d "$generated" ]] || ! diff -qr "$generated" "$temporary" >/dev/null; then
  mkdir -p "$generated"
  # Only generated files belong here. Replacing the directory also removes
  # obsolete output when messages or imports disappear from the source contract.
  rm -rf "$generated"
  mv "$temporary" "$generated"
fi
