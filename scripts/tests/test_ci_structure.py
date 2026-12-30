"""Full-CI ownership and single-build artifact contract checks."""

from __future__ import annotations

import json
import os
import re
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class CiStructureTests(unittest.TestCase):
    def test_rpc_typecheck_waits_for_its_source_generation(self) -> None:
        result = subprocess.run(
            ["pnpm", "exec", "turbo", "run", "typecheck", "--dry=json"],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=True,
        )
        tasks = {task["taskId"]: task for task in json.loads(result.stdout)["tasks"]}
        self.assertIn(
            "@chapchoo/rpc-client#generate",
            tasks["@chapchoo/rpc-client#typecheck"]["dependencies"],
        )

    def test_ci_jobs_and_steps_have_display_names(self) -> None:
        workflows = ROOT / ".github/workflows"
        paths = [workflows / "ci.yaml"]
        paths.extend(
            ROOT / path
            for path in re.findall(
                r"uses: (\./\.github/workflows/\S+)", paths[0].read_text()
            )
        )
        for path in paths:
            jobs = path.read_text().split("\njobs:\n", 1)[1]
            for job in re.split(r"^  [\w-]+:\n", jobs, flags=re.MULTILINE)[1:]:
                with self.subTest(workflow=path.name, job=job.splitlines()[0]):
                    self.assertRegex(job, r"(?m)^    name: \S")
                    for step in re.split(r"^      - ", job, flags=re.MULTILINE)[1:]:
                        self.assertRegex(step, r"(?m)^(?:        )?name: \S")

    def test_ios_ci_reuses_the_build_for_simulator_tests(self) -> None:
        workflow = (ROOT / ".github/workflows/ios.yaml").read_text()
        self.assertEqual(
            re.findall(r"run: bash swift/scripts/ios.sh (\S+)", workflow),
            ["quality", "generate", "ci-build-tests", "ci-run-tests"],
        )
        self.assertIn(
            "IOS_TEST_RUN_DIR: ${{ steps.build.outputs.directory }}", workflow
        )

    def test_rust_and_frontend_checks_have_one_ci_owner(self) -> None:
        workflow = (ROOT / ".github/workflows/ci.yaml").read_text()
        self.assertEqual(
            workflow.count("run: bash scripts/check-rust.sh --tests-only\n"), 1
        )
        self.assertEqual(
            workflow.count("run: bash scripts/check-rust.sh --quality-only\n"), 1
        )
        self.assertIn(
            "SKIP: rust-format,ts-format,ts-lint,ts-design-boundaries", workflow
        )
        frontend = workflow.split("  frontend-quality:", 1)[1].split(
            "  frontend-tests:", 1
        )[0]
        self.assertEqual(
            re.findall(r"^        run: pnpm run (.*)$", frontend, re.MULTILINE),
            ["format:check", "lint", "typecheck"],
        )
        self.assertIn("run: uvx pre-commit run --all-files", workflow)
        self.assertIn("  browser-e2e:\n", workflow)
        self.assertIn("run: pnpm --filter @chapchoo/e2e test:e2e", workflow)
        for command in [
            "pnpm --filter @chapchoo/testenv test",
            "pnpm --filter @chapchoo/ui test:components",
            "pnpm --filter @chapchoo/web-core test:browser",
            "pnpm --filter @chapchoo/web test:components",
            "pnpm --filter @chapchoo/admin-web test:components",
            "pnpm --filter @chapchoo/desktop test",
        ]:
            self.assertIn(command, workflow)
        rust_job = workflow.split("  rust:", 1)[1].split("  repository-checks:", 1)[0]
        self.assertIn('CARGO_PROFILE_DEV_DEBUG: "0"', rust_job)
        self.assertIn('CARGO_PROFILE_TEST_DEBUG: "0"', rust_job)

    def test_commit_hooks_are_static_and_ci_owns_contract_tests(self) -> None:
        hooks = (ROOT / ".pre-commit-config.yaml").read_text()
        self.assertIn("cargo fmt --all -- --check", hooks)
        self.assertNotRegex(
            hooks,
            r"(?m)^ +entry: .*(unittest|--test|check-(rust|rpc|chart)|pnpm run (lint|typecheck))",
        )
        self.assertIn("entry: node typescript/scripts/design-boundaries.mjs", hooks)
        self.assertIn("entry: pnpm exec turbo run lint:fix --only", hooks)
        workflow = (ROOT / ".github/workflows/ci.yaml").read_text()
        repository = workflow.split("  repository-checks:", 1)[1].split(
            "  frontend-quality:", 1
        )[0]
        for command in (
            "bash scripts/check-rpc.sh",
            "python scripts/check-chart.py",
            "scripts.tests.test_build_cache",
            "scripts.tests.test_snapshot",
            "scripts.tests.test_package_linux",
            "scripts.tests.test_setup_proof",
            "scripts.tests.test_validate_docs",
            "scripts.tests.test_ci_structure",
            "scripts.tests.test_build_artifacts",
        ):
            with self.subTest(command=command):
                self.assertEqual(repository.count(command), 1)

    def test_rust_quality_cache_uses_only_the_job_toolchain_inventory(self) -> None:
        workflow = (ROOT / ".github/workflows/ci.yaml").read_text()
        for job, following, mode in (
            ("rust-quality", "rust", "--quality-only"),
            ("rust", "repository-checks", "--tests-only"),
        ):
            section = workflow.split(f"  {job}:\n", 1)[1].split(f"  {following}:\n", 1)[
                0
            ]
            key = "rust-tests" if job == "rust" else job
            steps = [
                f'echo "RUSTUP_HOME=$RUNNER_TEMP/{key}-rustup" >> "$GITHUB_ENV"',
                "uses: dtolnay/rust-toolchain@",
                "uses: Swatinem/rust-cache@",
                f"shared-key: {key}\n",
                f"run: bash scripts/check-rust.sh {mode}\n",
            ]
            offsets = [section.index(step) for step in steps]
            self.assertEqual(offsets, sorted(offsets))
            self.assertIn("env-vars: ImageOS", section)
            self.assertNotIn("add-rust-environment-hash-key: false", section)
            self.assertNotIn("continue-on-error:", section)
            self.assertNotIn("needs:", section)
            self.assertIn(f"timeout-minutes: {25 if job == 'rust' else 15}", section)

    def test_documentation_and_lint_run_together_outside_the_rpc_build(self) -> None:
        workflow = (ROOT / ".github/workflows/ci.yaml").read_text()
        repository_job = workflow.split("  repository-checks:", 1)[1].split(
            "  frontend-quality:", 1
        )[0]
        self.assertIn("run: uvx pre-commit run --all-files", repository_job)
        self.assertNotIn("bash scripts/check-rust.sh", repository_job)
        self.assertNotIn("continue-on-error:", repository_job)
        self.assertIn("timeout-minutes: 15", repository_job)
        gate = (ROOT / "scripts/check-rust.sh").read_text()
        quality = gate.split('if [[ "$mode" != --tests-only ]]; then', 1)[1].split(
            'if [[ "$mode" == --quality-only ]]; then', 1
        )[0]
        self.assertIn("cargo clippy", quality)
        self.assertIn("  check_docs\n", quality)
        self.assertIn("--document-private-items", gate)

    def test_native_build_exports_outputs_to_one_downstream_browser_gate(self) -> None:
        workflow = (ROOT / ".github/workflows/linux-package.yaml").read_text()
        for required in [
            "architecture:\n        required: true",
            "scripts/package-linux.py",
            'test "$(uname -m)" = "$EXPECTED_ARCH"',
            "workflow_call:",
        ]:
            self.assertIn(required, workflow)
        self.assertNotIn("test:e2e", workflow)
        self.assertNotIn("test-installed-linux.py", workflow)
        self.assertIn(
            "if: inputs.verify-images\n"
            "        uses: ./.github/actions/verify-native-images",
            workflow,
        )
        ci = (ROOT / ".github/workflows/ci.yaml").read_text()
        self.assertIn("uses: ./.github/workflows/linux-package.yaml", ci)
        browser = ci.split("  browser-e2e:", 1)[1]
        self.assertIn("needs: native-build", browser)
        self.assertIn("name: chapchoo-linux-x86_64", browser)
        self.assertIn("sha256sum --check chapchoo-linux-x86_64.tar.gz.sha256", browser)
        self.assertIn("CHAPCHOO_E2E_PACKAGE_ROOT=", browser)
        self.assertEqual(ci.count("run: pnpm --filter @chapchoo/e2e test:e2e"), 1)
        self.assertNotIn("          pnpm run build\n", ci)
        self.assertNotIn("docker build ", workflow)
        self.assertNotIn("turbo run build", workflow)
        self.assertIn('web-artifacts/general/standalone"', workflow)
        self.assertIn('web-artifacts/admin/standalone"', workflow)
        self.assertNotIn("needs:", workflow)
        self.assertNotIn("uses: docker/bake-action@", workflow)
        self.assertNotIn("push: true", workflow)

    def test_native_image_action_bakes_and_checks_all_existing_targets(self) -> None:
        action = (ROOT / ".github/actions/verify-native-images/action.yaml").read_text()
        self.assertLess(
            action.index("docker/bake-action@"),
            action.index("test-container-images.py"),
        )
        self.assertIn("source: .\n        files: images/chapchoo/ci-bake.hcl", action)
        for artifact in ("web-artifacts", "binary-artifacts"):
            self.assertIn(f"fs.read=${{{{ inputs.{artifact} }}}}", action)
        for image in ("backend", "general", "admin"):
            self.assertIn(f"--{image} chapchoo-package-{image}:ci", action)
        self.assertNotIn("continue-on-error:", action)
        self.assertNotIn("push:", action)
        snapshot = (ROOT / ".github/workflows/snapshot.yaml").read_text()
        self.assertIn(
            "source: .\n          files: images/chapchoo/ci-bake.hcl", snapshot
        )
        self.assertIn("fs.read=${{ runner.temp }}/web-artifacts", snapshot)
        self.assertIn("fs.read=${{ runner.temp }}/binary-artifacts", snapshot)

    def test_root_workspace_owns_shared_testenv_and_builder_inputs(self) -> None:
        workspace = (ROOT / "pnpm-workspace.yaml").read_text()
        for path in ["typescript/apps/*", "typescript/packages/*", "testenv/chapchoo"]:
            self.assertIn(path, workspace)
        for filename in ["ci.yaml", "build-web.yaml"]:
            workflow = (ROOT / ".github/workflows" / filename).read_text()
            self.assertIn("package_json_file: package.json", workflow)
            self.assertIn("cache-dependency-path: pnpm-lock.yaml", workflow)
        builder = (ROOT / "images/chapchoo/web-build.Dockerfile").read_text()
        self.assertIn("COPY testenv/chapchoo ./testenv/chapchoo", builder)
        self.assertIn(
            "COPY package.json pnpm-workspace.yaml pnpm-lock.yaml turbo.json ./",
            builder,
        )
        hooks = (ROOT / ".pre-commit-config.yaml").read_text()
        self.assertIn("testenv/chapchoo/", hooks)

    def test_bake_targets_share_builder_outputs_without_publishing(self) -> None:
        result = subprocess.run(
            [
                "docker",
                "buildx",
                "bake",
                "-f",
                "images/chapchoo/ci-bake.hcl",
                "--print",
            ],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=True,
        )
        targets = json.loads(result.stdout)["target"]
        self.assertEqual(set(targets), {"backend", "general-web", "admin-web"})
        for name in ["backend", "general-web", "admin-web"]:
            self.assertEqual(targets[name]["target"], name)
            self.assertEqual(targets[name]["output"][0]["type"], "docker")
        dockerfile = (ROOT / "images/chapchoo/Dockerfile").read_text()
        self.assertIn("COPY --from=binary-artifacts", dockerfile)
        self.assertIn("COPY --from=web-artifacts", dockerfile)
        self.assertNotIn("cargo build", dockerfile)
        self.assertNotIn("pnpm", dockerfile)
        self.assertNotIn("COPY typescript", dockerfile)
        self.assertEqual(
            set(targets["general-web"]["contexts"]),
            {"binary-artifacts", "web-artifacts"},
        )

    def test_new_actions_are_immutable_and_cache_has_architecture_scope(self) -> None:
        for path in [
            ".github/workflows/ci.yaml",
            ".github/workflows/linux-package.yaml",
            ".github/workflows/build-web.yaml",
            ".github/workflows/build-binary.yaml",
            ".github/workflows/build-desktop.yaml",
            ".github/workflows/ios.yaml",
            ".github/workflows/snapshot.yaml",
            ".github/actions/verify-native-images/action.yaml",
        ]:
            content = (ROOT / path).read_text()
            for action in re.findall(r"uses: ([^\s]+)", content):
                if (
                    action.startswith("./.github/workflows/")
                    or action == "./.github/actions/verify-native-images"
                ):
                    continue
                self.assertRegex(action, r"^[^@]+@[0-9a-f]{40}$")
        native = (ROOT / ".github/actions/verify-native-images/action.yaml").read_text()
        self.assertEqual(native.count("cache-to=type=gha,scope="), 3)
        for line in native.splitlines():
            if "cache-to=" in line or "cache-from=" in line:
                self.assertIn("${{ inputs.architecture }}", line)

    def test_snapshot_reads_the_native_image_cache_scopes_written_by_ci(self) -> None:
        native = (ROOT / ".github/actions/verify-native-images/action.yaml").read_text()
        snapshot = (ROOT / ".github/workflows/snapshot.yaml").read_text()
        exports = {
            line.strip().split(",mode=")[0].replace(".cache-to=", ".cache-from=")
            for line in native.splitlines()
            if ".cache-to=" in line
        }
        for reader in (native, snapshot):
            imports = {
                line.strip().replace("matrix.machine", "inputs.architecture")
                for line in reader.splitlines()
                if ".cache-from=" in line
            }
            self.assertEqual(imports, exports)

    def test_local_mac_wrapper_builds_linux_before_packaging(self) -> None:
        script = (ROOT / "scripts/build-images.sh").read_text()
        self.assertLess(
            script.index("scripts/build-web.sh"), script.index("docker buildx bake")
        )
        self.assertLess(
            script.index("scripts/build-binary.sh"), script.index("docker buildx bake")
        )
        for filename in ["build-web.sh", "build-binary.sh"]:
            text = (ROOT / "scripts" / filename).read_text()
            self.assertIn("aarch64|arm64) architecture=arm64", text)
            self.assertIn('--platform "linux/$architecture"', text)
        web = (ROOT / ".github/workflows/build-web.yaml").read_text()
        self.assertIn("runner.arch", web)
        self.assertIn("hashFiles('pnpm-lock.yaml')", web)
        self.assertIn("pnpm exec turbo run build", web)

    def test_real_docker_integration_has_a_native_owner_and_same_run_binary(
        self,
    ) -> None:
        ci = (ROOT / ".github/workflows/ci.yaml").read_text()
        browser, native = ci.split("  browser-e2e:", 1)[1].split(
            "  docker-integration:", 1
        )
        for required in [
            "needs: [web-x86, binary-x86]",
            "name: binary-build-x86_64",
            "name: web-build-x86_64",
            "binary-artifacts.tar",
            "uses: ./.github/actions/verify-native-images",
            "architecture: x86_64",
            "CHAPCHOO_INTEGRATION_BINARY=",
            "CHAPCHOO_INTEGRATION_DOCKER_AUTHORIZED=disposable",
            "CHAPCHOO_INTEGRATION_DOCKER_SOCKET=/var/run/docker.sock",
            "CHAPCHOO_INTEGRATION_DOCKER_IMAGE=chapchoo-package-backend:ci",
            "pnpm --filter @chapchoo/integration test:integration",
            "python3 scripts/check-provider-auth-cluster.py --image chapchoo-package-backend:ci",
        ]:
            self.assertIn(required, native)
        self.assertIn("pnpm --filter @chapchoo/e2e test:e2e", browser)
        self.assertIn("pnpm --filter @chapchoo/e2e test:conversation", browser)
        self.assertIn("suite: [accounts, conversation-1, conversation-2]", browser)
        self.assertIn('--shard="${SUITE#conversation-}/2"', browser)
        conversation = ROOT / "typescript/apps/e2e/playwright.docker.config.ts"
        self.assertIn("fullyParallel: true", conversation.read_text())
        self.assertIn("CHAPCHOO_INTEGRATION_DOCKER_AUTHORIZED: disposable", browser)
        self.assertIn("binary-artifacts=$CHAPCHOO_E2E_PACKAGE_ROOT", browser)
        self.assertLess(
            native.index("uses: ./.github/actions/verify-native-images"),
            native.index("pnpm --filter @chapchoo/integration test:integration"),
        )
        self.assertNotIn("docker buildx build", native)
        self.assertNotIn("playwright", native)
        self.assertIn('wait "$docker_check" || status=$?', native)
        self.assertIn('wait "$cluster_check" || status=$?', native)
        image = (ROOT / "images/chapchoo/Dockerfile").read_text()
        self.assertIn("mkdir -p /opt/chapchoo /workspace", image)
        self.assertIn("chown 10001:10001 /opt/chapchoo /workspace", image)
        self.assertTrue((ROOT / "typescript/apps/e2e/src/computers.spec.ts").is_file())
        self.assertTrue(
            (ROOT / "typescript/apps/integration/src/docker.test.ts").is_file()
        )

    def test_independent_owners_and_architectures_have_narrow_dependencies(
        self,
    ) -> None:
        ci = (ROOT / ".github/workflows/ci.yaml").read_text()
        jobs = dict(
            re.findall(
                r"^  ([\w-]+):\n(.*?)(?=^  [\w-]+:\n|\Z)", ci, re.MULTILINE | re.DOTALL
            )
        )
        for owner in [
            "repository-checks",
            "rust-quality",
            "frontend-quality",
            "desktop-changes",
        ]:
            self.assertNotIn("needs:", jobs[owner])
        for owner in ("apple", "frontend-tests"):
            self.assertIn("needs: desktop-changes", jobs[owner])
        self.assertIn(
            "if: needs.desktop-changes.outputs.native == 'true'", jobs["apple"]
        )
        self.assertIn(
            "if: needs.desktop-changes.outputs.frontend == 'true'",
            jobs["frontend-tests"],
        )
        self.assertIn("uses: ./.github/workflows/ios.yaml", jobs["apple"])
        for architecture, runner, machine, node in [
            ("x86", "ubuntu-24.04", "x86_64", "x64"),
            ("arm", "ubuntu-24.04-arm", "aarch64", "arm64"),
        ]:
            package = "native-build" if architecture == "x86" else "native-build-arm"
            self.assertIn(
                f"needs: [web-{architecture}, binary-{architecture}]", jobs[package]
            )
            for producer, filename in [
                ("web", "build-web"),
                ("binary", "build-binary"),
            ]:
                job = jobs[f"{producer}-{architecture}"]
                self.assertNotIn("needs:", job)
                self.assertIn(f"uses: ./.github/workflows/{filename}.yaml", job)
                self.assertIn(f"runner: {runner}\n", job)
                self.assertIn(f"architecture: {machine}\n", job)
            self.assertIn(f"architecture: {machine}\n", jobs[package])
            self.assertIn(f"node-architecture: {node}\n", jobs[package])
        self.assertIn("verify-images: false", jobs["native-build"])
        self.assertIn("verify-images: true", jobs["native-build-arm"])
        self.assertIn("needs: [web-x86, binary-x86]\n", jobs["docker-integration"])
        self.assertIn("needs: native-build\n", jobs["browser-e2e"])
        self.assertIn("if: always()", jobs["validate"])
        self.assertIn(
            "needs: [repository-checks, rust-quality, frontend-quality, frontend-tests, frontend-components, desktop-changes, apple]",
            jobs["validate"],
        )
        self.assertIn("toJSON(needs)", jobs["validate"])
        # Direct unit tests import the built RPC exports before Storybook runs.
        self.assertLess(
            jobs["frontend-tests"].index(
                "turbo run build --filter=@chapchoo/rpc-client"
            ),
            jobs["frontend-tests"].index("pnpm --filter @chapchoo/testenv test"),
        )

    def test_component_jobs_share_one_build_and_cover_every_shard(self) -> None:
        ci = (ROOT / ".github/workflows/ci.yaml").read_text()
        producer, consumers = ci.split("  frontend-tests:\n", 1)[1].split(
            "  frontend-components:\n", 1
        )
        consumers = consumers.split("  validate:\n", 1)[0]
        self.assertIn("name: component-build", producer)
        self.assertIn("typescript/packages/{rpc-client,web-core}/dist", producer)
        self.assertIn(
            "typescript/{packages/ui,apps/web,apps/admin-web}/storybook-static",
            producer,
        )
        self.assertNotIn("test:components", producer)
        self.assertIn("needs: frontend-tests", consumers)
        self.assertIn("fail-fast: false", consumers)
        self.assertIn("name: component-build", consumers)
        self.assertNotIn("build-storybook", consumers)
        self.assertNotIn("rust-toolchain", consumers)
        self.assertIn("suite: [ui, web-1, web-2, web-3, admin-web]", consumers)
        script = textwrap.dedent(consumers.split("        run: |\n")[-1])
        for suite, target, options in [
            ("ui", "ui", []),
            ("admin-web", "admin-web", []),
            *((f"web-{i}", "web", [f"--shard={i}/3"]) for i in range(1, 4)),
        ]:
            with self.subTest(suite=suite):
                result = subprocess.run(
                    ["bash", "-ec", 'pnpm() { echo "$@"; }\n' + script],
                    env={**os.environ, "SUITE": suite},
                    capture_output=True,
                    text=True,
                    check=True,
                )
                self.assertEqual(
                    result.stdout.split(),
                    ["--filter", f"@chapchoo/{target}", "test:components", *options],
                )

    def test_desktop_pr_inputs(self) -> None:
        ci = (ROOT / ".github/workflows/ci.yaml").read_text()
        script = textwrap.dedent(
            ci.split("  desktop-changes:\n", 1)[1]
            .split("script: |\n", 1)[1]
            .split("  apple:", 1)[0]
        )
        harness = """
        import assert from 'node:assert/strict';
        const run = new (async () => {}).constructor('context', 'github', 'core', process.env.FILTER);
        async function check(filename, native, frontend, previous_filename, count = 1) {
          const pull_request = filename && { number: 1, changed_files: count };
          const outputs = {};
          await run({payload: {pull_request}, eventName: filename ? 'pull_request' : 'push',
                     ref: 'refs/heads/main'}, {
            rest: {pulls: {}},
            paginate: async () => [{filename, previous_filename}],
          }, {setOutput: (key, value) => outputs[key] = value});
          assert.deepEqual(outputs, {native, frontend}, filename);
        }
        await check(null, true, true);
        await check('README.md', false, true, undefined, 3001);
        await check('docs/example.md', false, false);
        await check('rust/apps/desktop/README.md', false, false);
        await check('rust/crates/docker/src/lib.rs', false, false);
        await check('rust/apps/chapchoo/src/provider.rs', false, false);
        await check('typescript/apps/web/src/page.tsx', false, false);
        await check('swift/apps/chapchoo-ios/Sources/Chat.swift', false, false);
        await check('rust/apps/desktop/native/attachment_identity.c', false, false);
        await check('rust/crates/persistence/migrations/sqlite/1/up.sql', false, false);
        await check('rust/apps/chapchoo/src/connector.rs', false, false);
        await check('rust/crates/relay/tests/support/mod.rs', false, false);
        await check('swift/apps/chapchoo-ios/Sources/Features/Connections/RelayBinding.swift', false, false);
        await check('proto/chapchoo/control.proto', false, false);
        await check('outside.rs', false, false, 'rust/apps/desktop/src/removed.rs');
        await check('typescript/apps/desktop/src/App.tsx', false, true);
        await check('typescript/packages/chat/src/index.ts', false, true);
        await check('.github/workflows/ci.yaml', false, true);
        """
        subprocess.run(
            ["node", "--input-type=module", "-e", harness],
            env={**os.environ, "FILTER": script},
            check=True,
        )

    def test_local_ios_inputs_follow_the_swift_generator(self) -> None:
        ios = (ROOT / ".github/workflows/ios.yaml").read_text()
        from scripts.apple_push import IOS_PROTO

        self.assertNotIn("  pull_request:", ios)
        self.assertNotIn("  push:", ios)
        self.assertIn("  workflow_call:", ios)
        self.assertIn("  workflow_dispatch:", ios)
        self.assertNotIn("    paths:", ios)
        generate = (ROOT / "swift/scripts/ios.sh").read_text()
        self.assertEqual(
            {f"{name}.proto" for name in IOS_PROTO},
            set(re.findall(r"[a-z_]+\.proto\b", generate)),
        )

    def test_main_uses_one_apple_runner_and_keeps_manual_ios_separate(self) -> None:
        workflows = ROOT / ".github/workflows"
        ci = (workflows / "ci.yaml").read_text()
        self.assertEqual(ci.count("uses: ./.github/workflows/ios.yaml"), 1)
        self.assertNotRegex(ci, r"runs-on: (macos|xcode)-")
        apple = (workflows / "ios.yaml").read_text()
        self.assertEqual(re.findall(r"runs-on: (\S+)", apple), ["xcode-27"])
        self.assertNotIn("matrix:", apple)
        self.assertNotIn("continue-on-error:", apple)
        self.assertEqual(apple.count("uses: actions/checkout@"), 1)
        self.assertEqual(apple.count("uses: Swatinem/rust-cache@"), 1)
        self.assertLess(apple.index("ci-run-tests"), apple.index("cargo clippy"))
        self.assertLess(apple.index("cargo clippy"), apple.index("cargo test"))
        # Desktop checks depend on their own prerequisites, even after an iOS failure.
        steps = apple.split("      - name: ")[1:]
        desktop = [
            step
            for step in steps
            if "working-directory: rust/apps/desktop" in step
            or "bash scripts/check-standalone-macos.sh" in step
            or "bash swift/tools/relay-probe/check.sh" in step
        ]
        self.assertEqual(len(desktop), 6)
        for step in desktop:
            self.assertIn("!cancelled()", step)
        for tool in ("python", "rust", "node"):
            setup = next(step for step in steps if f"id: {tool}\n" in step)
            self.assertIn("github.event_name == 'push'", setup)
        self.assertIn("run: bash swift/tools/relay-probe/check.sh", apple)
        self.assertIn("run: cargo fmt --all -- --check", apple)
        self.assertIn("cargo doc --locked --no-deps", apple)
        self.assertIn("native_compression", apple)

    def test_desktop_validation_is_independent_of_optional_packaging(self) -> None:
        workflows = ROOT / ".github/workflows"
        checks = (workflows / "ios.yaml").read_text()
        self.assertNotIn("package-desktop-macos.sh", checks)
        self.assertIn("cargo clippy --locked --all-targets -- -D warnings", checks)
        self.assertIn("bash scripts/check-standalone-macos.sh --managed", checks)

        desktop = (workflows / "build-desktop.yaml").read_text()
        self.assertIn("workflow_dispatch:", desktop)
        self.assertIn("issue_comment:", desktop)
        self.assertIn(
            "workflow_run:\n    workflows: [CI]\n    types: [requested]", desktop
        )
        self.assertIn("github.event.workflow_run.event == 'pull_request'", desktop)
        self.assertIn("cache-mode: none", desktop)
        self.assertNotIn("workflow_call:", desktop)
        access, package = desktop.split("  macos-arm64:", 1)
        self.assertNotIn("checkout@", access)
        self.assertIn("getCollaboratorPermissionLevel", access)
        self.assertIn("username: comment.user.login", access)
        self.assertIn("contents: read", package)
        self.assertNotIn(": write", package)
        self.assertIn("persist-credentials: false", package)
        self.assertIn("needs.authorize-comment.outputs.sha", package)
        self.assertIn("bash scripts/package-desktop-macos.sh", package)
        self.assertNotIn("CARGO_PROFILE_RELEASE_OPT_LEVEL", package)

    def test_snapshot_reuses_linux_ci_profile_without_saving_build_caches(self) -> None:
        workflows = ROOT / ".github/workflows"
        binary = (workflows / "build-binary.yaml").read_text()
        ci = (workflows / "ci.yaml").read_text()
        snapshot = (workflows / "snapshot.yaml").read_text()
        dockerfile = (ROOT / "images/chapchoo/binary-build.Dockerfile").read_text()

        self.assertIn('CARGO_PROFILE_RELEASE_OPT_LEVEL: "1"', binary)
        self.assertIn("ENV CARGO_PROFILE_RELEASE_OPT_LEVEL=1", dockerfile)
        for knob, value in (("LTO", "off"), ("CODEGEN_UNITS", "128")):
            self.assertIn(f'CARGO_PROFILE_RELEASE_{knob}: "{value}"', binary)
            self.assertIn(f"CARGO_PROFILE_RELEASE_{knob}={value}", dockerfile)
        self.assertEqual(ci.count("save-build-caches: true"), 2)
        self.assertIn("save-build-caches: false", snapshot)
        self.assertIn("save-if: ${{ inputs.save-build-caches }}", binary)
        self.assertIn(
            "if: inputs.save-build-caches && steps.binary-cache.outputs.cache-hit != 'true'",
            binary,
        )
        upload = binary.split("uses: actions/upload-artifact@", 1)[1].split(
            "- name: Cache the compiled archive", 1
        )[0]
        self.assertIn("name: binary-build-${{ inputs.architecture }}", upload)
        self.assertNotIn("cache-hit", upload)
        self.assertNotIn("restore-keys:", binary)

    def test_linux_binary_cache_provisions_zstd_before_restoring(self) -> None:
        workflow = (ROOT / ".github/workflows/build-binary.yaml").read_text()
        install = workflow.split("- name: Install cache compression tooling\n", 1)[
            1
        ].split("- name: Restore the exact Linux binary archive", 1)[0]
        self.assertTrue(install.startswith("        run: |\n"))
        self.assertIn("apt-get install -y --no-install-recommends zstd", install)
        self.assertIn("zstd --version", install)
        before_install = workflow.split("- name: Install cache compression tooling", 1)[
            0
        ]
        self.assertNotIn("uses: actions/cache/", before_install)
        self.assertNotIn("uses: Swatinem/rust-cache@", before_install)

    def test_linux_binary_cache_depends_on_server_inputs_and_architecture(self) -> None:
        workflow = (ROOT / ".github/workflows/build-binary.yaml").read_text()
        step = workflow.split("id: binary-inputs\n", 1)[1].split(
            "- name: Install cache compression tooling", 1
        )[0]
        self.assertIn("shell: bash", step)
        script = textwrap.dedent(step.split("run: |\n", 1)[1])
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            # A worktree commit hook can export an absolute GIT_INDEX_FILE.
            # Keep all fixture repository operations inside the temporary tree.
            fixture_env = {
                key: value
                for key, value in os.environ.items()
                if not key.startswith("GIT_")
            }
            subprocess.run(["git", "init", "-q", root], env=fixture_env, check=True)

            def stage(path: str, contents: str) -> None:
                file = root / path
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text(contents)
                subprocess.run(
                    ["git", "add", "--", path], cwd=root, env=fixture_env, check=True
                )

            def cache_key(architecture: str = "x86_64") -> str:
                output = root / "output"
                output.write_text("")
                subprocess.run(
                    ["bash", "-c", script],
                    cwd=root,
                    env={
                        **fixture_env,
                        "ARCHITECTURE": architecture,
                        "GITHUB_OUTPUT": str(output),
                    },
                    check=True,
                )
                return output.read_text()

            stage("rust/Cargo.lock", "server dependencies")
            stage("rust/crates/service/src/lib.rs", "server implementation")
            stage("proto/chapchoo/example.proto", "protocol")
            stage(".github/workflows/build-binary.yaml", "builder recipe")
            original = cache_key()
            self.assertRegex(original, r"^key=linux-binary-x86_64-[0-9a-f]{64}\n$")
            self.assertNotEqual(cache_key("aarch64"), original)

            stage("typescript/apps/desktop/src/App.tsx", "client change")
            stage("rust/apps/desktop/Cargo.lock", "desktop dependencies")
            self.assertEqual(cache_key(), original)

            for path in (
                "rust/Cargo.lock",
                "rust/crates/service/src/lib.rs",
                "proto/chapchoo/example.proto",
                ".github/workflows/build-binary.yaml",
            ):
                with self.subTest(path=path):
                    previous = cache_key()
                    stage(path, "updated build input")
                    self.assertNotEqual(cache_key(), previous)

    def test_desktop_package_notice_resolves_fork_pr_and_posts_once(self) -> None:
        workflow = (ROOT / ".github/workflows/build-desktop.yaml").read_text()
        notice = (
            workflow.split("  explain-on-pr:", 1)[1]
            .split("  authorize-comment:", 1)[0]
            .split("          script: |\n", 1)[1]
        )
        script = "\n".join(line[12:] for line in notice.splitlines())
        harness = """
          const assert = (await import('node:assert/strict')).default;
          const notify = new (Object.getPrototypeOf(async function() {}).constructor)(
            'context', 'github', process.env.NOTICE
          );
          const sha = 'e'.repeat(40);
          const branch = 'packaging-test';
          const run = {
            path: '.github/workflows/ci.yaml@refs/pull/123/merge',
            head_repository: { id: 42, owner: { login: 'contributor' } },
            head_branch: branch, head_sha: sha, pull_requests: [],
          };
          const context = {
            repo: { owner: 'azents', repo: 'chapchoo' },
            serverUrl: 'https://github.com', payload: { workflow_run: run },
          };
          const posts = [];
          const pullHead = { repo: { id: 42 }, ref: branch, sha };
          const rest = { pulls: { list() {} }, issues: { listComments() {},
            async createComment(post) {
              posts.push({ ...post, user: { login: 'github-actions[bot]' } });
            },
          } };
          const github = { rest, async paginate(endpoint, args) {
            assert.equal(args.owner, 'azents');
            assert.equal(args.repo, 'chapchoo');
            if (endpoint === rest.pulls.list) {
              assert.equal(args.state, 'open');
              assert.equal(args.head, 'contributor:packaging-test');
              return [
                { number: 123, head: pullHead },
                { number: 456, head: { ...pullHead, sha: 'f'.repeat(40) } },
                { number: 789, head: { ...pullHead, repo: { id: 14 } } },
              ];
            }
            assert.equal(endpoint, rest.issues.listComments);
            assert.equal(args.issue_number, 123);
            return [{ user: { login: 'other' }, body: '<!-- chapchoo-macos-package-help -->' },
                    ...posts];
          } };
          await notify(context, github);
          await notify(context, github);
          assert.equal(posts.length, 1);
          assert.match(posts[0].body, /`\\/package-macos`/);
          assert.match(posts[0].body, /build-desktop\\.yaml/);
          run.path = '.github/workflows/another.yaml@refs/pull/123/merge';
          await notify(context, { get rest() { assert.fail('wrong workflow'); } });
        """
        subprocess.run(
            ["node", "--input-type=module", "-e", harness],
            env={**os.environ, "NOTICE": script},
            check=True,
        )

    def test_desktop_package_comment_requires_live_write_permission(self) -> None:
        workflow = (ROOT / ".github/workflows/build-desktop.yaml").read_text()
        authorization = (
            workflow.split("  authorize-comment:", 1)[1]
            .split("  macos-arm64:", 1)[0]
            .split("          script: |\n", 1)[1]
        )
        script = "\n".join(line[12:] for line in authorization.splitlines())
        harness = """
          const authorize = new (Object.getPrototypeOf(async function() {}).constructor)(
            'context', 'github', 'core', process.env.AUTHORIZE
          );
          const cases = [
            { permission: 'write', selected: true },
            { permission: 'maintain', selected: true },
            { permission: 'admin', selected: true },
            { permission: 'read' },
            { permission: 'none' },
            { permission: 'write', command: '/package-macos branch' },
            { permission: 'write', state: 'closed' },
            { permission: 'write', userType: 'Bot' },
            { permission: 'write', missingRepository: true },
            { status: 404 },
            { status: 503, failed: true },
          ];
          const sha = 'e'.repeat(40);
          for (const row of cases) {
            const outputs = {};
            const core = { setOutput(name, value) { outputs[name] = value; } };
            const context = {
              repo: { owner: 'azents', repo: 'chapchoo' },
              issue: { number: 123 },
              payload: { comment: {
                body: row.command ?? '/package-macos',
                user: { login: 'reviewer', type: row.userType ?? 'User' },
              } },
            };
            const github = { rest: {
              repos: { async getCollaboratorPermissionLevel({ username }) {
                if (username !== 'reviewer') throw new Error('wrong actor');
                if (row.status) throw Object.assign(new Error('lookup failed'), { status: row.status });
                return { data: { permission: row.permission } };
              } },
              pulls: { async get() {
                return { data: {
                  state: row.state ?? 'open',
                  head: { sha, repo: row.missingRepository ? null : { full_name: 'author/fork' } },
                } };
              } },
            } };
            let failed = false;
            try { await authorize(context, github, core); } catch { failed = true; }
            if (Boolean(row.failed) !== failed ||
                (row.selected ? outputs.sha !== sha || outputs.repository !== 'author/fork'
                              : Object.keys(outputs).length !== 0)) {
              throw new Error(JSON.stringify({ row, outputs, failed }));
            }
          }
        """
        subprocess.run(
            ["node", "--input-type=module", "-e", harness],
            env={**os.environ, "AUTHORIZE": script},
            check=True,
        )

    def test_ios_package_comment_pins_only_an_authorized_repository_head(self) -> None:
        workflow = (ROOT / ".github/workflows/build-ios.yaml").read_text()
        authorization = workflow.split("          script: |\n", 1)[1].split(
            "\n  package:", 1
        )[0]
        script = textwrap.dedent(authorization)
        harness = """
          const assert = (await import('node:assert/strict')).default;
          const run = new (Object.getPrototypeOf(async function() {}).constructor)(
            'context', 'github', 'core', process.env.AUTHORIZE
          );
          const sha = 'e'.repeat(40);
          for (const row of [
            { selected: true }, { selected: true, permission: 'admin' },
            { permission: 'read' }, { repo: 2 }, { repo: null },
            { state: 'closed' }, { command: '/package-ios other' },
            { userType: 'Bot' }, { status: 404 }, { status: 503, fails: true },
            { sha: 'main', fails: true },
          ]) {
            const outputs = {};
            const context = {
              repo: { owner: 'owner', repo: 'repo' }, issue: { number: 123 },
              payload: {
                repository: { id: 1 },
                comment: {
                  body: row.command ?? '/package-ios',
                  user: { login: 'collaborator', type: row.userType ?? 'User' },
                },
              },
            };
            const github = { rest: {
              repos: { async getCollaboratorPermissionLevel({ username }) {
                assert.equal(username, 'collaborator');
                if (row.status) throw Object.assign(new Error('lookup failed'), { status: row.status });
                return { data: { permission: row.permission ?? 'write' } };
              } },
              pulls: { async get({ pull_number }) {
                assert.equal(pull_number, 123);
                return { data: {
                  state: row.state ?? 'open',
                  head: { repo: row.repo === null ? null : { id: row.repo ?? 1 }, sha: row.sha ?? sha },
                } };
              } },
            } };
            const action = run(context, github, { setOutput: (key, value) => { outputs[key] = value; } });
            if (row.fails) await assert.rejects(action);
            else await action;
            assert.deepEqual(outputs, row.selected ? { sha } : {}, JSON.stringify(row));
          }
        """
        subprocess.run(
            ["node", "--input-type=module", "-e", harness],
            env={**os.environ, "AUTHORIZE": script},
            check=True,
        )

    def test_aggregate_gate_rejects_every_non_success_result(self) -> None:
        ci = (ROOT / ".github/workflows/ci.yaml").read_text()
        gate = ci.split("  validate:", 1)[1].split("  browser-e2e:", 1)[0]
        script = gate.split("python3 - <<'PY'\n", 1)[1].split("          PY", 1)[0]
        for native, desktop, decision, owners, expected in [
            ("true", "success", "success", ["success"] * 5, 0),
            ("false", "skipped", "success", ["success"] * 5, 0),
            ("false", "skipped", "failure", ["success"] * 5, 1),
            ("true", "skipped", "success", ["success"] * 5, 1),
            ("true", "failure", "success", ["success"] * 5, 1),
            ("", "skipped", "success", ["success"] * 5, 1),
            (
                "true",
                "success",
                "success",
                ["failure", "success", "success", "success", "success"],
                1,
            ),
            (
                "true",
                "success",
                "success",
                ["success", "cancelled", "success", "success", "success"],
                1,
            ),
            (
                "false",
                "skipped",
                "success",
                ["success", "success", "success", "skipped", "success"],
                1,
            ),
            (
                "true",
                "success",
                "success",
                ["success", "success", "cancelled", "success", "success"],
                1,
            ),
            ("false", "skipped", "success", ["success"] * 4 + ["cancelled"], 1),
        ]:
            results = {
                "apple": {"result": desktop},
                "desktop-changes": {
                    "result": decision,
                    "outputs": {"native": native, "frontend": "true"},
                },
                **{
                    name: {"result": status}
                    for name, status in zip(
                        [
                            "repository-checks",
                            "rust-quality",
                            "frontend-quality",
                            "frontend-tests",
                            "frontend-components",
                        ],
                        owners,
                        strict=True,
                    )
                },
            }
            with self.subTest(results=results):
                result = subprocess.run(
                    [
                        "python3",
                        "-c",
                        "\n".join(line[10:] for line in script.splitlines()),
                    ],
                    env={**os.environ, "RESULTS": json.dumps(results)},
                    check=False,
                )
                self.assertEqual(result.returncode, expected)


if __name__ == "__main__":
    unittest.main()
