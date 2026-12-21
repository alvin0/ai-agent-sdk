# S3g session ownership experiment

Branch s3g starts at e2148acc with ABI 942. This is a decision experiment only.
The target is a Rust owner for session transitions using live JS handles.
The experiment measures handwritten lines, charged debt, named binding calls
and underlying carrier operations separately. No timings are collected.

**Recommendation. Keep this branch unmerged.** Moving the session flow
removes 474 handwritten TypeScript lines, but even a reused session adds
814 native calls or 668 WASM imports behind one extra named entry. Counting
only named entries would substantially understate this cost. The session
change alone adds 90 named calls in team-12, so I left the optional
managed-team port out to isolate that effect. I would keep the coarse
session receipts for production.

## Paired calls per operation

All five samples of each row agreed on both counts and the output digest.
The last column estimates added cost in microseconds per operation using
the requested fixed multipliers. It is not a measured latency change.

| Backend | Operation | Named entries | N-API calls or WASM imports | Added low-level calls | Estimate (µs) |
|---|---|---:|---:|---:|---:|
| native | agent-3x4 | 51 → 57 | 909 → 3865 | 2956 | 147.800 |
| native | agent-stream-3x4 | 54 → 60 | 936 → 4210 | 3274 | 163.700 |
| native | team-3 | 64 → 91 | 906 → 2600 | 1694 | 84.700 |
| native | team-12 | 136 → 226 | 1446 → 4706 | 3260 | 163.000 |
| native | reuse | 5 → 6 | 41 → 855 | 814 | 40.700 |
| wasm | agent-3x4 | 53 → 59 | 484 → 2916 | 2432 | 1.459 |
| wasm | agent-stream-3x4 | 56 → 62 | 490 → 3195 | 2705 | 1.623 |
| wasm | team-3 | 67 → 94 | 418 → 1742 | 1324 | 0.794 |
| wasm | team-12 | 139 → 229 | 445 → 2867 | 2422 | 1.453 |
| wasm | reuse | 5 → 6 | 3 → 671 | 668 | 0.401 |

## Measurement method

Each snapshot has its own compiled dist and carriers. The named entry probe
wraps exports, constructors and methods. It counts every sessionFlow entry.
Callbacks installed from Rust also do work that does not appear as named
entries. For native the Linux x86-64 probe links a private copy of the
SDK with counting wrappers for the addon's 74 imported `napi_*` symbols. This
counts calls at the SDK boundary, excluding Node internals and dynamic
symbol resolution. For WASM the probe wraps imported functions at
instantiation. Counts on the two backends have different units.

Each row excludes setup and checks, warms twice, then records five operations
and compares output digests. Reuse is one more run on a previously opened
session using the same adapter and history. The cost estimate multiplies
added calls by 50 ns or 0.6 ns respectively. It excludes Rust execution,
allocation cost, GC, and changes in the time spent in JS.

The native counter observes directly linked calls. It excludes the optional
dynamically resolved Node-API 10 property-key constructor. The two snapshot
symbol lists matched. A fresh process loads one instrumented addon, and the
probe reads its shared counter immediately before and after each operation.

## How to reproduce

Use the same release override environment on both checkouts (LTO off, 16
codegen units, incremental off). Build the ordinary core carriers and core
dist first. Run the count probe in a **separate** directory per snapshot,
on Linux x86-64. The counted addon requires the counter on fd 3. Do not
copy it back into a package. Keep an ordinary baseline archive, structured
like the probe directory but using the regular sdk.node, for parity tests.

```sh
out=target/s3g/measurement
mkdir -p "$out/packages/core"
cp -r packages/core/dist packages/core/package.json "$out/packages/core/"
cp -r target/sdk-wasm "$out/"
bash scripts/perf/s3g-native-count.sh "$out"
truncate -s 8 "$out/counter"
node --expose-gc scripts/perf/s3g-count.mjs native "$out" 3<>"$out/counter" >"$out/native.jsonl"
node --expose-gc scripts/perf/s3g-count.mjs wasm "$out" >"$out/wasm.jsonl"
```

Run the following with the two measurement directories and the unmetered
baseline archive. Use the scripts from this branch for both snapshots.

```sh
node scripts/perf/s3g-report.mjs "$before" "$after"
for lane in native wasm
do
  node scripts/perf/s3g-parity.mjs "$lane" "$archive"
  node scripts/perf/runtime-proof.mjs "$lane" "$archive" --s3g
done
```

The parity log includes the user-facing invocation signal accessor throwing
a sentinel, live getter reads on session and resume options, synchronous
stream handle return, callback receivers and argument counts, and microtask
checkpoints for model calls, events and completion. The shared proof prints
total named entries including sessionFlow. Its experimental flag compares
the other entries separately across callback intervals.

## Ownership and size

The meter on e2148acc gives 661 for the session file. The earlier inventory
estimate was 665. The same meter and allowlist are used on both trees.
The residual TypeScript facade stays fully charged.

| File or scope | Handwritten core before → after | Debt before → after |
|---|---:|---:|
| run-engine-session.ts | 661 → 187 | 661 → 187 |
| run-managed-team.ts | 621 → 621 | 621 → 621 |
| Core | 12,089 → 11,615 | 5,895 → 5,421 |

The session port removes 474 handwritten lines. Rust's session/flow module
and children use 2,097 physical lines. They implement admission and
reuse, restore, managed attachment, history and memory exposure, tool and
schema selection, request and command assembly, stream publication,
compaction, and callbacks. A bound JS object carries live references across
continuations. The Rust closures capture code pointers so cycles between
the request, callbacks and effects stay visible to the JS collector.

TypeScript retains typed exports, the lazy handle bag, channel wiring,
a queue lease and two native async functions to preserve the original
await and promise-adoption boundaries. Admission and execution still call
existing binding and effect modules. Team rows exercise the session changes
with the managed coordinator held fixed.

## Correctness

- Smoke tests passed 31/31 per carrier. The focused default set passed
  334/334 and forced native and WASM each passed 1,068/1,068.
- All 22 workload digest comparisons passed. Both pinned shared-fixture
  runs produced `d3ad55bdefa27ff913cd3c7333ea279f7a7e2ec4eb332c0fc93d1a4749ead32b`.
- Both paired parity tests passed. The newline-terminated JSON logs on both
  carriers hash to `980baa6881a1aab5e671d5dcfada683c1bf1a931bf4450c52a8bb534aa20baf0`.
  The session getter sequence was registry, runtimeLimits, trace, then
  limits.maxParallelToolCalls and trace.traceId. Direct run, stream,
  observed run and compact returned at checkpoint zero. They settled at
  checkpoints 24, 33, 38 and 9 on both versions. The stream returned
  a handle synchronously. A throwing signal accessor preserved its error.
- Generated public types, TypeScript, host boundaries and public API parity
  across 32 packages passed. The allowlist and ABI are unchanged.
- Full forced native passed on the first run with 8,019 passing and four
  skipped. It used the regular addon with no measurement wrappers.
- Full default passed after the permitted single rerun. The initial run
  passed 8,003 tests with four skipped. Two tests reached the 5,000 ms
  timeout in copilot-oauth-device and embedding/observation. The worker
  launching auth-node-audit timed out before collecting its 14 tests.
  Running those three files once with one worker and unchanged timeouts
  passed all 27 tests. No assertion failed.
- Both all-target, all-feature Clippy checks passed with one job and
  warnings denied (workspace and ai-agent-sdk-wasm on wasm32-unknown-unknown).
  Cargo formatting passed.

The separate workload proof counts six additional named entries on each
three-turn agent, 11 on agent-8x12, 27 on both team-3 and team-3-factory,
and 90 on team-12. These deltas agree across native and WASM. Both history
rows, both schema rows, program-4, retained snapshot and rejected worker
factory have no increase. Team-12 is particularly sensitive to repeated
session calls, even with no changes in run-managed-team.ts.

## S3g optimization experiment

Target and class — Reduce the extra native calls on agent-3x4, team-12
and session reuse by at least 70% versus the first port. Keep at least 474
handwritten lines removed and preserve D1. The per-operation total ceilings
are 1,795, 2,424 and 285 respectively against the same e2148acc control.
Mechanism — Use named native property operations within session callbacks,
pass bound arguments directly and batch ordered host projections. Keep
decisions and continuation ownership in Rust. Count only, with no timing.

The user subsequently approved Direction B. The optimization is promoted on
int32y with ABI 946. The recommendation above describes the original experiment.

### Direction B runtime 1 on int32y

The control is 85f6a890. Both sides use freshly built carriers. The original
session file accounts for 661 of 6,384 debt lines. The port leaves 178 charged
lines in that file. Handwritten core goes from 11,976 to 11,493 and debt
from 6,384 to 5,901. The allowlist is unchanged.

The installed function receives the current runtime and the operation arguments
directly. Bound continuations retain their own state in JS. The native backend
uses named properties for this flow to avoid loading each key from a JS array
on first use in each callback. Preparation keeps temporary handles on the
Rust stack. The host reads groups of live fields in order for the existing
lease, request context and effect slots. Rust selects the capabilities and
orders admission, opening, launch, stream delivery and completion.

The count probe includes calls to the installed function even when the module
has already cached it. It reports the median of five counts after warmup.
The low-level totals include property accesses and callbacks through the
generic Js trait. Only imported symbols are counted on the native side.

The control and candidate produced equal callback and getter sequences, including
microtask positions, synchronous stream handle returns and the thrown signal
getter's error identity. The additional `--live` run instruments reads of
options, definition, currentHistory, contextSections and runtimeLimits on the
same session. SHA-256 digests on both native and WASM were

- Standard log `980baa6881a1aab5e671d5dcfada683c1bf1a931bf4450c52a8bb534aa20baf0`
- Live log `73fa2ab6261824d63692c4d92f9332e0a45193230c11c999d2d40a2c28ce5f0e`
- Pinned shared fixtures `d3ad55bdefa27ff913cd3c7333ea279f7a7e2ec4eb332c0fc93d1a4749ead32b`

All 22 workload comparisons matched output digests. The focused suites passed
336 default tests and 1,070 tests per forced backend. Full forced native passed
8,024 tests with four skipped. Both Clippy gates, formatting, TypeScript,
boundaries and public API parity across 32 packages passed.

| Carrier | Operation | Named entries | N-API calls or WASM imports | Added |
| --- | --- | ---: | ---: | ---: |
| native | agent-3x4 | 51 → 57 | 909 → 2146 | 1237 |
| native | agent-stream-3x4 | 54 → 60 | 936 → 2380 | 1444 |
| native | team-3 | 64 → 91 | 906 → 1635 | 729 |
| native | team-12 | 136 → 226 | 1446 → 2814 | 1368 |
| native | reuse | 5 → 6 | 41 → 338 | 297 |
| wasm | agent-3x4 | 53 → 59 | 484 → 2139 | 1655 |
| wasm | agent-stream-3x4 | 56 → 62 | 490 → 2397 | 1907 |
| wasm | team-3 | 67 → 94 | 418 → 1394 | 976 |
| wasm | team-12 | 139 → 229 | 445 → 2312 | 1867 |
| wasm | reuse | 5 → 6 | 3 → 395 | 392 |

The control N-API totals match the original experiment. Relative to that
experiment, added calls fell from 2,956 to 1,237 on agent-3x4 (58.2%),
3,260 to 1,368 on team-12 (58.0%) and 814 to 297 on reuse (63.5%).
The optimization missed the earlier 70% target on all three. Reuse still
needs 297 additional native calls behind one extra named entry. Both native
addons imported the same 74 N-API symbols. All five samples per workload
agreed in counts and output digest on each carrier.

The initial default run failed the offline resume manifest check, which
compares the saved Git commit with HEAD. A documentation checkpoint changed
HEAD during the suite. The complete repeat on a fixed HEAD passed 8,024 tests
with four skipped. No test, timeout or SDK changes were made between runs.
