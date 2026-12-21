# C8 · Where program-4 spends time

## Control at 8a446ffb

Setup costs 280 µs more on native than on TS. Creating the first message and appending it accounts for 162 µs of that difference. Launch after tool-call costs another 137 µs more. The four nested calls already save 77 µs on native in aggregate, although the first return is 35 µs slower. Only the first round to tool-call and tool-result to second stream exceed 2× on native.

A scratch copy of P1 programTurn marked the same public boundaries in all three lanes, with 160 warmups and 240 checked operations each in six rotated runs per backend. TS used 65bdc1d. Each mark captured hrtime.bigint, threadCpuUsage and the more precise CLOCK_THREAD_CPUTIME_ID. Node's threadCpuUsage sometimes charged work to the following interval. In the first native sample it reported 2 µs for defineTool read and 57 µs for registration, while the thread clock recorded 57.4 and 5.5 µs respectively. Whole-op threadCpuUsage medians were 3,631 / 3,077 / 3,777 µs. The table uses the high resolution thread clock in µs with wall µs in parentheses. Ratios divide TS thread CPU by backend thread CPU. Each row is the median of 60 means of 24 consecutive operations, including probes. Totals are independent. Checks were outside timing.

Read entry runs from just before port.call to entering the read body. Return runs from leaving that body until the await resumes. Cleanup ends when the workload returns. Stream marks precede adapter invocation.

| Phase | TS | Native | WASM | Native × | WASM × |
|---|---:|---:|---:|---:|---:|
| Whole op | 3682.81 (3698.42) | 3132.49 (3151.06) | 3860.59 (3863.01) | 1.18 | 0.95 |
| Setup | 214.00 (213.91) | 493.57 (492.77) | 545.40 (544.14) | 0.43 | 0.39 |
| new ToolRegistry | 3.92 (4.08) | 7.82 (8.01) | 8.29 (8.46) | 0.50 | 0.47 |
| defineTool read | 35.55 (35.23) | 59.70 (59.34) | 60.35 (60.04) | 0.60 | 0.59 |
| register read | 2.60 (2.79) | 5.91 (6.20) | 5.79 (6.13) | 0.44 | 0.45 |
| defineTool program | 9.37 (9.24) | 12.38 (12.17) | 11.28 (11.06) | 0.76 | 0.83 |
| register program | 1.67 (1.80) | 2.16 (2.30) | 2.22 (2.32) | 0.77 | 0.75 |
| new ModelRegistry | 10.29 (10.20) | 46.84 (46.51) | 44.30 (43.85) | 0.22 | 0.23 |
| registerAdapter | 36.93 (36.64) | 72.47 (72.22) | 65.72 (65.32) | 0.51 | 0.56 |
| new History | 7.45 (7.64) | 18.08 (18.31) | 20.24 (20.60) | 0.41 | 0.37 |
| createTextMessage | 67.99 (67.57) | 141.36 (140.66) | 161.03 (159.92) | 0.48 | 0.42 |
| history.append | 33.95 (34.20) | 122.40 (122.44) | 156.99 (157.01) | 0.28 | 0.22 |
| runTurn to stream 1 | 715.79 (707.91) | 717.37 (710.90) | 842.45 (834.85) | 1.00 | 0.85 |
| stream 1 to tool-call | 604.96 (605.52) | 296.43 (300.45) | 385.07 (388.40) | 2.04 | 1.57 |
| tool-call to execute | 54.83 (61.58) | 191.57 (193.48) | 258.31 (260.94) | 0.29 | 0.21 |
| nested port lookup | 3.28 (3.77) | 3.76 (6.08) | 4.05 (7.32) | 0.87 | 0.81 |
| Four calls | 392.75 (391.57) | 315.36 (314.94) | 415.82 (417.68) | 1.25 | 0.94 |
| port.call 1 | 137.77 (137.44) | 151.83 (151.04) | 199.53 (198.59) | 0.91 | 0.69 |
| read entry 1 | 92.08 (91.23) | 71.16 (70.65) | 95.77 (95.02) | 1.29 | 0.96 |
| read body 1 | 2.20 (3.25) | 1.95 (2.64) | 2.14 (3.04) | 1.13 | 1.03 |
| read return 1 | 42.68 (42.31) | 77.94 (77.23) | 103.02 (102.12) | 0.55 | 0.41 |
| port.call 2 | 80.55 (80.47) | 59.87 (59.41) | 81.75 (81.21) | 1.35 | 0.99 |
| read entry 2 | 50.55 (49.98) | 35.28 (34.68) | 47.18 (46.38) | 1.43 | 1.07 |
| read body 2 | 1.78 (2.57) | 1.73 (2.31) | 1.86 (2.61) | 1.03 | 0.96 |
| read return 2 | 28.02 (27.83) | 23.23 (22.79) | 32.62 (31.73) | 1.21 | 0.86 |
| port.call 3 | 76.35 (75.95) | 48.64 (48.20) | 63.63 (63.27) | 1.57 | 1.20 |
| read entry 3 | 47.05 (46.26) | 27.43 (26.93) | 34.31 (34.11) | 1.72 | 1.37 |
| read body 3 | 1.75 (2.49) | 1.65 (2.23) | 1.72 (2.32) | 1.06 | 1.02 |
| read return 3 | 26.49 (26.13) | 19.42 (18.91) | 26.53 (26.11) | 1.36 | 1.00 |
| port.call 4 | 74.51 (74.07) | 49.20 (48.81) | 62.11 (61.55) | 1.51 | 1.20 |
| read entry 4 | 46.54 (45.75) | 28.34 (27.88) | 34.10 (33.62) | 1.64 | 1.36 |
| read body 4 | 1.75 (2.51) | 1.69 (2.17) | 1.75 (2.34) | 1.03 | 1.00 |
| read return 4 | 26.27 (25.68) | 18.87 (18.49) | 25.63 (25.16) | 1.39 | 1.03 |
| program tail | 1.48 (1.85) | 1.51 (1.95) | 1.63 (2.07) | 0.98 | 0.91 |
| program return to tool-result | 216.53 (214.74) | 277.37 (275.29) | 341.96 (338.20) | 0.78 | 0.63 |
| tool-result to stream 2 | 681.79 (676.51) | 309.81 (309.86) | 366.83 (366.57) | 2.20 | 1.86 |
| stream 2 to turn-end | 576.36 (576.29) | 346.71 (344.81) | 454.10 (452.85) | 1.66 | 1.27 |
| iterator cleanup | 94.29 (100.91) | 97.35 (101.00) | 128.52 (133.60) | 0.97 | 0.73 |

Separate binding probes (400 operations) attributed 79/100 µs native/WASM to constructing RunHistoryHandle. Native createTextMessage took 158 µs including 57 in its nested freeze callback. The first turn open and first catalog resume consumed 135 and 87 µs native. Registry admission itself took only 4 µs. Four child admissions took 71 µs total and four child completions took 75 µs native. These inclusive timings overlap the public phases.

## First-stream attribution

A separate probe timed top-level bindings between history.append and adapter.stream on the final control. Each row gives thread µs in the preceding interval and inside the binding (median of 25 means of 24 operations after 160 warmups). The intervals include JS, scheduling, GC and probe overhead. They are not Rust self time.

| Next boundary | Native gap | Native inside | WASM gap | WASM inside |
|---|---:|---:|---:|---:|
| admitPrograms | 69.8 | 8.4 | 77.1 | 11.7 |
| AgentSessionEngine constructor | 37.2 | 10.6 | 37.7 | 7.7 |
| startTurn | 98.6 | 112.6 | 103.1 | 141.1 |
| first resumeTurn | 119.2 | 68.7 | 129.5 | 98.0 |
| NamedRegistryRoutes.get | 87.3 | 6.5 | 94.9 | 4.4 |
| adapter.stream | 20.3 | — | 23.3 | — |
| Independent totals | 435.9 | 208.1 | 464.5 | 262.7 |

The largest gap is between startTurn returning captureModelCatalog and the first resumeTurn. In run-turn-port.ts, enabling programs requires request catalog capture even for static tools. The callback combines schemas and returns a receipt. This fixture sets no model request byte limit, so modelRequestLimit returns immediately. The gap includes delivery of turn-start events as well.

To isolate the impact of enabling programs, a scratch diagnostic kept both definitions and the same setup, made the first model response plain text, and alternated the grant on and off. It measured only the time before adapter.stream. It checked that the grant exposed only program, while the ordinary case exposed read and program. This intentionally changes the visible catalog, so it is separate from the output-equivalent gate. Each lane used 20 warmup pairs then 48 alternating pairs of 12 operations.

| Lane | No grant µs | Grant µs | Paired extra µs [IQR] |
|---|---:|---:|---:|
| TS | 469.5 | 572.9 | 99.6 [70.6, 126.3] |
| Native | 342.7 | 526.2 | 165.1 [144.9, 212.0] |
| WASM | 363.3 | 574.8 | 217.4 [176.9, 288.4] |

The grant costs an extra 65.5 µs native and 117.8 µs WASM over the TS grant premium. A future trial could retain the static visibility plan from initial admission, while capturing live tools at their existing boundaries. Eliminating only the engine constructor would recover about 8–11 µs.

## Isolation and gate

Second probes on the archived build split the four plain child calls by ordinal (300 checked operations). Each start packet was 154 bytes and each completion 80 bytes in deterministic replay. Native admission took 35.4, 13.2, 9.6 and 11.6 µs and completion 39.7, 13.4, 10.2 and 10.1. WASM admission took 45.0, 18.4, 13.3 and 14.3 and completion 52.0, 18.7, 15.1 and 14.9. The first-call penalty exists inside both bindings even for equal packet sizes. It does not grow with history. Each call already receives executePlain synchronously and requires two crossings, one for admission and one for result validation. Moving a JS callback inside the Rust borrow risks reentrancy and changes how synchronous failures are observed. This batch keeps the existing await order.

The CPU gate uses six processes per backend, alternating load order, 140 warmup pairs per workload and 32 adjacent pairs of 12 operations per process, alternating execution order. Changes below are medians of 192 paired CPU percentage differences with inclusive IQR. Negative means cheaper. These use CLOCK_THREAD_CPUTIME_ID without internal phase probes. Counts come from the difference between 14 and two operations under napi-count, or wrapped WASM imports averaged across 100 operations after 40 warmups. The deterministic replay compares serialized engine returns, requests, public events and final output under fixed entropy and time between archived and candidate code, separately per backend.

Trial A borrowed typed history messages through the existing validator, avoided the temporary flat ID stack and transferred the first ID set. It also forwarded the freeze and detached-message callbacks directly for primitive text. This eliminated the nested messageLeaf call for this case. The general JS value classification in WASM made multiple imports on the string path.

| Trial A | Native Δ% | N-API | WASM Δ% | Imports |
|---|---:|---:|---:|---:|
| program-4 | −0.06 [−4.56, 7.37] | 316 → 306 | −0.58 [−8.55, 8.75] | 46 → 50 |
| agent-stream-3x4 | −0.48 [−9.49, 6.26] | 964 → 964 | +0.03 [−5.98, 6.96] | 640 → 640 |
| agent-3x4 | +0.49 [−6.63, 11.33] | 958 → 958 | +0.82 [−5.16, 8.63] | 640 → 640 |

Rejected on WASM import growth. All six deterministic comparisons passed. The combined trial cannot isolate a history win, so all history changes were dropped.

Trial B isolated the primitive text change with a direct WASM string predicate. No changes to validation, history or the program port. Frozen replay still matched in all six comparisons. The count decrease passed, but native program CPU increased, so B failed.

| Trial B | Native Δ% | N-API | WASM Δ% | Imports |
|---|---:|---:|---:|---:|
| program-4 | +1.10 [−7.81, 11.60] | 316 → 306 | −0.36 [−8.78, 9.53] | 46 → 44 |
| agent-stream-3x4 | −0.82 [−11.04, 8.83] | 964 → 964 | −1.83 [−11.37, 8.81] | 640 → 640 |
| agent-3x4 | +0.53 [−7.75, 10.80] | 958 → 958 | +1.18 [−8.15, 11.32] | 640 → 640 |

The agent workloads supply strings directly to sessions and do not use programTurn's createTextMessage setup. Their counts are unchanged. Workload variation here is large relative to the point estimates.

Trial C used the captured private JSON codec to allocate the fixed message structure, inserting the opaque text and generated ID afterward. It retained B's direct freeze and string predicate. It saved 14 N-API calls and 11 WASM imports per program operation. Paired program CPU increased on both, so it was rejected.

| Trial C | Native Δ% | N-API | WASM Δ% | Imports |
|---|---:|---:|---:|---:|
| program-4 | +1.60 [−4.46, 8.84] | 316 → 302 | +0.83 [−5.24, 5.51] | 46 → 35 |
| agent-stream-3x4 | +0.65 [−5.41, 8.48] | 964 → 964 | +0.97 [−5.80, 5.98] | 640 → 640 |
| agent-3x4 | +0.61 [−6.92, 9.94] | 958 → 958 | −0.23 [−5.92, 4.62] | 640 → 640 |

All six deterministic comparisons passed for C. Additional checks on all three trials on both carriers verified key order, fresh immutable structures, NUL and unpaired UTF-16 preservation, getter reads, detached mutable inputs and DataCloneError for functions.

## What remains

At the control probe medians a 2× native result would need roughly 1,291 µs less CPU per operation. Even eliminating the entire measured setup and all four nested calls would save only about 809 µs. WASM needs about 1,028 µs for 1.3×. The cloned text path alone cannot close either gap. A broader change must include the 717/842 µs before the first stream and the model and tool transitions. The initial capture reads live adapter and tool state. Reusing it across requests without establishing stable identity and generation would suppress observable reads. No catalog or schema caching by structural similarity was added.

## Final release A/B

The native and core WASM artifacts match the archived control byte for byte. Two P1 invocations used three rotated child orders each, 90 warmups and nine rounds of twelve operations per child. Results are medians [inclusive IQR] of six child medians in wall ms/op. Ratios are medians of paired ratios, so they need not match the quotient of medians. Output digests matched across all lanes and both invocations. The marked phase runs above used different processes and CPU timing, so the totals are not interchangeable.

| Workload | TS | Native | WASM | Native × | WASM × |
|---|---:|---:|---:|---:|---:|
| program-4 | 4.886 [4.453, 6.020] | 4.443 [3.672, 5.971] | 5.883 [4.507, 7.608] | 1.273 [1.049, 1.356] | 0.961 [0.854, 1.033] |
| agent-stream-3x4 | 24.636 [23.654, 45.570] | 12.211 [10.543, 15.510] | 12.000 [9.137, 18.020] | 2.751 [2.299, 3.228] | 2.637 [2.472, 3.210] |
| agent-3x4 | 27.350 [25.375, 43.415] | 8.930 [6.658, 11.833] | 7.715 [7.192, 12.641] | 4.108 [3.427, 4.719] | 3.651 [3.419, 4.300] |

Both program-4 targets (2× native and 1.3× WASM) were missed. This is an evidence-only snapshot with zero production or hand-written TS delta. ABI remains 917. Program-4 still uses six turn resumes and two crossings per nested call. Final counts match the control (316 N-API calls and 46 WASM imports per program operation).

## Verification

Formatting, Rust boundaries, workspace all-target/all-feature Clippy, wasm32 Clippy, TypeScript, generated types and public API parity across 32 packages passed. Cargo tests for core, native and WASM passed (543 passed, one ignored). Getter replay matched TS on both backends. Both focused suites passed 38 files and 257 tests each with two skipped. The one full forced-native run passed 743 files with one file skipped, 7,754 tests passed and four skipped. No full WASM, default or packed Edge matrix was run.
