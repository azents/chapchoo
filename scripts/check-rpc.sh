#!/usr/bin/env bash
set -euo pipefail
if [[ "$(uname -s)" == Darwin && -z "${CI:-}" && -z "${CHAPCHOO_BUILD_CACHE_ACTIVE:-}" &&
      -z "${CARGO_BUILD_BUILD_DIR:-}" && -z "${CARGO_TARGET_DIR:-}" ]]; then
  exec python3 "$(dirname "$0")/build_cache.py" cargo bash "$0" "$@"
fi
cd "$(dirname "$0")/.."
source scripts/rust-check-env.sh
bash scripts/generate-rpc-clients.sh --check
pnpm --filter @chapchoo/rpc-client build
python3 scripts/run-rust-tests.py --rpc-clients
