# C6 turn performance

## Profiles before edits

Base caee4513 (int27c), TS 65bdc1d, offline P1. Linux x64, Node 24.13.0. Each child ran 168 rounds of 12 operations after 24 warmups and one checked operation with --cpu-prof --cpu-prof-interval 50. The control core WASM release has names. The scratch native preload used individually named, non-optimized method wrappers to separate caller JS from native time. I inspected profcol.mjs source snippets and profsum.mjs file totals, then grouped leaf samples by URL, capping individual sample deltas at 1 ms and dividing by 2,041 operations. These are sampled elapsed µs including amortized startup. Separate processes saw different host load, so selection uses independent, paired thread CPU.

H is harness and fixture code, S is SDK JS and dependencies, R is native binding wrapper self or core WASM. Glue is sdk.js self plus VM descendants such as decoding and randomFillSync. GC is explicit collector time. Other VM includes builtins and unattributed samples. The native and WASM R buckets also include a small amount of unrelated WASM startup and wrapper setup. For TS the roughly 20 µs of unrelated WASM startup is in Other VM.

| Workload | Total | H | S | R | Glue | GC | Other VM |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Program TS | 5810.8 | 86.7 | 4085.5 | 0 | 0 | 199.1 | 1439.5 |
| Program native | 4577.5 | 128.1 | 2051.9 | 1475.4 | 0 | 87.6 | 834.4 |
| Program WASM | 6112.8 | 134.1 | 2453.6 | 2166.7 | 435.4 | 98.5 | 824.6 |
| Stream TS | 29547.0 | 270.2 | 20045.8 | 0 | 0 | 979.8 | 8251.2 |
| Stream native | 7839.8 | 189.6 | 3042.0 | 3271.5 | 0 | 174.1 | 1162.7 |
| Stream WASM | 12174.6 | 192.0 | 4137.0 | 4930.6 | 1115.0 | 215.0 | 1584.9 |

The TS total divided by TS harness time is 67.0× for program and 109.3× for stream. Neither target is excluded by the harness. Eliminating all program glue at zero cost would save at most 7.1% of this WASM profile. This includes setup, callbacks and entropy work that a buffer cannot eliminate.

### Top ten native SDK self costs

The R rows include conversion and binding overhead and exclude time charged to JS descendants. These are disjoint sampled leaf costs. Native constructors without method wrappers can be charged to their JS callers.

| Rank | program-4 | µs | agent-stream-3x4 | µs |
| ---: | --- | ---: | --- | ---: |
| 1 | R resumeTurn | 899.45 | R resumeTurn | 1971.22 |
| 2 | Decode publication | 301.60 | Decode publication | 740.16 |
| 3 | R startTurn | 156.93 | R startAttached | 536.93 |
| 4 | History append | 112.01 | R coreJsGlue | 278.88 |
| 5 | Resume payload JS | 92.39 | R closedCheckpoint | 247.35 |
| 6 | Freeze traversal | 92.18 | Resume payload JS | 167.75 |
| 7 | R startProgramChild | 87.18 | createSession | 143.57 |
| 8 | R resumeProgramChild | 84.57 | Turn disposal callback | 142.38 |
| 9 | R coreJsGlue | 66.76 | Freeze traversal | 111.40 |
| 10 | Program schema snapshot | 63.69 | Model input assembly | 106.82 |

## WASM crossings

I intercepted the synchronous WebAssembly.Instance in a scratch runner, wrapping function imports and exports, with 40 checked warmups and 100 checked operations. Counts are per operation. Neither workload imported anything during resumeTurn. Calls from JS to exported functions such as malloc and free go the opposite direction.

| Control | Resumes | JS imports | malloc / realloc / free exports | Requested bytes | Decode calls / bytes | Linear memory growth in 100 ops |
| --- | ---: | ---: | --- | ---: | --- | --- |
| Program | 6 | 51 | 42 / 2 / 22 | 6270 | 30 / 12055 | 13 pages |
| Stream | 18 | 858 | 98 / 2 / 28 | 10524 | 237 / 74622 | 0 |

The externref table stayed at 1,156 entries. Program had 32 imports under coreJsGlue and 19 under agentJsBridge. Stream had 401 and 72 respectively, one under agentPolicy and 384 during 12 closure calls. Four closure creations appeared per stream, none per program. Both agent modes had 858 imports. Of those, 208 were string conversions, largely property names such as options, registry and team. The generated glue caches its TextEncoder, TextDecoder and memory view, uses a direct ASCII loop for ordinary JSON and decode over a subarray, refreshing the view on memory growth. A decoder must still produce the JS string required by JSON.parse.

The program WASM body charged 1361.38 µs to resume, 209.13 to start, 148.04 to child completion, 145.77 to child launch and 127.27 to the journal constructor. Allocator stacks summed to 142.7 µs across the whole module. The corresponding stream body charged 3331.16 to resume and 730.56 to startAttached. Allocator stacks summed to 289.9 µs. The largest WASM stream self frame was serde_json string escaping at 222.84 µs. In program the largest self frame was dlmalloc at 65.92 µs. No single internal allocator or UTF-8 conversion frame reached 5%.

## Transport trials

I captured all input strings and returned packets for start, resume and nested start/completion on each fixture. A scratch copy exposed the release wasm-bindgen codec, without changing the delivered package. Each comparison rotated 18 blocks, 400 program or 110 stream operations per block. Input control called bindgen's passStringToWasm0 and free. Reuse called encodeInto on one preallocated view, omitting reserve calls and checking byte round trips before timing. Output used actual packets already resident in linear memory and compared bindgen decoding with a single cached decoder and memory view. This isolated the host transfer opportunity and excluded Rust serialization, growth checks and engine scheduling.

| Median replay µs | Program | Stream |
| --- | ---: | ---: |
| Input control / reuse | 14.99 / 4.99 | 27.26 / 9.07 |
| Output control / reuse | 7.51 / 5.02 | 36.36 / 27.31 |
| Output with JSON.parse control / reuse | 70.00 / 70.01 | 408.84 / 372.54 |

Even the optimistic input and output savings are below the 5% threshold. I did not introduce an engine pointer ABI, extra JS branches or a second decoder. No generated glue edits ship.

A second scratch trial compared four parse-and-freeze strategies, checking deep equality for every event. Rust-directed slot lists were simulated from the recorded event batches. Each strategy restored the trace property in its original position with a separate trace object. The numbers exclude the producer cost of compacting the data. Each comparison used 18 rotating blocks of 350 program or 90 streaming operations.

| Layout | Program bytes / µs | Stream bytes / µs |
| --- | ---: | ---: |
| Public events directly | 11592 / 82.84 | 60665 / 563.54 |
| Trace dictionary and event slots | 9873 / 82.85 | 54818 / 531.14 |
| Packet trace ID and per-event ID pairs | 9810 / 85.72 | 54533 / 541.61 |
| Packet trace ID and flat ID pairs | 9951 / 82.85 | 55016 / 522.20 |

The stream includes each start and end as a separately observable event. Program child span starts carry names, call and parent IDs, not repeated raw arguments. Ends add independent timestamps and statuses. The JS host cannot infer the Rust-issued IDs from prior user input. All four representations can yield equivalent events, but the best replay saved under 1% of the complete operation. The candidate keeps the public layout. No TS reconstruction or per-item callback was added.

## Selection gate

Paired thread CPU is measured with process.threadCpuUsage around the complete fixture, outside stable-output assertions against TS. Six processes alternate load order and the order of adjacent blocks. Each uses 120 warmups per side and 30 pairs of 12-operation blocks. The decision statistic is the median paired percent change, with the inclusive IQR in brackets. The before and after columns are marginal medians in µs. Counts on WASM are actual calls to imports. For native, napi-count totals at 14 and 2 checked operations are subtracted and divided by 12.

| Trial | Workload | Before | After | Paired change % | Calls |
| --- | --- | ---: | ---: | ---: | ---: |
| WASM property keys | program | 3666.79 | 3708.04 | −0.03 [−6.63, 9.76] | 51 → 46 |
| WASM property keys | stream | 7680.00 | 7700.17 | −1.20 [−8.27, 5.63] | 858 → 658 |
| WASM property keys | agent | 7656.33 | 7540.67 | −1.62 [−9.92, 6.45] | 858 → 658 |
| Rust pre-encoded identity, native | program | 2999.92 | 3166.79 | +2.95 [−3.13, 12.97] | 322 → 322 |
| Rust pre-encoded identity, native | stream | 9582.00 | 9998.71 | +5.63 [−5.83, 16.24] | 1012 → 1012 |
| Rust pre-encoded identity, native | agent | 6246.46 | 6374.25 | +2.89 [−6.20, 11.40] | 1006 → 1006 |
| Rust pre-encoded identity, WASM | program | 5904.08 | 5862.25 | +0.05 [−4.19, 6.50] | 46 → 46 |
| Rust pre-encoded identity, WASM | stream | 14568.21 | 14369.08 | −1.24 [−6.17, 5.34] | 658 → 658 |
| Rust pre-encoded identity, WASM | agent | 10072.58 | 10331.92 | +1.30 [−6.60, 8.21] | 658 → 658 |
| Model receipt and assembly, native | program | 4921.88 | 5000.04 | +1.83 [−8.13, 10.35] | 322 → 322 |
| Model receipt and assembly, native | stream | 8038.54 | 7914.75 | −1.15 [−10.84, 8.52] | 1012 → 1012 |
| Model receipt and assembly, native | agent | 6249.88 | 6332.83 | −0.02 [−8.36, 5.86] | 1006 → 1006 |
| Model receipt and assembly, WASM | program | 4495.79 | 4494.21 | −0.47 [−9.98, 9.28] | 46 → 46 |
| Model receipt and assembly, WASM | stream | 9327.96 | 9333.33 | +1.77 [−6.95, 9.69] | 658 → 658 |
| Model receipt and assembly, WASM | agent | 6915.25 | 7083.46 | +1.42 [−8.32, 10.31] | 658 → 658 |

The WASM property change uses int27c as control. Subsequent WASM trials use that property change as control. The native trials both use int27c. Host load changed substantially between runs. Compare only the adjacent pairs within each row.

- Retained the core WASM bridge cache for dynamic property names. It holds at most 512 primitive names of at most 48 UTF-8 bytes each, clearing the set when full. Short user-defined names can remain until eviction. No receivers, getters or values are cached. Every property access still executes, and the map borrow ends before each observable access. Numeric single-digit indexes retain the direct read. Companions retain the original conversion. After warmup the stream's string imports fell from 208 to 8 and total decodes from 237 to 37. Its externref table stabilized at 1,540 entries instead of 1,156. The paired CPU point estimates passed, but all IQRs include zero. The import reduction is much clearer than the timing effect.
- Rejected pre-encoding immutable identities as RawValue per span. Native CPU increased on all fixtures. Child spans still carry independent start and end records.
- Rejected the model variant with a string-only decoder before the open content-block fallback, simple finish decoding, allocation-free leaf validation and a contiguous block prefix before sparse indexes. Native program CPU and both WASM agent costs rose. Restored the unmodified native control and archived WASM key build, verifying the artifact bytes.

### Memory follow-up

In a separate 600-operation control probe, linear memory grew from 2,228,224 bytes after warmup to 4,784,128 after 300 program operations with no turns of the JS event loop. I then forced collection and yielded twice after each 100 operations. Registry and history finalizers started running. The last two checkpoints were both 6,356,992 bytes, and the table remained at 1,156 entries. This distinguishes delayed cleanup in this tight fixture from growth on every resume. A turn cannot release caller-owned history or registry handles that may still be used. These GC probes are excluded from timings.

## Release results

Offline P1 used two invocations of three rotated lane orders. Each child checked outputs and ran 90 warmups and nine rounds of 12 operations. Cells are medians [inclusive IQR] over the six run medians. Speedups are medians of matched TS/backend ratios. The last columns compare against archived int27c with six alternating load orders and 15 adjacent pairs per process. Negative changes are faster. All output digests matched.

| Workload | TS ms | Native ms | WASM ms | Native × | WASM × | Native vs int27c % | WASM vs int27c % |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| program-4 | 5.211 [4.725, 5.992] | 3.679 [3.574, 4.105] | 5.279 [5.070, 5.391] | 1.441 [1.300, 1.463] | 0.995 [0.907, 1.004] | -0.566 [-8.750, 9.680] | -2.300 [-9.323, 8.467] |
| agent-stream-3x4 | 28.443 [27.447, 31.039] | 9.218 [8.800, 9.500] | 10.218 [9.972, 10.494] | 3.135 [3.013, 3.394] | 2.779 [2.640, 3.091] | -1.264 [-8.114, 7.691] | -2.390 [-8.925, 4.548] |
| agent-3x4 | 29.647 [29.406, 29.979] | 7.764 [7.435, 8.292] | 7.894 [7.367, 8.527] | 3.769 [3.592, 3.956] | 3.803 [3.446, 4.010] | 0.876 [-6.510, 5.563] | -2.891 [-9.451, 8.521] |

Program missed both 2× native and 1.5× WASM. Stream measured above 3× on native and below 3× on WASM. Native code and artifacts are unchanged, so the native variation relative to control reflects measurement noise. All three WASM comparisons show lower paired point estimates with wide spreads. The data do not establish a durable speedup of that magnitude. Reducing imports alone cannot close the program gap. The six resume bodies dominate WASM time and import nothing. Even an ideal zero-cost host string transfer would leave most of the gap.

## Integration and checks

Core ABI remains 916. Handwritten TS delta is zero lines and zero bytes. No team, session, provider or generated surface changes ship. Only the SDK-runtime feature of the shared WASM bridge enables the cache. A scratch call through numericCapabilities exercised 2,048 distinct property names, repeated reads across eviction, Chinese and supplementary characters, 48- and 49-byte names, numeric keys, nested reentry and thrown getter identity. Control and candidate each saw the expected 2,062 counted reads, plus the separately checked throwing and nested cases.

LIGHT passed. Checked fmt, Rust boundaries, workspace all-targets all-features Clippy and wasm32 Clippy with warnings denied, Cargo tests for core/native/wasm (538 passed, one ignored), tsc, generated public types, API parity across 32 packages and P1 getter replay on both carriers. Each focused suite passed 157 tests in 28 files with two skips. One full forced-native run passed 7,747 tests with four skips in 618.8 seconds. No full WASM, default, packed Edge matrix or live calls.
