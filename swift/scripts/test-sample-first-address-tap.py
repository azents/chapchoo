"""Verify the address tap trigger and owned process selection."""

import io
import runpy
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
from uuid import UUID

observer = runpy.run_path(str(Path(__file__).with_name("sample-first-address-tap.py")))


class TapTriggerTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tap = observer["FirstAddressTap"]()

    def first_tap(self) -> None:
        self.tap.observe(f"{observer['CASE']} started.", 0)
        self.tap.observe('    t =    18.23s Tap "server-address" TextField', 4)

    def test_watchdog_deadline_applies_to_first_tap_only(self) -> None:
        self.first_tap()
        self.tap.observe("    t =    18.90s     Wait for com.chapchoo.ios to idle", 5)
        self.assertFalse(self.tap.needs_sample(10.99))
        self.assertTrue(self.tap.needs_sample(11))

    def test_normal_entry_disarms_and_later_tap_cannot_arm(self) -> None:
        self.first_tap()
        self.tap.observe(
            "    t =    21.60s Type 'http:' into \"server-address\" TextField", 8
        )
        self.tap.observe('    t =   131.20s Tap "server-address" TextField', 134)
        self.assertFalse(self.tap.needs_sample(150))

    def test_never_arms_in_another_case(self) -> None:
        self.tap.observe(
            "Test Case '-[ChapchooUITests.ServerEntryTests testFreshLaunch]' started.",
            0,
        )
        self.tap.observe('    t =    18.23s Tap "server-address" TextField', 1)
        self.assertFalse(self.tap.needs_sample(20))


class ForegroundAppTest(unittest.TestCase):
    device = UUID("046752B5-3365-46DF-A825-A17F5387051C")
    case_start = "2026-12-15 16:05:22.670"
    bundle = (
        "/Users/runner/Library/Developer/CoreSimulator/Devices/"
        f"{str(device).upper()}/data/Containers/Bundle/Application/abc/Chapchoo.app"
    )
    executable = f"{bundle}/Chapchoo"

    def event(
        self, time: str, path: str, pid: int, state: str = "running foreground"
    ) -> str:
        return (
            f"2026-12-15 16:05:{time} Df testmanagerd[123:456] "
            "[com.apple.dt.xctest:Default] <XCTDProcessMonitor: 0x123> "
            f"passing update com.chapchoo.ios@{path} pid: {pid} state: {state} "
            "to Optional(<XCTDProcessManagementServicesProvider: 0x456>)\n"
        )

    def test_uses_latest_exact_device_foreground(self) -> None:
        other_bundle = self.bundle.replace(str(self.device).upper(), str(UUID(int=1)))
        events = (
            self.event("29.981", self.bundle, 42).replace(
                " pid:", " processName: Chapchoo pid:"
            )
            + self.event("28.232", self.bundle, 19)
            + self.event("30.142", other_bundle, 57)
        )
        candidate = observer["foreground_app"](events, self.device, self.case_start)
        self.assertEqual(candidate, observer["ForegroundApp"](42, self.executable))

    def test_previous_case_foreground_cannot_supply_pid(self) -> None:
        events = self.event("21.999", self.bundle, 19)
        self.assertIsNone(
            observer["foreground_app"](events, self.device, self.case_start)
        )

    def test_stopped_or_ambiguous_process_cannot_supply_pid(self) -> None:
        first = self.event("29.981", self.bundle, 42)
        for next_event in (
            self.event("30.011", self.bundle, 42, "not running"),
            self.event("30.011", self.bundle, 42, "running background"),
            self.event("30.011", "/Release Products/Chapchoo.app", 0, "not running"),
            self.event("30.011", self.bundle, 0),
            self.event("29.981", self.bundle, 43),
        ):
            with self.subTest(next_event=next_event):
                self.assertIsNone(
                    observer["foreground_app"](
                        first + next_event, self.device, self.case_start
                    )
                )

    def test_missing_partial_and_capped_live_logs_fail_closed(self) -> None:
        with (
            TemporaryDirectory() as root,
            patch("sys.stderr", new_callable=io.StringIO),
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            directory = Path(root)
            live = directory / "simulator-timeline.log"
            event = self.event("29.981", self.bundle, 42)
            (directory / "simulator-timeline-backfill.log").write_text(event)
            self.assertIsNone(
                observer["live_foreground_app"](directory, self.device, self.case_start)
            )
            for payload in (event + "unfinished", "x" * observer["TIMELINE_LIMIT"]):
                live.write_text(payload)
                self.assertIsNone(
                    observer["live_foreground_app"](
                        directory, self.device, self.case_start
                    )
                )

    def test_watch_samples_verified_candidate_once(self) -> None:
        watch = observer["watch"]
        with (
            TemporaryDirectory() as root,
            patch("sys.stdout", new_callable=io.StringIO) as status,
            patch.object(observer["signal"], "signal"),
            patch.object(observer["time"], "monotonic", side_effect=[0, 0, 0, 7, 7]),
            patch.object(observer["time"], "sleep"),
            patch.dict(
                watch.__globals__,
                {"process_executable": lambda _: self.executable},
            ),
            patch.object(observer["os"], "getuid", return_value=502),
            patch.object(
                observer["subprocess"], "check_output", return_value=" 502\n"
            ) as ps,
            patch.object(observer["subprocess"], "run") as sample,
        ):
            directory = Path(root)
            (directory / "test.log").write_text(
                f"{observer['CASE']} started.\n"
                f"    t =     0.13s Start Test at {self.case_start}\n"
                '    t =    20.70s Tap "server-address" TextField\n'
            )
            (directory / "simulator-timeline.log").write_text(
                self.event("29.981", self.bundle, 42)
            )
            sample.return_value.returncode = 0
            watch(self.device, directory)
            self.assertIn("sample=exit:0", status.getvalue())
        ps.assert_called_once_with(
            ["/bin/ps", "-p", "42", "-o", "uid="], text=True, timeout=2
        )
        sample.assert_called_once_with(
            [
                "/usr/bin/sample",
                "42",
                "1",
                "10",
                "-file",
                str(directory / "first-address-tap-stack.log"),
            ],
            check=False,
            timeout=5,
        )

    def test_case_advancing_during_pid_lookup_does_not_sample(self) -> None:
        sample_app = observer["sample_app"]
        candidate = observer["ForegroundApp"](42, self.executable)
        tap = observer["FirstAddressTap"](in_case=True, started_at=0)
        output = io.BytesIO()

        def process_is_owned(_pid: int) -> bool:
            output.write(
                b'    t =    25.24s Type text into "server-address" TextField\n'
            )
            output.seek(0)
            return True

        def still_pending() -> bool:
            return observer["drain"](output, tap, lambda: None) and tap.needs_sample(12)

        with (
            patch("sys.stdout", new_callable=io.StringIO) as status,
            patch.dict(
                sample_app.__globals__,
                {
                    "live_foreground_app": lambda *_: candidate,
                    "process_is_owned": process_is_owned,
                    "process_executable": lambda _: self.executable,
                },
            ),
            patch.object(observer["subprocess"], "run") as sample,
        ):
            sample_app(
                self.device, Path("."), self.case_start, candidate, still_pending
            )
            self.assertIn("sample=skipped-test-advanced", status.getvalue())
        sample.assert_not_called()

    def test_incomplete_xctest_output_is_not_caught_up(self) -> None:
        tap = observer["FirstAddressTap"](in_case=True, started_at=0)
        output = io.BytesIO(b"    t =    25.24s Type")
        self.assertFalse(observer["drain"](output, tap, lambda: None))
        self.assertEqual(output.tell(), 0)

    def test_unverified_owner_or_executable_does_not_sample(self) -> None:
        for owned, path in (
            (False, self.executable),
            (True, None),
            (True, self.executable.replace("/abc/", "/different-install/")),
        ):
            with (
                self.subTest(owned=owned, path=path),
                patch("sys.stdout", new_callable=io.StringIO) as status,
                patch.object(observer["subprocess"], "run") as sample,
            ):
                sample_app = observer["sample_app"]
                candidate = observer["ForegroundApp"](42, self.executable)
                with patch.dict(
                    sample_app.__globals__,
                    {
                        "live_foreground_app": lambda *_, result=candidate: result,
                        "process_is_owned": lambda _, result=owned: result,
                        "process_executable": lambda _, result=path: result,
                    },
                ):
                    sample_app(
                        self.device, Path("."), self.case_start, candidate, lambda: True
                    )
                self.assertIn("sample=skipped-no-verified-app", status.getvalue())
                sample.assert_not_called()

    def test_relaunch_while_checking_executable_does_not_sample(self) -> None:
        sample_app = observer["sample_app"]
        candidate = observer["ForegroundApp"](42, self.executable)
        with TemporaryDirectory() as root:
            directory = Path(root)
            timeline = directory / "simulator-timeline.log"
            timeline.write_text(self.event("29.981", self.bundle, 42))

            def process_executable(_pid: int) -> str:
                with timeline.open("a") as output:
                    output.write(self.event("30.011", self.bundle, 43))
                return self.executable

            with (
                patch("sys.stdout", new_callable=io.StringIO) as status,
                patch.dict(
                    sample_app.__globals__,
                    {
                        "process_is_owned": lambda _: True,
                        "process_executable": process_executable,
                    },
                ),
                patch.object(observer["subprocess"], "run") as sample,
            ):
                sample_app(
                    self.device, directory, self.case_start, candidate, lambda: True
                )
                self.assertIn("sample=skipped-foreground-changed", status.getvalue())
                sample.assert_not_called()


@unittest.skipUnless(sys.platform == "darwin", "requires macOS process inspection")
class DarwinProcessTest(unittest.TestCase):
    def test_can_verify_owner_and_executable_of_running_process(self) -> None:
        with subprocess.Popen(["/bin/cat"], stdin=subprocess.PIPE) as process:
            self.assertTrue(observer["process_is_owned"](process.pid))
            path = observer["process_executable"](process.pid)
            self.assertIsNotNone(path)
            self.assertTrue(Path(path).samefile("/bin/cat"))


if __name__ == "__main__":
    unittest.main()
