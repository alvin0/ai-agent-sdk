#!/usr/bin/env python3
"""Require every integration target to list and execute tests with all features."""

from pathlib import Path
import json
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
TARGET = re.compile(r"^\s*Running (tests/.+?\.rs) \(")
SUMMARY = re.compile(r"^test result: ok\. (\d+) passed; \d+ failed; (\d+) ignored;")


def cargo(args, *options):
    cmd = ["cargo", "test", "--locked", "--color", "never", "--tests", *args, "--", *options]
    print("+", *cmd, flush=True)
    run = subprocess.run(cmd, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if run.returncode:
        print(run.stdout)
        raise SystemExit(run.returncode)
    return run.stdout.splitlines()


def counts(lines, listing):
    totals = {}
    current = None
    for line in lines:
        if match := TARGET.match(line):
            current = match[1]
            totals[current] = 0
        elif current and listing and line.endswith(": test"):
            totals[current] += 1
        elif current and not listing and (match := SUMMARY.match(line)):
            totals[current] = int(match[1])
            current = None
    return totals


def check(expected, actual):
    missing = sorted(expected - actual.keys())
    empty = sorted(name for name, n in actual.items() if not n)
    if missing or empty:
        raise ValueError(f"uncovered Rust targets {missing}, empty Rust targets {empty}")


def self_test():
    # Exercise Cargo and libtest with a filter selecting no tests in a real target.
    target = next((ROOT / "rust/host/tests").glob("*.rs"))
    lines = cargo(["-p", "ai-agent-sdk", "--all-features", "--test", target.stem],
                  "--list", "--exact", "__deliberately_empty__")
    name = "tests/" + target.name
    result = counts(lines, True)
    if result.get(name) != 0:
        raise ValueError("self-test did not produce the expected empty test target")
    for actual in [result, {}]:
        try:
            check({name}, actual)
        except ValueError:
            continue
        raise ValueError("accepted an empty or missing target")


def verify(crate, args, *, detailed=False):
    targets = {str(p.relative_to(crate)) for pattern in ["tests/*.rs", "tests/*/main.rs"]
               for p in crate.glob(pattern)}
    listed = counts(cargo(args, "--list"), True)
    check(targets, listed)
    lines = cargo(args, "--format", "pretty" if detailed else "terse")
    for line in lines:
        if SUMMARY.match(line):
            print(line)
    executed = counts(lines, False)
    check(targets | listed.keys(), executed)
    print(f"{crate.name} executed {sum(executed.values())} tests in {len(executed)} targets")
    return lines


def passed_tests(lines):
    current = None
    for line in lines:
        if match := TARGET.match(line):
            current = Path(match[1]).stem
        elif current and (match := re.fullmatch(r"test (.+) \.\.\. ok", line)):
            yield f"consumer/{current}::{match[1]}"
        elif SUMMARY.match(line):
            current = None


def parity():
    args = ["--manifest-path", "rust/consumer/Cargo.toml", "--all-features"]
    lines = verify(ROOT / "rust/consumer", args, detailed=True)
    # Use Cargo's actual extern artifact. A target directory can contain stale
    # libraries with unrelated features, even for the same source revision.
    artifacts = cargo([*args, "--no-run", "--message-format=json"])
    libs = [path for line in artifacts if line.startswith("{")
            for obj in [json.loads(line)] if obj.get("target", {}).get("name") == "ai_agent_sdk"
            for path in obj.get("filenames", []) if path.endswith(".rlib")]
    if len(libs) != 1:
        raise ValueError(f"expected one consumer SDK library, found {libs}")
    print(json.dumps({"passed": list(passed_tests(lines)), "library": libs[0]}))


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif sys.argv[1:] == ["--parity"]:
        parity()
    elif not sys.argv[1:]:
        verify(ROOT / "rust/core", ["-p", "ai-agent-sdk-core", "--all-features"])
        verify(ROOT / "rust/host", ["-p", "ai-agent-sdk", "--all-features"])
        verify(ROOT / "rust/consumer", ["--manifest-path", "rust/consumer/Cargo.toml", "--all-features"])
    else:
        raise SystemExit("expected no arguments, --self-test or --parity")
