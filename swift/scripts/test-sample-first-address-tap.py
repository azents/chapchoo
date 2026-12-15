"""Verify the address tap trigger and owned process selection."""

import io
import runpy
import unittest
from pathlib import Path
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


class OwnedProcessTest(unittest.TestCase):
    device = UUID("046752B5-3365-46DF-A825-A17F5387051C")
    path = (
        "/Users/runner/Library/Developer/CoreSimulator/Devices/"
        f"{str(device).upper()}/data/Containers/Bundle/Application/abc/Chapchoo.app/Chapchoo"
    )

    def test_selects_only_owned_executable_on_requested_device(self) -> None:
        rows = (
            f" 502 42 {self.path} -SomeArgument\n"
            f" 501 12 {self.path}\n"
            f" 502 17 /bin/sh {self.path}\n"
            f" 502 72 {self.path.replace(str(self.device).upper(), 'other-device')}\n"
            f" 502 82 {self.path}-other"
        )
        self.assertEqual(observer["simulator_app_pid"](rows, self.device, 502), 42)

    def test_refuses_ambiguous_app(self) -> None:
        rows = f"502 42 {self.path}\n502 43 {self.path}"
        self.assertIsNone(observer["simulator_app_pid"](rows, self.device, 502))

    def test_case_advancing_during_pid_lookup_does_not_sample(self) -> None:
        tap = observer["FirstAddressTap"](in_case=True, started_at=0)
        output = io.BytesIO()
        sample_app = observer["sample_app"]

        def ps_output(*_args: object, **_kwargs: object) -> str:
            output.write(
                b'    t =    25.24s Type text into "server-address" TextField\n'
            )
            output.seek(0)
            return f"502 42 {self.path}"

        def still_pending() -> bool:
            return observer["drain"](output, tap) and tap.needs_sample(12)

        with (
            patch.dict(
                sample_app.__globals__, {"confirmed_app_path": lambda *_: self.path}
            ),
            patch.object(observer["os"], "getuid", return_value=502),
            patch.object(observer["subprocess"], "check_output", side_effect=ps_output),
            patch.object(observer["subprocess"], "run") as sample,
        ):
            sample_app(self.device, Path("."), still_pending)
        sample.assert_not_called()

    def test_unconfirmed_executable_does_not_sample(self) -> None:
        sample_app = observer["sample_app"]
        with (
            patch.dict(sample_app.__globals__, {"confirmed_app_path": lambda *_: None}),
            patch.object(observer["os"], "getuid", return_value=502),
            patch.object(
                observer["subprocess"],
                "check_output",
                return_value=f"502 42 {self.path}",
            ),
            patch.object(observer["subprocess"], "run") as sample,
        ):
            sample_app(self.device, Path("."), lambda: True)
        sample.assert_not_called()


if __name__ == "__main__":
    unittest.main()
