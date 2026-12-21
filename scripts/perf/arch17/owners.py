"""Reduce Arch17 allocation logs to live requested capacities and representative stacks."""
import collections
import json
from pathlib import Path
import struct
import subprocess
import sys

root = Path("target/a17")
mib = 1 << 20


def native():
    maps = root / "native-alloc-20-512--full.maps"
    base = int(maps.read_text().split("-")[0], 16)
    marks = iter(json.loads(line)["stage"] for line in (root / "native.512.alloc").open())
    stage = "init"
    for old, ptr, size, live, *stack in struct.iter_unpack("<44Q", (root / "512.bin").read_bytes()):
        if not old and not ptr:
            stage = next(marks)
            print(stage, flush=True)
            continue
        # Linux ET_DYN. Symbolize return PCs in this addon only.
        addresses = [hex(pc - base - 1) for pc in stack if base < pc < base + 0x20000000]
        yield old, ptr, size, live, stage, addresses


def wasm():
    linear = 0
    for line in (root / "wasm.alloc").open():
        row = json.loads(line)
        if "live" not in row:
            continue
        if row.get("linear", 0) > linear:
            linear = row["linear"]
            print("grow", row["stage"], linear / mib, "live", row["live"] / mib)
        yield (row[k] for k in ["old", "ptr", "size", "live", "stage", "stack"])


def report(lane):
    active = {}
    peak = 0
    owners = {}
    for old, ptr, size, live, stage, stack in native() if lane == "native" else wasm():
        active.pop(old, None)
        if size >= 8192:
            active[ptr] = size, stage, stack
        if live > peak:
            peak, owners = live, active.copy()
    widths = collections.Counter(size for size, _, _ in owners.values())
    print(lane, "peak MiB", peak / mib, "block counts", widths, flush=True)
    seen = set()
    for size, stage, stack in owners.values():
        if not stack or tuple(stack) in seen:
            continue
        seen.add(tuple(stack))
        print(size / mib, "MiB", stage, flush=True)
        if lane == "native":
            subprocess.run(["addr2line", "-aCif", "-e", root / "sdk.node", *stack], check=True)
        else:
            print(*stack, sep="\n")


for backend in sys.argv[1:]:
    if backend not in ("native", "wasm"):
        raise ValueError(backend)
    report(backend)
