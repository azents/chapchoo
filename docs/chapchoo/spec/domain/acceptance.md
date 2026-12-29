---
title: "Verification layers and release evidence"
---

# Verification layers and release evidence

Each test layer establishes a specific owned contract. Synthetic SDK bytes, real Engine acceptance, browser journeys and live cluster rollout are different evidence.

## Verification boundary

Local source verification covers safe assembly and offline chart contracts,
SQLite/PostgreSQL domain/RPC checks and four assembled PostgreSQL/browser journeys
(three account/team and one Computer owner/operator). App Storybooks/component
checks cover detailed copy/status/mobile behavior. The Computer fixture runs
actual processes over synthetic supported-client HTTP, not a real Kubernetes
cluster. New image/native-architecture acceptance belongs to exact-head CI and
must be reported separately rather than inferred from source checks. Lower Rust
lifecycle tests include partial startup, foreign listener isolation and
resistant-descendant cleanup.
A separate `@chapchoo/e2e test:conversation` lane requires explicit disposable
Docker inputs and composes production web listeners with actual backend,
Provider, Connector and the official ACP adapter. An execution-owned deterministic
app-server executable is selected through the existing-CLI capability. Its fixed
synthetic login/output/request never calls a model. The representative journey
checks the effective `send` catalog on New and exact Resume, and calls `send`
through the official SDK and real MCP/RPC boundaries. It adds and updates a plan
on the same Work, observes a qualified automatic follow-up without a user receipt,
and accepts a fresh reply to the work question before publishing the result and
removing the summary. Native/final output is not published automatically. Actual
full records retain the captured internal follow-up input, native utterances,
tool inputs/results and the explicit typed native answer. Browser reentry
checks server-rendered summary and receipt HTML independently of hydration.
The same journey also holds an unanswered message before any `send`, observes
no summary, and verifies that a normal ending leads to the reply objective and
a direct Agent receipt without a plan or extra User receipt.
Focused app component tests own receipt-reader races, full-record presentation,
scoped primary colors, locales and responsive layout rather than duplicating the
assembled journey. Missing
native prerequisites fail. This is deterministic assembled-plumbing coverage,
not authenticated Codex/model or general compatibility acceptance. Default
browser scenarios and browser-free native integration remain separate owners.
The same journey invokes the shipped restore relay during live Work and verifies
the complete amended tasks from the real Connector lookup. A separate isolated
native fixture uses released Codex and ACP with the managed hook and a synthetic
model endpoint. It verifies same-turn application before the next inference,
confirmed absence, failure, timeout, and Stop without a next inference. Neither
fixture is authenticated live-model acceptance.
Both-engine queue tests own orphan-consumer expiry, no resurrection, manual
replacement identity and successful-receipt versus deleted-row closure. Integrated
RPC tests cover processor return/error/panic, while Connector MCP tests own
pre-Submit receipt ordering, report-ACK loss and actual-owner isolation. Those
contracts do not establish successful real model-side use.
The [conversation acceptance boundaries](../../notes/chat-261108-implementation-acceptance.md)
separate implemented owned contracts, deterministic/native evidence and the
remaining authenticated CLI, architecture/ABI, CI and review gates. Fixture
success alone does not mark the approved snapshot implemented. In particular,
[server-tools acceptance](server-tools.md#native-provision-and-verification)
distinguishes real empty native New/restore rejection, controlled exact Resume
and intentional SDK publication from successful real persisted-context restore
and real model-side tool use.
Web-core separately owns the actual logout-response HTTP/browser integration.
Browser delayed-cookie arrival semantics are dependency behavior and are not a
product acceptance scenario.

General CI assembles archives and verifies native images from the same run's
architecture-matched outputs. The independent-image smoke checks cover
root/prefixed startup, runtime isolation, static assets, private RPC and
shutdown. On x86-64, image checks run in `docker-integration`, in parallel
with archive preparation; on ARM64, they remain with archive preparation.
`browser-e2e` waits for the x86-64 archive and verifies its checksum.
Its matrix runs the four core browser journeys and the two Docker conversation
journeys concurrently. Each uses the bundled
executable, Node and web outputs. The Docker journeys keep independent
assemblies and a container-reachable Control listener; neither browser suite
rebuilds the product. The reporter publishes wall times and named Docker
setup, scenario and teardown durations without native process output.
Each architecture's package waits only for its own web and binary producers.
ARM64 remains a native build/ELF/assembly/image-smoke gate rather than a second
product-test lane. Snapshot checks the exact images it publishes as well.
Workflow configuration is not an executed success; actual exact-head CI results
must be reported separately.

Required macOS CI runs formatting, Clippy and Rustdoc alongside native Rust
and Codex tests. The frontend owner runs the desktop Vite build and browser
smoke tests on each PR. The separate packaging workflow runs on manual dispatch or
when a repository writer requests `/package-macos` on an open PR. When PR CI is
requested, the separate workflow posts one comment explaining how to request a
package. The notice resolves the PR through GitHub and runs independently of CI.
The packaging job builds an Apple
Silicon application with bundled frontend assets and an ad hoc signature.
It checks the ZIP checksum, extracted
bundle identity and icon, ARM64 architecture, and signature before uploading.
The production frontend smoke test checks its heading, system appearance, and
bundled font loading via Vite preview. Native window rendering is a separate
macOS check. See [Desktop development](../../../../DEVELOPMENT.md#desktop-macos).

The `docker-integration` job uses the x86-64 web and binary artifacts
to build and smoke-test the native images, independently of archive preparation.
The browser-free real Docker lifecycle and the owned Kubernetes cluster test
run concurrently from the same smoke-tested backend image.
The lifecycle test itself starts no web servers or Chromium.
`typescript/apps/integration` calls generated public
account/Computer RPC and asserts connected Create, Stop/Start with original data,
successor no-copy including emptied storage, normal Delete and untouched canaries.
Public Docker SDK support supplies only prerequisites/marker IO. Existing browser
and synthetic-Kubernetes coverage stays unchanged. Missing required native
socket/image/route fails, never skips. Safe startup diagnostics distinguish
static native error classification and RPC status without raw source messages.
If Kubernetes Stop fails, acceptance reports whether the request failed,
the state read failed, or observation was blocked or timed out. It reports
only the last known public lifecycle enum values and whether that observation
belonged to the Stop request, without including raw response or error text.

Only this opt-in real-Docker Assembly binds ephemeral Client/Control to all
interfaces so the existing bridge gateway (or explicit host override) can route
the Connector. Ordinary fixtures remain loopback-bound. No guest port, host
networking or tunnel is introduced. Test teardown never force-deletes ambiguous
product work or prunes the daemon. A lost fixture-canary Create response permits
only exact reserved-name/run-label inspection and individually verified cleanup;
unknown Create outcomes remain failed even after observed cleanup. This does not
reconstruct product authority or replay Create/Start. Bounded native evidence is published only for
a passed test; raw guest/bootstrap output remains private.

Separate reusable web and binary build jobs produce architecture-matched
artifacts. The web job builds Next on a native Linux runner and exports validated
standalone/static/public inputs; the binary job uses the pinned Bookworm Rust
build environment. Linux CI and Snapshot use the same Cargo release profile at
optimization level 1. On-demand macOS artifacts keep the macOS release profile.
Same-run artifact transfer preserves hidden Next files and symlinks inside tar
files. Image and archive jobs both consume those outputs.
`images/chapchoo/Dockerfile` is packaging-only: named `binary-artifacts` and
`web-artifacts` contexts are required and it never runs Cargo, Next or pnpm.
`ci-bake.hcl` assembles three independent native images using those contexts.

Local `bash scripts/build-images.sh` first runs the same target builds through
separate Linux builder containers, then packages the outputs. On Apple Silicon
it defaults to Linux ARM64; Mac node_modules never enter Linux artifacts. Local
builder cache mounts are target-scoped. CI Cargo, web compiler/Turbo and packaging
layer caches are separated by their real toolchain/dependency/architecture
inputs. General and Admin export only final image layers to their runtime
cache scopes. This keeps intermediate staging layers out of remote cache
downloads when packaging the same-run artifacts. Snapshot reads those same
scopes. Linux binary jobs reuse the archive only on an exact match for the
architecture and the tracked server build inputs. On an archive miss, CI saves
the exact archive after uploading the binary artifact. CI opts into the
optional compiler-cache save only if the successful job has used less than
13 minutes since its first step; this leaves headroom within the 15-minute
job limit. Snapshot restores caches without saving them and uploads the
binary archive for its own run. Both provision Zstandard in the binary builder
before cache operations so they use the same cache format. Cache restoration
never replaces Rust SQLite/PostgreSQL tests, the browser gate, archive/checksum
checks or Snapshot's image execution checks.

General CI runs repository checks, frontend read-only quality, and frontend
unit/Storybook/component tests as independent jobs alongside Rust quality and
native builds. The `validate` aggregate succeeds only when all three validation
owners succeed; failures, cancellation and skipped owners fail the aggregate.
The frontend test owner explicitly builds shared RPC exports before direct unit
tests rather than relying on the repository hooks or static checks to build them.
The repository-hook step omits only the separately owned quality calls;
generated RPC and other contract hooks still execute. The repository job also
requires a warning-free workspace API documentation build, in parallel with
the Rust job's format, Clippy, workspace tests (including doctests), and
dependency checks. Local commit hooks retain the complete Rust check in one
invocation. Cargo, pre-commit environments, Turbo results and
Next compiler caches are reused with toolchain/dependency-aware keys; source
verification and actual tests remain required on every full CI execution.
The hosted Rust quality job installs its pinned toolchain into a job-private
Rustup home. Its Cargo cache includes the selected toolchain and runner OS
family, not unrelated toolchains preinstalled on the runner. A cache miss
still runs the same checks.

No live Helm/Argo deployment, external TLS/HTTP2 or live product acceptance is
established yet. Those gates require explicit cluster/namespace, exposure/TLS,
images, PostgreSQL data/retention, existing fixed-key Secret references and Argo
full-sync scope. Requirements/Design implementation state and plan cleanup remain
pending until the complete approved acceptance is achieved.

## Connections

- [Linux artifacts and image assembly](account-delivery.md) — Build owners produce deployment-neutral inputs; packaging validates and assembles those exact artifacts without rebuilding them.
- [Helm and Argo deployment boundaries](deployment.md) — The public chart composes workloads and explicit prerequisites; offline rendering does not prove a live rollout or substrate cleanup.
- [Snapshot publication and downstream handoff](snapshot-publication.md) — A Snapshot publication binds architecture artifacts, image digests and source/run identity. Downstream deployment owns its own activation and data prerequisites.
- [Docker connection, volume and container contracts](computer-docker.md) — The Docker adapter owns one selected source and exact native resources, with uncertainty distinct from absence or confirmed cleanup.
- [Kubernetes resource and retirement contracts](computer-kubernetes.md) — Supported Kubernetes SDK operations validate original resource identities and ordered terminal evidence, without equating a delete response with retirement.
- [General and Admin web ownership](account-web.md) — General and installation Admin are independent server-rendered applications with shared presentation, not interchangeable authority or API surfaces.

## References

- [`.github/workflows/ci.yaml`](../../../../.github/workflows/ci.yaml)
- [`typescript/apps/e2e`](../../../../typescript/apps/e2e)
- [`typescript/apps/integration`](../../../../typescript/apps/integration)
- [`testenv/chapchoo`](../../../../testenv/chapchoo)
