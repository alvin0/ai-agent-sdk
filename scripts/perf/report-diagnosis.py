"""Summarize one diagnostic campaign from the saved per-backend traces."""
from argparse import ArgumentParser
from collections import Counter, defaultdict
from pathlib import Path
import json
import sys

parser = ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path)
parser.add_argument("--require-budget", action="store_true")
parser.add_argument("--assert-owned-state", action="store_true")
args = parser.parse_args()
root = args.directory
lanes = ["typescript", "native", "wasm"]
runs = {lane: json.loads((root / f"{lane}.json").read_text()) for lane in lanes}
workloads = ["agent-3x4", "agent-8x12", "team-3"]
for name in workloads:
    assert len({runs[lane][name]["digest"] for lane in lanes}) == 1, name

def table(headers, rows):
    print("| " + " | ".join(headers) + " |")
    print("| " + " | ".join("---" for _ in headers) + " |")
    for row in rows:
        print("| " + " | ".join(map(str, row)) + " |")
    print()

def values(lane, name):
    return runs[lane][name]["counters"]

def entry_total(counters):
    return sum(value["count"] for value in counters["entries"].values())

def operation_modules(trace):
    modules = defaultdict(Counter)
    for file, operation, count in trace or []:
        module = file.split("js_glue/", 1)[-1].removesuffix(".rs")
        modules[module][operation] += count
    return modules

def timed_entries(counters, key):
    return sorted(counters["entries"].items(), key=lambda pair: pair[1][key], reverse=True)[:20]

print("## Agent and team boundary budgets\n")
budget_rows = []
failed = False
for name in ("agent-3x4", "team-3"):
    for lane in lanes[1:]:
        trace = runs[lane][name]
        operations = trace["rustOperations"]
        entries = entry_total(trace["counters"])
        count = sum(operation[2] for operation in operations or [])
        outcome = "uninstrumented" if operations is None else "pass" if count <= 6000 and entries <= 1500 else "fail"
        budget_rows.append((name, lane, entries, count if operations is not None else "—", outcome))
        failed |= args.require_budget and outcome != "pass"
table(["Workload", "Backend", "Binding entries (≤1,500)", "Tracked Js operations (≤6,000)", "Gate"], budget_rows)

print("## Async resources and binding entries\n")
async_rows = []
for name in workloads:
    for lane in lanes:
        counters = values(lane, name)
        created, ran, scheduled = (counters[key] for key in ["asyncInit", "asyncBefore", "scheduling"])
        self_time = sum(entry["selfMs"] for entry in counters["entries"].values())
        times = (entry_total(counters), f"{self_time:.1f}", sum(counters.get("syncEffects", {}).values()))
        async_rows.append((name, lane, *times, created.get("PROMISE", 0), ran.get("PROMISE", 0),
                           ran.get("Microtask", 0), created.get("Timeout", 0), ran.get("Timeout", 0),
                           scheduled.get("setImmediate", 0), ran.get("Immediate", 0),
                           ran.get("TickObject", 0), sum(v for k, v in ran.items() if "threadsafe" in k.lower()),
                           ran.get("RANDOMBYTESREQUEST", 0)))
table(["Workload", "Backend", "Entries", "Entry self ms", "Sync effect callbacks", "Promises", "Promise reactions",
       "Explicit microtasks run", "Timeouts created", "Timeouts run", "Immediates scheduled",
       "Immediates run", "Next ticks run", "Named TSFN wakeups", "RandomBytes wakeups"], async_rows)

print("## Encoding and cloning\n")
rows = []
for name in workloads:
    for lane in lanes:
        for operation, size in values(lane, name)["encoding"].items():
            histogram = size["buckets"]
            rows.append((name, lane, operation, size["count"], size["bytes"], size["maxBytes"],
                         f"{size['elapsedMs']:.2f}" if "elapsedMs" in size else "—",
                         "/".join(str(histogram.get(label, 0)) for label in ["<256", "256–1023", "1024–4095", "4096+"])))
table(["Workload", "Backend", "Operation", "Count", "Total bytes", "Max bytes", "Measured ms",
       "Size buckets <256 / 256–1023 / 1024–4095 / 4096+"], rows)

print("## Scaling from agent-3x4 to agent-8x12\n")
scale = []
for lane in lanes:
    small, large = [values(lane, name) for name in workloads[:2]]
    for name, select in (
        ("Binding entries", entry_total),
        ("Promises", lambda c: c["asyncInit"].get("PROMISE", 0)),
        ("Promise reactions", lambda c: c["asyncBefore"].get("PROMISE", 0)),
        ("Explicit microtasks", lambda c: c["asyncBefore"].get("Microtask", 0)),
        ("JSON.stringify calls", lambda c: c["encoding"]["stringify"]["count"]),
        ("JSON.stringify bytes", lambda c: c["encoding"]["stringify"]["bytes"]),
        ("JSON.parse calls", lambda c: c["encoding"]["parse"]["count"]),
        ("JSON.parse bytes", lambda c: c["encoding"]["parse"]["bytes"]),
        ("Clone calls", lambda c: c["encoding"]["structuredClone"]["count"]),
        ("Clone bytes", lambda c: c["encoding"]["structuredClone"]["bytes"]),
    ):
        a, b = select(small), select(large)
        scale.append((lane, name, a, b, f"{b / a:.2f}×" if a else "—"))
    a, b = (sum(count for _, _, count in runs[lane][name]["rustOperations"] or []) for name in workloads[:2])
    if a:
        scale.append((lane, "Tracked Js trait operations", a, b, f"{b / a:.2f}×"))
table(["Backend", "Measurement", "Small", "Large", "Growth"], scale)

if all("agent-3x12" in runs[lane] and "agent-8x4" in runs[lane] for lane in lanes):
    print("### One-variable controls\n")
    rows = []
    for name in ("agent-3x4", "agent-3x12", "agent-8x4", "agent-8x12"):
        assert len({runs[lane][name]["digest"] for lane in lanes}) == 1, name
        for lane in lanes:
            trace = runs[lane][name]
            counters = trace["counters"]
            rows.append((name, lane, entry_total(counters),
                         sum(count for _, _, count in trace["rustOperations"] or []),
                         counters["asyncInit"].get("PROMISE", 0),
                         counters["encoding"]["stringify"]["bytes"],
                         counters["encoding"]["structuredClone"]["bytes"]))
    table(["Workload", "Backend", "Entries", "Tracked Js trait operations", "Promises", "JSON output bytes", "Clone bytes"], rows)

print("## Binding and module rankings\n")
for lane in lanes[1:]:
    for name in ("agent-3x4", "team-3"):
        print(f"### {lane} {name}\n")
        counters = values(lane, name)
        ranking = []
        for (count_key, count), (time_key, time) in zip(timed_entries(counters, "count"), timed_entries(counters, "totalMs")):
            ranking.append((count_key, count["count"], time_key, f"{time['totalMs']:.2f}", time["count"], f"{time['selfMs']:.2f}"))
        table(["Entry by count", "Calls", "Entry by inclusive time", "Inclusive ms", "Calls", "Self ms"], ranking)
        families = sorted(counters.get("families", {}).items(), key=lambda pair: pair[1]["selfMs"], reverse=True)[:10]
        if families:
            table(["Dispatch family", "Count", "Self ms"],
                  [(family, metric["count"], f"{metric['selfMs']:.2f}") for family, metric in families])
        effects = sorted(counters.get("syncEffects", {}).items(), key=lambda pair: pair[1], reverse=True)[:10]
        if effects:
            table(["Synchronous policy", "JS callbacks"], effects)
        modules = operation_modules(runs[lane][name]["rustOperations"])
        if modules:
            ranked = sorted(modules.items(), key=lambda pair: pair[1].total(), reverse=True)[:20]
            fields = ("get", "set", "call", "new_instance", "function", "observe_promise", "has", "copy_defined_field")
            table(["Rust site", "Total", *fields],
                  [(module, counts.total(), *(counts.get(key, 0) for key in fields)) for module, counts in ranked])
        else:
            print("Rust call-site counters are pending the instrumented build.\n")

if args.assert_owned_state:
    retired = ("HistoryJournal.", "RunLedgerLifecycle.", "TeamRosterState.apply", "TeamWakeState.", "LoopEventQueue.step")
    for lane in lanes[1:]:
        for name in ("agent-3x4", "team-3"):
            entries = values(lane, name)["entries"]
            for entry, stats in entries.items():
                if entry.startswith(retired) and stats["count"] != 0:
                    print(f"{lane} {name} made {stats['count']} calls to {entry}", file=sys.stderr)
                    failed = True

if failed:
    raise SystemExit(1)
