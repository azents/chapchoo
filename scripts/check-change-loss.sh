#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../rust"
cargo build --locked -p chapchoo-changes --example producer_loss
image=redis:8-alpine@sha256:7c001f908c1ff6b7cb87fabf75dce17abea4de0f4a4a1e26d94a43a7c2a4ddb2
broker="$(docker run --rm -d -p 127.0.0.1::6379 "$image" redis-server --save '' --appendonly no)"
trap 'docker rm -f "$broker" >/dev/null' EXIT
for _ in {1..50}; do
  if docker exec "$broker" redis-cli ping 2>/dev/null | grep -qx PONG; then
    port="$(docker port "$broker" 6379/tcp)"
    cargo run --locked -p chapchoo-changes --example producer_loss -- "${port##*:}"
    exit 0
  fi
  sleep 0.1
done
echo "Disposable Redis did not become ready" >&2
exit 1
