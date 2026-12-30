# Repository Tooling

```sh
uvx pre-commit install
bash scripts/install-apple-hook.sh
uvx pre-commit run --all-files
uv run --project .codex python -m unittest discover -s .codex/hooks -p '*_test.py'
python -m unittest scripts.tests.test_validate_docs
python scripts/validate_docs.py
for skill in .claude/skills/*; do
  uv run --locked --project .codex python .claude/skills/skill-creator/scripts/quick_validate.py "$skill"
done
uv run --locked --project .codex --with 'pytest==9.1.1' python -m pytest .claude/skills/skill-creator/scripts -q
```

Run relevant local tests before committing and verify the results. Pre-commit
runs static checks only. TypeScript lint selects only the lint tasks, since
the full lint and typecheck graphs can build dependencies and generate code.
Use the full frontend commands for local frontend validation.

CI runs the full Rust and frontend checks in their dedicated jobs. Repository
checks run the remaining static hooks and explicitly test RPC compatibility,
build caches, snapshots, packaging, deployment, documentation and CI tooling.
For local contract checks, run the relevant commands directly.

```sh
bash scripts/check-rpc.sh
python -m unittest scripts.tests.test_build_cache
python -m unittest scripts.tests.test_snapshot scripts.tests.test_package_linux
uv run --locked --project .codex python scripts/check-chart.py
python -m unittest scripts.tests.test_setup_proof
python -m unittest scripts.tests.test_ci_structure scripts.tests.test_build_artifacts
```

## Local Apple checks

On a Mac, run `bash scripts/install-apple-hook.sh` once for the repository.
The installer leaves any existing custom hook intact. Use Python 3.11 or
later, Xcode with the iOS runtime, zstd and the repository toolchains.
Push the checked-out branch from a clean worktree and fetch the remote's
main branch first. The hook checks all updated branch ranges, including
deletions and both names of a rename. New branches use the merge base
with main. A failed check stops the push. A repeat push can reuse the last
success for that commit, selected commands and Xcode in that worktree.

- Chat and server entry UI changes run their own simulator journeys plus
  all unit tests. Shared app or generation inputs select the complete suite.
- Desktop changes run formatting, Clippy, native tests and the managed
  replies and approvals fixture. Relay changes select the Apple SDK probe.
- The Linux PR jobs cover portable code, browser behavior and the Apple
  test inventory. On main, CI allocates one Xcode runner for the
  complete iOS simulator plan followed by macOS quality, relay and native
  tests. Desktop checks share the checkout and Cargo cache. Independent
  checks continue after a failure, and the combined result is required.
  Local hooks cannot certify results on another contributor's machine.
  Request a manual iOS workflow when a contributor has no Mac.

### Where to test

Keep portable decisions in workspace crates, web tests or portable Swift
libraries. Use native tests for Apple SDK integration and XCTest for
observable device behavior. The baseline in `scripts/apple-test-scope.json`
records existing coverage, including legacy app-hosted logic. New files
need a reason. Raising a file's test count or non-comment line allowance
requires a changed reason explaining the Apple dependency. Run
`python3 scripts/apple_tests.py check origin/main` before committing.
The workflow warns on a chat journey over three minutes, another UI case
over 30 seconds or a desktop test suite over one minute excluding compilation.
Investigate warnings before extending a journey. Preserve failure logs and
fix the cause before another run.

Each inherited skill's companion scripts and references are preserved. Service
examples inside those skills are not runnable unless the referenced package and
infrastructure exist. Audit checkpoints start fresh; no Azents audit state is
inherited.

The Claude startup hook installs pre-commit. Codex hooks load path-scoped rules.
The optional upstream Claude marketplace plugin is not required or enabled.

Empty layout directories do not select a backend framework, runtime protocol,
cloud provider, or local adapter architecture.
