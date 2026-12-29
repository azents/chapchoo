"""Keep a bounded working set of Cargo artifacts under the shared build lock."""

from __future__ import annotations

import os
import re
import stat
import time
from collections import defaultdict
from pathlib import Path

# One full build can exceed the retention target in libraries alone. Allow
# one recent working set, with a shared ceiling across profiles and clones.
HOT_LIMIT = 4_000_000_000
RECENT = 24 * 60 * 60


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

    # A leaf executable can be rebuilt independently. Removing a foundation
    # crate instead can invalidate the entire graph on the next edit.
    def priority(key: tuple[Path, str]) -> tuple[int, float]:
        if ages[key] < cutoff:
            return (0, ages[key])
        return (leaves.get(key, 3), ages[key])

    for key in sorted(groups, key=priority):
        if total <= target or (total <= ceiling and ages[key] >= cutoff):
            break
        for item in reversed(groups[key]):
            if item.is_symlink() or not item.is_dir():
                item.unlink()
            elif not any(item.iterdir()):
                item.rmdir()
        total -= sizes[key]
