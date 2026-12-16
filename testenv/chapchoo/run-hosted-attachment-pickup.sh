#!/usr/bin/env bash
# Run the browser-free attachment test against only newly owned resources.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
if [[ "${CHAPCHOO_INTEGRATION_DOCKER_AUTHORIZED:-}" != disposable ]]; then
    echo "Explicit disposable Docker authorization is required" >&2
    exit 2
fi
socket="${CHAPCHOO_INTEGRATION_DOCKER_SOCKET:?Select the fixture Docker Unix socket}"
base="${CHAPCHOO_INTEGRATION_DOCKER_IMAGE:?Select the current backend fixture image}"
[[ "$socket" = /* && -S "$socket" ]]
unset DOCKER_HOST DOCKER_TLS_VERIFY DOCKER_CERT_PATH
docker() { command docker --host "unix://$socket" "$@"; }
docker image inspect "$base" >/dev/null

scratch=$(mktemp -d /tmp/chapchoo-attachment-pickup.XXXXXX)
name="chapchoo-attached-$(openssl rand -hex 7)"
cid=""
cleanup() {
    local status=$?
    if [[ -n "$cid" ]]; then docker rm "$cid" >/dev/null 2>&1 || status=1; fi
    if docker container inspect "$name" >/dev/null 2>&1; then
        docker rm -f "$name" >/dev/null || status=1
    fi
    if docker volume inspect "$name" >/dev/null 2>&1; then
        docker volume rm "$name" >/dev/null || status=1
    fi
    if docker image inspect "$name:fixture" >/dev/null 2>&1; then
        docker image rm "$name:fixture" >/dev/null || status=1
    fi
    rm -rf -- "$scratch"
    exit "$status"
}
trap cleanup EXIT

pnpm --filter @chapchoo/testenv build:fixtures
mkdir -m 0755 "$scratch/image" "$scratch/tls"
cp testenv/chapchoo/dist/fixtures/codex-app-server.cjs "$scratch/image/"
docker buildx build --load --tag "$name:fixture" --build-arg "BACKEND_IMAGE=$base" \
    --build-context "fixture-artifacts=$scratch/image" \
    --file testenv/chapchoo/fixtures/attachment-pickup.Dockerfile "$scratch/image"
cid=$(docker create --network none --cap-drop ALL --security-opt no-new-privileges "$base" --version)
docker cp "$cid:/opt/chapchoo/chapchoo" "$scratch/chapchoo"
docker rm "$cid" >/dev/null
cid=""

openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj '/CN=Disposable Attachment Fixture CA' \
    -addext 'basicConstraints=critical,CA:TRUE' -addext 'keyUsage=critical,keyCertSign' \
    -keyout "$scratch/ca.key" -out "$scratch/ca.pem" >/dev/null 2>&1
openssl req -new -newkey rsa:2048 -nodes -subj '/CN=127.0.0.1' \
    -keyout "$scratch/tls/rustfs_key.pem" -out "$scratch/server.csr" >/dev/null 2>&1
printf '%s\n' 'subjectAltName=IP:127.0.0.1' 'extendedKeyUsage=serverAuth' >"$scratch/server.ext"
openssl x509 -req -days 1 -in "$scratch/server.csr" -CA "$scratch/ca.pem" \
    -CAkey "$scratch/ca.key" -CAcreateserial -extfile "$scratch/server.ext" \
    -out "$scratch/tls/rustfs_cert.pem" >/dev/null 2>&1
rm -- "$scratch/ca.key"
# The non-root server needs both files even under a restrictive caller umask.
chmod 0444 "$scratch/tls/rustfs_key.pem" "$scratch/tls/rustfs_cert.pem"
cat /etc/ssl/certs/ca-certificates.crt "$scratch/ca.pem" >"$scratch/ca-bundle.pem"

export RUSTFS_ACCESS_KEY="fixture$(openssl rand -hex 8)" RUSTFS_SECRET_KEY="$(openssl rand -hex 24)"
docker volume create --label chapchoo.fixture=attachment "$name" >/dev/null
docker run -d --name "$name" --network bridge --cap-drop ALL --security-opt no-new-privileges \
    -p 127.0.0.1::9000 -e RUSTFS_ACCESS_KEY -e RUSTFS_SECRET_KEY \
    -e RUSTFS_CONSOLE_ENABLE=false -e RUSTFS_TLS_PATH=/tls \
    --mount "type=bind,src=$scratch/tls,dst=/tls,readonly" \
    --mount "type=volume,src=$name,dst=/data" \
    rustfs/rustfs@sha256:8cc9801755448b71a786705ce76692c77e14936cccd87cf2fc31842e58f4d1ff >/dev/null
port=$(docker port "$name" 9000/tcp)
[[ "$port" =~ ^127\.0\.0\.1:[0-9]+$ ]]
endpoint="https://$port/"
s3() {
    curl --noproxy '*' -fsS --max-time 3 --cacert "$scratch/ca.pem" \
        --aws-sigv4 'aws:amz:us-east-1:s3' \
        --config <(printf 'user = "%s:%s"\n' "$RUSTFS_ACCESS_KEY" "$RUSTFS_SECRET_KEY") "$@"
}
# Poll only a read. A TLS listener can respond before S3 is initialized.
ready=false
for _ in $(seq 1 25); do
    if s3 "$endpoint" >/dev/null 2>&1; then ready=true; break; fi
    sleep 1
done
if ! "$ready"; then
    echo "Disposable RustFS did not become ready over authenticated HTTPS" >&2
    exit 1
fi
bucket="${endpoint}chapchoo-attachment-fixture"
s3 -X PUT --data-binary '' "$bucket" >/dev/null
s3 -X PUT --data-binary '<VersioningConfiguration xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Status>Enabled</Status></VersioningConfiguration>' \
    "$bucket?versioning" >/dev/null
s3 "$bucket?versioning" | grep -q '<Status>Enabled</Status>'
export CHAPCHOO_INTEGRATION_BINARY="$scratch/chapchoo" CHAPCHOO_INTEGRATION_DOCKER_IMAGE="$name:fixture"
export CHAPCHOO_TEST_ATTACHMENT_ENDPOINT="$endpoint" CHAPCHOO_TEST_ATTACHMENT_CA="$scratch/ca-bundle.pem"
export CHAPCHOO_TEST_ATTACHMENT_ACCESS="$RUSTFS_ACCESS_KEY" CHAPCHOO_TEST_ATTACHMENT_SECRET="$RUSTFS_SECRET_KEY"
unset RUSTFS_ACCESS_KEY RUSTFS_SECRET_KEY
pnpm --filter @chapchoo/integration test:attachment-pickup
