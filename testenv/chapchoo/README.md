# Chapchoo test substrate

`@chapchoo/testenv` provides reusable local assembly/process/prerequisite support
through explicit built JavaScript subpath exports. It does not depend on Playwright or app
implementations and does not own product assertions or an E2E command.

- `assembly`: isolated PostgreSQL, backend and web lifecycle, process readiness,
  secondary user fixture seed through public generated RPC, exact
  owned cleanup.
- `processes`: bounded commands, event-driven readiness and owned process groups.
- `config`: explicit child environment allowlist and installed-package prerequisite.
- `seed`: account prerequisites through generated public domain RPC.
- `safety`: randomized fixture identities and secret-safe diagnostics.

From the repository root:

```sh
pnpm --filter @chapchoo/testenv... build
pnpm --filter @chapchoo/testenv test
pnpm --filter @chapchoo/testenv lint
pnpm --filter @chapchoo/testenv typecheck
```

`build` emits JavaScript and declarations to `dist/`; public exports run in plain
Node without Playwright or a TypeScript loader. Support tests also import every
built public export in Node without starting infrastructure.

Executable assemblies require `redis-server` (Redis 7 or later) on the fixture
runner PATH. The split Admin and Client/Control processes share a fresh
loopback broker with persistence disabled, owned by the assembly.

The executable E2E app in `typescript/apps/e2e` supplies its Playwright worker
wrapper and browser scenarios. `Assembly.create()` prepares only owned local
resources; `close()` reaps tracked process groups, stops its private PostgreSQL
and removes its private directory only after cleanup succeeds. No direct product
DB writes, global process scans, credential dumps or mutation retries are used.
Source mode builds the product and independent web listeners. On a local
Mac, those builds use the same serialized Cargo and Webpack caches as
[normal development](../../DEVELOPMENT.md). An enclosing managed build
already holds the lock, so its compiler children reuse the assigned paths.
The test executable goes into the disposable fixture directory and leaves
the developer’s server binary intact. The servers get only their runtime
settings. CI keeps its own cache policy.

An explicit
`CHAPCHOO_E2E_PACKAGE_ROOT` selects an already-extracted source-free bundle and
never falls back to a host build/Node runtime.

Source web mounts are `/app` and `/admin`; package acceptance uses root paths to
prove deployment-neutral artifacts. Required tools and stale/incomplete package
inputs fail honestly, not as skipped tests. Finite readiness/cleanup budgets are
preserved. Support tests remain Docker/server/browser-free; each executable test
app owns its assembled execution and evidence.

Computer acceptance uses the explicit Client/Admin/Control union and independent
web targets. `startComputerProvider()` adds an actual scoped Computer Provider
and a private loopback synthetic Kubernetes HTTP service. Standalone Pod
simulation launches the actual execution-bound Computer Connector, retains
original UID identities and emits terminal deletion observations only after that
owned Connector exits. It creates no cluster, PVC filesystem or CNI; those remain
separate live gates. Setup uses ordinary CLI/RPC, never SQL. Compiler cache is
private to each fixture; secure temporary ancestors remain a host prerequisite.

`Assembly.createDockerIntegration()` starts only native backend/Control services,
not web servers or a browser. `CHAPCHOO_INTEGRATION_BINARY` selects a current-run
executable without a web/Node package or source-build fallback. It requires
explicit real-Docker fixture inputs:
`CHAPCHOO_INTEGRATION_DOCKER_AUTHORIZED=disposable`,
`CHAPCHOO_INTEGRATION_DOCKER_SOCKET` (absolute selected Unix socket), and
`CHAPCHOO_INTEGRATION_DOCKER_IMAGE` (current built Linux image). This is authorization
for disposable test resources, never an inference from an available user socket.
The fixture uses public `dockerode` operations; optional native ssh2/cpu-features
install scripts are disabled because this fixture uses only Unix sockets.
Ambient Docker host/TLS/path overrides are rejected rather than mixed with
explicit fixture credentials. `startDockerProvider()` registers a unique scoped
Provider and supplies no product DB/root settings to its child.

The real-Docker Assembly exposes its own ephemeral Client/Control listener on
all interfaces so the already-configured bridge can reach it. The default
container route uses that bridge's gateway; an explicit
`CHAPCHOO_INTEGRATION_DOCKER_CONTROL_HOST` can name another already-reachable host (for
example an authorized Desktop fixture). It neither publishes guest ports nor
creates networks, host networking or tunnels. Ordinary Assemblies keep loopback
listeners. Use a disposable trusted host/network; this is not production wiring.

### Real RustFS attachment storage

Run `bash testenv/chapchoo/run-rustfs-attachments.sh` from the repository root
on an authorized disposable Docker daemon that can bind mount the runtime's
temporary directory. The runner uses a fresh volume and test credentials,
publishes no ports, and drops capabilities. It signs an IP-address certificate
with a fixture-only CA and trusts that CA only in the test client. The real
Chapchoo S3 adapter uploads a PNG and a multipart file over HTTPS, then verifies
the exact original and preview versions and their retirement. The script
removes only its own named containers and volume. It tests the storage
adapter with TLS verification, not the deployment entry point, Connector
delivery, or Codex.

For the browser-free Hosted pickup, select the current `backend` image and
the authorized local Unix socket as described for Docker integration above,
then run `bash testenv/chapchoo/run-hosted-attachment-pickup.sh`. It uses the
backend binary from that image, a fresh TLS RustFS bucket published only on
an ephemeral loopback port, and a derivative fixture image with the repo's
modeled App Server. Only the test backend receives storage credentials and the
fixture CA. Upload alone leaves the Computer stopped; attached Send wakes it
on the ordinary queue path. The test reads the saved-volume files in submit
order and checks one ordinary User receipt, unchanged text, and exact Send
recovery. The modeled App Server then calls the built-in `send` tool with an
image and checks for an ordinary Agent receipt after User in the same
conversation. This does not qualify stock Codex sandbox access or provider
fault settlement.

Native support observes exact full IDs and the original volume, provides bounded
non-root marker IO via SDK exec, and allocates unrelated labeled canaries.
Product lifecycle assertions stay in the browser-free integration app, while
browser E2E retains the existing UI coverage. Cleanup never prunes or force
removes product resources. Only Control/Provider owns native product cleanup;
unknown effects or failed product cleanup fail teardown and retain diagnostic
responsibility. Canary cleanup is separately scoped and checked.
