"""Measure local Chapchoo build caches without following workspace symlinks."""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path
from typing import NamedTuple

LIMIT = 1_000_000_000


def shared_store(home: Path) -> Path:
    base = "Library/Caches" if sys.platform == "darwin" else ".cache"
    return home / base / "chapchoo-build-v1"


class Usage(NamedTuple):
    category: str
    path: Path
    size: int


def git_output(root: Path, *args: str) -> bytes:
    # Hooks inherit the committing checkout's Git directory. Query each
    # registered repository from its own path, including independent clones.
    environment = os.environ.copy()
    for key in ("GIT_DIR", "GIT_COMMON_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
        environment.pop(key, None)
    return subprocess.check_output(["git", "-C", str(root), *args], env=environment)


def worktrees(root: Path) -> set[Path]:
    output = git_output(root, "worktree", "list", "--porcelain", "-z")
    return {
        Path(os.fsdecode(field.removeprefix(b"worktree ")))
        for field in output.split(b"\0")
        if field.startswith(b"worktree ")
    }


def discover(
    roots: set[Path],
    temporary: set[Path],
    derived: Path,
    *,
    targets: tuple[Path, ...] = (),
    cargo_objects: tuple[Path, ...] = (),
    include_packages: bool = False,
) -> dict[Path, str]:
    """Count compiler state separately from deliverables and test diagnostics."""
    paths: dict[Path, str] = {}

    def add(path: Path, category: str) -> None:
        if path.exists() and path.resolve() == path:
            paths[path] = category

    def cargo(target: Path) -> None:
        if not target.is_dir():
            return
        for prefix in [target, *target.glob("*-*-*")]:
            for profile in ("debug", "release"):
                if not (prefix / profile).is_dir():
                    continue
                for name in (
                    "build",
                    ".fingerprint",
                    "deps",
                    "incremental",
                    "examples",
                ):
                    add(prefix / profile / name, "Cargo")
        add(target / "doc", "Rustdoc")

    def xcode(directory: Path) -> None:
        if not directory.is_dir():
            return
        for name in (
            "Build",
            "ModuleCache.noindex",
            "Index.noindex",
            "SDKStatCaches.noindex",
            "CompilationCache.noindex",
            "SymbolCache.noindex",
            "ExplicitPrecompiledModules",
            "SDKExplicitPrecompiledModules",
        ):
            add(directory / name, "Xcode")

    for target in targets:
        cargo(target)
    for objects in cargo_objects:
        # Count explicitly registered stores, including unreferenced objects.
        # Project symlinks alone must never trigger scans outside the checkout.
        if objects.is_absolute() and objects.name:
            add(objects, "Cargo")
    for root in roots:
        if not root.is_dir():
            continue
        cargo(root / "rust/target")
        cargo(root / "rust/apps/desktop/target")
        cargo(root / "target")
        add(root / "swift/.tools/rpc-codegen/out", "SwiftPM")
        if include_packages:
            # Older and unmanaged worktrees keep their own dependency mirrors.
            # Walking them on every build would slow even unrelated commands.
            tools = root / "swift/.tools"
            add(tools / "app-packages", "Swift packages")
            for name in ("repositories", "checkouts", "artifacts"):
                add(tools / "rpc-codegen" / name, "Swift packages")
        for pattern in (
            "swift/.build/*DerivedData",
            "swift/.build/*/*DerivedData",
            "swift/apps/*/DerivedData",
            "swift/.build/*/Derived",
        ):
            for directory in root.glob(pattern):
                xcode(directory)
        for pattern in (
            "node_modules/.cache",
            ".turbo",
            ".eslintcache",
            "*.tsbuildinfo",
        ):
            for cache in root.glob(pattern):
                add(cache, "Web")
        for pattern in ("typescript/apps/*", "typescript/packages/*", "testenv/*"):
            for package in root.glob(pattern):
                if package.is_symlink() or not package.is_dir():
                    continue
                for name in (
                    ".turbo",
                    ".eslintcache",
                    ".next/cache",
                    ".next/dev/cache",
                    "node_modules/.cache",
                    "node_modules/.vite",
                ):
                    add(package / name, "Web")
                for cache in package.glob("*.tsbuildinfo"):
                    add(cache, "Web")
    for path in derived.glob("Chapchoo-*"):
        xcode(path)
    for base in temporary:
        for path in base.glob("*[cC]hapchoo*"):
            if not path.is_dir() or path.is_symlink():
                continue
            if path.name.endswith("-swift-modules"):
                add(path, "Swift")
            cargo(path / "target")
            if (path / ".rustc_info.json").exists():
                cargo(path)
            for name in ("", "Derived", "derived", "DerivedData", "derived-data"):
                xcode(path / name)
    return {
        p: category
        for p, category in paths.items()
        if not any(d in paths for d in p.parents)
    }


def measure(paths: dict[Path, str]) -> list[Usage]:
    if not paths:
        return []
    # One invocation counts hard-linked build artifacts once across roots.
    result = subprocess.check_output(["du", "-sk", *paths], text=True)
    rows = []
    for line in result.splitlines():
        kib, name = line.split("\t", 1)
        path = Path(name)
        rows.append(Usage(paths[path], path, int(kib) * 1024))
    return rows


def inventory(root: Path, home: Path, *, include_packages: bool = False) -> list[Usage]:
    roots = worktrees(root)
    registry = home / ".config/chapchoo-build/roots"
    if registry.is_file():
        for name in registry.read_text().splitlines():
            path = Path(name)
            if (
                path.is_absolute()
                and path not in roots
                and ((path / ".git").exists() or (path / "HEAD").is_file())
            ):
                roots.update(worktrees(path))

    def registered(name: str) -> tuple[Path, ...]:
        path = registry.with_name(name)
        if not path.is_file():
            return ()
        return tuple(
            Path(line)
            for line in path.read_text().splitlines()
            if Path(line).is_absolute()
        )

    paths = discover(
        roots,
        {Path(tempfile.gettempdir()).resolve(), Path("/tmp").resolve()},
        home / "Library/Developer/Xcode/DerivedData",
        targets=registered("targets"),
        cargo_objects=registered("cargo-objects"),
        include_packages=include_packages,
    )
    return measure(paths)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Fail above 1 GB")
    options = parser.parse_args()
    home = Path.home()
    rows = inventory(Path(__file__).resolve().parents[1], home, include_packages=True)
    store = shared_store(home)
    if store.exists():
        rows.extend(measure({store: "Shared"}))
    totals: Counter[str] = Counter()
    for row in sorted(rows, key=lambda r: r.size, reverse=True):
        totals[row.category] += row.size
        if row.size:
            print(f"{row.size / 1e6:.2f} MB", row.category, row.path)
    print(", ".join(f"{key} {size / 1e6:.1f} MB" for key, size in totals.items()))
    total = sum(totals.values())
    print(f"Total allocated {total / 1e6:.1f} MB")
    if options.check and total > LIMIT:
        raise SystemExit("Local build cache exceeds 1 GB")
