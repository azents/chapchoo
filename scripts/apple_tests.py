"""Check Apple-only test growth on Linux and report measured Apple test times."""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LIMITS = ROOT / "scripts/apple-test-scope.json"
SWIFT = re.compile(r"^\s*(?:@Test\b|func\s+test\w*\s*\()", re.MULTILINE)
RUST = re.compile(r"^\s*#\[\s*(?:\w+::)*test\b", re.MULTILINE)


def inventory(root: Path) -> dict[str, list[int]]:
    counts = {}
    for folder, suffix, pattern in (
        ("swift/apps/chapchoo-ios", "*.swift", SWIFT),
        ("rust/apps/desktop", "*.rs", RUST),
    ):
        # Only walk source directories. DerivedData, target and generated RPC
        # files may be present locally and should never change this inventory.
        for name in ("Tests", "UITests") if suffix == "*.swift" else ("src", "tests"):
            for file in (root / folder / name).rglob(suffix):
                source = file.read_text()
                if (
                    suffix == "*.rs"
                    and "tests" not in file.relative_to(root).parts
                    and file.name != "tests.rs"
                ):
                    block = re.search(
                        r"(?m)^#\[cfg\(test\)\]\s*(?:pub )?mod \w+\s*\{", source
                    )
                    if block:
                        source = source[block.start() :]
                    elif not pattern.search(source):
                        continue
                lines = sum(
                    bool(s.strip()) and not s.lstrip().startswith("//")
                    for s in source.splitlines()
                )
                counts[file.relative_to(root).as_posix()] = [
                    len(pattern.findall(source)),
                    lines,
                ]
    return counts


def violations(counts, limits):
    for path, (tests, lines) in counts.items():
        limit = limits.get(path)
        if not limit or not limit.get("reason", "").strip():
            yield f"{path} needs a documented Apple dependency."
        elif tests > limit["tests"] or lines > limit["lines"]:
            yield (
                f"{path} grew to {tests} tests / {lines} code lines "
                f"(reviewed {limit['tests']} / {limit['lines']})."
            )


def increases(limits, previous):
    for path, limit in limits.items():
        prior = previous.get(path)
        if (
            prior
            and any(limit[k] > prior[k] for k in ("tests", "lines"))
            and limit["reason"].strip() == prior["reason"].strip()
        ):
            yield f"{path} needs a new explanation of the Apple-only behavior."


def check(base: str | None = None) -> None:
    counts = inventory(ROOT)
    limits = json.loads(LIMITS.read_text())
    problems = list(violations(counts, limits))
    if base:
        name = LIMITS.relative_to(ROOT).as_posix()
        # The first PR that introduces the inventory has no previous limits.
        if subprocess.check_output(["git", "ls-tree", base, "--", name]):
            previous = json.loads(
                subprocess.check_output(["git", "show", f"{base}:{name}"])
            )
            problems.extend(increases(limits, previous))
    if problems:
        raise SystemExit(
            "\n".join(problems)
            + "\nMove portable cases to Linux. For native coverage, "
            "explain the Apple dependency in scripts/apple-test-scope.json and review the change."
        )
    print(
        f"Apple test scope: {sum(v[0] for v in counts.values())} declarations across {len(counts)} files."
    )


def desktop_times(output: str) -> None:
    times = re.findall(r"test result: ok\..*finished in ([\d.]+)s", output)
    if not times:
        raise SystemExit("Missing macOS test timing")
    elapsed = sum(map(float, times))
    print(f"Desktop test execution: {elapsed:.1f}s")
    if elapsed > 60:
        print(
            f"::warning::Review macOS test duration ({elapsed:.1f}s, compilation excluded)"
        )


def report(selection: str, output: str) -> None:
    # Successful xcodebuild exits can include an empty selection after a rename.
    if not re.search(r"Test run with [1-9]\d* tests? .*passed", output):
        raise SystemExit("No passing Swift unit tests found in the simulator log.")
    suites = {"chat": "ConnectedChatTests", "entry": "ServerEntryTests"}
    for key, name in suites.items():
        if selection not in ("all", key):
            continue
        if f"Test Suite '{name}' passed" not in output:
            raise SystemExit(f"Missing simulator result for {name}")
    for name, duration in re.findall(
        r"Test Case '([^']+)' passed \(([\d.]+) seconds\)", output
    ):
        seconds = float(duration)
        print(f"{name}: {seconds:.1f}s")
        if seconds > (180 if "ConnectedChatTests" in name else 30):
            print(f"::warning::Review slow Apple UI journey {name} ({seconds:.1f}s)")


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["check", base]:
            check(base)
        case ["check"]:
            check()
        case ["desktop", log]:
            desktop_times(Path(log).read_text(errors="replace"))
        case ["result", selection, log]:
            report(selection, Path(log).read_text(errors="replace"))
        case _:
            raise SystemExit("Expected check or result SELECTION LOG")
