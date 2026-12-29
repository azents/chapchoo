"""Keep a bounded working set of Cargo artifacts under the shared build lock."""

from __future__ import annotations

import filecmp
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from pathlib import Path

# One full build can exceed the retention target in libraries alone. Allow
# one recent working set, with a shared ceiling across profiles and clones.
HOT_LIMIT = 4_000_000_000
RECENT = 24 * 60 * 60
LIBRARY = re.compile(r"lib[\w-]+-[0-9a-f]{16}\.(?:rlib|rmeta)")
EXECUTABLE = re.compile(r"[\w-]+-[0-9a-f]{16}")
MACRO = re.compile(r"lib[\w-]+-[0-9a-f]{16}\.dylib")
MIN_ARTIFACT = 512_000 if sys.platform == "darwin" else 2_000_000


def eligible_output(path: Path, profile: Path, *, leaf: bool) -> bool:
    """Only compact known compiler outputs, never arbitrary build-script data."""
    if path.parent == profile / "deps":
        if LIBRARY.fullmatch(path.name):
            return True
        return sys.platform == "darwin" and bool(
            MACRO.fullmatch(path.name) or (leaf and EXECUTABLE.fullmatch(path.name))
        )
    return (
        sys.platform == "darwin"
        and path.parent.parent == profile / "build"
        and (
            path.name in ("build-script-build", "build-script-main")
            or bool(
                re.fullmatch(r"build_script_(?:build|main)-[0-9a-f]{16}", path.name)
            )
        )
    )


def compact_macos(path: Path, info: os.stat_result) -> bool:
    """Keep large Cargo outputs directly usable without unpacking on every run."""
    if sys.platform != "darwin" or not os.access("/usr/bin/ditto", os.X_OK):
        return False
    with tempfile.TemporaryDirectory(dir=path.parent) as folder:
        copy = Path(folder) / path.name
        result = subprocess.run(
            ["/usr/bin/ditto", "--noclone", "--hfsCompression", path, copy],
            check=False,
        )
        if result.returncode:
            return False
        candidate = copy.lstat()
        if (
            candidate.st_mode != info.st_mode
            or candidate.st_size != info.st_size
            or candidate.st_blocks >= info.st_blocks
            or not candidate.st_flags & stat.UF_COMPRESSED
            or not filecmp.cmp(path, copy, shallow=False)
            or path.lstat().st_ctime_ns != info.st_ctime_ns
        ):
            return False
        os.utime(copy, ns=(info.st_atime_ns, info.st_mtime_ns))
        copy.replace(path)
        return True


def transcode(source: Path, target: Path, *, unpack: bool) -> bool:
    """Publish complete zstd streams only, preserving Cargo's nanosecond timestamps."""
    info = source.lstat()
    if not stat.S_ISREG(info.st_mode) or os.path.lexists(target):
        return False
    with tempfile.NamedTemporaryFile(dir=source.parent, delete=False) as output:
        tmp = Path(output.name)
        try:
            mode = ["-d"] if unpack else ["-1", "--single-thread"]
            result = subprocess.run(
                ["zstd", "-qq", *mode, "-c", source], stdout=output, check=False
            )
            if result.returncode or (
                not unpack and tmp.stat().st_blocks >= info.st_blocks
            ):
                return False
            os.utime(tmp, ns=(info.st_atime_ns, info.st_mtime_ns))
            tmp.replace(target)
            return True
        finally:
            tmp.unlink(missing_ok=True)


def restore_libraries(work: Path, scratch: Path) -> dict[Path, tuple[Path, int]]:
    """Expand managed libraries before Cargo validates their fingerprints."""
    restored = {}
    available = shutil.which("zstd")
    for base, dirs, files in os.walk(work):
        if len(Path(base).relative_to(work).parts) >= 3:
            dirs.clear()
        if Path(base).name != "deps":
            continue
        dirs.clear()
        for name in files:
            if not name.endswith(".zst") or not LIBRARY.fullmatch(name[:-4]):
                continue
            packed = Path(base) / name
            library = packed.with_suffix("")
            if available and transcode(packed, library, unpack=True):
                # Never leave an old stream in the live store during compilation.
                # An interrupted rebuild may remove or replace the library.
                scratch.mkdir(exist_ok=True)
                saved = packed.replace(scratch / str(len(restored)))
                restored[library] = (saved, library.stat().st_ctime_ns)
            else:
                # A corrupt stream is a miss. On interruption the live file wins.
                packed.unlink()
    return restored


def retire_expanded(restored: dict[Path, tuple[Path, int]]) -> None:
    """Reuse the compressed copy only if Cargo left the restored file untouched."""
    for library, (saved, stamp) in restored.items():
        if library.is_file() and library.lstat().st_ctime_ns == stamp:
            info = library.stat()
            os.utime(saved, ns=(info.st_atime_ns, info.st_mtime_ns))
            saved.replace(library.with_suffix(library.suffix + ".zst"))
            library.unlink()
        else:
            saved.unlink()


def trim_cargo(directory: Path, target: int, ceiling: int = HOT_LIMIT) -> None:
    """Evict cold units first, preserving dependency metadata with its library."""
    groups: dict[tuple[Path, str], list[Path]] = defaultdict(list)
    ages: dict[tuple[Path, str], float] = defaultdict(float)
    sizes: dict[tuple[Path, str], int] = defaultdict(int)
    leaves: dict[tuple[Path, str], int] = {}
    seen = set()
    for store in directory.iterdir():
        if not re.fullmatch(r"[0-9a-f]{16}-cargo", store.name) or store.is_symlink():
            continue
        for base, dirs, files in os.walk(store):
            parent = Path(base)
            rel = parent.relative_to(store).parts
            for name in dirs + files:
                path = parent / name
                parts = (*rel, name)
                # Never evict the owner marker or lock files. Cargo handles
                # intermediate invalidation for missing compiler outputs.
                if name.startswith(".cargo-") or name == ".chapchoo-checkout":
                    continue
                key = (path, name)
                for i, part in enumerate(parts[:-1]):
                    if part in {
                        ".fingerprint",
                        "deps",
                        "build",
                        "incremental",
                        "examples",
                    }:
                        unit = parts[i + 1]
                        match = re.search(r"-([a-f0-9]{16})(?:\.|$)", unit)
                        key = (store.joinpath(*parts[:i]), match[1] if match else unit)
                        if part == ".fingerprint":
                            if name.startswith("test-"):
                                leaves[key] = 1
                            elif name.startswith(("bin-", "example-")):
                                leaves[key] = 2
                        break
                else:
                    if (
                        name
                        in {
                            ".fingerprint",
                            "deps",
                            "build",
                            "incremental",
                            "examples",
                            "debug",
                            "release",
                        }
                        or len(parts) == 1
                    ):
                        continue
                info = path.lstat()
                if not stat.S_ISDIR(info.st_mode):
                    ages[key] = max(ages[key], info.st_atime, info.st_mtime)
                inode = (info.st_dev, info.st_ino)
                if inode not in seen:
                    sizes[key] += info.st_blocks * 512
                    seen.add(inode)
                groups[key].append(path)
    total = sum(sizes.values())
    cutoff = time.time() - RECENT

    # Clippy also emits test and binary fingerprints, but only writes
    # metadata. Evicting those small records forces a full lint of the crate.
    leaves = {
        key: rank
        for key, rank in leaves.items()
        if any(
            path.parent.name in {"deps", "examples"} and not path.suffix
            for path in groups[key]
        )
    }

    # A leaf executable can be rebuilt independently. Removing a foundation
    # crate instead can invalidate the entire graph on the next edit.
    def priority(key: tuple[Path, str]) -> tuple[int, float]:
        if ages[key] < cutoff:
            return (0, ages[key])
        return (leaves.get(key, 3), ages[key])

    compressed = False
    for key in sorted(groups, key=priority):
        if total <= target or (total <= ceiling and ages[key] >= cutoff):
            break
        if not compressed and priority(key)[0] >= (
            1 if sys.platform == "darwin" else 2
        ):
            compressed = True
            zstd = shutil.which("zstd")
            # A unit-test binary can cost more than a minute to compile.
            # Try to keep the entire recent graph before dropping any leaves.
            candidates = [
                (path.lstat().st_blocks, path, group, index)
                for group, files in groups.items()
                if ages[group] >= cutoff
                and (sys.platform == "darwin" or group not in leaves)
                for index, path in enumerate(files)
                if len(group[0].relative_to(directory).parts) in (2, 3)
                and eligible_output(path, group[0], leaf=group in leaves)
            ]
            for blocks, path, group, index in sorted(candidates, reverse=True):
                # Once under pressure, finish compacting the eligible macOS
                # working set to leave room for edits without extra unpacking.
                if (
                    blocks * 512 < MIN_ARTIFACT
                    or total <= target
                    or (total <= ceiling and sys.platform != "darwin")
                ):
                    break
                info = path.lstat()
                if (
                    not stat.S_ISREG(info.st_mode)
                    or info.st_nlink != 1
                    or (sys.platform == "darwin" and info.st_flags & stat.UF_COMPRESSED)
                ):
                    continue
                try:
                    native = compact_macos(path, info)
                except OSError:
                    # Filesystem compression is optional on the build volume.
                    native = False
                if not native:
                    if total <= ceiling or not zstd or not LIBRARY.fullmatch(path.name):
                        continue
                    packed = path.with_suffix(path.suffix + ".zst")
                    if not transcode(path, packed, unpack=False):
                        continue
                    path.unlink()
                    groups[group][index] = packed
                    path = packed
                saved = (blocks - path.stat().st_blocks) * 512
                sizes[group] -= saved
                total -= saved
            if total <= ceiling:
                break
        for item in reversed(groups[key]):
            if item.is_symlink() or not item.is_dir():
                item.unlink()
            elif not any(item.iterdir()):
                item.rmdir()
        total -= sizes[key]
