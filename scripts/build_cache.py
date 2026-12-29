"""Serialize local builds and reuse compiler state across Chapchoo worktrees."""

from __future__ import annotations

import argparse
import hashlib
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
from collections import defaultdict, deque
from pathlib import Path
from typing import BinaryIO

if __package__:
    from .build_inventory import LIMIT, git_output, shared_store
    from .build_metrics import Metrics, acquire, activity, execute
    from .cargo_cache import restore_libraries, retire_expanded, trim_cargo
else:
    from build_inventory import LIMIT, git_output, shared_store
    from build_metrics import Metrics, acquire, activity, execute
    from cargo_cache import restore_libraries, retire_expanded, trim_cargo

ROOT = Path(__file__).resolve().parents[1]


def macos_build_defaults(env: dict[str, str]) -> None:
    """Use the same SDK defaults as Apple's Git shim for terminal builds."""
    if sys.platform != "darwin" or "SDKROOT" in env:
        return
    # cc-rs fingerprints CPATH and SDKROOT. Alternating a terminal build and
    # a Git hook otherwise invalidates SQLite and the TLS dependency trees.
    settings = subprocess.run(
        ["/usr/bin/xcrun", "env"],
        env={k: env[k] for k in ("HOME", "PATH", "DEVELOPER_DIR") if k in env},
        capture_output=True,
        check=False,
    )
    if settings.returncode == 0:
        for line in os.fsdecode(settings.stdout).splitlines():
            name, _, value = line.partition("=")
            if name in {"SDKROOT", "CPATH", "LIBRARY_PATH"} and value:
                env.setdefault(name, value)


def cache_identity(checkout: Path, kind: str) -> str:
    scope = os.fsencode(checkout)
    if kind == "cargo":
        scope = git_output(
            checkout, "rev-parse", "--path-format=absolute", "--git-common-dir"
        ).rstrip(b"\n")
    return hashlib.sha256(
        scope + os.fsencode(f":{platform.machine()}:{kind}")
    ).hexdigest()[:16]


def select_cargo_checkout(work: Path, checkout: Path) -> None:
    """Keep external dependencies, invalidating all Chapchoo path crates on a switch."""
    owner = work / ".chapchoo-checkout"
    if owner.is_symlink():
        raise RuntimeError("Unexpected Cargo checkout marker link")
    identity = os.fsencode(checkout)
    if owner.is_file() and owner.read_bytes() == identity:
        return
    # A different worktree can have older source timestamps. Force Cargo to
    # rebuild the workspace and its build scripts even in that case.
    for fingerprints in work.rglob(".fingerprint"):
        if fingerprints.is_symlink() or not fingerprints.is_dir():
            continue
        profile = fingerprints.parent
        # An invalidated unit's outputs are no longer reusable, including test
        # binaries that may have a different name from their owning package.
        invalidated = {
            entry.name.rsplit("-", 1)[-1]
            for entry in fingerprints.glob("chapchoo-*")
            if re.search(r"-[a-f0-9]{16}$", entry.name)
        }
        for outputs in (profile / "deps", profile / "examples"):
            if outputs.is_symlink() or not outputs.is_dir():
                continue
            for path in outputs.iterdir():
                unit = re.search(r"-([a-f0-9]{16})(?:\.|$)", path.name)
                if unit and unit[1] in invalidated and not path.is_dir():
                    path.unlink()
        for base in (fingerprints, profile / "build"):
            if base.is_symlink():
                continue
            for entry in base.glob("chapchoo-*"):
                if entry.is_dir() and not entry.is_symlink():
                    shutil.rmtree(entry)
        incremental = profile / "incremental"
        if incremental.is_dir() and not incremental.is_symlink():
            shutil.rmtree(incremental)
    # Record the switch before invoking Cargo. A failed or interrupted build
    # may already have written new fingerprints when the next checkout runs.
    owner.unlink(missing_ok=True)
    owner.write_bytes(identity)


def allocated(path: Path) -> int:
    return path.lstat().st_blocks * 512


def entries(directory: Path) -> tuple[int, deque[list[Path]]]:
    """Group snapshots, Turbo entries and Webpack packs in last-use order."""
    groups: dict[str, list[Path]] = defaultdict(list)
    total = 0
    for path in directory.iterdir():
        if path.name == "active" or re.fullmatch(r"[0-9a-f]{16}-cargo", path.name):
            continue
        total += allocated(path)
        if path.is_symlink():
            continue
        if path.name == "turbo" and path.is_dir():
            for item in path.rglob("*"):
                total += allocated(item)
                if (
                    item.parent == path
                    and not item.is_symlink()
                    and item.is_file()
                    and re.fullmatch(
                        r"[0-9a-f]{16}(?:-(?:meta|manifest)\.json|\.tar\.zst)",
                        item.name,
                    )
                ):
                    groups[item.name[:16]].append(item)
        elif path.is_dir() and re.fullmatch(r"[0-9a-f]{16}-webpack", path.name):
            # Webpack already stores compressed packs. Keep the index and its
            # chunks together, independently for each app and compiler.
            for app in path.iterdir():
                total += allocated(app)
                if app.is_symlink() or not app.is_dir():
                    continue
                for compiler in app.iterdir():
                    members = [compiler]
                    if compiler.is_dir() and not compiler.is_symlink():
                        members.extend(compiler.rglob("*"))
                    total += sum(allocated(item) for item in members)
                    groups[str(compiler)] = members
        elif path.is_file() and re.fullmatch(
            r"[0-9a-f]{16}-(cargo|ios|web)\.tar\.zst", path.name
        ):
            groups[path.name].append(path)

    def last_use(group: list[Path]) -> int:
        latest = 0
        for path in group:
            if path.is_symlink() or not path.is_dir():
                info = path.lstat()
                latest = max(latest, info.st_atime_ns, info.st_mtime_ns)
        return latest

    return total, deque(sorted(groups.values(), key=last_use))


def evict(total: int, groups: deque[list[Path]], limit: int) -> int:
    while total > limit and groups:
        for path in reversed(groups.popleft()):
            total -= allocated(path)
            if path.is_dir() and not path.is_symlink():
                path.rmdir()
            else:
                path.unlink()
    return total


def prune(directory: Path, limit: int = LIMIT) -> int:
    return evict(*entries(directory), limit)


def snapshot_files(work: Path, manifest: BinaryIO) -> None:
    """Keep related compiler outputs adjacent in the compression window."""
    for directory, folders, files in os.walk(work):
        relative = Path(directory).relative_to(work)
        folders[:] = sorted(
            name
            for name in folders
            if name not in {"Index.noindex", "Logs"} and not name.endswith(".dSYM")
        )
        for name in folders + sorted(files):
            if name.endswith(".xctestrun"):
                continue
            manifest.write(b"./" + os.fsencode(relative / name) + b"\0")


def compress(
    work: Path,
    manifest: BinaryIO,
    output: BinaryIO,
    writable: int,
    capacity: int,
) -> int:
    """Measure the full stream but only write within currently free space."""
    manifest.seek(0)
    args = ["tar", "--format=pax", "--no-recursion", "-cf", "-", "--null", "-T", "-"]
    size = 0
    with subprocess.Popen(
        args, cwd=work, stdin=manifest, stdout=subprocess.PIPE
    ) as tar:
        assert tar.stdout is not None
        with subprocess.Popen(
            ["zstd", "-q", "--single-thread", "-3", "--long=27", "-c"],
            stdin=tar.stdout,
            stdout=subprocess.PIPE,
        ) as encoder:
            tar.stdout.close()
            assert encoder.stdout is not None
            with encoder.stdout:
                while chunk := encoder.stdout.read(256 * 1024):
                    size += len(chunk)
                    if size > capacity:
                        encoder.terminate()
                        tar.terminate()
                        return size
                    if size <= writable:
                        output.write(chunk)
            if encoder.wait() or tar.wait():
                raise RuntimeError("Could not archive build intermediates")
    return size


def pack(work: Path, archive: Path, limit: int = LIMIT) -> None:
    """Replace only complete snapshots and preserve useful entries on overflow."""
    temporary = archive.with_suffix(".partial")
    occupied, groups = entries(archive.parent)
    groups = deque(group for group in groups if archive not in group)
    previous = allocated(archive) if archive.exists() else 0
    evictable = sum(allocated(path) for group in groups for path in group)
    try:
        with temporary.open("xb") as output, tempfile.TemporaryFile() as manifest:
            snapshot_files(work, manifest)
            block = os.statvfs(temporary).f_frsize
            writable = max(0, limit - occupied) // block * block
            capacity = max(0, limit - occupied + previous + evictable) // block * block
            size = compress(work, manifest, output, writable, capacity)
            if size > capacity:
                print("Snapshot exceeds available cache budget", file=sys.stderr)
                return
            if size > writable:
                # The old and new snapshots cannot coexist. Only reclaim space
                # after verifying the new snapshot fits, then replay the stream.
                output.seek(0)
                output.truncate()
                if previous:
                    archive.unlink()
                    occupied -= previous
                required = (size + block - 1) // block * block
                occupied = evict(occupied, groups, limit - required)
                writable = (limit - occupied) // block * block
                if compress(work, manifest, output, writable, writable) > writable:
                    raise RuntimeError("Build cache changed during compression")
        if allocated(temporary) + occupied <= limit:
            temporary.replace(archive)
    finally:
        temporary.unlink(missing_ok=True)


def run(
    directory: Path, command: list[str], kind: str, *, checkout: Path | None = None
) -> int:
    label = activity(kind, command)
    snapshot = kind != "cargo" and label not in ("web format", "web format:check")
    metrics = Metrics(directory, checkout, label)
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    if directory.is_symlink() or directory.stat().st_uid != os.getuid():
        raise RuntimeError("Unexpected build cache owner or location")
    if any((directory / name).is_symlink() for name in ("active", "turbo", "lock")):
        raise RuntimeError("Unexpected link in local build cache")
    with (directory / "lock").open("a") as lock:
        queued = acquire(lock, metrics.start)
        # Stable paths let Cargo and Xcode validate their own fingerprints.
        for partial in directory.glob("*.tar.partial"):
            if re.fullmatch(
                r"[0-9a-f]{16}-(cargo|ios|web)\.tar\.partial", partial.name
            ):
                partial.unlink()
        work = directory / "active"
        if work.exists():
            shutil.rmtree(work)
        identity = cache_identity(checkout or ROOT, kind)
        if kind == "cargo":
            work = directory / f"{identity}-cargo"
            if work.is_symlink():
                raise RuntimeError("Unexpected Cargo cache link")
        metrics.sample(refresh=True)
        archive = directory / f"{identity}-{kind}.tar.zst"
        env = dict(
            os.environ,
            TURBO_CACHE_DIR=str(directory / "turbo"),
            CHAPCHOO_BUILD_CACHE_ACTIVE="1",
        )
        env.setdefault("CARGO_BUILD_JOBS", "2")
        env.setdefault("RUST_TEST_THREADS", "1")
        env.setdefault("TURBO_CONCURRENCY", "2")
        env.setdefault("RAYON_NUM_THREADS", "2")
        env.setdefault("PLAYWRIGHT_WORKERS", "1")
        env.setdefault("IOS_BUILD_JOBS", "2")
        if kind in ("cargo", "web"):
            macos_build_defaults(env)
            env["CARGO_BUILD_BUILD_DIR"] = str(work)
            webpack = directory / f"{identity}-webpack"
            if webpack.is_symlink():
                raise RuntimeError("Unexpected Webpack cache link")
            env["CHAPCHOO_WEBPACK_CACHE"] = str(webpack)
        elif kind == "ios":
            env["IOS_DERIVED_DATA_PATH"] = str(work / "DerivedData")
            env["IOS_CODEGEN_SCRATCH"] = str(work / "rpc-codegen")
        status = 1
        restored = {}
        work.mkdir(exist_ok=kind == "cargo")
        try:
            if archive.is_symlink():
                raise RuntimeError("Unexpected archive link")
            if kind == "cargo":
                select_cargo_checkout(work, checkout or ROOT)
                restored = restore_libraries(work, directory / "active")
            elif snapshot and archive.exists():
                restore = subprocess.run(
                    ["tar", "-xf", str(archive), "-C", str(work)], check=False
                )
                if restore.returncode:
                    shutil.rmtree(work)
                    work.mkdir()
                    archive.unlink()
                else:
                    archive.touch()
                    print(
                        f"Restored {archive.name} ({allocated(archive) / 1e6:.1f} MB)",
                        file=sys.stderr,
                        flush=True,
                    )
            with tempfile.TemporaryFile(mode="w+t") as phases:
                env["CHAPCHOO_PHASE_FD"] = str(phases.fileno())
                started = time.monotonic()
                status = execute(
                    command,
                    label,
                    monitor=metrics,
                    env=env,
                    pass_fds=(lock.fileno(), phases.fileno()),
                )
                runtime = time.monotonic() - started
                phases.seek(0)
                metrics.summaries.extend(phases.read().splitlines())
            metrics.sample(refresh=False)
            if snapshot and status == 0 and any(work.iterdir()):
                pack(work, archive)
                metrics.sample(refresh=False)
        finally:
            if kind == "cargo":
                retire_expanded(restored)
                if (directory / "active").exists():
                    shutil.rmtree(directory / "active")
            else:
                shutil.rmtree(work)
            # Reclaim obsolete files on interrupted builds as well as regular exits.
            other = prune(directory)
            # Only Cargo writes into the shared Rust stores. A cached Turbo
            # check should not walk every Rust fingerprint and object file.
            if kind == "cargo":
                trim_cargo(directory, max(0, LIMIT - metrics.outside - other))
        metrics.finish(queued, runtime, status, work)
        return status


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=("cargo", "ios", "web"))
    parser.add_argument("command", nargs=argparse.REMAINDER)
    options = parser.parse_args()
    if not options.command:
        parser.error("Expected a build or lint command")
    if os.environ.get("CHAPCHOO_BUILD_CACHE_ACTIVE") == "1":
        sys.exit(subprocess.call(options.command))
    if sys.platform == "darwin":
        # Keep interactive work ahead of compilers. Darwin's additional
        # background I/O throttle also delays every compiler metadata read.
        options.command = [
            "/usr/bin/nice",
            "-n",
            "15",
            "/usr/sbin/taskpolicy",
            "-c",
            "utility",
            *options.command,
        ]
    sys.exit(
        run(shared_store(Path.home()), options.command, options.kind, checkout=ROOT)
    )
