# Runtime C1

Base 638b17fa (int22), Node 24.13.0, Linux x64, offline scripted adapter. The TS lane loads the built 65bdc1d baseline. The public P1 runner checks tool replies, histories as observed by the adapter, stream event kinds and accounting through its workload assertions and stable output digest. The runtime runner separately checks the tool result and all 38 events.

## Where the time goes

I profiled each workload in its own process with 120 warmups followed by ten samples of twelve invocations. The V8 profiles include startup and warmup. Counts below are self samples mapped through the built source maps. A native binding appears under its JS caller. WASM has separate compiled frames. These are attribution clues, not clean latency measurements.

| Workload | TS | Native | WASM |
| --- | --- | --- | --- |
| program-4 | 10,915 samples, including randomFillSync 521, structuredClone 426 and snapshot.ts:70 238 | 6,846 samples, including resumeTurn caller 1,186, publication decoder 333, startTurn caller 205 and child call 205 | 9,101 samples, including publication decoder 313, child call 148 and freezePacket 130 |
| agent-stream-3x4 | 41,927 samples, including history.ts:223 2,568, randomFillSync 2,500, freeze.ts:32 2,001 and structuredClone 1,742 | 15,758 samples, including resume caller 4,477, publication decoder 1,466 and startAttached caller 971 | 16,871 samples, including publication decoder 1,343, serde_json string escaping 281 and IndexMap cloning 179 |

Linux perf sampled user cycles at 999 Hz in separate native runs. Of 2,335 program samples and 4,573 streaming samples, the hottest individual addon symbol by weighted cycles was serde_json's format_escaped_str (0.48% and 1.95% of all cycles respectively). Other program frames included commit_history, program_trace and request_trace::preview. Stream frames included IndexMap cloning and number_widths. Allocations, copies and encoding are spread across functions. No single Rust symbol accounts for the gap.

Reproduce on the built SDK with B set to typescript, native or wasm and W set to program-4 or agent-stream-3x4. Use the printed diagnostics separately from timings.

```sh
export P1_AGENT_WARMUPS=120 P1_AGENT_ROUNDS=10
node --cpu-prof --cpu-prof-interval=200 scripts/perf/p1-agent-ab.mts --child "$B" "$W"
perf record -F 999 -e cycles:u -- node scripts/perf/p1-agent-ab.mts --child native "$W"
perf report --stdio --sort dso,symbol
node scripts/perf/p1-agent-ab.mts --diagnose-child "$B" "$W"
```

## Flow and dependencies

- The standalone program turn opens shared history and a session engine. Rust captures the live catalog before each of two model requests. The parent program needs preparation and launch. Each child checks the live generation before and after user execution. The parent awaits each child before constructing the next request. Preissuing four calls would bypass the one-in-flight guard and change observable callback order.
- The streaming session starts once per turn with an attached event queue. The cursor pulls one batch per immediate model round in this fixture. Rust issues four exclusive tool bodies in sequence. Each completion publishes the previous result and can include the next effect. The final model reply closes the turn. Receipt ordering, cancellation, error guards and budgets can change the next effect.
- The counters measure JS entries into the installed binding, including constructors. They exclude Rust-internal transitions and reverse calls. WASM includes free and its internal pointer extraction. Session setup and checkpoint work are counted once per workload. JS parser and stringifier probes count application and protocol operations together. Dispatch is already batched per provider pull, but exclusive user calls and JSON validation still scale with tool count.

## Changes

- The cursor shares fulfillment and rejection handlers for all reads and reuses the progress check within a pull. A pending read can finish between pulls, and closing fences it. First-output timing remains at the original read before the next adapter call. Standalone delivery freezes the decoded events in place.
- Rust borrows the program argument subtree until size admission and keeps the call ID and name on the child. It only copies the name for a conclusion if the tool actually concludes the turn. The host constructs the deadline callback only for a timed child.
- The turn decoder handles plain text and reasoning deltas directly. Unknown fields, extensions and malformed rows take the existing open decoder. The only change inside session/ is the decoder call site. The response byte budget still charges the original wire width.
- The retention check uses a conservative upper bound for a single text block and a shallow value. Near the limit or for complex shapes the exact ECMAScript byte calculation still runs. Request previews borrow single-part result text and reserve field capacity.

## Crossings

Each cell is int22 → C1. P1 measures a fresh public run with fixture setup and teardown. A three-turn stream includes session work only once. Pure TS makes no calls to these bindings.

| Scope | Native | WASM |
| --- | ---: | ---: |
| program-4, one standalone turn | 42 → 42 | 44 → 44 |
| startTurn plus resumeTurn | 7 → 7 | 7 → 7 |
| Per nested call | 4 → 4 | 4 → 4 |
| agent-stream-3x4, three turns | 73 → 73 | 75 → 75 |
| Per streamed turn, excluding setup and teardown | 15 → 15 | 15 → 15 |
| Per exclusive tool in the stream | 2 → 2 | 2 → 2 |

The nested call includes two jsonGraph validations, startProgramChild and resumeProgramChild. On the streaming path each steady turn includes callConfigProjection, three route lookups, startAttached, six resumes and four result validations. Each tool accounts for one of the resumes and one validation. The two model rounds account for the other two resumes. No event iterator callback enters Rust per event. The stream consumes three groups of 37 events in this workload.

The host counters stayed at 31 stringify and 22 parse calls for program-4 and 27 stringify and 39 parse calls for the three streamed turns. The admission and retention changes reduce Rust work within these calls. They do not remove the session JSON transport, engine allocation, or per-tool validation calls. Consequently C1 does not meet the requested constant crossing count for an arbitrary tool wave.

## Public comparison

Times are milliseconds, median [Q1, Q3] across twelve interleaved rotations in two groups of six. Each P1 rotation uses a fresh process per backend, 90 warmups, then the median of five samples of twelve invocations. The runtime script uses 100 warmups and 200 measured turns per rotation with concurrency one. Speedups are medians of paired TS time divided by the corresponding carrier time. They can differ from the ratio of the displayed medians. The shared machine produced substantial spread.

| Workload | TS | Native | WASM | Paired native | Paired WASM |
| --- | ---: | ---: | ---: | ---: | ---: |
| program-4 | 5.663 [5.092, 6.419] | 4.055 [3.860, 5.103] | 5.858 [5.576, 7.207] | 1.241× [1.130, 1.487] | 0.965× [0.781, 1.112] |
| agent-stream-3x4 | 29.481 [27.216, 37.928] | 11.017 [9.790, 11.969] | 11.258 [10.369, 13.900] | 2.861× [2.448, 3.501] | 2.612× [2.393, 2.847] |
| runtime turn p50 | 6.696 [6.382, 7.857] | 2.448 [2.256, 2.747] | 3.120 [2.888, 3.485] | 2.803× [2.631, 2.970] | 2.123× [1.895, 2.529] |

The same candidate ran before and after the full native suite. Group medians in milliseconds show the variation.

| Workload | TS first / second | Native first / second | WASM first / second |
| --- | ---: | ---: | ---: |
| program-4 | 5.663 / 5.780 | 4.908 / 3.825 | 7.285 / 5.710 |
| agent-stream-3x4 | 39.567 / 27.126 | 11.298 / 10.508 | 14.074 / 10.272 |
| runtime turn p50 | 7.571 / 6.393 | 2.765 / 2.287 | 3.443 / 3.005 |

P1 output digests matched in every rotation. The program digest starts with 96799a7abde9 and streaming with 9b0e77cf28dc. Both getter trace comparisons against TS passed. The program targets and the 3× runtime native target were missed.

## Adjacent int22 comparison

The saved int22 distribution and its matching carriers ran beside C1 in the P1 host-pair harness. Each of six processes per backend checked both builds against TS and alternated the two builds across twelve measured pairs after 90 warmups each. Load order was reversed in three processes. The table reports median [Q1, Q3] percent change in elapsed time for C1 relative to int22 across all 72 pairs. Negative values mean less time.

| Workload | Native | WASM |
| --- | ---: | ---: |
| program-4 | −0.08% [−6.63, +7.96] | −2.12% [−13.37, +8.52] |
| agent-stream-3x4 | +1.06% [−8.55, +9.99] | −0.83% [−12.91, +8.79] |

The paired samples do not demonstrate a consistent streaming improvement. The changes remove specific allocations, but the main transport costs remain. The addon itself accounted for 17.96% of sampled program cycles and 22.98% of streaming cycles, excluding allocator and V8 work. Optimizing only the code inside those Rust symbols is insufficient for the requested program speedup. A carrier change would need to transfer typed effect batches across both bindings and the shared session channel while preserving the order of user reads, generation checks, exact byte accounting and error delivery. The synchronous graph verdict is needed before serializing potentially cyclic inputs or invoking user renderers.

## Verification

Formatting, strict workspace Clippy (one-job retry after a SIGKILL), strict wasm32 Clippy, 476 core tests, Rust boundaries, no-emit type checking, generated types and the public API comparison passed. Both forced backends passed 239 focused tests each. Full forced native passed 7,735 tests with four skipped. No full WASM, default, packed Edge or live tests were run. The four hand-written TS files changed by +68/−77 lines, a net reduction of nine.
