"""Check the shared local cache budget and actual reuse between runs."""

import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import tomllib

from scripts.build_cache import (
    LIMIT,
    allocated,
    cache_identity,
    macos_build_defaults,
    pack,
    prune,
    run,
)
from scripts.build_inventory import Usage, discover, measure, shared_store, worktrees
from scripts.build_metrics import Metrics, activity, duration, reuse, slow_units
from scripts.cargo_cache import (
    batches,
    restore_libraries,
    retire_expanded,
    select_cargo_checkout,
    trim_cargo,
)


class BuildCacheTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def test_terminal_matches_git_sdk_without_replacing_build_overrides(self):
        defaults = b"SDKROOT=/sdk\nCPATH=/include\nLIBRARY_PATH=/lib\nOTHER=yes\n"
        with (
            patch.object(sys, "platform", "darwin"),
            patch(
                "scripts.build_cache.subprocess.run",
                return_value=subprocess.CompletedProcess([], 0, stdout=defaults),
            ) as probe,
        ):
            env = {"CPATH": "/mine", "DEVELOPER_DIR": "/tools"}
            macos_build_defaults(env)
            self.assertEqual(
                env,
                {
                    "SDKROOT": "/sdk",
                    "CPATH": "/mine",
                    "LIBRARY_PATH": "/lib",
                    "DEVELOPER_DIR": "/tools",
                },
            )
            self.assertEqual(probe.call_args.kwargs["env"], {"DEVELOPER_DIR": "/tools"})
            explicit = {"SDKROOT": "/custom"}
            macos_build_defaults(explicit)
            self.assertEqual(explicit, {"SDKROOT": "/custom"})
            probe.assert_called_once()

    def test_shared_store_matches_the_platform_cache_directory(self):
        for platform, base in (("linux", ".cache"), ("darwin", "Library/Caches")):
            with (
                self.subTest(platform=platform),
                patch.object(sys, "platform", platform),
            ):
                self.assertEqual(
                    shared_store(self.root), self.root / base / "chapchoo-build-v1"
                )

    def test_webpack_evicts_one_compiler_pack_with_its_index(self):
        web = self.root / ("a" * 16 + "-webpack") / "web"
        old = web / "server-production"
        new = web / "client-production"
        for directory, timestamp in [(old, 1), (new, 100)]:
            directory.mkdir(parents=True)
            for name in ["index.pack.gz", "0.pack.gz"]:
                file = directory / name
                file.write_bytes(b"pack")
                os.utime(file, (timestamp, timestamp))
        retained = sum(allocated(p) for p in [web.parent, web, new, *new.iterdir()])
        self.assertEqual(prune(self.root, retained), retained)
        self.assertFalse(old.exists())
        self.assertEqual((new / "index.pack.gz").read_bytes(), b"pack")
        self.assertEqual((new / "0.pack.gz").read_bytes(), b"pack")

    def test_codegen_eviction_removes_one_workspace_without_following_links(self):
        store = self.root / "store"
        scratch = store / ("f" * 16 + "-swiftpm")
        output = scratch / "debug/generator"
        output.parent.mkdir(parents=True)
        output.write_bytes(b"binary")
        source = self.root / "source"
        source.mkdir()
        (source / "keep").write_bytes(b"source")
        (scratch / "link").symlink_to(source, target_is_directory=True)
        self.assertGreaterEqual(prune(store), allocated(output))
        self.assertTrue(output.is_file())
        self.assertEqual(prune(store, limit=0), 0)
        self.assertFalse(scratch.exists())
        self.assertEqual((source / "keep").read_bytes(), b"source")

    def test_codegen_rejects_linked_staging_root(self):
        store = self.root / "store"
        scratch = store / ("a" * 16 + "-swiftpm")
        scratch.mkdir(parents=True)
        (scratch / "package").symlink_to(self.root, target_is_directory=True)
        with (
            patch("scripts.build_cache.cache_identity", return_value="a" * 16),
            self.assertRaisesRegex(RuntimeError, "SwiftPM cache link"),
        ):
            run(store, ["true", "generate"], "ios")

    def test_worktrees_share_xcode_package_sources_outside_compiler_eviction(self):
        first = self.root.resolve() / "first"
        second = first.parent / "second"
        store = first.parent / "store"
        env = {"PATH": os.environ["PATH"]}
        subprocess.run(["git", "init", "-q", first], env=env, check=True)
        subprocess.run(
            ["git", "-C", first, "worktree", "add", "--orphan", "-b", "other", second],
            env=env,
            check=True,
        )
        command = """
import os, sys
from pathlib import Path
packages = Path(os.environ["CHAPCHOO_IOS_APP_PACKAGES"])
if sys.argv[1] == "seed":
    packages.mkdir()
    (packages / "source").write_bytes(b"package")
else:
    assert (packages / "source").read_bytes() == b"package"
"""
        with patch("scripts.build_metrics.inventory", return_value=[]):
            for checkout, action in [(first, "seed"), (second, "reuse")]:
                args = [sys.executable, "-c", command, action, "generate"]
                self.assertEqual(run(store, args, "ios", checkout=checkout), 0)
                prune(store, limit=0)

    def test_inventory_reports_unmanaged_swift_packages_only_on_full_scan(self):
        root = self.root.resolve()
        tools = root / "swift/.tools"
        packages = tools / "app-packages"
        plugins = tools / "rpc-codegen/checkouts"
        for folder in (packages, plugins):
            folder.mkdir(parents=True)
        (tools / "rpc-codegen/repositories").symlink_to(
            packages, target_is_directory=True
        )
        self.assertEqual(discover({root}, set(), root), {})
        self.assertEqual(
            discover({root}, set(), root, include_packages=True),
            {packages: "Swift packages", plugins: "Swift packages"},
        )

    @unittest.skipUnless(shutil.which("zstd"), "local compression requires zstd")
    def test_ios_generate_reuses_tools_without_unpacking_xcode_outputs(self):
        store = self.root / "store"
        command = """
import os, sys
from pathlib import Path
scratch = Path(os.environ["IOS_CODEGEN_SCRATCH"])
derived = Path(os.environ["IOS_DERIVED_DATA_PATH"])
if sys.argv[1] == "test":
    scratch.mkdir(parents=True)
    (scratch / "tool").write_bytes(b"binary")
    derived.mkdir()
    (derived / "app").write_bytes(b"app")
else:
    assert (scratch / "tool").read_bytes() == b"binary"
    assert not derived.exists()
"""
        for action in ("test", "generate"):
            self.assertEqual(
                run(store, [sys.executable, "-c", command, action], "ios"), 0
            )
        (archive,) = store.glob("*-ios.tar.zst")
        listing = subprocess.check_output(["tar", "-tf", archive], text=True)
        self.assertIn("DerivedData/app", listing)
        self.assertNotIn("tool", listing)

    @unittest.skipUnless(shutil.which("zstd"), "local compression requires zstd")
    def test_old_ios_snapshot_restores_derived_data_only(self):
        work = self.root / "active"
        for directory in ("rpc-codegen", "DerivedData"):
            (work / directory).mkdir(parents=True)
            (work / directory / "item").write_bytes(b"cached")
        archive = self.root / ("a" * 16 + "-ios.tar.zst")
        pack(work, archive)
        command = """
import os
from pathlib import Path
derived = Path(os.environ["IOS_DERIVED_DATA_PATH"])
assert (derived / "item").read_bytes() == b"cached"
assert not (derived.parent / "rpc-codegen").exists()
"""
        with patch("scripts.build_cache.cache_identity", return_value="a" * 16):
            self.assertEqual(
                run(self.root, [sys.executable, "-c", command, "test"], "ios"), 0
            )

    def test_format_reuses_turbo_without_touching_compiler_state(self):
        archive = self.root / (cache_identity(self.root, "web") + "-web.tar.zst")
        archive.write_bytes(b"existing compiler snapshot")
        with (
            patch("scripts.build_cache.trim_cargo") as trim,
            patch("scripts.build_cache.cache_identity", return_value=archive.name[:16]),
        ):
            self.assertEqual(run(self.root, ["true", "format:check"], "web"), 0)
        trim.assert_not_called()
        self.assertEqual(archive.read_bytes(), b"existing compiler snapshot")

    def test_web_build_reuses_compressed_packs_without_an_archive_copy(self):
        script = """
import os, sys
from pathlib import Path
file = Path(os.environ["CHAPCHOO_WEBPACK_CACHE"]) / "web/client/0.pack.gz"
if sys.argv[1] == "seed":
    file.parent.mkdir(parents=True)
    file.write_bytes(b"compressed")
elif file.read_bytes() != b"compressed":
    raise SystemExit(8)
"""
        for action in ["seed", "read"]:
            command = [sys.executable, "-c", script, action]
            self.assertEqual(run(self.root, command, "web"), 0)
            self.assertFalse(list(self.root.glob("*.tar.zst")))

    def test_evicts_oldest_turbo_entry_as_a_unit_across_worktrees(self):
        turbo = self.root / "turbo"
        turbo.mkdir()
        files = [
            turbo / ("a" * 16 + s) for s in ("-meta.json", "-manifest.json", ".tar.zst")
        ]
        for path in files:
            path.write_bytes(b"old")
            os.utime(path, (1, 1))
        recent = self.root / ("b" * 16 + "-cargo.tar.zst")
        recent.write_bytes(b"new")
        limit = allocated(recent) + allocated(turbo)
        self.assertEqual(prune(self.root, limit), limit)
        self.assertEqual(recent.read_bytes(), b"new")
        self.assertFalse(any(turbo.iterdir()))

    @patch.dict(os.environ, {"RUSTUP_TOOLCHAIN": "stable"})
    def test_managed_commands_use_repository_pin_outside_rust_directory(self):
        pin = Path(__file__).resolve().parents[2] / "rust/rust-toolchain.toml"
        expected = tomllib.loads(pin.read_text())["toolchain"]["channel"]
        command = [
            sys.executable,
            "-c",
            "import os, sys; sys.exit(os.environ['RUSTUP_TOOLCHAIN'] != sys.argv[1])",
            expected,
        ]
        for kind in ("cargo", "web"):
            with self.subTest(kind=kind):
                self.assertEqual(run(self.root, command, kind), 0)
        self.assertEqual(os.environ["RUSTUP_TOOLCHAIN"], "stable")

    def test_retains_cargo_units_even_when_a_later_crate_fails(self):
        command = [
            sys.executable,
            "-c",
            """
import os, sys
from pathlib import Path
file = Path(os.environ['CARGO_BUILD_BUILD_DIR']) / 'debug/deps/dep.rlib'
if sys.argv[1] == 'seed':
    file.parent.mkdir(parents=True)
    file.write_text('usable')
elif file.read_text() != 'usable':
    raise SystemExit(8)
elif sys.argv[1] == 'fail':
    raise SystemExit(7)
""",
        ]
        for action, status in [("seed", 0), ("fail", 7), ("read", 0)]:
            self.assertEqual(run(self.root, [*command, action], "cargo"), status)
            self.assertFalse((self.root / "active").exists())
            self.assertFalse(list(self.root.glob("*.tar.zst")))

    def test_cargo_evicts_stale_units_with_their_fingerprints_before_recent_files(self):
        debug = self.root / ("a" * 16 + "-cargo") / "debug"
        deps = debug / "deps"
        deps.mkdir(parents=True)
        old = "1234567890abcdef"
        fingerprint = debug / ".fingerprint" / ("dep-" + old)
        fingerprint.mkdir(parents=True)
        stale = [
            deps / f"libdep-{old}.rlib",
            deps / f"libdep-{old}.rmeta",
            fingerprint / "lib-dep",
        ]
        for path in stale:
            path.write_bytes(b"stale")
            os.utime(path, (1, 1))
        fresh = deps / "librecent-abc.rlib"
        fresh.write_bytes(b"recent")
        trim_cargo(self.root, 0)
        self.assertTrue(fresh.exists())
        self.assertFalse(fingerprint.exists())
        self.assertFalse(any(p.exists() for p in stale))
        trim_cargo(self.root, 0, ceiling=0)
        self.assertFalse(fresh.exists())

    @unittest.skipUnless(
        sys.platform == "darwin", "requires macOS filesystem compression"
    )
    def test_native_compression_preserves_linked_test_and_library_for_cargo(self):
        debug = self.root / ("a" * 16 + "-cargo") / "debug"
        deps = debug / "deps"
        deps.mkdir(parents=True)
        unit = "suite-abcdef0123456789"
        fp = debug / ".fingerprint" / unit
        fp.mkdir(parents=True)
        (fp / "test-lib-suite").write_bytes(b"hash")
        executable = deps / unit
        library = deps / "libdep-1234567890abcdef.rlib"
        executable.write_bytes(b"#!/bin/sh\nexit 0\n#" + b"code" * 750_000 + b"\n")
        executable.chmod(0o751)
        library.write_bytes(b"data" * 375_000)
        macro = deps / "libmacro-0123456789abcdef.dylib"
        macro.write_bytes(b"macro" * 120_000)
        build = debug / "build" / "dep-abcdef0123456789"
        build.mkdir(parents=True)
        script = build / "build-script-build"
        script.write_bytes(b"script" * 100_000)
        generated = build / "out" / "build-script-build"
        generated.parent.mkdir()
        generated.write_bytes(b"custom" * 100_000)
        before = {
            f: (f.stat(), f.read_bytes()) for f in (executable, library, macro, script)
        }
        with patch("scripts.cargo_cache.shutil.which", return_value=None):
            trim_cargo(self.root, 0, ceiling=4_000_000)
        for path, (metadata, content) in before.items():
            self.assertEqual(path.read_bytes(), content)
            self.assertTrue(path.stat().st_flags & stat.UF_COMPRESSED)
            self.assertLess(allocated(path), metadata.st_blocks * 512)
            self.assertEqual(path.stat().st_mode, metadata.st_mode)
            self.assertEqual(path.stat().st_mtime_ns, metadata.st_mtime_ns)
        subprocess.run([executable], check=True)
        self.assertFalse(generated.stat().st_flags & stat.UF_COMPRESSED)
        self.assertEqual((fp / "test-lib-suite").read_bytes(), b"hash")

    def test_native_compression_failure_still_allows_eviction(self):
        deps = self.root / ("a" * 16 + "-cargo") / "debug/deps"
        deps.mkdir(parents=True)
        library = deps / "libdep-1234567890abcdef.rlib"
        library.write_bytes(b"data" * 750_000)
        with (
            patch("scripts.cargo_cache.shutil.which", return_value=None),
            patch("scripts.cargo_cache.compact_macos", side_effect=OSError) as compress,
        ):
            trim_cargo(self.root, 0, ceiling=0)
        compress.assert_called_once()
        self.assertFalse(library.exists())

    def test_native_compression_limits_temporary_copies_and_separates_names(self):
        files = {}
        for name in ["one", "two"]:
            parent = self.root / name
            parent.mkdir()
            for index in range(34):
                path = parent / str(index)
                with path.open("wb") as handle:
                    handle.truncate(20_000_000 if index < 2 else 100_000)
                files[path] = path.stat()
        groups = list(batches(files))
        self.assertCountEqual([p for group in groups for p in group], files.keys())
        self.assertTrue(any(len(group) > 1 for group in groups))
        for group in groups:
            self.assertEqual(len({p.parent for p in group}), 1)
            self.assertLessEqual(len(group), 32)
            self.assertLessEqual(sum(s.st_size for s in group.values()), 32_000_000)

    @unittest.skipUnless(
        sys.platform == "darwin", "requires macOS filesystem compression"
    )
    def test_native_compression_reuses_small_libraries_and_examples_under_pressure(
        self,
    ):
        debug = self.root / ("a" * 16 + "-cargo") / "debug"
        deps = debug / "deps"
        deps.mkdir(parents=True)
        libraries = [
            deps / f"libprobe-0123456789abcdef.{suffix}"
            for suffix in ("rlib", "rmeta", "a")
        ]
        example = debug / "examples/probe-1234567890abcdef"
        example.parent.mkdir()
        fingerprint = debug / ".fingerprint/probe-1234567890abcdef/example-probe"
        fingerprint.parent.mkdir(parents=True)
        fingerprint.write_bytes(b"hash")
        other = example.with_name("untracked-abcdef0123456789")
        data = b"#!/bin/sh\nexit 0\n#" + b"data" * 64_000 + b"\n"
        for path in [*libraries, example, other]:
            path.write_bytes(data)
        example.chmod(0o755)
        # The normal budget can be exceeded before hitting the safety ceiling.
        with patch("scripts.cargo_cache.subprocess.run", wraps=subprocess.run) as run:
            trim_cargo(self.root, 100_000)
            self.assertEqual(run.call_count, 2)
            trim_cargo(self.root, 100_000)
            self.assertEqual(run.call_count, 2)
        for path in [*libraries, example]:
            self.assertEqual(path.read_bytes(), data)
            self.assertLess(allocated(path), len(data))
        self.assertFalse(other.stat().st_flags & stat.UF_COMPRESSED)
        subprocess.run([example], check=True)

    def test_pressure_does_not_replace_linked_outputs_or_follow_symlinks(self):
        deps = self.root / ("a" * 16 + "-cargo") / "debug/deps"
        deps.mkdir(parents=True)
        output = self.root / "external.rlib"
        output.write_bytes(b"external" * 400_000)
        original = output.stat()
        os.link(output, deps / "libshared-1234567890abcdef.rlib")
        (deps / "libother-0123456789abcdef.rlib").symlink_to(output)
        with patch("scripts.cargo_cache.compact_macos") as compact:
            trim_cargo(self.root, 0, ceiling=0)
        compact.assert_not_called()
        self.assertEqual(output.stat().st_ino, original.st_ino)
        self.assertEqual(output.read_bytes(), b"external" * 400_000)

    @unittest.skipUnless(shutil.which("zstd"), "requires zstd")
    @patch("scripts.cargo_cache.compact_macos", new=lambda *_: False)
    def test_pressure_preserves_libraries_and_does_not_restore_old_outputs(self):
        work = self.root / ("a" * 16 + "-cargo")
        scratch = self.root / "active"
        deps = work / "debug/deps"
        deps.mkdir(parents=True)
        raw = b"a" * 3_000_000
        binary = deps / "chapchoo-abcdef0123456789"
        binary.write_bytes(b"linked server")
        fingerprint = work / "debug/.fingerprint/chapchoo-abcdef0123456789"
        fingerprint.mkdir(parents=True)
        (fingerprint / "bin-chapchoo").write_bytes(b"hash")
        library = deps / "libshared-0123456789abcdef.rlib"
        library.write_bytes(raw)
        compressed = library.with_suffix(".rlib.zst")
        modified = library.stat().st_mtime_ns
        trim_cargo(self.root, 0, ceiling=100_000)
        self.assertEqual(binary.read_bytes(), b"linked server")
        self.assertFalse(library.exists())
        self.assertLess(allocated(compressed), 100_000)
        original_inode = compressed.stat().st_ino
        restored = restore_libraries(work, scratch)
        self.assertEqual(library.read_bytes(), raw)
        self.assertEqual(library.stat().st_mtime_ns, modified)
        self.assertFalse(compressed.exists())
        retire_expanded(restored)
        self.assertEqual(compressed.stat().st_ino, original_inode)
        restored = restore_libraries(work, scratch)
        library.write_bytes(b"recompiled")
        retire_expanded(restored)
        self.assertFalse(compressed.exists())
        self.assertEqual(library.read_bytes(), b"recompiled")

    @unittest.skipUnless(shutil.which("zstd"), "requires zstd")
    def test_failed_or_interrupted_restore_cannot_overwrite_compiler_output(self):
        work = self.root / ("a" * 16 + "-cargo")
        deps = work / "debug/deps"
        deps.mkdir(parents=True)
        library = deps / "libshared-0123456789abcdef.rmeta"
        packed = library.with_suffix(".rmeta.zst")
        packed.write_bytes(b"truncated")
        self.assertFalse(restore_libraries(work, self.root / "active"))
        self.assertEqual(list(deps.iterdir()), [])
        library.write_bytes(b"new")
        packed.write_bytes(b"old")
        self.assertFalse(restore_libraries(work, self.root / "active"))
        self.assertEqual(library.read_bytes(), b"new")
        self.assertFalse(packed.exists())

    @unittest.skipUnless(
        shutil.which("zstd") and shutil.which("cargo"), "requires zstd and Cargo"
    )
    @patch("scripts.cargo_cache.compact_macos", new=lambda *_: False)
    def test_cargo_reports_fresh_after_compaction_and_rebuilds_on_edit(self):
        self.check_cargo_reuse(native=False)

    @unittest.skipUnless(
        sys.platform == "darwin" and shutil.which("cargo"), "requires macOS and Cargo"
    )
    def test_native_compression_reuses_cargo_outputs_until_source_changes(self):
        self.check_cargo_reuse(native=True)

    def check_cargo_reuse(self, *, native):
        checkout = self.root.resolve()
        src = checkout / "rust/src"
        src.mkdir(parents=True)
        store = checkout / "store"
        subprocess.run(
            ["git", "init", "-q", checkout],
            env={"PATH": os.environ["PATH"]},
            check=True,
        )
        (src.parent / "Cargo.toml").write_text(
            '[package]\nname="chapchoo-probe"\nversion="0.1.0"\nedition="2021"\n'
            "[profile.dev]\nincremental=false\n"
        )
        source = src / "lib.rs"
        source.write_text("pub static DATA: [u8; 3_000_000] = [1; 3_000_000];\n")
        command = [
            "cargo",
            "build",
            "--offline",
            "--timings",
            "--manifest-path",
            str(src.parent / "Cargo.toml"),
            "--target-dir",
            str(src.parent / "target"),
        ]
        with patch("scripts.build_metrics.inventory", return_value=[]):
            self.assertEqual(run(store, command, "cargo", checkout=checkout), 0)
            # Drop the fixture's public hard link on filesystems where Cargo
            # shares its inode with the intermediate library.
            (src.parent / "target/debug/libchapchoo_probe.rlib").unlink()
            trim_cargo(store, 0, ceiling=1_000_000)
            if native:
                (library,) = store.glob("*-cargo/debug/deps/*.rlib")
                self.assertTrue(library.stat().st_flags & stat.UF_COMPRESSED)
            else:
                self.assertTrue(list(store.glob("*-cargo/debug/deps/*.rlib.zst")))
            self.assertEqual(run(store, command, "cargo", checkout=checkout), 0)
            self.assertIn(
                "Cargo reused 1/1", (store / "history.log").read_text().splitlines()[-1]
            )
            source.write_text("pub static DATA: [u8; 3_000_000] = [2; 3_000_000];\n")
            self.assertEqual(run(store, command, "cargo", checkout=checkout), 0)
            self.assertIn(
                "Cargo reused 0/1", (store / "history.log").read_text().splitlines()[-1]
            )
            self.assertFalse(list(store.glob("*-cargo/debug/deps/*.rlib.zst")))

    def test_disk_sampling_retries_transient_object_replacement(self):
        metrics = Metrics(self.root, self.root, "server build")
        args = ["du", "-sk", self.root]
        collision = subprocess.CompletedProcess(args, 1, "1\tpartial")
        success = subprocess.CompletedProcess(args, 0, "42\tshared")
        with (
            patch("scripts.build_metrics.inventory", return_value=[]) as inventory,
            patch(
                "scripts.build_metrics.subprocess.run", side_effect=[collision, success]
            ),
        ):
            metrics.sample(refresh=True)
        inventory.assert_called_once()
        self.assertEqual(metrics.shared, 42 * 1024)
        self.assertEqual(metrics.missed_samples, 0)

    def test_reports_reuse_from_fixture_target_without_reading_checkout_timings(self):
        metrics = Metrics(self.root, self.root, "server build")
        metrics.started_ns = 0
        target = self.root / "fixture/target"
        for directory, count in ((target, 15), (self.root / "rust/target", 3)):
            reports = directory / "cargo-timings"
            reports.mkdir(parents=True)
            (reports / "cargo-timing-test.html").write_text(
                f"<td>Fresh units:</td><td>{count}</td><td>Total units:</td><td>16</td>"
            )
        with (
            patch.dict(os.environ, CARGO_TARGET_DIR=str(target)),
            patch.object(metrics, "sample"),
        ):
            metrics.finish(0, 0, 0, self.root)
        self.assertEqual(
            metrics.summaries, ["Cargo reused 15/16 units in unknown time"]
        )

    def test_reports_actual_cargo_reuse(self):
        fixture = self.root / "report.html"
        fixture.write_text(
            "<td>Fresh units:</td><td>15</td><td>Total units:</td><td>16</td><td>Total time:</td><td>1.2s</td>"
        )
        self.assertEqual(reuse(fixture), "Cargo reused 15/16 units in 1.2s")
        self.assertEqual(duration(75.8251), "1m 15.83s")
        fixture.write_text("unexpected report")
        self.assertEqual(reuse(fixture), "Cargo reuse unavailable")

    def test_slow_units_distinguish_library_and_test_checks(self):
        report = """const UNIT_DATA = [
          {"name":"store", "target":" (check)", "duration":91.4, "features":[]},
          {"name":"store", "target":" (check-test)", "duration":79},
          {"name":"small", "target":"", "duration":0.01},
          {"name":"invalid", "target":"", "duration":null}
        ];"""
        self.assertEqual(
            slow_units(report), [(91.4, "store (check)"), (79, "store (check-test)")]
        )
        self.assertEqual(slow_units("const UNIT_DATA = ["), [])

    def test_pressure_drops_old_queries_before_relinking_recent_tests(self):
        debug = self.root / ("a" * 16 + "-cargo") / "debug"
        binary = debug / "deps/feature-fedcba9876543210"
        marker = debug / ".fingerprint/chapchoo-fedcba9876543210/test-feature"
        old = debug / "incremental/chapchoo-fedcba9876543210/s-old/dep-graph.bin"
        fresh = debug / "incremental/chapchoo-new/s-new/dep-graph.bin"
        for path in (binary, marker, old, fresh):
            path.parent.mkdir(parents=True)
            path.write_bytes(b"output")
        stamp = old.stat().st_mtime - 600
        os.utime(old, (stamp, stamp))
        trim_cargo(self.root, 0)
        self.assertTrue(old.exists())
        preserved = sum(
            allocated(p)
            for p in (
                binary,
                marker.parent,
                marker,
                fresh.parent.parent,
                fresh.parent,
                fresh,
            )
        )
        trim_cargo(self.root, 0, ceiling=preserved)
        self.assertFalse(old.parent.parent.exists())
        self.assertTrue(fresh.exists())
        self.assertTrue(binary.exists())
        self.assertTrue(marker.exists())

    def test_pressure_reclaims_old_local_variants_before_active_tests(self):
        debug = self.root / ("a" * 16 + "-cargo") / "debug"
        deps = debug / "deps"
        deps.mkdir(parents=True)
        binary = deps / "feature-fedcba9876543210"
        marker = debug / ".fingerprint/chapchoo-fedcba9876543210/test-feature"
        marker.parent.mkdir(parents=True)
        binary.write_bytes(b"test")
        marker.write_bytes(b"fingerprint")
        stamp = binary.stat().st_mtime
        units = []
        for i in range(4):
            stem = f"libchapchoo_rpc-{i:016x}"
            outputs = [deps / f"{stem}.{extension}" for extension in ("rlib", "rmeta")]
            for path in outputs:
                path.write_bytes(b"library")
                os.utime(path, (stamp - 600 + i, stamp - 600 + i))
            units.append(outputs)
        active = [path for unit in units[1:] for path in unit]
        retained = [binary, marker.parent, marker, *active]
        ceiling = sum(allocated(path) for path in retained)
        trim_cargo(self.root, 0, ceiling=ceiling)
        self.assertTrue(all(path.exists() for path in retained))
        self.assertFalse(any(path.exists() for path in units[0]))
        trim_cargo(self.root, 0, ceiling=ceiling - allocated(binary))
        self.assertFalse(binary.exists())
        self.assertTrue(all(path.exists() for path in active))

    def test_pressure_keeps_dependencies_before_recent_leaf_test_binaries(self):
        debug = self.root / ("a" * 16 + "-cargo") / "debug"
        deps = debug / "deps"
        deps.mkdir(parents=True)
        library = deps / "libcommon-0123456789abcdef.rlib"
        library.write_bytes(b"dependency")
        binary = deps / "feature-fedcba9876543210"
        binary.write_bytes(b"integration")
        fingerprint = debug / ".fingerprint/chapchoo-fedcba9876543210"
        fingerprint.mkdir(parents=True)
        (fingerprint / "test-integration-test-feature").write_bytes(b"hash")
        server = deps / "chapchoo-abcdef0123456789"
        server.write_bytes(b"executable")
        server_info = debug / ".fingerprint/chapchoo-abcdef0123456789"
        server_info.mkdir()
        marker = server_info / "bin-chapchoo"
        marker.write_bytes(b"hash")
        lint = debug / ".fingerprint/chapchoo-1111111111111111"
        lint.mkdir()
        lint_marker = lint / "test-lib-chapchoo"
        lint_marker.write_bytes(b"lint")
        meta = deps / "libchapchoo-1111111111111111.rmeta"
        meta.touch()
        preserved = sum(
            allocated(p)
            for p in (server, server_info, marker, library, lint, lint_marker, meta)
        )
        trim_cargo(self.root, 0, ceiling=preserved)
        self.assertTrue(server.exists())
        self.assertTrue(library.exists())
        self.assertFalse(binary.exists())
        self.assertFalse(fingerprint.exists())
        trim_cargo(
            self.root,
            0,
            ceiling=sum(allocated(p) for p in (library, lint, lint_marker, meta)),
        )
        self.assertTrue(library.exists())
        self.assertTrue(lint_marker.exists())
        self.assertTrue(meta.exists())
        self.assertFalse(server.exists())
        self.assertFalse(server_info.exists())

    def test_combined_check_retains_phase_durations_and_failure(self):
        checkout = self.root / "checkout"
        checkout.mkdir()
        wrapper = Path(__file__).resolve().parents[1] / "build_metrics.py"
        script = checkout / "check-rust.sh"
        script.write_text('set -e\n"$1" "$2" clippy true\n"$1" "$2" tests false\n')
        store = self.root / "store"
        with (
            patch("scripts.build_metrics.inventory", return_value=[]),
            patch("scripts.build_cache.cache_identity", return_value="a" * 16),
        ):
            result = run(
                store,
                ["bash", str(script), sys.executable, str(wrapper)],
                "cargo",
                checkout=checkout,
            )
        self.assertEqual(result, 1)
        history = (store / "history.log").read_text()
        self.assertIn("workspace checks exit 1", history)
        self.assertIn("clippy exit 0 after", history)
        self.assertIn("tests exit 1 after", history)
        self.assertNotIn(str(checkout), history)

    def test_interruption_still_prunes_obsolete_cargo_units(self):
        unit = self.root / ("b" * 16 + "-cargo") / "debug/deps/obsolete.rlib"
        unit.parent.mkdir(parents=True)
        unit.write_bytes(b"obsolete")
        os.utime(unit, (1, 1))
        with (
            patch("scripts.build_cache.execute", side_effect=KeyboardInterrupt),
            patch("scripts.build_cache.LIMIT", 0),
            self.assertRaises(KeyboardInterrupt),
        ):
            run(self.root, ["cargo", "build"], "cargo")
        self.assertFalse(unit.exists())

    def test_wrapper_only_interrupt_stops_compiler_before_removing_active_cache(self):
        store = self.root / "store"
        compiler = self.root / "compiler.py"
        compiler.write_text(
            """
import os, signal
from pathlib import Path

active = Path(os.environ["CARGO_BUILD_BUILD_DIR"])
wrapper = os.getppid()
signal.alarm(8)
signal.signal(signal.SIGINT, signal.SIG_IGN)
pid = os.fork()
if pid:
    os.waitpid(pid, 0)
    raise SystemExit(0)

def finish(*_):
    (active / "final-write").write_text("complete")
    (active.parent / "finished").write_text("stopped")
    raise SystemExit(0)

signal.alarm(8)
signal.signal(signal.SIGINT, finish)
os.kill(wrapper, signal.SIGINT)
signal.pause()
"""
        )
        result = subprocess.run(
            [
                sys.executable,
                "-c",
                (
                    "import sys; from pathlib import Path; from scripts.build_cache import run; "
                    "run(Path(sys.argv[1]), [sys.executable, sys.argv[2]], 'web')"
                ),
                str(store),
                str(compiler),
            ],
            cwd=Path(__file__).resolve().parents[2],
            timeout=12,
            check=False,
        )
        self.assertEqual(result.returncode, 130)
        self.assertEqual((store / "finished").read_text(), "stopped")
        self.assertFalse((store / "active").exists())

    def test_history_distinguishes_commands_without_recording_private_arguments(self):
        for kind, args, expected in [
            ("cargo", "cargo build --bin chapchoo", "server build"),
            ("cargo", "pnpm run tauri build --config private", "desktop build"),
            (
                "cargo",
                "cargo clippy --manifest-path rust/apps/desktop/Cargo.toml",
                "desktop clippy",
            ),
            ("cargo", "bash scripts/check-rust.sh --docs-only", "workspace docs"),
            ("cargo", "python3 scripts/run-rust-tests.py --rpc-clients", "RPC tests"),
            ("web", "node turbo run lint --token private", "web lint"),
            ("ios", "bash swift/scripts/ios.sh test", "ios test"),
        ]:
            with self.subTest(args=args):
                self.assertEqual(activity(kind, args.split()), expected)

    @unittest.skipUnless(shutil.which("zstd"), "local compression requires zstd")
    def test_oversized_snapshot_leaves_a_valid_cache_in_place(self):
        work = self.root / "work"
        work.mkdir()
        (work / "file").write_bytes(os.urandom(16384))
        archive = self.root / "snapshot.tar.zst"
        archive.write_bytes(b"previous")
        pack(work, archive, limit=4096)
        self.assertEqual(archive.read_bytes(), b"previous")
        self.assertFalse(archive.with_suffix(".partial").exists())

    @unittest.skipUnless(shutil.which("zstd"), "local compression requires zstd")
    def test_streaming_snapshot_reclaims_old_entries_before_publication(self):
        work = self.root / "active"
        work.mkdir()
        old = self.root / ("1" * 16 + "-web.tar.zst")
        previous = self.root / ("2" * 16 + "-cargo.tar.zst")
        old.write_bytes(os.urandom(64 * 1024))
        os.utime(old, (1, 1))
        previous.write_bytes(b"previous")
        limit = allocated(old) + allocated(previous)
        (work / "compiler").write_bytes(os.urandom(16384))
        pack(work, previous, limit)
        self.assertFalse(old.exists())
        self.assertNotEqual(previous.read_bytes(), b"previous")
        self.assertLessEqual(allocated(previous), limit)
        self.assertFalse(previous.with_suffix(".partial").exists())

    @unittest.skipUnless(shutil.which("zstd"), "local compression requires zstd")
    def test_nested_snapshot_restores_links_and_timestamps_without_logs(self):
        work = self.root / "active"
        deps = work / "debug/deps"
        deps.mkdir(parents=True)
        library = deps / "name with spaces\nand newline.rlib"
        library.write_bytes(b"library")
        os.utime(library, ns=(1700000000123456789, 1700000000123456789))
        (work / "products").symlink_to("debug/deps")
        (work / "Logs").mkdir()
        (work / "Logs/private").write_bytes(b"diagnostic")
        (deps / "chapchoo-ab123").write_bytes(b"product")
        (work / "empty").mkdir()
        archive = self.root / ("a" * 16 + "-cargo.tar.zst")
        pack(work, archive)
        dest = self.root / "restored"
        dest.mkdir()
        subprocess.run(["tar", "-xf", archive, "-C", dest], check=True)
        self.assertTrue((dest / "products").is_symlink())
        result = dest / "products" / library.name
        self.assertEqual(result.read_bytes(), b"library")
        self.assertEqual(result.stat().st_mtime_ns, library.stat().st_mtime_ns)
        self.assertTrue((dest / "empty").is_dir())
        self.assertFalse((dest / "Logs").exists())
        self.assertEqual((dest / "products/chapchoo-ab123").read_bytes(), b"product")

    @unittest.skipUnless(shutil.which("zstd"), "local compression requires zstd")
    def test_refreshes_a_large_snapshot_without_evicting_unrelated_work(self):
        work = self.root / "active"
        work.mkdir()
        old = self.root / ("a" * 16 + "-web.tar.zst")
        old.write_bytes(b"other checkout")
        os.utime(old, (1, 1))
        archive = self.root / ("b" * 16 + "-cargo.tar.zst")
        limit = 128 * 1024
        for _ in range(3):
            payload = os.urandom(80 * 1024)
            (work / "output").write_bytes(payload)
            pack(work, archive, limit)
            self.assertGreater(allocated(archive), limit // 2)
            self.assertLessEqual(allocated(archive) + allocated(old), limit)
            self.assertEqual(subprocess.check_output(["tar", "-xOf", archive]), payload)
        (work / "output").write_bytes(os.urandom(2 * limit))
        pack(work, archive, limit)
        self.assertEqual(subprocess.check_output(["tar", "-xOf", archive]), payload)
        self.assertEqual(old.read_bytes(), b"other checkout")

    def test_hook_environment_does_not_hide_independent_worktrees(self):
        one = self.root.resolve() / "one"
        two = self.root.resolve() / "two"
        for root in (one, two):
            subprocess.run(
                ["git", "init", "-q", root],
                env={"PATH": os.environ["PATH"]},
                check=True,
            )
        with patch.dict(os.environ, GIT_DIR=str(one / ".git"), GIT_WORK_TREE=str(one)):
            self.assertEqual(worktrees(two), {two})
            self.assertNotEqual(
                cache_identity(one, "cargo"), cache_identity(two, "cargo")
            )

    def test_switching_worktrees_preserves_only_dependency_fingerprints(self):
        first = self.root.resolve() / "first"
        second = first.parent / "second"
        env = {"PATH": os.environ["PATH"]}
        subprocess.run(["git", "init", "-q", first], check=True, env=env)
        subprocess.run(
            ["git", "-C", first, "worktree", "add", "--orphan", "-b", "other", second],
            check=True,
            env=env,
        )
        self.assertEqual(
            cache_identity(first, "cargo"), cache_identity(second, "cargo")
        )
        self.assertEqual(
            cache_identity(first, "swiftpm"), cache_identity(second, "swiftpm")
        )
        self.assertNotEqual(cache_identity(first, "ios"), cache_identity(second, "ios"))
        self.assertNotEqual(cache_identity(first, "web"), cache_identity(second, "web"))
        store = self.root / "cache"
        command = """
import os, sys
from pathlib import Path
profile = Path(os.environ["CARGO_BUILD_BUILD_DIR"]) / "debug"
dependency = profile / ".fingerprint/ring-abc"
local = [profile / path for path in (".fingerprint/chapchoo-0123456789abcdef", "build/chapchoo-protocol-b", "incremental/local")]
binary = profile / "deps/integration-0123456789abcdef"
library = profile / "deps/libring-fedcba9876543210.rlib"
if sys.argv[1] == "seed":
    for path in [dependency, *local]:
        path.mkdir(parents=True)
    binary.parent.mkdir()
    binary.write_bytes(b"obsolete")
    library.write_bytes(b"keep")
else:
    if library.read_bytes() != b"keep" or not dependency.is_dir() or any(p.exists() != (sys.argv[1] == "same") for p in [*local, binary]):
        sys.exit(5)
"""
        with patch("scripts.build_metrics.inventory", return_value=[]):
            for checkout, step in [
                (first, "seed"),
                (first, "same"),
                (second, "switch"),
            ]:
                self.assertEqual(
                    run(
                        store,
                        [sys.executable, "-c", command, step],
                        "cargo",
                        checkout=checkout,
                    ),
                    0,
                )
        self.assertEqual(len(list(store.glob("*-cargo"))), 1)

    def test_only_one_previous_checkout_is_kept_and_under_pressure_it_goes_first(self):
        work = self.root / ("a" * 16 + "-cargo")
        checkout = [self.root / name for name in ("one", "two", "three")]
        work.mkdir()
        for tree in checkout:
            tree.mkdir()
        profile = work / "debug"
        unit = "0" * 16
        fp = profile / ".fingerprint" / f"chapchoo-app-{unit}"
        binary = profile / "deps" / f"app-{unit}"
        binary.parent.mkdir(parents=True)
        for tree in checkout:
            select_cargo_checkout(work, tree)
            self.assertFalse(binary.exists())
            fp.mkdir(parents=True)
            (fp / "test-bin-app").write_bytes(b"hash")
            binary.write_text(tree.name)
        self.assertCountEqual(
            [p.read_text() for p in work.rglob(binary.name)], ["two", "three"]
        )
        retained = sum(allocated(p) for p in (binary, fp, fp / "test-bin-app"))
        trim_cargo(self.root, 0, ceiling=retained)
        self.assertEqual([p.read_text() for p in work.rglob(binary.name)], ["three"])
        self.assertTrue(fp.is_dir())

    @unittest.skipUnless(
        sys.platform == "darwin", "requires macOS filesystem compression"
    )
    def test_native_compression_keeps_previous_worktree_within_the_same_budget(self):
        first = self.root / "one"
        second = self.root / "two"
        store = self.root / "cache"
        work = store / ("a" * 16 + "-cargo")
        for root in (first, second, work):
            root.mkdir(parents=True)
        select_cargo_checkout(work, first)
        unit = "a" * 16
        fp = work / "debug/.fingerprint" / f"chapchoo-demo-{unit}"
        fp.mkdir(parents=True)
        output = work / "debug/deps" / f"libchapchoo_demo-{unit}.rlib"
        output.parent.mkdir()
        output.write_bytes(b"library" * 400_000)
        stamp = output.stat().st_mtime_ns
        select_cargo_checkout(work, second)
        self.assertFalse(output.exists())
        active = output.with_name("libother-bbbbbbbbbbbbbbbb.rlib")
        active.write_bytes(os.urandom(300_000))
        trim_cargo(store, 0, ceiling=1_000_000)
        select_cargo_checkout(work, first)
        self.assertTrue(active.exists())
        self.assertTrue(fp.exists())
        self.assertEqual(output.read_bytes(), b"library" * 400_000)
        self.assertEqual(output.stat().st_mtime_ns, stamp)
        self.assertTrue(output.stat().st_flags & stat.UF_COMPRESSED)

    def test_a_link_in_an_inactive_store_cannot_redirect_eviction(self):
        work = self.root / ("a" * 16 + "-cargo")
        work.mkdir()
        outside = self.root / "other"
        outside.mkdir()
        marker = outside / ".chapchoo-checkout"
        marker.write_text("untouched")
        (work / ".chapchoo-previous").symlink_to(outside)
        with self.assertRaises(RuntimeError):
            trim_cargo(self.root, 0, ceiling=0)
        self.assertEqual(marker.read_text(), "untouched")

    def test_interrupted_switch_never_publishes_mixed_local_outputs(self):
        first = self.root / "first"
        second = self.root / "second"
        work = self.root / "work"
        for directory in (first, second, work):
            directory.mkdir()
        select_cargo_checkout(work, first)
        fp = work / "debug/.fingerprint/chapchoo-app-0123456789abcdef"
        fp.mkdir(parents=True)
        with (
            patch("scripts.cargo_cache.move_local_units", side_effect=InterruptedError),
            self.assertRaises(InterruptedError),
        ):
            select_cargo_checkout(work, second)
        select_cargo_checkout(work, first)
        self.assertFalse(fp.exists())

    def test_recreated_worktree_cannot_restore_the_old_checkouts_fingerprint(self):
        work = self.root / "work"
        checkout = self.root / "one"
        other = self.root / "two"
        for directory in (work, checkout, other):
            directory.mkdir()
        select_cargo_checkout(work, checkout)
        fp = work / "debug/.fingerprint/chapchoo-app-0123456789abcdef"
        fp.mkdir(parents=True)
        select_cargo_checkout(work, other)
        checkout.rename(self.root / "original")
        checkout.mkdir()
        select_cargo_checkout(work, checkout)
        self.assertFalse(fp.exists())

    @unittest.skipUnless(shutil.which("cargo"), "requires a Rust toolchain")
    def test_cargo_runs_edited_source_and_older_worktree_without_stale_binaries(self):
        first = self.root.resolve() / "one"
        other = first.parent / "two"
        store = first.parent / "store"
        git_env = {"PATH": os.environ["PATH"]}
        subprocess.run(["git", "init", "-q", first], env=git_env, check=True)
        subprocess.run(
            ["git", "-C", first, "worktree", "add", "--orphan", "-b", "other", other],
            env=git_env,
            check=True,
        )
        for checkout in (first, other):
            (checkout / "rust/src").mkdir(parents=True)
            (checkout / "rust/Cargo.toml").write_text(
                '[package]\nname = "chapchoo-example"\nversion = "0.1.0"\nedition = "2021"\n'
            )

        def build(checkout, value, *, older=False):
            root = checkout / "rust"
            source = root / "src/main.rs"
            if value is not None:
                source.write_text(f'fn main() {{ println!("{value}"); }}\n')
            if older:
                os.utime(source, (1, 1))
            command = [
                "cargo",
                "build",
                "--offline",
                "--timings",
                "--manifest-path",
                str(root / "Cargo.toml"),
                "--target-dir",
                str(root / "target"),
            ]
            self.assertEqual(run(store, command, "cargo", checkout=checkout), 0)
            binary = root / "target/debug/chapchoo-example"
            return subprocess.check_output([binary], text=True).strip()

        with patch("scripts.build_metrics.inventory", return_value=[]):
            self.assertEqual(build(first, "initial"), "initial")
            self.assertEqual(build(first, "edited"), "edited")
            self.assertEqual(build(first, None), "edited")
            self.assertIn(
                "Cargo reused 1/1", (store / "history.log").read_text().splitlines()[-1]
            )
            self.assertEqual(build(other, "different", older=True), "different")
            self.assertEqual(build(first, None), "edited")
            self.assertIn(
                "Cargo reused 1/1", (store / "history.log").read_text().splitlines()[-1]
            )
            self.assertEqual(build(other, None), "different")
            self.assertEqual(build(first, "backdated", older=True), "backdated")

    def test_inventory_counts_distinct_compiler_files_and_excludes_deliverables(self):
        root = self.root.resolve()
        checkout = root / "one"
        other = root / "two"
        standalone = root / "outside"
        temporary = root / "tmp"
        xcode = root / "DerivedData"
        caches = [
            checkout / "rust/target/debug/deps",
            standalone / "release/deps",
            checkout / "rust/apps/desktop/target/aarch64-apple-darwin/release/build",
            checkout / "swift/.build/ios-run.123/DerivedData/Build",
            other / "swift/.build/TestFlight/DerivedData/SDKExplicitPrecompiledModules",
            other / "typescript/apps/web/.next/cache",
            other / ".turbo",
            temporary / "chapchoo-build.123/target/release/incremental",
            xcode / "Chapchoo-abc/ModuleCache.noindex",
        ]
        for path in caches:
            path.mkdir(parents=True)
            (path / "entry").write_bytes(b"compiler")
        info = other / "typescript/apps/web/tsconfig.tsbuildinfo"
        info.write_text("state")
        caches.append(info)
        (other / "target").symlink_to(checkout / "rust/target")
        os.link(caches[0] / "entry", caches[1] / "link")
        for product in [
            other / "swift/.build/TestFlight/App.xcarchive",
            checkout / "rust/apps/desktop/target/release/bundle",
            temporary / "other-app/target/release/incremental",
            xcode / "OtherApp-abc/Build",
        ]:
            product.mkdir(parents=True)
            (product / "keep").write_bytes(b"product")
        paths = discover({checkout, other}, {temporary}, xcode, targets=(standalone,))
        self.assertSetEqual(set(paths), set(caches))
        self.assertEqual(
            sum(row.size for row in measure(paths)),
            sum(
                allocated(path) + (allocated(path / "entry") if path.is_dir() else 0)
                for path in caches
            ),
        )

    def test_inventory_recognizes_named_xcode_builds_without_counting_archives(self):
        root = self.root.resolve()
        checkout = root / "repo"
        builds = checkout / "swift/.build"
        temp = root / "tmp"
        work = temp / "chapchoo-tests.123/work"
        caches = {
            builds / "OuterDerivedData/DerivedData/Build": "Xcode",
            builds / "taskview/Build": "Xcode",
            builds / "taskview/Index.noindex": "Xcode",
            builds / "prototype/dd/ModuleCache.noindex": "Xcode",
            work / "ios-run.123/DerivedData/Build": "Xcode",
            work / "rpc-codegen/out": "SwiftPM",
            temp
            / "chapchoo-test/ios-run.456/DerivedData/SDKStatCaches.noindex": "Xcode",
        }
        for item in caches:
            item.mkdir(parents=True)
        (builds / "taskview/Build/Intermediates.noindex").mkdir()
        for item in [
            builds / "distribution/Build",
            builds / "release/Chapchoo.xcarchive/ModuleCache.noindex",
            builds / "results.xcresult/A/ModuleCache.noindex",
            root / "other/ModuleCache.noindex",
            temp / "Chapchoo.xcarchive/Build",
            temp / "unrelated/work/ios-run.123/DerivedData/Build",
            work / "ios-run.123/screenshots",
            work / "rpc-codegen/checkouts",
        ]:
            item.mkdir(parents=True)
        (builds / "linked").symlink_to(root / "other")
        (work / "ios-run.linked").symlink_to(builds / "OuterDerivedData")
        self.assertEqual(discover({checkout}, {temp}, root), caches)
        caches[work / "rpc-codegen/checkouts"] = "Swift packages"
        self.assertEqual(
            discover({checkout}, {temp}, root, include_packages=True), caches
        )

    def test_rejects_linked_active_directory(self):
        original = self.root / "original"
        original.mkdir()
        keep = original / "keep"
        keep.write_text("safe")
        (self.root / "active").symlink_to(original)
        with self.assertRaises(RuntimeError):
            run(self.root, [sys.executable, "-V"], "cargo")
        self.assertEqual(keep.read_text(), "safe")

    def test_inventory_counts_only_registered_external_object_stores_once(self):
        base = self.root.resolve()
        objects = base / "external/objects"
        objects.mkdir(parents=True)
        (objects / "liba.rlib").write_bytes(b"dependency")
        (objects / "unused.rlib").write_bytes(b"old")
        deps = base / "target/debug/deps"
        deps.mkdir(parents=True)
        (deps / "liba.rlib").symlink_to(objects / "liba.rlib")
        (deps / "alias.rlib").symlink_to(objects / "liba.rlib")
        self.assertEqual(discover({base}, set(), base), {deps: "Cargo"})
        paths = discover(
            {base}, set(), base, cargo_objects=(objects, objects, deps, Path("/"))
        )
        self.assertEqual(paths, {deps: "Cargo", objects: "Cargo"})
        self.assertEqual(
            sum(row.size for row in measure(paths)),
            sum(
                allocated(p)
                for p in (deps, *deps.iterdir(), objects, *objects.iterdir())
            ),
        )

    def test_unmanaged_cache_does_not_flush_active_shared_work(self):
        subprocess.run(
            ["git", "init", "-q", self.root],
            check=True,
            env={"PATH": os.environ["PATH"]},
        )
        protected = self.root / "external"
        protected.write_bytes(b"external")
        store = self.root / "cache"
        store.mkdir()
        entry = store / ("a" * 16 + "-web.tar.zst")
        entry.write_bytes(b"expendable")
        with patch(
            "scripts.build_metrics.inventory",
            return_value=[Usage("Web", protected, LIMIT)],
        ):
            self.assertEqual(
                run(store, [sys.executable, "-V"], "cargo", checkout=self.root), 0
            )
        self.assertTrue(entry.exists())
        self.assertIn("1000.0 MB", (store / "history.log").read_text())
        self.assertEqual(protected.read_bytes(), b"external")
