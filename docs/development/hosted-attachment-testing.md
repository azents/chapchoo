# Kubernetes Hosted Attachment Acceptance

Run on a disposable Docker/kind host with `kubectl`, Helm, OpenSSL, Node/pnpm
and an ext4 `/tmp`. Supply a locally loaded
[backend image built from the checkout](linux-delivery.md#build-and-package-in-docker),
a verified RustFS `rc` binary, and a scoped consumer policy for the
test bucket/prefix (`chapchoo` / `attachments/`). The policy must allow the
two scoped connection checks and the exact attachment object operations; use
a fixture policy, not operator credentials. The runner creates and cleans up
its own cluster, TLS storage, and disposable credentials.

```sh
pnpm --filter @chapchoo/rpc-client build
pnpm --filter @chapchoo/testenv build:fixtures
docker build --load -f testenv/chapchoo/fixtures/attachment-pickup.Dockerfile \
  --build-context "fixture-artifacts=$PWD/testenv/chapchoo/dist/fixtures" \
  --build-arg "BACKEND_IMAGE=$BACKEND_IMAGE" -t chapchoo-attachment-fixture .
python3 -u scripts/check-provider-auth-cluster.py \
  --image chapchoo-attachment-fixture --verify-saved-mount \
  --rustfs-cli "$RUSTFS_CLI" --attachment-policy "$ATTACHMENT_POLICY" \
  --verify-split-settings
```

Omit `--verify-split-settings` for the combined workload. The split run first
binds with deployment-owned admission off. It removes that override only in
the disposable installation, waits for rollout, then verifies real denial
and transfer after Admin saves without replacing or restarting any measured
backend Pod. The deterministic App Server exercises the native boundary;
this is not a production rollout or external harness release test.
