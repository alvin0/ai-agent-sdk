# Runtime C3

The control is d8f01c26 plus the accepted C2 changes, rebuilt after removing the binary publication format. The candidate includes that same subset. Both use release carriers and JSON.parse. The TypeScript reference is 65bdc1d. All provider work is scripted offline. Node 24.13.0, Linux x64, shared host.

## What the control actually does

- The startTurn admission decodes SessionConfig and consumes config.tools into an indexed Rust catalog. That config does not appear in any of the six direct resume packets. Before each model request, a public catalog can return new tools or schemas. In program-4 two 515-byte catalog receipts repeated the same registrations, generations and schemas. Their classifyConcurrency flag differed from admission. Reusing the initial catalog unconditionally would change tool scheduling and miss mutations.
- The journal already commits assistant rows in Rust. The initial user write still has to pass through public History.append. Of ten structuredClone calls in program-4, one copied the initial message, one copied the public journal row and eight copied tool schemas. None copied a Rust assistant row. The attached stream produced no structuredClone calls. The JS freeze walk targets public event batches, adapter messages, program descriptors and child results. There was no whole-publication deep freeze to remove.
- The control program emitted 10,897 bytes from startTurn and six resumes, plus 1,216 bytes from the eight child calls. Approximately 9.1 KB of the parent traffic was public events including span facts. Suppressing that output would change the API. The attached stream emitted 71,106 bytes, including growing model inputs and three final responses.

## Changes

The direct turn retains the journal acquired at start. Rust swaps journal pointers and reconciles only on a changed cursor. The same command binding carries attached and direct receipts, with a numeric operation and effect ordinal. A JSON array carries the callback fields, remaining replies, clock samples, optional metadata and stream demand. The ordinary model, catalog, preparation, tool and settlement lanes use concrete Rust decoders. Uncommon first replies still use the strict general decoder with the ordinal reinstated. Both command paths still stringify payloads. Child control and stamp traffic is unchanged.

One program activation retains at most one catalog spelling up to 64 KiB for exact equality. Changed receipts go through fresh admission. Getter capture and generation checks still run. Arc shares capability facts, schema trees and the assistant body across the journal, public event and terminal response. The model projection retains its independent appendable vector. Image pruning uses copy-on-write. Journal admission still counts each new row once because it needs the actual sequence, surface operation and history metadata. The byte count of a model chunk cannot substitute for the size of the journal row.

For opted-in model requests, Rust issues the length of the unchanged prefix and the new suffix. The host concatenates the retained, frozen prefix with the newly frozen suffix. Non-append edits, different projection ownership and new runs invalidate reuse. The provider sideband keeps its full encoded history. Direct delivery omits the attached-reader wake flag and child wake wrappers. The public stream still includes the child spans. Open provider extensions, tool values and message extras still use serde_json::Value. The engine is only partially converted to typed data.

## Object transport experiment

A disposable Rust cdylib replayed each captured batch as either pre-encoded strings decoded by JSON.parse or directly constructed N-API objects. The latter used node_api_create_property_key_utf8 once per distinct key per batch and reused the keys within that call. Both used a single call returning an array, and deep equality was checked before timing. The numbers below are medians of nine alternating blocks of 400 replays after 500 warmups. The napi-count totals subtract an empty invocation and divide by 100 replays. These are the calls visible to the installed uprobes. The replay excludes Rust serialization, so it isolates the host handoff and materialization.

| Batch | JSON ms | Direct ms | JSON calls | Direct calls |
| --- | ---: | ---: | ---: | ---: |
| Seven program publications | 0.101 | 0.210 | 14 | 998 |
| Eight child publications | 0.012 | 0.019 | 16 | 164 |
| 21 attached publications | 0.403 | 0.915 | 42 | 6,475 |

The replay favored JSON on all three paths. C3 keeps one JSON publication on both carriers, except for the existing encoded-history sideband.

## Profiling method

The disposable runner captured arguments, UTF-8 output bytes, structuredClone call sites and calls to globalThis.crypto.getRandomValues and randomUUID for one checked iteration after warmup. The CPU profiles and hardware sampling used separate, unmodified runs.

```sh
P1_AGENT_WARMUPS=20 P1_AGENT_ROUNDS=400 node --cpu-prof --cpu-prof-interval=100 scripts/perf/p1-agent-ab.mts --child native "$workload"
P1_AGENT_WARMUPS=20 P1_AGENT_ROUNDS=400 perf record -F 999 -e cycles:u -- node scripts/perf/p1-agent-ab.mts --child native "$workload"
```

Each profile covers 4,800 measured iterations plus warmup and startup. V8 self percentages include native time charged to the JS caller. They overlap the separate perf view and should not be added to it. The initial append and structuredClone rows count self samples separately. Web IDL and EventTarget aggregate self samples across the corresponding Node modules.

| Native self % | Program control | Program C3 | Stream control | Stream C3 |
| --- | ---: | ---: | ---: | ---: |
| Resume caller | 24.87 | 22.94 | 32.45 | 29.76 |
| Publication decoder | 6.83 | 6.64 | 10.38 | 10.02 |
| Start caller | 4.53 | 4.62 | 8.67 | 8.98 |
| Child dispatch | 3.37 | 2.94 | — | — |
| Delivery loop | 3.11 | 3.00 | 0.44 | 0.28 |
| randomFillSync | 2.70 | 3.00 | 3.01 | 3.40 |
| Initial append | 2.74 | 2.79 | — | — |
| structuredClone | 2.56 | 2.71 | — | — |
| freezePacket | 1.86 | 1.78 | 1.52 | 1.62 |
| Registry admission | 0.59 | 0.60 | 0.36 | 0.38 |
| AbortSignal.any | 0.98 | 0.89 | 0.97 | 0.87 |
| Web IDL | 1.42 | 1.43 | 1.51 | 1.50 |
| EventTarget | 1.19 | 1.18 | 0.76 | 0.84 |
| GC | 1.97 | 2.30 | 1.64 | 2.17 |
| perf sdk.node cycles % | 23.78 | 22.51 | 26.99 | 24.09 |
| perf format_escaped_str % | 0.73 | 0.71 | 1.96 | 1.97 |

The resume caller dropped 1.93 and 2.69 percentage points respectively. String escaping remained the largest addon symbol on both. SliceRead skip_to_escape and ignore_raw_value accounted for 0.31% and 0.25% of program cycles after the change. IndexMap buckets and hashing still appear near the top of the stream profile. The percentages measure shares of different runs, so elapsed comparisons follow separately.

## Native boundary bytes

The following UTF-8 sizes are in emission order. Input includes string arguments to the same methods, including child stamps. It excludes numeric arguments and handles. Clock spellings vary by a few bytes.

| Traffic | Control | C3 |
| --- | ---: | ---: |
| Program input | 5,830 | 5,661 |
| Program parent | 10,897 | 10,656 |
| Four children | 1,216 | 984 |
| Combined program output | 12,113 | 11,640 |
| Stream input | 9,249 | 8,739 |
| Stream output | 71,106 | 71,107 |

| Publication | Control bytes | C3 bytes |
| --- | --- | --- |
| program-4 1 | 613, 986, 1648, 241, 3053, 1572, 2784 | 594, 967, 1629, 241, 3034, 1426, 2765 |
| agent-stream-3x4 1 | 2570, 1926, 1305, 1305, 1305, 4421, 7283 | 2570, 1926, 1305, 1305, 1305, 4421, 7281 |
| agent-stream-3x4 2 | 4567, 1926, 1305, 1305, 1306, 6040, 7282 | 4567, 1926, 1305, 1305, 1306, 6040, 7283 |
| agent-stream-3x4 3 | 6331, 1927, 1306, 1306, 1306, 7803, 7281 | 6331, 1927, 1306, 1306, 1306, 7803, 7283 |
| Each child launch, completion | 195, 109 | 166, 80 |

The second direct request reused one message and sent two. On the attached stream the task-memory projection at the front changed. All six model requests still needed full projections. The event arrays alone accounted for 9,097 and 37,765 bytes respectively in both versions.

## Entropy and copying

| Workload | TS draws | Native and WASM draws, each | TS clones | Native and WASM clones, each |
| --- | --- | --- | ---: | ---: |
| program-4 | 15 × 16 + 10 × 8 = 320 bytes | 16 + 64 + 24 = 104 bytes | 20 | 10 |
| agent-stream-3x4 | 160 × 16 + 63 × 8 = 3,064 bytes | 3 × (80 + 8 + 24) + 16 = 352 bytes | 87 | 0 |

The probe saw no randomUUID calls. Counts stayed the same from control to C3. Rust already derives identifiers from scoped seeds. The calls to getRandomValues are fewer than in TS, and TS did not batch these draws. I preserved the existing entropy scheme. This does not establish equality of all internal ID counts or match TS draw counts.

A separate warmed iteration walked enumerable event and response fields and counted distinct string values per ID key. The counts matched on all three implementations. Some values occur under multiple keys, so these columns should not be summed.

| Workload | traceId | spanId | parentSpanId | lastMessageId | id | callId | messageId | runId | modelCallId |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| program-4 | 1 | 8 | 2 | 2 | 3 | 1 | 1 | 0 | 0 |
| agent-stream-3x4 | 6 | 27 | 3 | 6 | 18 | 12 | 3 | 3 | 6 |

## Crossings

Diagnostics repeated the C2 counts. Relative to d8f01c26, program-4 went from 42 to 33 native binding entries and from 44 to 35 on WASM. Each run constructs one session engine and calls startTurn once and resumeTurn six times. Four pairs of startProgramChild and resumeProgramChild cover validation, admission and completion, down from four entries per child to two. The attached stream went from 73 to 61 native entries and 75 to 63 WASM entries, including three startAttached and 18 resumeTurn calls. WASM also reports free and __destroy_into_raw.

## Timings

On the recorded native perf runs the program median went from 4.007 to 2.791 ms and stream from 11.403 to 7.624 ms. These long profiles ran separately at different host loads. Use the interleaved results below to assess the changes.

The P1 table uses six process rotations, nine samples of 12 iterations each after 90 warmups per workload in each process. The runtime row uses six rotations of p50 from 200 single-concurrency turns after 100 warmups, checking 38 events. Values are medians in ms [Q1, Q3]. Speedups are medians of the six paired ratios.

| Workload | TS | Native | WASM | Native ratio | WASM ratio |
| --- | ---: | ---: | ---: | ---: | ---: |
| program-4 | 5.567 [4.723, 7.307] | 4.631 [3.937, 6.785] | 7.521 [5.772, 8.149] | 1.20× [0.83, 1.46] | 0.82× [0.70, 1.08] |
| agent-stream-3x4 | 39.421 [28.907, 43.349] | 11.268 [9.341, 12.689] | 11.954 [10.932, 12.363] | 3.04× [2.79, 3.20] | 2.83× [2.21, 3.57] |
| agent-3x4 | 39.747 [29.462, 44.878] | 8.676 [7.630, 9.365] | 11.195 [7.949, 14.374] | 3.90× [3.49, 4.39] | 3.22× [2.57, 4.61] |
| runtime | 12.204 [12.035, 13.116] | 4.056 [3.914, 4.159] | 5.030 [4.912, 5.113] | 3.12× [2.97, 3.31] | 2.49× [2.39, 2.66] |

All P1 output digests matched TS. The separate control comparison used six paired processes per backend, alternating load order and timing order, with seven sample pairs per process after 90 warmups. Each row gives the median of 42 paired percentage changes in time [Q1, Q3]. Negative means faster.

| Workload | Native | WASM |
| --- | ---: | ---: |
| program-4 | 2.42% [-7.90, 9.34] | -2.13% [-11.53, 10.90] |
| agent-stream-3x4 | -0.20% [-12.63, 11.05] | 0.17% [-10.87, 14.97] |
| agent-3x4 | -1.31% [-14.93, 9.55] | 3.54% [-7.95, 11.89] |

The initial program samples had wide spreads. I also ran six longer program-only rotations, 240 warmups followed by 40 samples of 12 iterations per process. The output digest matched the first comparison.

| Workload | TS | Native | WASM | Native ratio | WASM ratio |
| --- | ---: | ---: | ---: | ---: | ---: |
| program-4 | 8.335 [6.512, 10.394] | 4.812 [4.537, 5.879] | 6.455 [5.995, 7.048] | 1.28× [1.24, 2.07] | 1.31× [1.08, 1.55] |

Program missed both targets on both comparisons. Native stream narrowly cleared 3× in the first table. WASM stream fell short. All paired time-change interquartile ranges include zero. In particular, the higher median native program time and higher median WASM agent time prevent a claim of non-regression. The profile changes and byte savings have not translated to a clear throughput improvement against the retained C2 control. The largest remaining costs include the resume payload and Rust work, repeated public event serialization, full attached model inputs and publication parsing.

## Integration and verification

- Core ABI 913 → 914 in rust/native/src/lib.rs and scripts/rust-build/common.mts. Coordinate with concurrent ABI changes and rebuild both carriers. Relative to the retained control, the Linux x64 addon changed from 61,704,240 to 61,405,584 bytes and core WASM from 28,156,232 to 28,315,332 bytes (+0.57%).
- Shared Rust session files changed for the common receipt, journal and projection representation. These include session.rs and session/{commands,decode,publication,recovery_gate,response,shared_history,transitions,turn_receipt}.rs. Internal Rust consumers constructing assistant events or model requests now use shared message types. The team channel, session driver TS and run-host-executor were untouched. The generated channels forward ordinal arguments and callback fields.
- The initial runtime benchmark probe missed the second model round after attached resumes changed binding names. scripts/benchmark-rust-runtime.mjs now observes resumeTurn alongside resume. The assertion requiring two Rust dispatches is unchanged and all six runtime rotations passed.
- Relative to d8f01c26 the hand-written SDK TypeScript delta is +108/−161 lines (−53 lines, −1,367 bytes). Tests add ten net lines and 244 bytes. Total hand-written TS including tests is −43 lines and −1,123 bytes. The benchmark observer is one added MJS line.
- Formatting, strict workspace and wasm32 Clippy, boundaries, TypeScript, generated public types, API parity across 32 packages and both getter replays passed. Cargo tests for core, native and WASM reported 532 passes and one ignored wire stress test requiring a separate offline fixture. Focused tests passed on both backends (211 per backend across 35 files). The single full native run passed 7,736 tests with four skips across 739 passing files and one skipped file. Full WASM, default and packed Edge checks remain with integration. No live calls.
