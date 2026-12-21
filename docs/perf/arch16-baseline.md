# Arch16 runtime baseline

The reference is the supplied integration HEAD at `2325a413df4b7bbcf6aca3a7f2f9c7b4a7c6cf7f` with the Arch16 scripts applied. The TS reference is the supplied, prebuilt, read-only 65bdc1d distribution. The three lanes use identical local scripted adapters. Each child disables network fetch. No credentials or live providers are needed.

## What the numbers say

- Multi-turn work benefits most. Agent-8x12 took 98.0 ms on TS, 12.3 ms native and 17.0 ms WASM. V8 allocated about 41.4 MiB per operation on TS versus 1.85 and 1.90 MiB. Native allocator activity is outside those estimates.
- For 100 concurrent agents, native throughput was 2.73× TS and WASM was 1.40×. At 1,000 held sessions, incremental RSS was 202 / 87 / 105 KiB per session. WASM still paid a higher starting RSS on short workloads.
- History projection and ingestion diverge. Native projected the 4,096-row P1 replacement fixture 13.76× faster, but appending 10,000 individual rows took 535 ms versus 145 ms on TS. The separate 10,000-row projection has no replacements and showed a smaller gain. Compaction also lost on both carriers. Per-row validation, cloning and public object creation warrant profiling together before redesign.
- A run of 1,000 direct tool calls was 5.90× faster on native and 2.93× on WASM. In contrast, program-4 was 1.28× native and 0.74× WASM. All three program variants made 349 N-API calls or 46 WASM imports per op. Simplifying the callback left the WASM variants slower than TS. Schema preparation was close to parity.
- Native cold start was 83 ms, versus 245 ms TS and 206 ms WASM. The first WASM operation alone took 66 ms, falling to 2.4 ms for the second session. Cold-start and steady-state conclusions differ.

- The 20 MiB SSE case is the largest memory concern. Peak RSS was 353 MiB TS, 674 MiB native and 1,305 MiB WASM. All three WASM replays reached 1,026.88 MiB linear memory from 1.81 MiB. A candidate for profiling is simultaneous retention of encoded event bytes and the contiguous publication string in [Publication::protected_json](../../rust/core/src/run_engine/session/publication.rs). These peaks do not identify the source of the allocations.
- Each lane settled 768 public promises across 256 cancellations. The one-hour run completed 100,000 turns per lane. WASM linear memory was flat from turn 10,000 onward. TS RSS grew in steps, including about 21 MiB between turns 70,000 and 75,000, with less than 1 MiB change in used heap during that interval. The smoke cannot establish or rule out a leak.

## Reproduction

Use Linux x64, Node 24.13.0, the workspace's pinned pnpm and Rust toolchains, the reviewer's `napi-count` with Node uprobes registered, and GNU stdbuf. Run from the benchmark worktree root. The fixed TS distribution must be at `/tmp/sdk-baseline-65bdc1d`. Keep the prebuilt TS directory read-only. The native and core WASM builds are each needed once. No companion build is needed.

```bash
export PATH=/tmp/claude-0/s/208457560084/scratchpad/bin:$HOME/.cargo/bin:$PATH CARGO_BUILD_JOBS=3
export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$PWD/target"
pnpm install --frozen-lockfile --prefer-offline
df -h /
node scripts/build-rust-artifacts.mts --native-only
df -h /
node scripts/build-rust-artifacts.mts --wasm-only core
df -h /
pnpm workspace:build --concurrency=2
df -h /
pnpm build:cli
node scripts/perf/arch16/check.mjs
node scripts/perf/arch16/run.mjs all
node scripts/perf/arch16/report.mjs
```

The coordinator waits for both quiet files to clear, creates `quiet-request` exclusively with lane name `perf-runtime`, waits for the reviewer to create `quiet-granted`, checks the grant before each child or smoke batch, then removes its request. The reviewer owns the grant. The default coordination directory is `/tmp/claude-0/s/208457560084/scratchpad`. Set `ARCH16_QUIET_DIR` to the reviewer's directory on another machine. The all command runs cold, p1, alloc, count, stress and smoke serially under one grant. Each group can also be run by name in its own window. Each group writes JSON to `target/arch16/<group>/`. Use a clean results directory per revision. To repeat an individual case, append its exact workload name to p1, alloc or count, or use the stress names concurrent, active, cancel, large, tools and history. Run report after all groups complete.

## Reading the tables

- Ratios divide TS by the candidate, inverted for throughput. Above 1 means faster or smaller. Unavailable or noncomparable ratios are marked —. Memory is binary MiB or KiB. RSS, external and arrayBuffers overlap and must not be summed.
- P1 uses the original 11 factories and checks from `p1-agent-ab.mts`. For each case the coordinator rotates three process orders. Each child checks a reference operation, warms at least eight times or half a sample, then measures five samples of the original iteration count with GC before each. Tables give the median [min, max] of three child medians and median paired ratio. The CPU clock is main-thread user plus system from process.threadCpuUsage. Wall timing uses performance.now. Neither includes sample checks. Small deltas require more pairs before applying the +3% regression ceiling.
- The runner checks the canonical output digest across all three lanes and measurement modes. The two extra program cases must match program-4's digest too. Program-4 uses the original four synchronous JS read callbacks. Mixed alternates synchronous and Promise results. Minimal returns the input object directly. All three require the JS program body and JS tool callbacks. A pure Rust tool program is unreachable through the current TS API.
- V8 used-heap delta uses `v8.getHeapStatistics().used_heap_size` around each sample, divided by operations. This is net change and can include collections. This Node release does not expose total_allocated_bytes. A separate untimed child sums V8 GC trace allocated bytes over complete intervals bounded by forced collections, after four warmups and for up to 20 operations. This estimates allocation volume including harness work. Release native Rust allocations and live Rust object counts are **n/a** because no counters are exported.
- Native N-API counts use the difference between six and two checked operations in separate uprobe runs divided by four. WASM imports count wrapped imported functions over six checked operations after setup. Neither count is a count of JS-to-Rust entries. Timed processes have no import wrappers or uprobes.
- Memory snapshots use process.memoryUsage and the installed WASM instance's memory.buffer.byteLength after two GC cycles and event-loop drains. Warm is just before timed samples and end is after them. Entries are medians across processes. Memory ratios use the first metric at end.
- Cold numbers are medians of five fresh processes. Import includes core, agent and tools loading, backend selection and installation. The first operation defines the agent and registry, opens a session, runs one turn and closes it. The warm operation opens a second session with that definition and registry. Process startup and harness imports are excluded.
- Stress numbers use the median of three rotated processes per backend except cancellation. Concurrent starts 100 independent sessions together with one event-loop yield in each adapter. Latencies include session creation and close. The capacity test holds 1,000 sessions inside their first adapter until all arrive, then divides post-GC memory growth by 1,000. Each pending run must finish after release.
- Cancellation uses a fixed seed across 256 streams, aborting at positions 1–16. Each run checks stream and result rejection, an aborted report, generator exit and session closure. Counts include the stream drain, result and report promises. The check inspects extra Node handles, active resources excluding stdio, and outstanding Timeout objects via async_hooks.
- The large-response test sends 1,280 in-memory SSE frames of 16 KiB text through provider-http parseSse, a scripted adapter and session.stream. It checks every delta and final length. RSS is process high-water, heap, external and linear memory are sampled at public events. The response cap is 96 MiB, with a 64 MiB history entry limit and a 128 MiB history total. The event buffer ceiling is 512 MiB in all lanes. At 128 MiB native reported a public run event buffer overflow in functional replay while TS completed. This behavioral difference needs separate investigation. The first SSE measurement was discarded because provider-http’s bare core imports could activate the Node native loader in the WASM lane. The corrected fixture resolves those imports to the selected core distribution and checks the backend and engine start count. Timing includes frame creation, parsing, delivery, memory sampling and closure.
- Tool stress executes ten rounds of 100 distinct tool calls followed by a text response in one session.run. The history test preconstructs 10,000 user rows, times single appends, projects the whole surface once and times session.compact with a scripted summary. Session construction and close are outside those three intervals.

## Measurement results

The main quiet grant started on 2026-12-18 at 04:28 UTC. The corrected SSE group ran under a second grant starting at 05:33 UTC. Both requests were released. The commands above reproduce the corrected suite. The one-hour smoke rows compare turn 10,000 to turn 100,000, with slopes in KiB per 1,000 turns.

### Wall ms/op

| Workload | TS | Native | WASM | Native × | WASM × |
| --- | ---: | ---: | ---: | ---: | ---: |
| agent-3x4 | 18.263 [18.079, 19.521] | 3.723 [3.713, 3.976] | 6.227 [6.218, 6.767] | 4.91 | 2.90 |
| agent-stream-3x4 | 17.686 [17.628, 17.911] | 5.353 [4.987, 5.618] | 7.805 [7.756, 8.435] | 3.35 | 2.26 |
| agent-8x12 | 98.007 [96.731, 99.806] | 12.306 [11.835, 12.739] | 17.035 [16.596, 17.700] | 7.86 | 5.86 |
| history-128 | 0.018 [0.018, 0.018] | 0.012 [0.011, 0.012] | 0.014 [0.013, 0.014] | 1.53 | 1.32 |
| history-4096 | 4.215 [4.207, 4.600] | 0.306 [0.256, 0.389] | 0.256 [0.219, 0.285] | 13.76 | 17.96 |
| schema-16 | 0.016 [0.015, 0.016] | 0.016 [0.016, 0.016] | 0.015 [0.015, 0.018] | 0.97 | 1.00 |
| schema-768 | 0.303 [0.298, 0.341] | 0.308 [0.303, 0.312] | 0.301 [0.299, 0.303] | 1.00 | 1.01 |
| team-3 | 13.323 [13.193, 13.524] | 3.687 [3.613, 4.191] | 5.959 [5.565, 6.161] | 3.61 | 2.21 |
| team-3-factory | 14.137 [13.493, 15.644] | 3.621 [3.448, 4.240] | 5.637 [5.479, 6.207] | 3.90 | 2.39 |
| program-4 | 3.348 [3.139, 3.380] | 2.607 [2.341, 2.987] | 4.497 [3.695, 6.136] | 1.28 | 0.74 |
| team-12 | 36.829 [35.878, 40.305] | 5.833 [5.816, 6.724] | 9.035 [8.567, 9.966] | 6.33 | 4.08 |
| program-mixed | 3.282 [3.237, 3.460] | 2.282 [2.271, 2.345] | 4.052 [3.663, 4.512] | 1.45 | 0.81 |
| program-minimal | 3.195 [3.073, 3.383] | 2.615 [2.319, 2.687] | 3.647 [3.438, 4.481] | 1.29 | 0.84 |

### Main-thread CPU µs/op

| Workload | TS | Native | WASM | Native × | WASM × |
| --- | ---: | ---: | ---: | ---: | ---: |
| agent-3x4 | 18195.8 [18038.9, 19444.8] | 3748.8 [3745.1, 3950.7] | 6249.7 [6164.8, 6747.8] | 4.86 | 2.89 |
| agent-stream-3x4 | 17651.5 [17596.8, 17830.3] | 5414.3 [4975.1, 5582.8] | 7750.7 [7749.3, 8456.2] | 3.29 | 2.27 |
| agent-8x12 | 97780.8 [96480.2, 99501.4] | 12354.4 [11788.2, 12768.6] | 16935.6 [16579.2, 17600.6] | 7.81 | 5.88 |
| history-128 | 19.9 [15.0, 20.0] | 9.6 [9.4, 9.8] | 14.9 [12.6, 15.0] | 2.05 | 1.33 |
| history-4096 | 4215.3 [4197.5, 4618.5] | 293.8 [249.8, 402.7] | 250.4 [209.8, 290.6] | 14.29 | 18.44 |
| schema-16 | 15.6 [15.0, 15.6] | 15.6 [15.0, 16.6] | 15.7 [15.0, 16.7] | 1.00 | 1.00 |
| schema-768 | 299.9 [297.7, 350.0] | 299.9 [299.2, 311.0] | 299.9 [297.4, 299.9] | 1.00 | 1.00 |
| team-3 | 13289.6 [13151.3, 13538.8] | 3666.5 [3583.3, 4166.1] | 5914.7 [5583.4, 6119.0] | 3.62 | 2.22 |
| team-3-factory | 14112.1 [13490.6, 15576.4] | 3631.4 [3416.4, 4166.7] | 5664.8 [5482.1, 6230.3] | 3.89 | 2.38 |
| program-4 | 3310.7 [3133.0, 3312.6] | 2637.5 [2332.9, 2965.7] | 4500.0 [3737.6, 6083.9] | 1.26 | 0.74 |
| team-12 | 36760.0 [35716.8, 40099.2] | 5800.8 [5799.2, 6600.0] | 8999.2 [8495.0, 9960.8] | 6.34 | 4.08 |
| program-mixed | 3242.0 [3214.8, 3459.4] | 2250.1 [2250.0, 2333.1] | 4039.8 [3709.2, 4569.7] | 1.44 | 0.80 |
| program-minimal | 3198.7 [3055.3, 3395.7] | 2583.1 [2305.1, 2655.6] | 3664.3 [3404.2, 4417.3] | 1.31 | 0.83 |

### V8 allocated KiB/op

| Workload | TS | Native | WASM | Native × | WASM × |
| --- | ---: | ---: | ---: | ---: | ---: |
| agent-3x4 | 6209.09 | 514.98 | 547.81 | 12.06 | 11.33 |
| agent-stream-3x4 | 6205.93 | 714.54 | 748.10 | 8.69 | 8.30 |
| agent-8x12 | 42392.49 | 1891.35 | 1947.31 | 22.41 | 21.77 |
| history-128 | 39.21 | 14.57 | 15.69 | 2.69 | 2.50 |
| history-4096 | 629.09 | 475.61 | 501.03 | 1.32 | 1.26 |
| schema-16 | 6.09 | 5.57 | 5.48 | 1.09 | 1.11 |
| schema-768 | 135.18 | 134.53 | 134.56 | 1.00 | 1.00 |
| team-3 | 4574.13 | 430.89 | 467.86 | 10.62 | 9.78 |
| team-3-factory | 4580.90 | 434.82 | 471.14 | 10.54 | 9.72 |
| program-4 | 934.79 | 345.18 | 354.53 | 2.71 | 2.64 |
| team-12 | 14592.14 | 1121.35 | 1172.95 | 13.01 | 12.44 |
| program-mixed | 934.82 | 346.28 | 356.41 | 2.70 | 2.62 |
| program-minimal | 934.42 | 344.96 | 355.10 | 2.71 | 2.63 |

### V8 used-heap delta and boundary counts per op

| Workload | TS KiB | Native KiB | WASM KiB | N-API | WASM imports |
| --- | ---: | ---: | ---: | ---: | ---: |
| agent-3x4 | 1034.91 | 433.54 | 450.24 | 1124 | 640.0 |
| agent-stream-3x4 | 1034.02 | 623.49 | 640.21 | 1130 | 640.0 |
| agent-8x12 | 4428.38 | 1799.00 | 1859.94 | 2086 | 655.0 |
| history-128 | 20.41 | 13.40 | 14.39 | 4 | 0.0 |
| history-4096 | 571.09 | 320.18 | 327.89 | 4 | 0.0 |
| schema-16 | 4.07 | 3.52 | 3.52 | 0 | 0.0 |
| schema-768 | 75.44 | 74.94 | 74.94 | 0 | 0.0 |
| team-3 | 1924.30 | 403.00 | 426.17 | 1188 | 643.0 |
| team-3-factory | 1906.16 | 407.42 | 429.56 | 1188 | 643.0 |
| program-4 | 250.89 | 314.29 | 321.71 | 349 | 46.0 |
| team-12 | 2882.11 | 1056.05 | 1093.86 | 1728 | 670.0 |
| program-mixed | 253.70 | 304.93 | 322.70 | 349 | 46.0 |
| program-minimal | 240.27 | 306.86 | 321.40 | 349 | 46.0 |

### rss / heapUsed / heapTotal in MiB, warm → end

| Workload | TS | Native | WASM | Native rss × | WASM rss × |
| --- | ---: | ---: | ---: | ---: | ---: |
| agent-3x4 | 106.73→164.47 / 15.95→17.30 / 34.38→84.76 | 114.36→120.67 / 12.28→12.79 / 30.30→31.05 | 152.98→171.77 / 14.03→14.74 / 30.85→32.35 | 1.36 | 0.96 |
| agent-stream-3x4 | 107.11→165.08 / 15.95→17.31 / 34.38→85.26 | 114.85→126.10 / 12.39→12.91 / 30.80→31.55 | 153.79→175.22 / 14.20→14.92 / 31.85→48.85 | 1.31 | 0.94 |
| agent-8x12 | 133.36→240.18 / 17.15→18.40 / 51.01→152.01 | 122.86→133.29 / 12.69→13.35 / 31.05→47.55 | 167.54→180.46 / 14.58→15.49 / 31.85→49.10 | 1.80 | 1.33 |
| history-128 | 97.36→97.98 / 13.45→13.52 / 31.38→31.63 | 97.58→97.98 / 11.46→11.54 / 20.80→21.05 | 125.31→127.56 / 12.70→12.80 / 22.10→22.35 | 1.00 | 0.77 |
| history-4096 | 103.70→104.08 / 15.52→15.63 / 33.38→49.38 | 107.95→108.82 / 13.57→13.75 / 31.05→31.30 | 138.34→138.88 / 14.86→15.04 / 32.60→32.85 | 0.96 | 0.75 |
| schema-16 | 96.09→96.09 / 13.40→13.43 / 31.13→31.13 | 98.11→98.11 / 11.40→11.45 / 21.30→21.55 | 120.59→121.21 / 12.64→12.68 / 21.85→22.10 | 0.98 | 0.79 |
| schema-768 | 99.94→99.94 / 13.50→13.57 / 31.63→31.88 | 99.21→99.21 / 11.51→11.59 / 21.05→21.05 | 121.52→122.27 / 12.75→12.82 / 22.35→22.60 | 1.01 | 0.82 |
| team-3 | 108.74→160.52 / 16.77→18.77 / 51.13→86.51 | 115.36→117.73 / 12.56→12.90 / 30.30→30.55 | 145.52→169.08 / 14.46→14.84 / 31.60→32.60 | 1.36 | 0.95 |
| team-3-factory | 107.86→160.46 / 16.77→18.76 / 51.63→87.51 | 115.61→117.73 / 12.57→12.91 / 30.30→30.55 | 146.02→167.20 / 14.46→14.89 / 31.60→32.35 | 1.36 | 0.96 |
| program-4 | 103.45→105.45 / 15.04→15.50 / 33.13→34.38 | 110.15→112.03 / 12.29→12.66 / 21.55→30.55 | 127.05→150.47 / 13.91→14.27 / 23.10→32.10 | 0.94 | 0.70 |
| team-12 | 132.23→184.18 / 17.62→19.63 / 54.38→153.76 | 117.61→119.73 / 12.62→12.89 / 30.55→31.30 | 159.97→171.83 / 14.51→14.87 / 31.85→32.10 | 1.54 | 1.07 |
| program-mixed | 103.36→106.11 / 15.04→15.52 / 33.13→34.13 | 109.85→112.10 / 12.30→12.66 / 21.80→30.30 | 129.18→152.06 / 13.91→14.40 / 22.85→31.85 | 0.95 | 0.70 |
| program-minimal | 104.73→106.86 / 15.04→15.52 / 33.38→34.13 | 109.61→111.36 / 12.29→12.66 / 22.05→31.05 | 126.86→150.34 / 13.89→14.35 / 23.10→31.85 | 0.96 | 0.71 |

### external / arrayBuffers / linear in MiB, warm → end

| Workload | TS | Native | WASM | Native external × | WASM external × |
| --- | ---: | ---: | ---: | ---: | ---: |
| agent-3x4 | 8.84→8.84 / 0.02→0.02 / — | 8.85→8.85 / 0.04→0.04 / — | 10.79→10.79 / 0.04→0.04 / 1.94→1.94 | 1.00 | 0.82 |
| agent-stream-3x4 | 8.84→8.84 / 0.02→0.02 / — | 8.85→8.85 / 0.04→0.04 / — | 10.79→10.79 / 0.04→0.04 / 1.94→1.94 | 1.00 | 0.82 |
| agent-8x12 | 8.84→8.84 / 0.02→0.02 / — | 8.85→8.85 / 0.04→0.04 / — | 11.41→11.41 / 0.04→0.04 / 2.56→2.56 | 1.00 | 0.77 |
| history-128 | 8.81→8.84 / 0.02→0.02 / — | 8.83→8.85 / 0.04→0.04 / — | 10.64→10.66 / 0.04→0.04 / 1.81→1.81 | 1.00 | 0.83 |
| history-4096 | 8.81→8.84 / 0.02→0.02 / — | 8.83→8.85 / 0.04→0.04 / — | 10.64→10.66 / 0.04→0.04 / 1.81→1.81 | 1.00 | 0.83 |
| schema-16 | 8.81→8.81 / 0.02→0.02 / — | 8.83→8.83 / 0.04→0.04 / — | 10.64→10.64 / 0.04→0.04 / 1.81→1.81 | 1.00 | 0.83 |
| schema-768 | 8.81→8.81 / 0.02→0.02 / — | 8.83→8.83 / 0.04→0.04 / — | 10.64→10.64 / 0.04→0.04 / 1.81→1.81 | 1.00 | 0.83 |
| team-3 | 8.84→8.84 / 0.02→0.02 / — | 8.85→8.85 / 0.04→0.04 / — | 10.91→10.91 / 0.04→0.04 / 2.06→2.06 | 1.00 | 0.81 |
| team-3-factory | 8.84→8.84 / 0.02→0.02 / — | 8.85→8.85 / 0.04→0.04 / — | 10.91→10.91 / 0.04→0.04 / 2.06→2.06 | 1.00 | 0.81 |
| program-4 | 8.84→8.84 / 0.02→0.02 / — | 8.85→8.85 / 0.04→0.04 / — | 10.73→11.16 / 0.04→0.04 / 1.88→2.31 | 1.00 | 0.79 |
| team-12 | 8.84→8.84 / 0.02→0.02 / — | 8.85→8.85 / 0.04→0.04 / — | 11.23→11.23 / 0.04→0.04 / 2.38→2.38 | 1.00 | 0.79 |
| program-mixed | 8.84→8.84 / 0.02→0.02 / — | 8.85→8.85 / 0.04→0.04 / — | 10.73→11.16 / 0.04→0.04 / 1.88→2.31 | 1.00 | 0.79 |
| program-minimal | 8.84→8.84 / 0.02→0.02 / — | 8.85→8.85 / 0.04→0.04 / — | 10.73→11.23 / 0.04→0.04 / 1.88→2.38 | 1.00 | 0.79 |

### Session startup in ms

| Phase | TS | Native | WASM | Native × | WASM × |
| --- | ---: | ---: | ---: | ---: | ---: |
| importMs | 215.81 | 68.80 | 140.07 | 3.14 | 1.54 |
| firstMs | 29.18 | 13.93 | 65.51 | 2.10 | 0.45 |
| coldMs | 244.51 | 82.99 | 206.21 | 2.95 | 1.19 |
| secondMs | 6.23 | 1.77 | 2.42 | 3.52 | 2.58 |

### P0 concurrency, capacity and large stream

| Metric | TS | Native | WASM | Native × | WASM × |
| --- | ---: | ---: | ---: | ---: | ---: |
| 100 agents, turns/s | 434.36 | 1185.90 | 606.80 | 2.73 | 1.40 |
| Latency p50 ms | 158.98 | 51.06 | 80.65 | 3.11 | 1.97 |
| Latency p99 ms | 218.03 | 58.50 | 123.96 | 3.73 | 1.76 |
| 1,000 held, rss KiB/session | 201.84 | 86.78 | 104.94 | 2.33 | 1.92 |
| 1,000 held, heapUsed KiB/session | 67.03 | 28.21 | 29.03 | 2.38 | 2.31 |
| 1,000 held, external KiB/session | 0.02 | 0.02 | 12.18 | 1.00 | 0.0019 |
| 1,000 held, arrayBuffers KiB/session | 0.00 | 0.00 | 0.00 | — | — |
| 1,000 held, linear KiB/session | — | — | 12.16 | — | — |
| 20 MiB SSE ms | 1212.53 | 1251.15 | 1885.47 | 0.97 | 0.64 |
| Process peak RSS MiB | 352.96 | 673.64 | 1304.56 | 0.52 | 0.27 |
| Sampled peak heapUsed MiB | 160.25 | 212.79 | 210.01 | 0.75 | 0.76 |
| Sampled peak external MiB | 29.32 | 12.92 | 1035.87 | 2.27 | 0.03 |
| Sampled peak linear MiB | — | — | 1026.88 | — | — |

### Cancellation

| Lane | Aborts | Settlements | Extra handles | Timeouts | Active resources before → after |
| --- | ---: | ---: | ---: | ---: | ---: |
| typescript | 256 | 768 | 0 | 0 | 0 → 0 |
| native | 256 | 768 | 0 | 0 | 0 → 0 |
| wasm | 256 | 768 | 0 | 0 | 0 → 0 |

### P1 larger workloads in ms

| Metric | TS | Native | WASM | Native × | WASM × |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1,000 tool calls | 630.48 | 106.93 | 215.29 | 5.90 | 2.93 |
| 10,000 messages, append | 145.42 | 535.21 | 464.49 | 0.27 | 0.31 |
| 10,000 messages, project | 5.47 | 3.97 | 4.11 | 1.38 | 1.33 |
| 10,000 messages, compact | 191.10 | 261.74 | 330.25 | 0.73 | 0.58 |

Compaction left 2 visible messages in every lane.

### Smoke after 3600.00 seconds

| Lane | Turns | Heap MiB | RSS MiB | Linear MiB | Heap slope | RSS slope | Linear slope |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| typescript | 100000 | 12.20→13.27 | 235.65→269.32 | — | 8.79 | 446.97 | — |
| native | 100000 | 13.12→13.12 | 245.11→247.11 | — | 0.85 | 8.35 | — |
| wasm | 100000 | 15.17→15.42 | 278.31→278.95 | 1.88→1.88 | 2.44 | 3.05 | 0.00 |

### Active time per completed smoke turn, ms

| Metric | TS | Native | WASM | Native × | WASM × |
| --- | ---: | ---: | ---: | ---: | ---: |
| Active batch time / turns | 2.463 | 1.199 | 1.150 | 2.05 | 2.14 |

## Long-run design

The smoke uses three persistent processes. Each warms 100 times, then completes 1,000 blocks of 100 checked turns in new sessions, reusing one agent definition and registry. Only one child runs at once. The coordinator rotates order and paces the blocks across one hour. It holds the time series outside the measured processes. Every 1,000 turns each process drains the event loop and forces two GCs. Slopes are ordinary least squares in KiB per 1,000 turns over turns 10,000–100,000. A positive slope alone cannot distinguish retained objects, allocator high-water marks and deferred runtime cleanup. The fixture measures repeated session creation and disposal, excluding intentional growth of a single unbounded conversation.

For a 24-hour soak, retain each process across 24 consecutive 100,000-turn epochs with the same pace and seed. Persist each epoch from the coordinator, compare post-GC slopes and hourly minima, and capture heap snapshots in a separate diagnostic replay if late-epoch retained heap keeps rising. Fail on unresolved runs, uncaught rejections, grant loss, unexpected exit or output mismatch. This longer soak is design-only.

## Verification

A separate correctness-only pass matched all 13 canonical SHA-256 digests on all three backends. The checked-in reference is [outputs.json](../../scripts/perf/arch16/outputs.json). All three program variants produced the same digest. The stress fixtures checked the 1,000 distinct calls, compacted history, cancellation outcomes, 1,000 admissions, 100 completions and 1,280 SSE deltas per lane.

Release native and core WASM, workspace and CLI builds succeeded. Formatting, boundaries, both Clippy passes, TypeScript and generated type checks passed. No Rust crate changed. Both getter replays matched the TS baseline. On each backend, 38 focused files passed with 257 tests passing and two skipped. The single full forced-native run passed 7,771 tests with four skipped.

The public API check against 65bdc1d **failed** on two pre-existing differences in 2325a413. The persistence scope now includes team and the agent barrel exports managed team-memory types. Both are in the supplied integration HEAD. This batch has no production changes.

## What the earlier measurements say

These are historical comparisons, separate from the Arch16 release measurements.

- [C5](runtime-c5.md) attributed 48.6 µs of 3,343.7 µs of TS program CPU to the harness. Retaining message history across model requests cut repeated projection work, especially in multi-turn agents.
- [C6](runtime-c6.md) put an optimistic upper bound of 7.1% on savings from eliminating WASM program glue. Counting imports alone misses the cost of executing Rust and materializing public objects.
- [C7](runtime-c7.md) found publication and journal work prominent in both program and stream profiles. The request-limit path remeasured unchanged prefixes only with a configured limit. The profiling allocator was separate from the release carrier.
- [C8](runtime-c8.md) measured 4.11× native and 3.65× WASM on agent-3x4 against 1.27× and 0.96× for program-4. Native program setup alone consumed 494 µs versus 214 µs on TS. Extra costs include first-message construction, journal admission and the first model catalog capture. The four nested calls combined were already faster on native. This makes lifetime ownership and repeated projections stronger candidates than replacing individual host operations.
