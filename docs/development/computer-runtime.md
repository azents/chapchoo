# Computer Runtime and Providers

See [local backend setup](backend.md#local-backend-and-operator-commands) for
database preparation, service groups and Control listener settings.

## Standalone and independent components

`serve --standalone-docker` explicitly selects in-process Docker composition.
It defaults to Provider-bound internal Trust without a credential file.
Native image/daemon/outbound Control prerequisites remain required; Provider ID
and name default to `standalone-docker` and `Standalone Docker`. Explicit bootstrap
policy can prohibit Trust. Public TCP never receives this internal privilege.
This is not Docker Provider Helm deployment support.

Computer components run independently from the backend:

- `chapchoo computer-provider` requires `CHAPCHOO_CONTROL_ENDPOINT`,
  `CHAPCHOO_PROVIDER_ID`, `CHAPCHOO_PROVIDER_NAME`,
  `CHAPCHOO_PROVIDER_AUTH_METHOD`, `CHAPCHOO_PROVIDER_AUTH_FILE`, `CHAPCHOO_KUBERNETES_NAMESPACE`,
  `CHAPCHOO_COMPUTER_IMAGE`, and `CHAPCHOO_COMPUTER_SERVICE_ACCOUNT`.
  Select either `--in-cluster` or `--kubeconfig <explicit-file>` (also
  `CHAPCHOO_KUBECONFIG`); there is no implicit current-cluster selection.
  Authentication method is `service-account`, `secret-key` or `random-token`;
  its absolute bounded credential file is reread for reauthentication. The
  installation root remains server-side. Kubernetes credentials must have only the
  designated namespace's managed Pod/PVC/Secret permissions, with Pod watch for
  termination evidence. Never provision production credentials for tests.
- Runtime Computer policy uses `CHAPCHOO_COMPUTER_STORAGE_CLASS`,
  `CHAPCHOO_COMPUTER_STORAGE_REQUEST` (10Gi),
  `CHAPCHOO_COMPUTER_SAVED_MOUNT` (/workspace),
  `CHAPCHOO_COMPUTER_IMAGE_PULL_POLICY` (IfNotPresent), and CPU/memory
  `CHAPCHOO_COMPUTER_CPU_REQUEST` (100m), `CHAPCHOO_COMPUTER_MEMORY_REQUEST`
  (128Mi), `CHAPCHOO_COMPUTER_CPU_LIMIT` (1),
  `CHAPCHOO_COMPUTER_MEMORY_LIMIT` (1Gi). StorageClass omission deliberately
  uses the operator's default class; no class is provisioned by the process.
- `chapchoo docker-provider` requires `CHAPCHOO_CONTROL_ENDPOINT`,
  `CHAPCHOO_PROVIDER_ID`, `CHAPCHOO_PROVIDER_NAME`,
  `CHAPCHOO_PROVIDER_AUTH_METHOD`, `CHAPCHOO_PROVIDER_AUTH_FILE`, and `CHAPCHOO_COMPUTER_IMAGE`. It does not
  load backend DB/root configuration. Default Docker selection uses the
  executing account's CLI environment/context once; it never changes context or
  starts Docker Desktop. Linux workloads require the selected daemon's supported
  architecture, seccomp and CPU/memory enforcement.
  An explicit `--docker-host` / `CHAPCHOO_DOCKER_HOST` selects a complete override:
  optional `CHAPCHOO_DOCKER_TLS`, `CHAPCHOO_DOCKER_TLS_SKIP_VERIFY`,
  `CHAPCHOO_DOCKER_CA_FILE`, paired `CHAPCHOO_DOCKER_CERT_FILE`/
  `CHAPCHOO_DOCKER_KEY_FILE`, and `CHAPCHOO_DOCKER_API_VERSION` do not borrow
  ambient context credentials. Without a pinned API version, startup negotiates
  once. TLS material is captured; SSH keeps one authenticated OpenSSH master
  and requires local `ssh` plus remote `docker system dial-stdio`. Lost SSH
  source cannot reauthenticate under changed account settings; restart the
  Provider explicitly to select new credentials/target.
  TCP configurations requiring `HTTP_PROXY`/`HTTPS_PROXY` are currently rejected
  before direct connection, not silently bypassed; Docker-style `NO_PROXY`
  exclusions and loopback are honored. Unix/SSH do not use these HTTP proxy inputs.
  No proxy credentials are printed.
- Docker workload policy uses `CHAPCHOO_COMPUTER_SAVED_MOUNT` (/workspace),
  `CHAPCHOO_COMPUTER_IMAGE_PULL_POLICY` (IfNotPresent; public images only),
  `CHAPCHOO_DOCKER_NANO_CPUS` (1000000000),
  `CHAPCHOO_DOCKER_MEMORY_BYTES` (1073741824) and optional
  `CHAPCHOO_DOCKER_NETWORK` (existing outbound network; default bridge).
  `CHAPCHOO_CONTAINER_CONTROL_ENDPOINT` overrides only the Container's outbound
  Control target when the Provider's endpoint is not container-reachable.
  The operator owns trusted listeners, network and firewall; the Provider creates
  no tunnel, published port, host-network workaround or network. Its image must
  supply the non-root saved-directory ownership. Existing data is never chowned,
  refilled or replaced. Source fixtures are not real Engine/Mac acceptance;
  see [the native contract](../chapchoo/spec/domain/computer-docker.md).
- `chapchoo computer-connector` requires only its explicit Control endpoint,
  `CHAPCHOO_CONNECTOR_SESSION_ID`, and `CHAPCHOO_CONNECTOR_INITIAL_KEY`,
  supplied by the execution's immutable Kubernetes Secret or Docker container
  configuration. It receives neither
  Provider/owner credentials nor Kubernetes service-account API tokens. The
  Provider issues this initial key under an exact execution; do not manually
  reuse another execution's key or copy its Secret. Retire/revoke the session
  when its execution ends. Raw keys are environment/secret-manager inputs only.

Control runs owned lease and 15-second reconciliation workers. The current
Computer Connector owner reconciles through the current Computer Provider owner;
the Provider owner handles pre-bootstrap/absent-Connector work. Supported-client
fixtures exercise automatic create/stop/start/restart/restoration/delete through
real local streams and peer delivery. These tests are not browser or live
Kubernetes release-gate evidence. Do not deploy or provision a cluster merely to
run the offline suites.

The Docker Provider respects the selected CLI context/socket and keeps host
behavior portable so it can naturally be built on Mac later. This effort adds
no Mac-only build workflow, archive or distribution, and real-Mac validation is
not its completion gate. It never installs or launches Docker Desktop. A future
claim of a tested Desktop or remote SSH/TCP/TLS combination still needs explicit
real-target evidence; Linux socket results do not imply those results.

## Ownership metadata

Kubernetes uses `chapchoo.com/provider`, `chapchoo.com/computer`, and
`chapchoo.com/execution` annotations. Docker uses the corresponding
`com.chapchoo.provider`, `com.chapchoo.computer`, and
`com.chapchoo.execution` labels. Existing Providers are expected to find the
exact keys and values associated with the recorded resources.

A namespace cutover on an existing installation requires an inventory of
managed resources and their recorded identities before a rollout. Kubernetes
annotations can be updated in place while preserving resource UIDs and volume
bindings. Docker volume and container labels are immutable, so an existing
Docker installation requires a data-preserving migration of both the native
resources and their persisted identities before changing the Provider. Keep the
previous Provider build in use until its existing resources have a verified
cutover. Fresh installations create resources with the current keys.

### Check Kubernetes ownership before the cutover

`python3 scripts/check_kubernetes_ownership.py allocations.json observations.json`
compares **two local exports**. It does not discover resources, connect to a
database or cluster, patch objects, or declare the installation ready. Collect
both exports for the same installation and Provider during a separately
authorized maintenance window. Reconcile the inventory count with the source
database; omitting the same object from both exports is not detectable.

Each file contains a JSON array keyed by Kubernetes `kind`, `namespace`, and
`name`. In the allocation export, take `uid` from `computer_resources.resource_uid`
and `computer`, `provider`, `execution` from `allocation_computer_id`,
`allocation_provider_id`, `allocation_execution_id`. Do not substitute the
current Computer or Provider ID. Map `POD`, `PVC`, and `BOOTSTRAP_SECRET` to
`Pod`, `PersistentVolumeClaim`, and `Secret`. A PVC has `execution: null`.

For each exact address, record an authorized metadata-only read. For a 200
response supply `status: 200`, `uid`, `annotations` (only the ownership keys),
`deletionTimestamp` (`null` if absent), and the boolean `hasOwnerReferences`
(whether `metadata.ownerReferences` is nonempty). For a non-200 response
supply only the native address and integer HTTP status.
Never export bootstrap data, Secret bodies, tokens, or the full annotations map.
Record an actual 404 as `status: 404`; a timeout, denied read, or skipped item
is not a 404. Keep the files private.

Exit 0 means every **supplied** allocation was observed with its canonical
keys and original UID. Exit 1 means a valid inventory needs attention (including
an empty inventory); exit 2 rejects malformed input. `needs-conversion` means
that only the prior namespace matched the full recorded witness. A different
UID, a partial or conflicting witness, deletion in progress, or an unexpected
owner reference is **not** a conversion candidate. `observed-absent` is not
permission to recreate storage, replay an operation or delete a database row.

Any authorized conversion must re-read the original and guard the change by
its UID and current resource version. Re-read and repeat the comparison after
conversion; verify the original PVC binding independently. Do not give the
long-running Provider patch permission or teach it to accept old annotations.

## Docker integration checks

The browser-free Docker integration job requires a disposable authorized Engine,
not merely a CLI. It uses the same run's native binary artifact for actual
backend/Control/Provider and the Computer image, without web servers or Chromium.
The existing four browser E2E journeys remain unchanged. Run
`pnpm --filter @chapchoo/integration test:integration` with
`CHAPCHOO_INTEGRATION_DOCKER_AUTHORIZED=disposable`, an absolute
`CHAPCHOO_INTEGRATION_DOCKER_SOCKET`, and `CHAPCHOO_INTEGRATION_DOCKER_IMAGE`
naming the current built Linux image. `CHAPCHOO_INTEGRATION_BINARY` selects an
explicit built executable without source-build fallback. Keep ambient Docker
transport variables unset. The default existing bridge gateway must reach the
fixture Control listener; optional `CHAPCHOO_INTEGRATION_DOCKER_CONTROL_HOST`
selects an already-reachable host. No networks, guest ports or tunnels are
created by the Provider. Missing required inputs fail rather than skip. See
[the native owner](../../typescript/apps/integration/README.md) for evidence boundaries.

The Docker supported-SDK/real-Control fixture checks allocation ACK order,
normal stop/start/restart/delete, original-volume retention, source replacement
before ACK and unknown Start across stream reconnect. A separate explicit local
OpenSSH fixture uses disposable keys and an unprivileged inetd-mode server:
`cargo test --locked -p chapchoo-docker --features ssh-fixture` from `rust/`.
It requires `ssh`, `sshd`, `ssh-keygen` and `id` on PATH and fails for missing
prerequisites. It changes no account SSH configuration or system daemon. This
proves mux policy/lifetime, not remote Engine or Mac/Desktop compatibility.

## Credential lifetimes and timing

Provider operational keys have fixed 15-minute validity with reauthentication
from five minutes, retaining at most five minutes of prior-key overlap capped
by original expiry. Failed verification never extends authority. Connector key
policy remains separate. The common owner-bearer config/RPC has no compatibility
alias; schema preparation invalidates old Provider keys without deleting native
identity or Connector credential data.

Control/Connector policy is runtime-configurable: `CHAPCHOO_CONTROL_VALIDITY_MS` and
`CHAPCHOO_COMPONENT_VALIDITY_MS` default to 60000,
`CHAPCHOO_CONTROL_HEARTBEAT_MS` to 20000,
`CHAPCHOO_COMPONENT_KEY_VALIDITY_MS` to 86400000,
`CHAPCHOO_COMPONENT_KEY_REFRESH_MS` to 43200000,
`CHAPCHOO_COMPONENT_KEY_OVERLAP_MS` to 300000, and
`CHAPCHOO_START_DELAYED_MS` to 300000. Invalid timing/overlap combinations fail
before admission. Schema preparation includes the durable Prepare admission
fence; it remains distinct from actual first-start dispatch timing.
