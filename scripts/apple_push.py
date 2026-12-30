"""Select local Apple checks for the exact commits sent by Git pre-push."""

from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

import tomllib

if __package__:
    from .apple_tests import check
else:
    from apple_tests import check

IOS = "swift/apps/chapchoo-ios/"
BINDING = IOS + "Sources/Features/Connections/RelayBinding.swift"
IOS_PROTO = {"accounts", "authentication", "computers", "conversations", "relay"}
MAC_INPUT = re.compile(
    r"rust/(apps/desktop/|apps/chapchoo/(Cargo\.toml$|build\.rs$|src/(lib\.rs$|completion\.rs$|connector[./]))"
    r"|crates/(attachment-raster|changes|crypto|domain|harness|openai-auth|persistence|protocol|relay|rpc|service)/"
    r"(src/|migrations/|Cargo\.toml$|build\.rs$)|Cargo\.(toml|lock)$|clippy\.toml$|rust-toolchain\.toml$)"
    r"|proto/chapchoo/.*\.proto$"
)
RELAY = (
    "scripts/apple-desktop.sh",
    "swift/tools/relay-probe/",
    "rust/crates/relay/",
    BINDING,
    "proto/chapchoo/relay.proto",
)
DESKTOP_CHECKS = (
    "scripts/apple-desktop.sh",
    "scripts/check-standalone-macos.sh",
    "testenv/chapchoo/fixtures/standalone-model.cjs",
    ".github/workflows/check-desktop.yaml",
)


def ios_suite(path: str) -> str | None:
    if path == "DESIGN.md":
        return "all"
    if path.endswith(".md"):
        return None
    if path.startswith(IOS + "Tests/"):
        return "unit"
    if (
        path.startswith(IOS + "Sources/Features/Chat/")
        or path == IOS + "UITests/ConnectedChatTests.swift"
    ):
        return "chat"
    if path in (
        IOS + "UITests/ServerEntryTests.swift",
        IOS + "Sources/Features/Connections/PairMacView.swift",
    ):
        return "entry"
    if path.startswith(
        (
            IOS,
            "swift/libs/",
            "swift/scripts/",
            "swift/tools/rpc-codegen/",
            "swift/toolchain.sh",
            "swift/.swift",
            ".github/workflows/ios.yaml",
            "typescript/packages/ui/assets/mascots/transparent/",
            "typescript/packages/ui/assets/icons/01-retriever/icon-1024.png",
            "typescript/packages/ui/assets/icons/codex/",
            "typescript/packages/ui/src/profileColors.json",
        )
    ):
        return "all"
    if (
        path.startswith("proto/chapchoo/")
        and Path(path).stem in IOS_PROTO
        and path.endswith(".proto")
    ):
        return "all"
    return None


def plan(paths: set[str]) -> list[list[str]]:
    paths = {p for p in paths if not p.endswith(".md") or p == "DESIGN.md"}
    commands = []
    suites = {suite for path in paths if (suite := ios_suite(path))}
    if suites:
        ui = suites - {"unit"}
        selection = next(iter(ui)) if len(ui) == 1 else ("all" if ui else "unit")
        commands.append(["bash", "swift/scripts/ios.sh", "local-test", selection])
    native = any(MAC_INPUT.match(p) or p in DESKTOP_CHECKS for p in paths)
    relay = any(
        p.startswith(RELAY)
        or p
        in {
            ".github/workflows/check-desktop.yaml",
            "rust/Cargo.lock",
            "rust/Cargo.toml",
            "rust/rust-toolchain.toml",
        }
        for p in paths
    )
    if native or relay:
        mode = "all" if native and relay else "desktop" if native else "relay"
        commands.append(
            [
                "python3",
                "scripts/build_cache.py",
                "cargo",
                "bash",
                "scripts/apple-desktop.sh",
                mode,
            ]
        )
    return commands


def git(*args: str) -> str:
    return os.fsdecode(subprocess.check_output(["git", *args])).rstrip("\n")


def changes(refs: list[str], remote: str) -> set[str]:
    paths = set()
    for line in refs:
        _, new, target, old = line.split()
        if not target.startswith("refs/heads/") or not new.strip("0"):
            continue
        if not old.strip("0"):
            old = git("merge-base", new, f"refs/remotes/{remote}/main")
        changed = set(
            git("diff", "--name-only", "-z", "--no-renames", old, new, "--").split("\0")
        ) - {""}
        if plan(changed) and new != git("rev-parse", "HEAD"):
            raise SystemExit(
                "Push Apple changes from the worktree checked out at the commit being pushed."
            )
        paths.update(changed)
    return paths


def clean_head(head: str) -> None:
    if git("rev-parse", "HEAD") != head or git(
        "status", "--porcelain", "--untracked-files=normal"
    ):
        raise SystemExit("Apple checks require a clean worktree at the pushed commit.")


def main() -> None:
    if sys.platform != "darwin":
        return
    head = git("rev-parse", "HEAD")
    paths = changes(sys.stdin.readlines(), sys.argv[1])
    commands = plan(paths)
    if not commands and "scripts/apple-test-scope.json" not in paths:
        return
    clean_head(head)
    check(f"refs/remotes/{sys.argv[1]}/main")
    if not commands:
        return
    env = os.environ.copy()
    # Git hooks export worktree-local settings that would redirect SwiftPM's Git commands.
    for name in git("rev-parse", "--local-env-vars").splitlines():
        env.pop(name, None)
    with Path("rust/rust-toolchain.toml").open("rb") as toolchain:
        env["RUSTUP_TOOLCHAIN"] = tomllib.load(toolchain)["toolchain"]["channel"]
    if "DEVELOPER_DIR" not in env and Path("/Applications/Xcode.app").is_dir():
        env["DEVELOPER_DIR"] = "/Applications/Xcode.app/Contents/Developer"
    # Toolchains and the complete checked-in tree must match for a repeat push.
    sdk = subprocess.check_output(["xcodebuild", "-version"], env=env, text=True)
    stamp = Path(git("rev-parse", "--git-path", "chapchoo-apple-checks"))
    identity = f"{head}\n{sdk}\n{commands!r}"
    if stamp.exists() and stamp.read_text() == identity:
        print("Reusing successful Apple checks for this commit and Xcode.")
        return
    env.update(CARGO_BUILD_JOBS="2", RUST_TEST_THREADS="1", IOS_BUILD_JOBS="2")
    for command in commands:
        print("Local Apple validation:", *command, flush=True)
        subprocess.run(command, env=env, check=True)
        clean_head(head)
    stamp.write_text(identity)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode)
