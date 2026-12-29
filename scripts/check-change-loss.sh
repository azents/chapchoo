#!/usr/bin/env bash
set -euo pipefail
if [[ "$(uname -s)" == Darwin && -z "${CI:-}" && -z "${CHAPCHOO_BUILD_CACHE_ACTIVE:-}" &&
      -z "${CARGO_BUILD_BUILD_DIR:-}" && -z "${CARGO_TARGET_DIR:-}" ]]; then
  exec python3 "$(dirname "$0")/build_cache.py" cargo bash "$0" "$@"
fi
cd "$(dirname "$0")/../rust"
cargo build --locked --timings -p chapchoo-changes --examples
image=redis:8-alpine@sha256:7c001f908c1ff6b7cb87fabf75dce17abea4de0f4a4a1e26d94a43a7c2a4ddb2
broker="$(docker run --rm -d -p 127.0.0.1::6379 "$image" sh -ec 'while :; do docker-entrypoint.sh redis-server --save "" --appendonly no; done')"
observer=
cleanup() {
  if [[ -n "$observer" ]]; then kill "$observer" 2>/dev/null || true; fi
  docker rm -f "$broker" >/dev/null
}
trap cleanup EXIT
for _ in {1..50}; do
  if docker exec "$broker" redis-cli ping 2>/dev/null | grep -qx PONG; then
    port="$(docker port "$broker" 6379/tcp)"
    CHAPCHOO_TEST_RELAY_REDIS_PORT="${port##*:}" cargo test --locked -p chapchoo-relay --test channel pool:: -- --ignored
    cargo run --locked -p chapchoo-changes --example producer_loss -- "${port##*:}"
    (
      for _ in {1..300}; do
        if [[ "$(docker exec "$broker" redis-cli exists restart-fixture)" == 1 ]]; then
          docker exec "$broker" redis-cli shutdown nosave
          exit 0
        fi
        sleep 0.1
      done
      exit 1
    ) &
    observer=$!
    cargo run --locked -p chapchoo-changes --example delivery -- "${port##*:}"
    wait "$observer"
    observer=
    exit 0
  fi
  sleep 0.1
done
echo "Disposable Redis did not become ready" >&2
exit 1
