#!/usr/bin/env bash
set -euo pipefail
mode="${1:-all}"
if (( $# > 1 )) || [[ "$mode" != all && "$mode" != --tests-only && "$mode" != --quality-only && "$mode" != --docs-only ]]; then
  printf 'Usage: %s [--quality-only | --tests-only | --docs-only]\n' "$0" >&2
  exit 2
fi
if [[ "$(uname -s)" == Darwin && -z "${CI:-}" && -z "${CHAPCHOO_BUILD_CACHE_ACTIVE:-}" &&
      -z "${CARGO_BUILD_BUILD_DIR:-}" && -z "${CARGO_TARGET_DIR:-}" ]]; then
  exec python3 "$(dirname "$0")/build_cache.py" cargo bash "$0" "$@"
fi
cd "$(dirname "$0")/../rust"
source ../scripts/rust-check-env.sh
expected="$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)"
actual="$(rustc --version | cut -d ' ' -f 2)"
if [[ "$actual" != "$expected" ]]; then
  printf 'Rust toolchain mismatch: expected %s, found %s\n' "$expected" "$actual" >&2
  exit 1
fi
check_docs() {
  RUSTDOCFLAGS="${RUSTDOCFLAGS:-} -D warnings" python3 ../scripts/build_metrics.py docs cargo doc --timings --locked --workspace --no-deps --document-private-items
}
if [[ "$mode" == --docs-only ]]; then
  check_docs
  exit 0
fi
if [[ "$mode" != --tests-only ]]; then
  cargo fmt --all -- --check
  python3 ../scripts/build_metrics.py clippy cargo clippy --locked --workspace --all-targets --timings -- -D warnings
  python3 ../scripts/tests/test_rust_tooling.py
  check_docs
fi
if [[ "$mode" == --quality-only ]]; then
  exit 0
fi
python3 ../scripts/build_metrics.py tests python3 ../scripts/run-rust-tests.py
cargo metadata --locked --format-version 1 --no-deps | python3 -c '
import json, sys
packages = {p["name"]: p for p in json.load(sys.stdin)["packages"]}
allowed = {
    "chapchoo-generate-node": {"protoc-bin-vendored"},
    "chapchoo-changes": {"redis", "serde", "serde_json", "getrandom", "tokio"},
    "chapchoo-relay": {
        "chapchoo-protocol", "tokio", "tokio-stream", "tonic", "rustls",
        "zeroize", "ring", "futures-util", "base64", "prost", "serde",
        "rcgen", "tower", "hyper-util", "hyper", "tokio-rustls", "redis",
    },
    "chapchoo-domain": {"email_address", "jiff", "thiserror", "zeroize", "jsonschema", "serde", "serde_json"},
    "chapchoo-attachment-raster": {"image", "thiserror"},
    "chapchoo-crypto": {
        "base64", "bcrypt", "chacha20poly1305", "chapchoo-domain", "getrandom", "hkdf",
        "hmac", "sha2", "subtle", "thiserror", "zeroize",
    },
    "chapchoo-persistence": {
        "chapchoo-changes",
        "chapchoo-crypto", "chapchoo-domain", "diesel", "diesel-async",
        "diesel_migrations", "libsqlite3-sys", "thiserror", "zeroize", "tokio",
        "base64", "tempfile", "serde", "serde_json", "uuid", "getrandom", "any_ascii", "url", "rustix",
    },
    "chapchoo-protocol": {
        "prost", "prost-types", "tonic", "tonic-prost", "tonic-prost-build",
        "protoc-bin-vendored",
    },
    "chapchoo-service": {
        "a2", "hpke-rs",
        "chapchoo-changes",
        "chapchoo-crypto", "chapchoo-domain", "chapchoo-persistence", "tokio",
        "chapchoo-attachment-raster",
        "zeroize", "url", "base64", "tempfile", "parking_lot", "sha2", "aws-sdk-s3",
        "agent-client-protocol", "serde", "serde_json", "reqwest", "rustls",
        "rustls-platform-verifier", "thiserror", "rmcp", "futures-util", "mime", "sse-stream",
        "octocrab", "oauth2", "tower", "http-body-util", "jiff", "rcgen", "tokio-rustls",
        # Validate captured arguments against the selected MCP input schema.
        "jsonschema",
    },
    "chapchoo-rpc": {
        "chapchoo-changes", "futures-util",
        "chapchoo-crypto", "chapchoo-domain", "chapchoo-protocol", "chapchoo-service",
        "prost-types", "prost", "tonic", "tracing", "zeroize", "chapchoo-persistence",
        "base64", "tempfile", "tokio", "tokio-stream", "tokio-util", "tower", "hyper-util", "url", "serde", "serde_json", "sha2", "thiserror",
    },
    "chapchoo-mail": {
        "chapchoo-service", "lettre", "tokio", "chapchoo-domain", "rcgen", "tokio-rustls",
    },
    "chapchoo-openai-auth": {
        "chapchoo-service", "reqwest", "oauth2", "rustls", "rustls-platform-verifier",
        "serde", "serde_json", "base64", "zeroize", "tokio", "jiff",
    },
    "chapchoo-kubernetes": {
        "chapchoo-domain", "chapchoo-protocol", "kube", "k8s-openapi", "thiserror", "tokio", "futures-util",
        "tower", "http", "http-body-util", "serde_json",
    },
    "chapchoo-docker": {
        "bollard", "chapchoo-domain", "chapchoo-protocol", "futures-util", "hyper", "hyper-util", "jiff", "percent-encoding", "rustls", "rustls-native-certs", "serde", "serde_json", "sha2", "thiserror", "tokio", "tokio-rustls", "url", "zeroize",
        "http-body-util", "rcgen", "tempfile",
    },
    "chapchoo-harness": {
        "async-openai", "agent-client-protocol", "chapchoo-domain", "chapchoo-crypto", "tokio", "tokio-util",
        "futures-util", "libproc", "nix", "reqwest", "rustix", "rustls", "rustls-platform-verifier",
        "serde", "serde_json", "sha2", "semver", "flate2", "tar", "tempfile", "thiserror", "zeroize", "jiff", "chapchoo-attachment-raster",
    },
    "chapchoo": {
        "axum", "chapchoo-changes",
        "chapchoo-crypto", "chapchoo-domain", "chapchoo-persistence", "chapchoo-service",
        "chapchoo-rpc", "chapchoo-mail", "chapchoo-openai-auth", "chapchoo-kubernetes", "chapchoo-docker", "chapchoo-harness", "clap", "tokio", "tokio-stream", "tokio-util",
        "tonic", "tonic-health", "tracing", "tracing-subscriber", "thiserror", "zeroize",
        "url", "base64", "tempfile", "chapchoo-protocol", "prost-types", "nix",
        "kube", "k8s-openapi", "tower", "http", "http-body-util", "serde", "serde_json",
        "rmcp", "hyper", "hyper-util", "reqwest", "rustls", "aws-sdk-s3", "jiff",
    },
}
dev_only = {
    "chapchoo-changes": {"tempfile"},
    "chapchoo-relay": {"tempfile", "sha2"},
    # The held-response fixture starts real TLS; Store never owns runtime I/O.
    "chapchoo-persistence": {"rcgen", "rustls", "tokio-rustls"},
    # RPC fixtures exercise the real preview decoder and Hosted storage client.
    "chapchoo-rpc": {"aws-sdk-s3", "chapchoo-harness"},
    "chapchoo-harness": {"image"},
}
for name, dependencies in allowed.items():
    actual = {d["name"] for d in packages[name]["dependencies"]}
    if actual != dependencies | dev_only.get(name, set()):
        raise SystemExit(f"Unreviewed dependency boundary for {name}: {actual}")
if set(packages) != set(allowed):
    raise SystemExit("Workspace crate boundary must be reviewed explicitly")
for name, package in packages.items():
    runtime = {d["name"] for d in package["dependencies"] if d["kind"] != "dev"}
    if runtime & dev_only.get(name, set()):
        raise SystemExit(f"Test-only dependency crossed into {name} runtime")
    if name != "chapchoo" and "chapchoo" in runtime:
        raise SystemExit("Reusable crates must not depend on the deployable app")
    if name in {"chapchoo-protocol", "chapchoo-rpc"} and "chapchoo-persistence" in runtime:
        raise SystemExit("Protocol runtime must not import the database implementation")
print("Rust dependency boundaries verified")
'
