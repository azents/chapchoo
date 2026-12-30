# Development

Run commands from the repository root unless a guide specifies a working directory.
See the [project README](README.md#development-start) for shared prerequisites.

## Rust backend

- [Backend setup, configuration, and checks](docs/development/backend.md)
- [Computer runtime, Docker and Kubernetes Providers](docs/development/computer-runtime.md)
- [RPC client generation and service ownership](docs/development/rpc.md)

## Frontend

- [General and Admin web apps, Storybook, and browser checks](docs/development/frontend.md)

## Desktop (macOS)

- [Tauri development, packaging, and verification](docs/development/desktop.md)

## iOS

- [SwiftUI development, quality checks, and release artifacts](docs/development/ios.md)

## Installed Linux and deployment validation

- [Linux builds, container images, and deployment verification](docs/development/linux-delivery.md)
- [Hosted attachment acceptance on Kubernetes](docs/development/hosted-attachment-testing.md)

## Repository tooling

- [Commit hooks, documentation validation, and skill checks](docs/development/repository-tooling.md)

## Local build reuse

On macOS the Rust and RPC checks and desktop packaging share a build lock
and compiler cache. With `zstd`, the root pnpm checks and builds and iOS
build and test commands also use this lock. The local defaults are two
compiler jobs and one test worker. Commands run with nice level 15 and a
utility QoS ceiling. Leave off the extra `taskpolicy -b` when calling the
wrapper since it also throttles compiler metadata reads.
For a server build from the repo root,
use the same wrapper with the pinned Rust toolchain:

```sh
(cd rust && python3 ../scripts/build_cache.py cargo cargo build --locked -p chapchoo --bin chapchoo --timings)
(cd rust && python3 ../scripts/build_cache.py cargo cargo clippy --locked --workspace --all-targets --timings -- -D warnings)
(cd rust && python3 ../scripts/build_cache.py cargo cargo test --locked --manifest-path apps/desktop/Cargo.toml --timings)
python3 scripts/build_inventory.py
```

The inventory counts compiler state in the checkout's Git worktrees, Xcode
DerivedData, Chapchoo temporary directories and the shared store in
`~/Library/Caches/chapchoo-build-v1` on macOS or `~/.cache/chapchoo-build-v1`
on Linux. It recognizes custom Xcode build directories up to two levels under
`swift/.build` by their compiler directories. It also counts simulator builds
and RPC generator output in temporary Chapchoo runs, including runs under
`work/`. The full inventory adds Swift package mirrors and checkouts in
`swift/.tools` and those temporary runs. Normal build summaries skip this
dependency scan. To include separate clones, list one
absolute checkout or bare repository path per line in
`~/.config/chapchoo-build/roots`. Register custom Cargo target directories
the same way in `~/.config/chapchoo-build/targets`. If a target links to
a separate object store, list that directory in
`~/.config/chapchoo-build/cargo-objects`. The inventory counts registered
stores including orphaned objects and does not follow project symlinks.
The optional `--check`
flag exits nonzero above the 1 GB target. Installed tools, other dependency sources,
distribution artifacts and diagnostics are separate from compiler caches.

Managed Cargo and web commands set `RUSTUP_TOOLCHAIN` from
`rust/rust-toolchain.toml` for child processes, even when invoked outside
`rust/`. The cache relies on the pinned Cargo output layout to isolate local
units when switching worktrees. The parent shell keeps its toolchain setting.

Cargo uses one stable build directory per repository and architecture.
Worktrees share external dependencies. Switching moves local package
fingerprints, compiled outputs and build scripts out of Cargo's view and
discards incremental queries. Returning to the previous worktree can reuse
its own outputs after Cargo validates them. Recreating the worktree, restoring
backdated inputs or interrupting a switch invalidates that reuse. There is
room for at most one inactive worktree within the same Cargo budget.
When total usage exceeds the target, the manager removes stale Cargo units
first. It keeps recently used units for up to a day, with a 4 GB safety
limit across managed Cargo directories to contain growth during heavy use.
Above the target, macOS batches filesystem compression of compiler outputs
including Rust metadata, static libraries, test binaries and linked examples.
Each batch holds at most 32 files and 32 MB of input. A larger file runs
alone. Cargo can use those files directly.
The manager checks content and permissions before replacing a file, preserves
timestamps and skips shared inodes. On volumes without filesystem compression,
zstd can compact libraries for restoration before Cargo checks fingerprints.
Damaged streams become cache misses. When the working set still exceeds the
limit, the manager drops the inactive worktree, then incremental query caches
by age. Server builds, workspace tests and desktop tests can each use a
different local library variant. Per profile, the three most recently used
variants of each Chapchoo library keep dependency priority. Older variants
compete with test executables by last use, ahead of other binaries and
dependencies in the eviction order.
Final products in the project's
target directory are preserved. Interrupted builds also run cleanup when
control returns to the wrapper.
The iOS RPC generators use one SwiftPM workspace per repository and host
architecture. The local build lock protects the staged package inputs and
compiled tools. SwiftPM still validates the pinned dependencies on each run.
Managed iOS builds also share one Xcode package directory per repository
and host architecture. Xcode manages these pinned dependencies. They count
toward shared disk use and are excluded from compiler eviction. Unmanaged
builds and CI retain their own package directories. Xcode snapshots stay
checkout-specific and `ios.sh generate` leaves them alone.
The SwiftPM workspace, Turbo entries, Webpack packs and compressed snapshots
share a separate 1 GB ceiling. The workspace is evicted as a unit under
pressure. A large independent checkout cannot flush all shared caches.
The combined inventory can exceed the target and reports this explicitly.

The manager leaves independent build directories untouched. Direct tools
and explicit target directories can create additional caches and run outside
the lock. Check the largest paths in the inventory when diagnosing growth.

The wrapper reports the workload, lock waits, command time, overhead, sampled
peak and retained storage, system load and available Cargo timing counts.
It lists the three longest Cargo units taking at least one second. These
wall times can overlap and include periods when the process is suspended.
The retained total includes a breakdown by shared and independent storage.
The workspace checks also record Clippy, docs and test phase durations. The last
100 summaries are in `~/Library/Caches/chapchoo-build-v1/history.log`.
It reports long waits after ten seconds and slow commands at three minutes
for lint or five minutes for builds. Use the same command with an empty
cache, after a local source edit, then without changes. Compare fresh and
total Cargo units as well as wall time. Repeat from another worktree to
check dependency reuse. Avoid clearing an active cache for a benchmark.
