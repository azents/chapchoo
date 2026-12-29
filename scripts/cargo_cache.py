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
from collections.abc import Iterator
from pathlib import Path

if __package__:
    from .build_inventory import worktrees
else:
    from build_inventory import worktrees

# One full build can exceed the retention target in libraries alone. Allow
# one recent working set, with a shared ceiling across profiles and clones.
HOT_LIMIT = 4_000_000_000
# Server builds, workspace tests and desktop tests can each resolve a
# different feature graph for the same local library in the debug profile.
LOCAL_GRAPHS = 3
LOCAL_RLIB = re.compile(r"(libchapchoo(?:_\w+)?)-[a-f0-9]{16}\.rlib(?:\.zst)?")
RECENT = 24 * 60 * 60
OWNER = ".chapchoo-checkout"
PREVIOUS = ".chapchoo-previous"
MOVING = ".chapchoo-moving"
LIBRARY = re.compile(r"lib[\w-]+-[0-9a-f]{16}\.(?:rlib|rmeta)")
EXECUTABLE = re.compile(r"[\w-]+-[0-9a-f]{16}")
NATIVE_LIBRARY = re.compile(r"lib[\w-]+-[0-9a-f]{16}\.(?:dylib|a)")
MIN_ARTIFACT = 128_000 if sys.platform == "darwin" else 2_000_000


def checkout_id(checkout: Path) -> bytes:
    """Distinguish a new checkout even if it reoccupies an old worktree path."""
    root = checkout.stat()
    git = checkout / ".git"
    marker = git.lstat() if git.exists() else root
    stamp = marker.st_ctime_ns if stat.S_ISREG(marker.st_mode) else 0
    identity = f"{root.st_dev}:{root.st_ino}:{marker.st_ino}:{stamp}"
    return os.fsencode(checkout) + b"\0" + identity.encode()


def backdated_inputs(checkout: Path, since: int) -> bool:
    """Cargo checks mtimes. Reject restored files that kept an older timestamp."""
    for subtree in ("rust", "proto", "infra", ".cargo"):
        root = checkout / subtree
        if root.is_symlink():
            return True
        if not root.is_dir():
            continue
        for base, dirs, files in os.walk(root):
            if "target" in dirs:
                dirs.remove("target")
            for name in files:
                try:
                    info = (Path(base) / name).lstat()
                except FileNotFoundError:
                    return True
                if info.st_ctime_ns > since and info.st_mtime_ns < info.st_ctime_ns:
                    return True
    return False


def move_local_units(source: Path, destination: Path, *, compact: bool = False) -> None:
    """Move local fingerprints together with their outputs under the build lock."""

    def move(item: Path) -> None:
        target = destination / item.relative_to(source)
        if any(
            parent.is_symlink()
            for parent in target.parents
            if parent.is_relative_to(destination)
        ):
            raise RuntimeError("Unexpected link in Cargo output directory")
        target.parent.mkdir(parents=True, exist_ok=True)
        item.replace(target)

    for fingerprints in source.rglob(".fingerprint"):
        relative = fingerprints.relative_to(source)
        if relative.parts[0] in (PREVIOUS, MOVING) or fingerprints.is_symlink():
            continue
        profile = fingerprints.parent
        local = list(fingerprints.glob("chapchoo-*"))
        hashes = {
            entry.name.rsplit("-", 1)[-1]
            for entry in local
            if re.search(r"-[a-f0-9]{16}$", entry.name)
        }
        for outputs in (profile / "deps", profile / "examples"):
            if outputs.is_symlink() or not outputs.is_dir():
                continue
            local_outputs = []
            candidates = {}
            for item in outputs.iterdir():
                unit = re.search(r"-([a-f0-9]{16})(?:\.|$)", item.name)
                if unit and unit[1] in hashes and not item.is_dir():
                    if compact and eligible_output(item, profile, leaf=True):
                        info = item.lstat()
                        if info.st_blocks * 512 >= MIN_ARTIFACT and can_compact(info):
                            candidates[item] = info
                    local_outputs.append(item)
            for batch in batches(candidates):
                try_native(batch)
            for item in local_outputs:
                move(item)
        build = profile / "build"
        if not build.is_symlink():
            for entry in build.glob("chapchoo-*"):
                move(entry)
        incremental = profile / "incremental"
        if incremental.is_dir() and not incremental.is_symlink():
            shutil.rmtree(incremental)
        for entry in local:
            move(entry)


def select_cargo_checkout(work: Path, checkout: Path) -> None:
    """Keep at most the last checkout's local units alongside shared dependencies."""
    owner = work / OWNER
    previous = work / PREVIOUS
    moving = work / MOVING
    if any(p.is_symlink() for p in (owner, previous, moving, previous / OWNER)):
        raise RuntimeError("Unexpected link in Cargo checkout cache")
    current = owner.read_bytes() if owner.is_file() else None
    incoming = checkout_id(checkout)
    if current == incoming:
        # Bound the backdated-input check by the last Cargo invocation.
        owner.touch()
        return

    path, _, identity = (current or b"").partition(b"\0")
    keep = bool(identity)
    if keep and (checkout / ".git").exists():
        # A temporary worktree can be removed before the next build starts.
        keep = Path(os.fsdecode(path)) in worktrees(checkout)

    # Without a published owner a prior swap may have stopped midway. Discard
    # both sets of local units before letting Cargo consider any fingerprints.
    if moving.exists():
        shutil.rmtree(moving)
    moving.mkdir()
    if current:
        owner.rename(moving / OWNER)
    move_local_units(work, moving, compact=keep and sys.platform == "darwin")
    if previous.exists():
        saved = previous / OWNER
        if (
            current
            and saved.is_file()
            and saved.read_bytes() == incoming
            and not backdated_inputs(checkout, saved.stat().st_mtime_ns)
        ):
            move_local_units(previous, work)
        shutil.rmtree(previous)
    if keep and any(entry.name != OWNER for entry in moving.iterdir()):
        moving.rename(previous)
    else:
        shutil.rmtree(moving)
    owner.write_bytes(incoming)


def eligible_output(path: Path, profile: Path, *, leaf: bool) -> bool:
    """Only compact known compiler outputs, never arbitrary build-script data."""
    if path.parent == profile / "deps":
        if LIBRARY.fullmatch(path.name):
            return True
        return sys.platform == "darwin" and bool(
            NATIVE_LIBRARY.fullmatch(path.name)
            or (leaf and EXECUTABLE.fullmatch(path.name))
        )
    if path.parent == profile / "examples":
        return (
            sys.platform == "darwin" and leaf and bool(EXECUTABLE.fullmatch(path.name))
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


def can_compact(info: os.stat_result) -> bool:
    return (
        stat.S_ISREG(info.st_mode)
        and info.st_nlink == 1
        and not (sys.platform == "darwin" and info.st_flags & stat.UF_COMPRESSED)
    )


def batches(files: dict[Path, os.stat_result]) -> Iterator[dict[Path, os.stat_result]]:
    """Bound temporary space and keep identical names in separate directories."""
    batch = {}
    size = 0
    parent = None
    for path in sorted(files):
        info = files[path]
        if batch and (
            path.parent != parent
            or len(batch) >= 32
            or size + info.st_size > 32_000_000
        ):
            yield batch
            batch = {}
            size = 0
        parent = path.parent
        batch[path] = info
        size += info.st_size
    if batch:
        yield batch


def try_native(batch: dict[Path, os.stat_result]) -> None:
    try:
        compact_macos(batch)
    except OSError:
        # Filesystem compression is optional on the build volume.
        pass


def compact_macos(batch: dict[Path, os.stat_result]) -> None:
    """Keep large Cargo outputs directly usable without unpacking on every run."""
    if sys.platform != "darwin" or not os.access("/usr/bin/ditto", os.X_OK):
        return
    with tempfile.TemporaryDirectory(dir=next(iter(batch)).parent) as folder:
        result = subprocess.run(
            ["/usr/bin/ditto", "--noclone", "--hfsCompression", *batch, folder],
            check=False,
        )
        if result.returncode:
            return
        for path, info in batch.items():
            copy = Path(folder) / path.name
            candidate = copy.lstat()
            if (
                candidate.st_mode != info.st_mode
                or candidate.st_size != info.st_size
                or candidate.st_blocks >= info.st_blocks
                or not candidate.st_flags & stat.UF_COMPRESSED
                or not filecmp.cmp(path, copy, shallow=False)
                or path.lstat().st_ctime_ns != info.st_ctime_ns
            ):
                continue
            os.utime(copy, ns=(info.st_atime_ns, info.st_mtime_ns))
            copy.replace(path)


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
        if Path(base) == work:
            dirs[:] = [d for d in dirs if d not in (PREVIOUS, MOVING)]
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


def compact_outputs(
    files: dict[Path, os.stat_result], excess: int, required: int
) -> Iterator[tuple[Path, Path, int]]:
    """Try transparent compression before packing any libraries for later restore."""
    for batch in batches(files):
        try_native(batch)
        for path, info in batch.items():
            saved = (info.st_blocks - path.lstat().st_blocks) * 512
            if saved > 0:
                excess -= saved
                required -= saved
                yield path, path, saved
        if excess <= 0:
            return
    if required <= 0 or not shutil.which("zstd"):
        return
    for path in sorted(files, key=lambda p: files[p].st_blocks, reverse=True):
        if not LIBRARY.fullmatch(path.name) or not can_compact(path.lstat()):
            continue
        packed = path.with_suffix(path.suffix + ".zst")
        if not transcode(path, packed, unpack=False):
            continue
        path.unlink()
        saved = (files[path].st_blocks - packed.stat().st_blocks) * 512
        required -= saved
        yield path, packed, saved
        if required <= 0:
            return


def trim_cargo(directory: Path, target: int, ceiling: int = HOT_LIMIT) -> None:
    """Evict cold units first, preserving dependency metadata with its library."""
    groups: dict[tuple[Path, str], list[Path]] = defaultdict(list)
    ages: dict[tuple[Path, str], float] = defaultdict(float)
    sizes: dict[tuple[Path, str], int] = defaultdict(int)
    leaves: dict[tuple[Path, str], int] = {}
    parked: set[tuple[Path, str]] = set()
    queries: set[tuple[Path, str]] = set()
    variants: dict[tuple[Path, str], set[tuple[Path, str]]] = defaultdict(set)
    candidates: dict[Path, tuple[tuple[Path, str], int, os.stat_result]] = {}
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
                if parts[0] == PREVIOUS:
                    # Treat the inactive checkout as one expendable unit.
                    key = (store, PREVIOUS)
                    info = path.lstat()
                    if len(parts) == 1:
                        if not stat.S_ISDIR(info.st_mode):
                            raise RuntimeError("Invalid previous Cargo checkout")
                        parked.add(key)
                        ages[key] = info.st_mtime
                    sizes[key] += info.st_blocks * 512
                    groups[key].append(path)
                    continue
                # Never evict the owner marker or lock files. Cargo handles
                # intermediate invalidation for missing compiler outputs.
                if name.startswith(".cargo-") or name == OWNER:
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
                        if part == "incremental":
                            # rustc can reconstruct a crate's query cache on its
                            # next edit without invalidating the current binary.
                            key = (store.joinpath(*parts[: i + 1]), unit)
                            queries.add(key)
                            break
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
                    if parent.name == "deps" and (
                        library := LOCAL_RLIB.fullmatch(name)
                    ):
                        variants[parent, library[1]].add(key)
                inode = (info.st_dev, info.st_ino)
                if inode not in seen:
                    sizes[key] += info.st_blocks * 512
                    seen.add(inode)
                if info.st_blocks * 512 >= MIN_ARTIFACT and can_compact(info):
                    candidates[path] = (key, len(groups[key]), info)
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

    # A profile change can leave an entire prior graph behind. Under pressure
    # let older local variants compete with test executables by last use.
    # Preserve the current graphs, external libraries and lint-only metadata.
    surplus = {
        key
        for units in variants.values()
        for key in sorted(units, key=ages.__getitem__)[:-LOCAL_GRAPHS]
    }

    # A leaf executable can be rebuilt independently. Removing a foundation
    # crate instead can invalidate the entire graph on the next edit.
    def priority(key: tuple[Path, str]) -> tuple[int, float]:
        if ages[key] < cutoff:
            return (0, ages[key])
        if key in parked:
            return (1, ages[key])
        if key in queries:
            return (2, ages[key])
        if key in surplus:
            return (3, ages[key])
        return (2 + leaves.get(key, 3), ages[key])

    compressed = False
    for key in sorted(groups, key=priority):
        if total <= target:
            break
        if not compressed and (
            (sys.platform == "darwin" and ages[key] >= cutoff)
            or (total > ceiling and priority(key)[0] >= 4)
        ):
            compressed = True
            # A unit-test binary can cost more than a minute to compile.
            # Try to keep the entire recent graph before dropping any leaves.
            files = {
                path: info
                for path, (group, _, info) in candidates.items()
                if ages[group] >= cutoff
                and (sys.platform == "darwin" or group not in leaves)
                and len(group[0].relative_to(directory).parts) in (2, 3)
                and eligible_output(path, group[0], leaf=group in leaves)
            }
            for path, replacement, saved in compact_outputs(
                files, total - target, total - ceiling
            ):
                group, index, _ = candidates[path]
                groups[group][index] = replacement
                sizes[group] -= saved
                total -= saved
        if total <= ceiling and ages[key] >= cutoff:
            break
        if key in parked:
            # Invalidate before deleting any of the saved fingerprints.
            (key[0] / PREVIOUS / OWNER).unlink(missing_ok=True)
            shutil.rmtree(key[0] / PREVIOUS)
            total -= sizes[key]
            continue
        for item in reversed(groups[key]):
            if item.is_symlink() or not item.is_dir():
                item.unlink()
            elif not any(item.iterdir()):
                item.rmdir()
        total -= sizes[key]
