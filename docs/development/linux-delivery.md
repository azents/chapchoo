# Linux Packaging and Deployment Validation

## Validate installed artifacts

The source-free Linux bundle contains the executable, matching official Node,
both standalone applications and static assets. It needs no host Node/pnpm/Turbo.
See [the delivery Spec](../chapchoo/spec/domain/account-delivery.md),
[independent image commands](../../images/chapchoo/README.md), and
[chart prerequisites](../../infra/charts/chapchoo/README.md). Assembly consumes explicit
built inputs and rejects overwrites; it does not build or download dependencies.

```sh
python3 -m unittest scripts.tests.test_package_linux
uv run --locked --project .codex python scripts/check-chart.py
python3 scripts/test-installed-linux.py --root /absolute/extracted/chapchoo-linux-x86_64 --architecture x86_64
python3 scripts/test-container-images.py --backend local-backend:tag --general local-general:tag --admin local-admin:tag
```

Native x86-64/ARM64 CI uses the fixed Bookworm release builder, architecture-matched
standalone outputs/Node, bundle lifecycle checks and the same four PostgreSQL
browser journeys. The image check owns only its ephemeral Docker containers and
network. Neither command authorizes cluster deployment. Live Helm/Argo acceptance
still requires explicit environment, exposure, data/Secret and full-sync scope.

## Build and package in Docker

Separate CI build jobs produce the target's release binary and complete Next
standalone/static/public outputs. Image and tarball packaging reuse those exact
same-run outputs. Docker image assembly does not run Next, pnpm or Cargo.

For local Mac/Linux Docker development, one script runs the target builds in
pinned Linux builder containers, then packages their outputs. Mac node_modules
never enter Linux images; Apple Silicon defaults to Linux ARM64.

```sh
bash scripts/build-images.sh
# Or package outputs produced by a separate native build:
export WEB_ARTIFACTS=/absolute/build-artifacts/web
export BINARY_ARTIFACTS=/absolute/build-artifacts/binary
docker buildx bake --allow "fs.read=$WEB_ARTIFACTS" --allow "fs.read=$BINARY_ARTIFACTS" \
  -f images/chapchoo/ci-bake.hcl
python3 -m unittest scripts.tests.test_ci_structure scripts.tests.test_build_artifacts
```

No images are pushed by this command. Standard CI still verifies both native
architectures, archive checksums, SQLite/PostgreSQL journeys and runtime images.
Cold and cache-restored timing are separate measurements, not coverage modes.
