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

    def test_rust_and_frontend_checks_have_one_ci_owner(self) -> None:
        workflow = (ROOT / ".github/workflows/ci.yaml").read_text()
        self.assertEqual(
            workflow.count("run: bash scripts/check-rust.sh --ci-checks\n"), 1
        )
        self.assertEqual(
            workflow.count("run: bash scripts/check-rust.sh --docs-only\n"), 1
        )
        self.assertIn("SKIP: rust-quality,ts-format,ts-lint,ts-typecheck", workflow)
        self.assertIn(
            "pnpm run format:check && pnpm run lint && pnpm run typecheck", workflow
        )
        self.assertIn("run: uvx pre-commit run --all-files", workflow)
        hooks = (ROOT / ".pre-commit-config.yaml").read_text()
        self.assertIn("entry: bash scripts/check-rust.sh", hooks)
        self.assertIn("entry: bash scripts/check-rpc.sh", hooks)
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

    def test_rust_quality_cache_uses_only_the_job_toolchain_inventory(self) -> None:
        workflow = (ROOT / ".github/workflows/ci.yaml").read_text()
        rust_job = workflow.split("  rust:", 1)[1].split("  repository-checks:", 1)[0]
        isolation = (
            'echo "RUSTUP_HOME=$RUNNER_TEMP/rust-quality-rustup" >> "$GITHUB_ENV"'
        )
        install = "uses: dtolnay/rust-toolchain@"
        cache = "uses: Swatinem/rust-cache@"
        check = "run: bash scripts/check-rust.sh --ci-checks"
        self.assertEqual(workflow.count(isolation), 1)
        offsets = [rust_job.index(step) for step in (isolation, install, cache, check)]
        self.assertEqual(offsets, sorted(offsets))
        self.assertIn("env-vars: ImageOS", rust_job)
        self.assertNotIn("add-rust-environment-hash-key: false", rust_job)

    def test_rust_docs_remain_mandatory_in_the_parallel_repository_job(self) -> None:
        workflow = (ROOT / ".github/workflows/ci.yaml").read_text()
        repository_job = workflow.split("  repository-checks:", 1)[1].split(
            "  frontend-quality:", 1
        )[0]
        hooks = "run: uvx pre-commit run --all-files"
        docs_step = "- run: bash scripts/check-rust.sh --docs-only"
        self.assertIn(f"\n      {docs_step}\n", repository_job)
        self.assertLess(repository_job.index(hooks), repository_job.index(docs_step))
        self.assertNotIn("continue-on-error:", repository_job)
        self.assertIn("timeout-minutes: 15", repository_job)
        rust_job = workflow.split("  rust:", 1)[1].split("  repository-checks:", 1)[0]
        self.assertIn("timeout-minutes: 25", rust_job)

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
            ".github/workflows/check-desktop.yaml",
            ".github/workflows/snapshot.yaml",
            ".github/actions/isolate-docker-config/action.yaml",
            ".github/actions/verify-native-images/action.yaml",
        ]:
            content = (ROOT / path).read_text()
            for action in re.findall(r"uses: ([^\s]+)", content):
                if action.startswith("./.github/workflows/") or action in {
                    "./.github/actions/isolate-docker-config",
                    "./.github/actions/verify-native-images",
                }:
                    continue
                self.assertRegex(action, r"^[^@]+@[0-9a-f]{40}$")
        native = (ROOT / ".github/actions/verify-native-images/action.yaml").read_text()
        self.assertEqual(native.count("cache-to=type=gha,scope="), 3)
        for line in native.splitlines():
            if "cache-to=" in line or "cache-from=" in line:
                self.assertIn("${{ inputs.architecture }}", line)

    def test_hosted_registry_config_does_not_inherit_or_modify_runner_auth(
        self,
    ) -> None:
        action = (
            ROOT / ".github/actions/isolate-docker-config/action.yaml"
        ).read_text()
        script = textwrap.dedent(action.split("      run: |\n", 1)[1])
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            default_config = root / "host"
            default_config.mkdir()
            host_json = default_config / "config.json"
            host_json.write_text('{"credsStore":"host-helper"}\n')
            github_env = root / "github_env"
            subprocess.run(
                ["bash", "-c", script],
                env={
                    **os.environ,
                    "DOCKER_CONFIG": str(default_config),
                    "RUNNER_TEMP": str(root),
                    "GITHUB_ENV": str(github_env),
                },
                check=True,
            )
            key, config_dir = github_env.read_text().strip().split("=", 1)
            config = Path(config_dir)
            self.assertEqual(key, "DOCKER_CONFIG")
            self.assertEqual(config.parent, root)
            self.assertNotEqual(config, default_config)
            self.assertEqual(config.stat().st_mode & 0o777, 0o700)
            self.assertEqual(
                json.loads((config / "config.json").read_text()),
                {"auths": {"https://index.docker.io/v1/": {}}},
            )
            self.assertEqual(host_json.read_text(), '{"credsStore":"host-helper"}\n')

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
            "frontend-quality",
            "frontend-tests",
            "desktop-macos",
        ]:
            self.assertNotIn("needs:", jobs[owner])
        self.assertIn(
            "uses: ./.github/workflows/check-desktop.yaml", jobs["desktop-macos"]
        )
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
            "needs: [repository-checks, frontend-quality, frontend-tests, desktop-macos]",
            jobs["validate"],
        )
        self.assertIn("toJSON(needs.*.result)", jobs["validate"])
        # Direct unit tests import the built RPC exports before Storybook runs.
        self.assertLess(
            jobs["frontend-tests"].index(
                "turbo run build --filter=@chapchoo/rpc-client"
            ),
            jobs["frontend-tests"].index("pnpm --filter @chapchoo/testenv test"),
        )

    def test_desktop_validation_is_independent_of_optional_packaging(self) -> None:
        workflows = ROOT / ".github/workflows"
        checks = (workflows / "check-desktop.yaml").read_text()
        self.assertIn("task: [quality, native-tests]", checks)
        self.assertIn("fail-fast: false", checks)
        self.assertNotIn("needs:", checks)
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

    def test_linux_binary_cache_depends_on_server_inputs_and_architecture(self) -> None:
        workflow = (ROOT / ".github/workflows/build-binary.yaml").read_text()
        step = workflow.split("id: binary-inputs\n", 1)[1].split(
            "- name: Restore the exact Linux binary archive", 1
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
        for results, expected in [
            (["success"] * 3, 0),
            (["failure", "success", "success"], 1),
            (["success", "cancelled", "success"], 1),
            (["success", "success", "skipped"], 1),
            ([], 1),
        ]:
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
