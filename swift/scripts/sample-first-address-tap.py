"""Capture an app stack when the first ConnectedChat address tap stalls."""

import ctypes
import os
import re
import signal
import subprocess
import sys
import time
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from typing import BinaryIO
from uuid import UUID

CASE = (
    "Test Case '-[ChapchooUITests.ConnectedChatTests "
    "testAuthorizedChatRestoresAfterRelaunchAndDisablesOfflineSend]'"
)
ACTION = re.compile(r"^\s*t =\s*\d+\.\d+s (\S.*)$")
TAP = 'Tap "server-address" TextField'
SAMPLE_AFTER = 7
TIMELINE_LIMIT = 1024 * 1024  # Matches the live collector's file cap.
LOG_STAMP = r"[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]{3}"
TEST_START = re.compile(rf"Start Test at ({LOG_STAMP})")
PROCESS_UPDATE = re.compile(
    rf"^(?P<stamp>{LOG_STAMP}) "
    r"\S+\s+testmanagerd\[[^\]]+\] "
    r"\[com\.apple\.dt\.xctest:Default\] <XCTDProcessMonitor: [^>]+> "
    r"passing update com\.chapchoo\.ios@(?P<bundle>/.*?\.app)"
    r"(?: processName: Chapchoo)? pid: (?P<pid>[0-9]{1,10}) "
    r"state: (?P<state>.+?) to "
)
INSTALLED_BUNDLE = re.compile(
    r"/.+/CoreSimulator/Devices/(?P<device>[0-9a-fA-F-]{36})/"
    r"data/Containers/Bundle/Application/[^/\s]+/Chapchoo\.app"
)


@dataclass
class FirstAddressTap:
    in_case: bool = False
    case_start: str | None = None
    started_at: float | None = None
    finished: bool = False

    def observe(self, line: str, now: float) -> None:
        if self.finished:
            return
        if line.startswith(CASE):
            self.in_case = line.rstrip() == f"{CASE} started."
            self.finished = not self.in_case
        if self.in_case and (action := ACTION.match(line)):
            if self.started_at is not None:
                self.finished = True
            elif action[1] == TAP:
                self.started_at = now
            elif (start := TEST_START.fullmatch(action[1])) and self.case_start is None:
                self.case_start = start[1]

    def needs_sample(self, now: float) -> bool:
        return (
            not self.finished
            and self.started_at is not None
            and now - self.started_at >= SAMPLE_AFTER
        )


@dataclass(frozen=True)
class ForegroundApp:
    pid: int
    executable: str


def foreground_app(
    timeline: str, device: UUID, case_start: str
) -> ForegroundApp | None:
    latest: ForegroundApp | None = None
    latest_stamp = ""
    for line in timeline.splitlines():
        if not (event := PROCESS_UPDATE.match(line)):
            continue
        bundle, pid_text, state, stamp = event.group("bundle", "pid", "state", "stamp")
        if stamp < case_start:
            continue
        installed = INSTALLED_BUNDLE.fullmatch(bundle)
        if installed and installed["device"].lower() != str(device):
            continue
        pid = int(pid_text)
        if not installed and not (pid == 0 and state == "not running"):
            continue
        # XCTest can report a build path with pid 0 between app launches.
        candidate = None
        if installed and state == "running foreground" and 0 < pid < 2**31:
            candidate = ForegroundApp(pid, f"{bundle}/Chapchoo")
        if stamp > latest_stamp:
            latest_stamp, latest = stamp, candidate
        elif stamp == latest_stamp and candidate != latest:
            latest = None
    return latest


def live_foreground_app(
    directory: Path, device: UUID, case_start: str
) -> ForegroundApp | None:
    try:
        with (directory / "simulator-timeline.log").open("rb") as output:
            data = output.read(TIMELINE_LIMIT)
    except OSError as exc:
        print(f"observer=timeline-unavailable:{exc}", file=sys.stderr, flush=True)
        return None
    if len(data) == TIMELINE_LIMIT or (data and not data.endswith(b"\n")):
        print("observer=timeline-capped-or-incomplete", flush=True)
        return None
    return foreground_app(data.decode("utf-8", errors="replace"), device, case_start)


def process_executable(pid: int) -> str | None:
    pidpath = ctypes.CDLL("/usr/lib/libproc.dylib").proc_pidpath
    pidpath.argtypes = (ctypes.c_int, ctypes.c_void_p, ctypes.c_uint32)
    pidpath.restype = ctypes.c_int
    path = ctypes.create_string_buffer(4096)
    if pidpath(pid, path, len(path)) <= 0:
        return None
    return os.fsdecode(path.value)


def process_is_owned(pid: int) -> bool:
    owner = subprocess.check_output(
        ["/bin/ps", "-p", str(pid), "-o", "uid="], text=True, timeout=2
    )
    return owner.strip() == str(os.getuid())


def sample_app(
    device: UUID,
    directory: Path,
    case_start: str,
    candidate: ForegroundApp,
    still_pending: Callable[[], bool],
) -> None:
    if live_foreground_app(directory, device, case_start) != candidate:
        print("sample=skipped-foreground-changed", flush=True)
        return
    try:
        pid = candidate.pid
        if not process_is_owned(pid) or process_executable(pid) != candidate.executable:
            print("sample=skipped-no-verified-app", flush=True)
            return
        if live_foreground_app(directory, device, case_start) != candidate:
            print("sample=skipped-foreground-changed", flush=True)
            return
        if not still_pending():
            print("sample=skipped-test-advanced", flush=True)
            return
        print(f"sample=requested pid={pid}", flush=True)
        result = subprocess.run(
            [
                "/usr/bin/sample",
                str(pid),
                "1",
                "10",
                "-file",
                str(directory / "first-address-tap-stack.log"),
            ],
            check=False,
            timeout=5,
        )
        print(f"sample=exit:{result.returncode}", flush=True)
    except (OSError, subprocess.SubprocessError) as exc:
        print(f"sample=failed:{exc}", file=sys.stderr, flush=True)


def drain(
    output: BinaryIO, tap: FirstAddressTap, first_tap_seen: Callable[[], None]
) -> bool:
    # Return true only at the current end of the log. Cap each batch so even
    # a noisy producer cannot prevent the observer from checking for shutdown.
    for _ in range(1024):
        if tap.finished:
            break
        offset = output.tell()
        line = output.readline()
        if not line.endswith(b"\n"):
            output.seek(offset)
            return not line
        was_pending = tap.started_at is not None
        tap.observe(line.decode("utf-8", errors="replace"), time.monotonic())
        if not was_pending and tap.started_at is not None:
            first_tap_seen()
    return False


def watch(device: UUID, directory: Path) -> None:
    stopped = False

    def stop(_signum: int, _frame: object) -> None:
        nonlocal stopped
        stopped = True

    signal.signal(signal.SIGTERM, stop)
    tap = FirstAddressTap()
    candidate: ForegroundApp | None = None
    print("observer=started", flush=True)
    with (directory / "test.log").open("rb") as output:

        def first_tap_seen() -> None:
            nonlocal candidate
            print("observer=first-tap-seen", flush=True)
            if tap.case_start is None:
                return
            candidate = live_foreground_app(directory, device, tap.case_start)
            if candidate is not None:
                print(f"observer=foreground-at-tap pid={candidate.pid}", flush=True)

        def still_pending() -> bool:
            return (
                drain(output, tap, first_tap_seen)
                and not stopped
                and tap.needs_sample(time.monotonic())
            )

        while not stopped and not tap.finished:
            if still_pending():
                if tap.case_start is None:
                    print("sample=skipped-no-test-start-timestamp", flush=True)
                elif candidate is None:
                    print("sample=skipped-no-live-foreground-at-tap", flush=True)
                else:
                    sample_app(
                        device, directory, tap.case_start, candidate, still_pending
                    )
                return
            # This poll is limited to the detached observer, not an XCTest wait.
            if not stopped and not tap.finished:
                time.sleep(0.25)
    print(
        f"sample=not-triggered first_tap_seen={str(tap.started_at is not None).lower()}",
        flush=True,
    )


if __name__ == "__main__":
    watch(UUID(sys.argv[1]), Path(sys.argv[2]))
