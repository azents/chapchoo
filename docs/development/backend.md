# Rust Backend

## Quality checks

The Rust workspace contains domain and crypto crates, SQLite/PostgreSQL
persistence, application services, generated RPC, Agent execution components and
the backend/operator executable. Build, run and check the backend on Linux. Its
harness uses Linux-specific filesystem operations. On macOS, use
[the Docker-based Linux builds](linux-delivery.md) for
the backend. The web development servers run on the host.

On Linux, install the pinned toolchain and run its integrated checks:

```sh
rustup toolchain install 1.99.1 --profile minimal --component clippy,rustfmt
bash scripts/check-rust.sh
```

The server and standalone desktop workspaces omit debug information by
default in development and tests, including direct Cargo invocations. This
keeps object files for generated RPC code small and avoids a redundant
post-build strip operation. Debug assertions and incremental compilation
retain their normal settings. To enable full debug information for a
verification run, override the profiles for that command:

```sh
CARGO_PROFILE_DEV_DEBUG=2 CARGO_PROFILE_TEST_DEBUG=2 bash scripts/check-rust.sh
CARGO_PROFILE_TEST_DEBUG=2 cargo test --manifest-path rust/apps/desktop/Cargo.toml --locked
```

Node RPC generation uses the `chapchoo-generate-node` workspace binary and
the pinned protoc executable. It can run independently of the Rust service
and protocol crates. The backend enables the `server-routes` feature of
`chapchoo-rpc` to assemble the public service groups. The desktop app uses
the individual services directly. The workspace checks cover the full server
feature set, including the group integration tests.

`rust/rust-toolchain.toml` is the toolchain authority. The workspace lockfile is
committed; checks deny unsafe code, unhandled lint warnings, production unwraps/
expects and secret-revealing diagnostic formatting. Domain and crypto crates
have explicit dependency boundaries and do not depend on persistence or RPC.
Password hashing uses bounded blocking admission in the application service.
Cancellation retains its permit until the started CPU worker actually completes.

Semantic Rust guidance is indexed by `.claude/rules/rust-conventions.md`.
Mechanical policy lives in the workspace lint tables and `rust/clippy.toml`;
Rustfmt follows the pinned toolchain. The canonical gate also checks rustdoc,
member lint inheritance and compile-only negative/positive policy probes.
Those probes use cached dependencies offline after workspace Clippy and never
execute the intentionally invalid fixture program. Research and the complete
Python/TypeScript disposition are in
`docs/chapchoo/design/rust-conventions-research-2026-11-04.md`.

These primitives do not authorize a server-secret-key change or persist data.
No actual installation secret belongs in source control, test fixtures or logs.

The persistence phase adds real SQLite/PostgreSQL integration tests. The Rust
quality script starts and removes a private Unix-socket PostgreSQL instance when
`initdb` and `pg_ctl` are available. Otherwise explicitly supply
`CHAPCHOO_TEST_POSTGRES_URL` for a disposable test server with schema-creation
permission. Never point this setting at a production database. Tests use isolated
schemas and do not count missing PostgreSQL prerequisites as skipped successes.
CI supplies a fresh PostgreSQL service to each validation job.

## Local backend and operator commands

Supply one database through `CHAPCHOO_SQLITE_PATH` or
`CHAPCHOO_POSTGRES_URL`, plus `CHAPCHOO_SECRET_KEY` containing the original
32-byte root encoded as padded URL-safe base64. Obtain/store the root securely
outside the checkout. There is no automatic generation or replacement.

```sh
cd rust
cargo run --locked -p chapchoo -- prepare
cargo run --locked -p chapchoo -- serve --groups client,admin,control
# Independent choices: serve --groups client; serve --groups admin; serve --groups control
cargo run --locked -p chapchoo -- grant-admin --email existing@example.invalid
```

Preparation explicitly migrates and binds the installation. Normal service startup
only checks readiness and refuses missing/wrong schema or key.
Preparation also initializes display defaults from its machine's IANA time zone
and supported locale (English/en-US for an unsupported locale), and backfills
missing existing-user display values atomically. Set the preparation process's
ordinary environment correctly before its first successful run; subsequent runs
preserve initialized defaults and user choices. Missing existing-user time zones
come from that migration machine, not an administrator-edited default.
Timezone name validation uses bundled data rather than requiring host tzdata.
The selected service union uses `127.0.0.1:50051` by default. Override it with
`--listen` or `CHAPCHOO_LISTEN`. This is plaintext HTTP/2; do not publish it directly.
Deployments require a trusted internal route and an operator-managed TLS gRPC
edge for external callers.

Control-only local compositions own a same-handler memory peer server. Distributed
Control additionally requires paired `--peer-listen`/`--peer-advertise` (or
`CHAPCHOO_PEER_LISTEN`/`CHAPCHOO_PEER_ADVERTISE`) on a distinct restricted-network
listener. PeerRelay is never registered on the public component/client listener.
The operator must enforce network isolation; no peer application credential or
mandatory peer mTLS is introduced.

Bootstrap Provider admission uses `CHAPCHOO_PROVIDER_BOOTSTRAP_CONFIG`, a typed JSON
policy with `serviceAccounts`, `secretKeyProviderIds` and `trustProviderIds`.
Default Helm installation requires only explicit `kubernetesProvider.enabled: true`
beyond the common installation prerequisites: it wires SA identity/audience and
TokenReview permission, not a manually prepared common owner token.
See [Provider authentication](../chapchoo/spec/domain/provider-authentication.md).
See [Computer runtime and Providers](computer-runtime.md) for component commands
and integration prerequisites.

For a deliberately selected protected-credential deployment, the server-side
`provider-credential --provider-id <id> --output-file <new-private-path>` command
loads the existing root key without DB access. Allow that ID in bootstrap policy
and deliver only its protected output to the Provider. Helm automates Secret
issuance when this method is explicitly selected. Never pass the proof/root as
an argument, print it, or supply the root to an external Provider.

## Installation configuration and service lifecycle

Set `CHAPCHOO_SETUP_PROOF` to a separately secured 256-bit unpadded URL-safe
bearer before the first administrator flow. Consumed setup never reopens from
configuration. `grant-admin` acts directly on an existing account using local
database/key authority; it is not a remote RPC.

`CHAPCHOO_GENERAL_WEB_URL` controls issued link destinations (default
`http://localhost:3003`). HTTP accepts loopback hosts only. Remote URLs require
HTTPS. The [independent Node web applications](frontend.md) serve the product
screens.
Optional `CHAPCHOO_SESSION_VALIDITY_DAYS` defaults to 180; optional
`CHAPCHOO_SESSION_ABSOLUTE_DAYS` imposes a positive absolute lifetime cap.
Rotation/previous-token overlap default to 10/5 minutes.
`CHAPCHOO_PASSWORD_WORKERS` bounds active bcrypt jobs (default 4, 1–256).

Email is optional. Configure `CHAPCHOO_SMTP_SENDER` and `CHAPCHOO_SMTP_HOST`.
`CHAPCHOO_SMTP_TLS` defaults to `starttls` (required upgrade, port 587); `implicit`
uses TLS from connection start (port 465). `CHAPCHOO_SMTP_PORT` can explicitly
select another nonzero port. Both modes verify the server certificate and never
downgrade. Optional `CHAPCHOO_SMTP_USERNAME` and `CHAPCHOO_SMTP_PASSWORD` must be
provided together. For an unauthenticated local relay only, explicit
`loopback-plaintext` permits a numeric loopback IP (default port 25), never a
remote host or authentication. SMTP credentials are backend-only runtime inputs.
The former SES variables and AWS credential chain are removed; configure your
SMTP relay instead, including an SES SMTP endpoint if desired. Mail-only flows
fail when SMTP is absent; manual signup/reset grants remain usable.
Email is submitted after commit, without automatic submission retries; failure
does not compensate state and provider acceptance is not mailbox delivery.

SIGINT/SIGTERM stops admission and drains all selected backend tasks. Combined
groups form one failure unit. Startup has a 60-second budget; shutdown has
20 seconds for graceful drain and a further 5 seconds for forced task cleanup.
Liveness is the gRPC health service name `chapchoo.liveness`; readiness checks
the selected business service or empty service and rereads schema/key readiness.
An unhealthy database can leave liveness serving while readiness is not serving.
