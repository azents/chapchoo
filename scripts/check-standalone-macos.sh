#!/usr/bin/env bash
set -euo pipefail

usage() {
  printf 'Usage on Apple Silicon macOS: %s [--managed | --local]\n' "$0" >&2
  exit 2
}

[[ $# -le 1 ]] && [[ "$(uname -s):$(uname -m)" == Darwin:arm64 ]] || usage
case "${1:---managed}" in
  --managed) export CHAPCHOO_TEST_MANAGED=1 ;;
  --local) unset CHAPCHOO_TEST_MANAGED ;;
  *) usage ;;
esac

if [[ "$(uname -s)" == Darwin && -z "${CI:-}" && -z "${CHAPCHOO_BUILD_CACHE_ACTIVE:-}" &&
      -z "${CARGO_BUILD_BUILD_DIR:-}" && -z "${CARGO_TARGET_DIR:-}" ]]; then
  exec python3 "$(dirname "$0")/build_cache.py" cargo bash "$0" "$@"
fi
cd "$(dirname "$0")/.."
scratch="$(mktemp -d)"
scratch="$(cd "$scratch" && pwd -P)"
fixture_pid=""
cleanup() {
  if [[ -n "$fixture_pid" ]]; then
    kill "$fixture_pid" 2>/dev/null || true
    wait "$fixture_pid" 2>/dev/null || true
  fi
  rm -rf "$scratch"
}
trap cleanup EXIT
export TMPDIR="$scratch"

for scenario in overlap approval; do
  unset CHAPCHOO_TEST_APPROVALS CHAPCHOO_TEST_ATTACHMENTS
  args=()
  if [[ "$scenario" == approval ]]; then
    export CHAPCHOO_TEST_APPROVALS=1
    args=(--approval)
  else
    export CHAPCHOO_TEST_ATTACHMENTS=1
    args=(--attachments)
  fi
  fixture_log="$scratch/$scenario-requests"
  node testenv/chapchoo/fixtures/standalone-model.cjs ${args[@]+"${args[@]}"} > "$fixture_log" &
  fixture_pid=$!
  for ((attempt=0; attempt<100; attempt++)); do
    [[ -s "$fixture_log" ]] && break
    kill -0 "$fixture_pid"
    sleep 0.05
  done
  IFS= read -r CHAPCHOO_TEST_MODEL_FIXTURE < "$fixture_log"
  export CHAPCHOO_TEST_MODEL_FIXTURE
  printf 'Checking Standalone %s with %s\n' "$scenario" "${1:---managed}"
  if ! cargo test --manifest-path rust/apps/desktop/Cargo.toml --locked --timings -- --ignored real_codex_replies; then
    tail -n +2 "$fixture_log"
    exit 1
  fi
  kill "$fixture_pid"
  wait "$fixture_pid" 2>/dev/null || true
  fixture_pid=""
done
