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


@dataclass
class FirstAddressTap:
    in_case: bool = False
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

    def needs_sample(self, now: float) -> bool:
        return (
            not self.finished
            and self.started_at is not None
            and now - self.started_at >= SAMPLE_AFTER
        )


def app_path_pattern(device: UUID) -> str:
    return (
        rf"^/\S*/CoreSimulator/Devices/{device}/data/Containers/Bundle/Application/"
        r"[^\s/]+/Chapchoo\.app/Chapchoo"
    )


def simulator_app_pid(processes: str, device: UUID, uid: int) -> int | None:
    executable = re.compile(app_path_pattern(device) + r"(?:\s|$)", re.IGNORECASE)
    matches = []
    for row in processes.splitlines():
        fields = row.split(maxsplit=2)
        if len(fields) != 3:
            continue
        owner, pid, command = fields
        if owner == str(uid) and pid.isdecimal() and executable.match(command):
            matches.append(int(pid))
    return matches[0] if len(matches) == 1 else None


def confirmed_app_path(pid: int, device: UUID) -> str | None:
    pidpath = ctypes.CDLL("/usr/lib/libproc.dylib").proc_pidpath
    pidpath.argtypes = (ctypes.c_int, ctypes.c_void_p, ctypes.c_uint32)
    pidpath.restype = ctypes.c_int
    path = ctypes.create_string_buffer(4096)
    if pidpath(pid, path, len(path)) <= 0:
        return None
    value = os.fsdecode(path.value)
    return (
        value if re.fullmatch(app_path_pattern(device), value, re.IGNORECASE) else None
    )


def sample_app(
    device: UUID, directory: Path, still_pending: Callable[[], bool]
) -> None:
    try:
        processes = subprocess.check_output(
            ["/bin/ps", "-axww", "-o", "uid=,pid=,command="], text=True, timeout=2
        )
        pid = simulator_app_pid(processes, device, os.getuid())
        if pid is None or confirmed_app_path(pid, device) is None:
            print("sample=skipped-no-verified-app", flush=True)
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


def drain(output: BinaryIO, tap: FirstAddressTap) -> bool:
    # Return true only at the current end of the log. Cap each batch so even
    # a noisy producer cannot prevent the observer from checking for shutdown.
    for _ in range(1024):
        if tap.finished:
            break
        offset = output.tell()
        line = output.readline()
        if not line.endswith(b"\n"):
            output.seek(offset)
            return True
        was_pending = tap.started_at is not None
        tap.observe(line.decode("utf-8", errors="replace"), time.monotonic())
        if not was_pending and tap.started_at is not None:
            print("observer=first-tap-seen", flush=True)
    return False


def watch(device: UUID, directory: Path) -> None:
    stopped = False

    def stop(_signum: int, _frame: object) -> None:
        nonlocal stopped
        stopped = True

    signal.signal(signal.SIGTERM, stop)
    tap = FirstAddressTap()
    print("observer=started", flush=True)
    with (directory / "test.log").open("rb") as output:

        def still_pending() -> bool:
            return (
                drain(output, tap)
                and not stopped
                and tap.needs_sample(time.monotonic())
            )

        while not stopped and not tap.finished:
            if still_pending():
                sample_app(device, directory, still_pending)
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
