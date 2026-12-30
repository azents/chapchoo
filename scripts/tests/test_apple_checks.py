"""Contracts for PR-time Apple coverage and the macOS push gate."""

from __future__ import annotations

import contextlib
import io
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts import apple_push as push
from scripts import apple_tests as scope


class AppleSelectionTests(unittest.TestCase):
    def test_linux_only_changes(self):
        self.assertEqual(
            push.plan(
                {
                    "README.md",
                    "rust/apps/desktop/README.md",
                    "typescript/apps/desktop/App.tsx",
                    "rust/apps/chapchoo/src/provider.rs",
                }
            ),
            [],
        )

    def test_simulator_suites(self):
        chat = push.IOS + "Sources/Features/Chat/AgentChatView.swift"
        entry = push.IOS + "UITests/ServerEntryTests.swift"
        unit = push.IOS + "Tests/MarkdownTests.swift"
        for changes, expected in (
            ({chat}, "chat"),
            ({entry}, "entry"),
            ({unit}, "unit"),
            ({unit, entry}, "entry"),
            ({entry, chat}, "all"),
            ({"DESIGN.md"}, "all"),
            ({push.IOS + "project.yml"}, "all"),
            ({"swift/scripts/ios.sh"}, "all"),
            ({"typescript/packages/ui/src/profileColors.json"}, "all"),
        ):
            self.assertEqual(
                push.plan(changes),
                [["bash", "swift/scripts/ios.sh", "local-test", expected]],
            )

    def test_paired_and_native_inputs(self):
        for path, modes in (
            ("rust/apps/desktop/native/attachment_identity.c", ["desktop"]),
            ("rust/crates/persistence/migrations/sqlite/1/up.sql", ["desktop"]),
            ("rust/apps/chapchoo/src/connector.rs", ["desktop"]),
            ("rust/crates/relay/tests/support/mod.rs", ["relay"]),
            ("rust/crates/relay/src/lib.rs", ["all"]),
            ("swift/tools/relay-probe/Probe.swift", ["relay"]),
            (push.BINDING, ["all", "relay"]),
            ("proto/chapchoo/control.proto", ["desktop"]),
            ("proto/chapchoo/relay.proto", ["all", "all"]),
            (".github/workflows/ios.yaml", ["all", "all"]),
        ):
            self.assertEqual([cmd[-1] for cmd in push.plan({path})], modes, path)

    def test_empty_or_deleted_branches(self):
        self.assertEqual(
            push.changes(["(delete) 0000 refs/heads/topic 1234"], "origin"), set()
        )

    def test_git_range_rename_and_wrong_worktree(self):
        with tempfile.TemporaryDirectory() as temp, contextlib.chdir(temp):

            def git(*args):
                return subprocess.check_output(["git", *args], text=True).strip()

            git("init", "-q")
            file = Path(push.IOS) / "Sources/View.swift"
            file.parent.mkdir(parents=True)
            file.write_text("import SwiftUI\n")
            git("add", ".")
            git(
                "-c",
                "user.email=test@example.org",
                "-c",
                "user.name=test",
                "commit",
                "-qm",
                "initial",
            )
            first = git("rev-parse", "HEAD")
            git("update-ref", "refs/remotes/origin/main", first)
            git("mv", str(file), "moved.txt")
            git(
                "-c",
                "user.email=test@example.org",
                "-c",
                "user.name=test",
                "commit",
                "-qm",
                "rename",
            )
            head = git("rev-parse", "HEAD")
            for base in (first, "0" * 40):
                changed = push.changes(
                    [f"HEAD {head} refs/heads/topic {base}"], "origin"
                )
                self.assertEqual(changed, {str(file), "moved.txt"})
            with self.assertRaises(SystemExit):
                push.changes([f"HEAD {first} refs/heads/old {head}"], "origin")
            Path("moved.txt").write_text("dirty")
            with self.assertRaises(SystemExit):
                push.clean_head(head)

    def test_failures_are_not_cached_and_success_is_scoped_to_the_sdk(self):
        with tempfile.TemporaryDirectory() as temp:
            stamp = Path(temp) / "stamp"
            with (
                patch.object(push.sys, "platform", "darwin"),
                patch.object(push.sys, "argv", ["hook", "origin"]),
                patch.object(push.sys, "stdin", io.StringIO("")),
                patch.object(push, "changes", return_value={"DESIGN.md"}),
                patch.object(
                    push,
                    "git",
                    side_effect=lambda *args: (
                        str(stamp)
                        if "--git-path" in args
                        else ""
                        if "status" in args
                        else "head"
                    ),
                ),
                patch.object(push, "check"),
                patch.object(
                    push.subprocess, "check_output", return_value="Xcode 27"
                ) as sdk,
                patch.object(
                    push.subprocess,
                    "run",
                    side_effect=subprocess.CalledProcessError(1, "test"),
                ) as run,
            ):
                with self.assertRaises(subprocess.CalledProcessError):
                    push.main()
                self.assertFalse(stamp.exists())
                run.side_effect = None
                push.main()
                push.main()
                self.assertEqual(run.call_count, 2)
                sdk.return_value = "Xcode 27.3"
                push.main()
                self.assertEqual(run.call_count, 3)


class AppleScopeTests(unittest.TestCase):
    def test_growth_of_existing_tests_and_new_suites(self):
        limits = {"file": {"tests": 1, "lines": 4, "reason": "UIKit"}}
        self.assertFalse(list(scope.violations({"file": [1, 4]}, limits)))
        for counts in ({"file": [2, 4]}, {"file": [1, 5]}, {"new": [1, 1]}):
            self.assertTrue(list(scope.violations(counts, limits)))

    def test_raising_a_limit_requires_reviewable_reason(self):
        base = {"file": {"tests": 1, "lines": 4, "reason": "UIKit"}}
        limits = {"file": {"tests": 2, "lines": 4, "reason": "UIKit"}}
        self.assertTrue(list(scope.increases(limits, base)))
        limits["file"]["reason"] = "Verify keyboard avoidance after rotation"
        self.assertFalse(list(scope.increases(limits, base)))

    def test_counts_inline_rust_async_and_swift_ui_methods(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for file, code in (
                (
                    "rust/apps/desktop/src/example.rs",
                    'fn production() {}\n#[cfg(test)]\nmod tests {\n#[tokio::test(flavor="multi_thread")]\nasync fn check() {}\n}',
                ),
                (push.IOS + "UITests/Journey.swift", "  func testJourney() {}\n"),
                (push.IOS + "Tests/Logic.swift", "  @Test func example() {}\n"),
            ):
                path = root / file
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(code)
            counts = scope.inventory(root)
            self.assertEqual(sum(value[0] for value in counts.values()), 3)
            self.assertEqual(counts["rust/apps/desktop/src/example.rs"], [1, 5])

    def test_missing_selection_fails_and_slow_journeys_warn(self):
        unit = "Test run with 60 tests in 0 suites passed after 4.435 seconds."
        scope.report("unit", unit)
        with self.assertRaises(SystemExit):
            scope.report("all", unit)
        with self.assertRaises(SystemExit):
            scope.report("unit", "Test run with 0 tests passed")
        with contextlib.redirect_stdout(io.StringIO()) as output:
            scope.report(
                "chat",
                unit
                + "\nTest Suite 'ConnectedChatTests' passed\nTest Case 'ConnectedChatTests.testChat' passed (200.1 seconds).",
            )
            scope.desktop_times("test result: ok. 29 passed; finished in 65.03s")
        self.assertEqual(output.getvalue().count("::warning::"), 2)
