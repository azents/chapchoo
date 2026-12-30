"""Measure local build latency, queueing, disk use and Cargo reuse."""

from __future__ import annotations

import fcntl
import json
import os
import re
import signal
import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path
from typing import IO

if __package__:
    from .build_inventory import LIMIT, inventory
else:
    from build_inventory import LIMIT, inventory


def duration(seconds: float) -> str:
    minutes, seconds = divmod(round(seconds, 2), 60)
    return f"{int(minutes)}m {seconds:.2f}s"


def activity(kind: str, command: list[str]) -> str:
    """Identify the workload without recording command lines or user arguments."""
    names = {Path(arg).name for arg in command}
    if "check-rust.sh" in names:
        return "workspace docs" if "--docs-only" in command else "workspace checks"
    if "check-rpc.sh" in names:
        return "RPC checks"
    if "check-change-loss.sh" in names:
        return "change delivery checks"
    if "generate-rpc-clients.sh" in names:
        return "RPC generation"
    if "package-desktop-macos.sh" in names:
        return "desktop package"
    if "check-standalone-macos.sh" in names:
        return "desktop integration"
    if "run-rust-tests.py" in names:
        return "RPC tests" if "--rpc-clients" in command else "workspace tests"
    action = next(
        (
            arg
            for arg in command
            if arg
            in {
                "build",
                "check",
                "ci",
                "clippy",
                "doc",
                "format",
                "format:check",
                "generate",
                "lint",
                "lint:fix",
                "test",
                "typecheck",
            }
        ),
        None,
    )
    target = kind
    if (
        "tauri" in names
        or "@chapchoo/desktop" in command
        or any(arg.endswith("apps/desktop/Cargo.toml") for arg in command)
    ):
        target = "desktop"
    elif "--workspace" in command:
        target = "workspace"
    elif "chapchoo" in command and "--bin" in command:
        target = "server"
    return f"{target} {action}" if action else target


def acquire(lock: IO[str], start: float) -> float:
    next_notice = 10
    while True:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return time.monotonic() - start
        except BlockingIOError:
            elapsed = time.monotonic() - start
            if elapsed >= next_notice:
                print(
                    f"Waiting for the Chapchoo build lock ({duration(elapsed)})",
                    file=sys.stderr,
                    flush=True,
                )
                next_notice += 60
            time.sleep(0.25)


def slow_units(html: str) -> list[tuple[float, str]]:
    """Read the pinned Cargo report as data. Ignore unsupported report formats."""
    _, marker, payload = html.partition("const UNIT_DATA = ")
    if not marker:
        return []
    try:
        records, _ = json.JSONDecoder().raw_decode(payload.lstrip())
    except (ValueError, RecursionError):
        return []
    if not isinstance(records, list):
        return []
    units: list[tuple[float, str]] = []
    for record in records:
        if not isinstance(record, dict):
            continue
        name, target, seconds = (
            record.get("name"),
            record.get("target"),
            record.get("duration"),
        )
        if not (
            isinstance(name, str)
            and re.fullmatch(r"[\w-]+", name)
            and isinstance(target, str)
            and re.fullmatch(r"[\w ().:-]*", target)
            and type(seconds) in (int, float)
            and 1 <= seconds < 1e9
        ):
            continue
        units.append((seconds, name + target))
    return sorted(units, reverse=True)[:3]


def reuse(report: Path) -> str:
    html = report.read_text(errors="replace")
    counts = dict(
        re.findall(
            r"<td>(Fresh units|Total units|Total time):</td><td>([^<]+)</td>", html
        )
    )
    if "Fresh units" not in counts or "Total units" not in counts:
        return "Cargo reuse unavailable"
    summary = f"Cargo reused {counts['Fresh units']}/{counts['Total units']} units in {counts.get('Total time', 'unknown time')}"
    units = slow_units(html)
    if units:
        summary += ", longest " + ", ".join(
            f"{name} {duration(seconds)}" for seconds, name in units
        )
    return summary


class Metrics:
    def __init__(self, directory: Path, checkout: Path | None, kind: str):
        self.start = time.monotonic()
        self.directory = directory
        self.checkout = checkout
        self.kind = kind
        self.peak = 0
        self.current = None
        self.shared = 0
        self.outside = 0
        self.latest_scan = None
        self.warned = False
        self.missed_samples = 0
        self.summaries: list[str] = []
        self.max_load = os.getloadavg()[0]

    def sample(self, *, refresh: bool) -> None:
        if not self.checkout:
            return
        now = time.monotonic()
        self.max_load = max(self.max_load, os.getloadavg()[0])
        try:
            if refresh or self.latest_scan is None or now - self.latest_scan >= 20:
                self.outside = sum(
                    row.size for row in inventory(self.checkout, Path.home())
                )
                self.latest_scan = now
            # Cargo can replace an object while du walks the build directory.
            # Retry the shared directory once, leaving the outside scan intact.
            result = subprocess.run(
                ["du", "-sk", self.directory],
                capture_output=True,
                text=True,
                check=False,
            )
            if result.returncode:
                result = subprocess.run(
                    result.args, capture_output=True, text=True, check=True
                )
            self.shared = int(result.stdout.split()[0]) * 1024
            current = self.outside + self.shared
        except (OSError, subprocess.CalledProcessError) as exc:
            self.current = None
            self.missed_samples += 1
            print(
                f"Build cache measurement incomplete ({exc.__class__.__name__})",
                file=sys.stderr,
            )
            return
        self.current = current
        self.peak = max(self.peak, current)
        if current > LIMIT and not self.warned:
            print(
                f"Cache above target during {self.kind} ({current / 1e6:.1f} MB, {self.outside / 1e6:.1f} MB outside shared storage)",
                file=sys.stderr,
                flush=True,
            )
            self.warned = True

    def finish(self, queued: float, runtime: float, status: int, work: Path) -> None:
        if not self.checkout:
            return
        self.sample(refresh=True)
        # Source acceptance builds publish their executable and timings to
        # a fixture-owned target while sharing compiler units with other builds.
        target = os.environ.get("CARGO_TARGET_DIR")
        bases = (
            (Path(target),)
            if target and Path(target).is_absolute()
            else (
                work,
                self.checkout / "rust/target",
                self.checkout / "rust/apps/desktop/target",
            )
        )
        for base in bases:
            for report in (base / "cargo-timings").glob("cargo-timing-*.html"):
                try:
                    if (
                        not report.is_symlink()
                        and report.stat().st_mtime_ns >= self.started_ns
                    ):
                        self.summaries.append(reuse(report))
                except OSError as exc:
                    self.summaries.append(
                        f"Cargo timing report unavailable ({exc.__class__.__name__})"
                    )
        elapsed = time.monotonic() - self.start
        if self.missed_samples:
            self.summaries.append(f"Missed disk samples: {self.missed_samples}")
        retained = (
            f"{self.current / 1e6:.1f} MB (shared {self.shared / 1e6:.1f} MB, "
            f"outside {self.outside / 1e6:.1f} MB)"
            if self.current is not None
            else "unknown"
        )
        summary = (
            f"{self.kind} exit {status} in {duration(elapsed)} "
            f"(queue {duration(queued)}, command {duration(runtime)}, "
            f"overhead {duration(elapsed - queued - runtime)}), "
            f"sampled peak {self.peak / 1e6:.1f} MB, retained {retained}, "
            f"peak 1m load {self.max_load:.1f}"
        )
        line = " | ".join(
            [time.strftime("%Y-%m-%d %H:%M:%S"), summary, *self.summaries]
        )
        print(line, file=sys.stderr)
        history = self.directory / "history.log"
        if not history.is_symlink():
            try:
                previous = (
                    history.read_text(errors="replace").splitlines()[-99:]
                    if history.is_file()
                    else []
                )
                history.write_text("\n".join([*previous, line, ""]))
            except OSError as exc:
                print(
                    f"Build history unavailable ({exc.__class__.__name__})",
                    file=sys.stderr,
                )


def stop_build(proc: subprocess.Popen) -> None:
    """Stop the owned process group before the wrapper reclaims its files."""
    # The group leader can exit before its compiler children. Poll the entire
    # group, reaping the leader as soon as possible. Give fixtures a chance to
    # run their interrupt handlers before forcing a stop.
    try:
        os.killpg(proc.pid, signal.SIGINT)
        deadline = time.monotonic() + 3
        while time.monotonic() < deadline:
            proc.poll()
            os.killpg(proc.pid, 0)
            time.sleep(0.05)
        os.killpg(proc.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    proc.wait()


@contextmanager
def build_process(command: list[str], managed: bool, **kwargs):
    if not managed:
        # Nested phase timers must stay inside the outer wrapper's group.
        with subprocess.Popen(command, **kwargs) as proc:
            yield proc, []
        return

    cancelled = []

    def request_stop(signum, _frame):
        # Defer cleanup until Popen has returned a process we can safely reap.
        if not cancelled:
            cancelled.append(signum)

    previous = {}
    try:
        for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            previous[sig] = signal.signal(sig, request_stop)
        with subprocess.Popen(command, start_new_session=True, **kwargs) as proc:
            try:
                yield proc, cancelled
            except BaseException:
                stop_build(proc)
                raise
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)


def execute(
    command: list[str], label: str, *, monitor: Metrics | None, **kwargs
) -> int:
    start = time.monotonic()
    if monitor:
        monitor.started_ns = time.time_ns()
    threshold = 180 if label.split()[-1] in ("clippy", "lint", "lint:fix") else 300
    next_sample = start + 5
    with build_process(command, monitor is not None, **kwargs) as (proc, cancelled):
        while True:
            try:
                status = proc.wait(timeout=0.25 if monitor else 5)
                if cancelled:
                    raise SystemExit(128 + cancelled[0])
                break
            except subprocess.TimeoutExpired:
                if cancelled:
                    raise SystemExit(128 + cancelled[0]) from None
                if time.monotonic() < next_sample:
                    continue
                next_sample = time.monotonic() + 5
                if monitor:
                    monitor.sample(refresh=False)
                elapsed = time.monotonic() - start
                if elapsed >= threshold:
                    print(
                        f"{label} still running after {duration(elapsed)}",
                        file=sys.stderr,
                        flush=True,
                    )
                    threshold += 60
    if not monitor:
        summary = f"{label} exit {status} after {duration(time.monotonic() - start)}"
        print(summary, file=sys.stderr)
        descriptor = os.environ.get("CHAPCHOO_PHASE_FD")
        if descriptor and descriptor.isdecimal():
            try:
                os.write(int(descriptor), (summary + "\n").encode())
            except OSError:
                print("Build phase history unavailable", file=sys.stderr)
    return status


if __name__ == "__main__":
    sys.exit(execute(sys.argv[2:], sys.argv[1], monitor=None))
