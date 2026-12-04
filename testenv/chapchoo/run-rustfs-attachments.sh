#!/usr/bin/env bash
# Disposable, no published ports and no host or production storage credentials.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d /tmp/chapchoo-rustfs.XXXXXX)
name="chapchoo-attach-$(openssl rand -hex 8)"
volume="$name-data"
cleanup() {
    docker rm -f "$name-test" "$name" >/dev/null 2>&1 || :
    docker volume rm "$volume" >/dev/null 2>&1 || :
    rm -rf -- "$work"
}
trap cleanup EXIT
chmod 0755 "$work"

binary=$(
    cd "$root/rust"
    source ../scripts/rust-check-env.sh
    cargo test --locked -p chapchoo-service --lib --no-run --message-format=json |
        python3 -c 'import json,sys
for line in sys.stdin:
    entry=json.loads(line)
    if entry.get("executable") and entry["target"]["name"] == "chapchoo_service":
        print(entry["executable"])'
)
test -n "$binary"
install -m 0755 "$binary" "$work/attachment-tests"

export RUSTFS_ACCESS_KEY="fixture$(openssl rand -hex 8)"
export RUSTFS_SECRET_KEY="$(openssl rand -hex 24)"
image=rustfs/rustfs@sha256:8cc9801755448b71a786705ce76692c77e14936cccd87cf2fc31842e58f4d1ff
docker volume create --label chapchoo.fixture=attachment "$volume" >/dev/null
docker run -d --name "$name" --network none --cap-drop ALL --security-opt no-new-privileges \
    -e RUSTFS_ACCESS_KEY -e RUSTFS_SECRET_KEY -e RUSTFS_CONSOLE_ENABLE=false \
    --mount "type=volume,src=$volume,dst=/data" "$image" >/dev/null
timeout 115 docker run --rm --name "$name-test" --network "container:$name" \
    --cap-drop ALL --security-opt no-new-privileges --user 10001:10001 \
    -e RUSTFS_ACCESS_KEY -e RUSTFS_SECRET_KEY -e CHAPCHOO_TEST_RUSTFS_AUTHORIZED=disposable \
    --mount "type=bind,src=/etc/ssl/certs/ca-certificates.crt,dst=/etc/ssl/certs/ca-certificates.crt,readonly" \
    --mount "type=bind,src=$work,dst=/fixture,readonly" \
    debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 \
    /fixture/attachment-tests actual_rustfs_keeps_verified_uploads_and_retires_exact_versions --ignored
