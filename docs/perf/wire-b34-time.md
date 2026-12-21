# Batch 34 time attribution

Control e2d7a0a8, Node 24.13.0, optimized native release and core wasm-release, 65bdc1d TS. All requests are scripted. No code changes preceded this measurement.

## What to change

The largest measured addition across the three cases is the binding and host API, followed closely by Rust compute including the glue that constructs host effects. For P23 those two buckets account for about 13.8 ms of a 17.5 ms standalone native gap. The adapter and wrapper constructor gap is 1.7 ms. Reducing constructor cost alone cannot close the gap. Nor does an N-API call have a uniform microsecond price. A named property lookup that interns a string is much more expensive than a type test.

The next change targets a whole prepared HTTP operation. Carry the operation's request and response admission data together, hand off a flat capture in the existing observable order and consume the typed result directly in Rust. Preserve the generic callback paths for user overrides. Judge the change on paired complete test bodies and retain getter replay as a correctness gate.

## Experimental unit

Scratch copies of the three specs select the original test body and keep the assertions. The cases are P23 credential resolution, P41 provider-authored message and P4 editor-header HTTP 400. P41 skips two of its 100 generated situations by design. One exercised seed runs the reference provider and Copilot. Divide by 100 generated seeds in every timing row. Adapter and memory-store construction is timed separately on every seed. P23 also constructs withRetry, then prepares each operation and drains all of its attempts. P4 and P41 resolve on demand inside stream. Their prepare column is therefore zero. No registry or agent-engine instance is built in these three bodies. Runtime selection, module import and WASM instantiation happen before the first mark.

Node runs the transformed fixtures outside Vitest, recording process.hrtime.bigint and process.threadCpuUsage at phase changes. Each row uses the middle elapsed run of three rotating lane orders. CPU increments can quantize a very short wrapper to zero. Wait / preemption is elapsed minus main-thread CPU, including backoff, off-thread work and machine contention. It must not all be charged to timers. These are standalone diagnostic timings. The acceptance measurement uses separate uninstrumented Vitest runs. In particular, do not scale the earlier 2,118 and 778 ms Vitest bodies by these percentages as though they were this run.

## Tables

The first table gives CPU phases, total CPU and elapsed microseconds per seed. The second counts async_hooks PROMISE init, before on those promise IDs, Timeout and Microtask initializations in a separate run divided by logical operations. The third estimates exclusive microseconds per seed. The last subtracts the corresponding TS row. Rounding may leave one or two microseconds of difference.

| Property | Backend | Seeds exercised | Setup | Wrapper | Prepare | Operation | Fixture | CPU | Wait / preemption | Elapsed |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| P23 | ts | 100 | 533 | 0 | 3,326 | 7,395 | 397 | 11,651 | 4,012 | 15,663 |
| P23 | native | 100 | 2,190 | 84 | 7,703 | 18,391 | 392 | 28,760 | 4,444 | 33,204 |
| P23 | wasm | 100 | 3,660 | 110 | 9,792 | 23,341 | 518 | 37,420 | 9,011 | 46,431 |
| P41 | ts | 98 | 727 | 0 | 0 | 5,219 | 670 | 6,616 | 329 | 6,945 |
| P41 | native | 98 | 3,197 | 0 | 0 | 12,163 | 623 | 15,983 | 529 | 16,512 |
| P41 | wasm | 98 | 4,783 | 0 | 0 | 15,939 | 643 | 21,365 | 5,347 | 26,711 |
| P4 | ts | 100 | 652 | 0 | 0 | 4,702 | 235 | 5,588 | 516 | 6,104 |
| P4 | native | 100 | 2,617 | 0 | 0 | 11,274 | 306 | 14,197 | 436 | 14,633 |
| P4 | wasm | 100 | 3,940 | 0 | 0 | 15,266 | 316 | 19,522 | 6,974 | 26,495 |

| Property | Backend | Ops/seed | Promises/op | Reactions/op | Timers/op | queueMicrotask/op |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| P23 | ts | 2.01 | 689.96 | 369.17 | 9.23 | 3.13 |
| P23 | native | 2.01 | 237.03 | 100.35 | 11.70 | 53.46 |
| P23 | wasm | 2.01 | 237.03 | 100.35 | 11.70 | 53.46 |
| P41 | ts | 1.96 | 125.73 | 62.44 | 3.42 | 1.85 |
| P41 | native | 1.96 | 72.80 | 33.66 | 3.00 | 15.85 |
| P41 | wasm | 1.96 | 72.80 | 33.66 | 3.00 | 15.85 |
| P4 | ts | 1.00 | 213.03 | 105.01 | 7.00 | 4.00 |
| P4 | native | 1.00 | 131.03 | 60.01 | 7.00 | 36.00 |
| P4 | wasm | 1.00 | 131.03 | 60.01 | 7.00 | 36.00 |

| Property | Backend | Setup | API | Rust | SDK JS | GC | Scheduling | Fixture | Node / unattributed | Wait / preemption | Total |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| P23 | ts | 533 | 0 | 0 | 4,663 | 278 | 281 | 807 | 5,090 | 4,012 | 15,663 |
| P23 | native | 2,274 | 7,010 | 6,800 | 4,231 | 636 | 205 | 661 | 6,943 | 4,444 | 33,204 |
| P23 | wasm | 3,770 | 13,000 | 11,222 | 1,377 | 431 | 378 | 838 | 6,404 | 9,011 | 46,431 |
| P41 | ts | 727 | 0 | 0 | 2,495 | 122 | 132 | 571 | 2,569 | 329 | 6,945 |
| P41 | native | 3,197 | 3,510 | 2,700 | 1,852 | 160 | 87 | 236 | 4,240 | 529 | 16,512 |
| P41 | wasm | 4,783 | 6,360 | 5,090 | 1,101 | 158 | 143 | 537 | 3,193 | 5,347 | 26,711 |
| P4 | ts | 652 | 0 | 0 | 1,896 | 180 | 105 | 441 | 2,315 | 516 | 6,104 |
| P4 | native | 2,617 | 2,995 | 2,732 | 937 | 274 | 85 | 214 | 4,344 | 436 | 14,633 |
| P4 | wasm | 3,940 | 6,033 | 4,531 | 641 | 217 | 187 | 572 | 3,400 | 6,974 | 26,495 |

| Property | Backend | Setup | API | Rust | SDK JS | GC | Scheduling | Fixture | Node / unattributed | Wait / preemption | Gap |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| P23 | native | 1,741 | 7,010 | 6,800 | -431 | 358 | -76 | -145 | 1,853 | 431 | 17,541 |
| P23 | wasm | 3,237 | 13,000 | 11,222 | -3,285 | 153 | 96 | 32 | 1,315 | 4,998 | 30,768 |
| P41 | native | 2,471 | 3,510 | 2,700 | -643 | 39 | -45 | -335 | 1,670 | 200 | 9,567 |
| P41 | wasm | 4,056 | 6,360 | 5,090 | -1,394 | 36 | 11 | -34 | 623 | 5,018 | 19,766 |
| P4 | native | 1,965 | 2,995 | 2,732 | -959 | 94 | -20 | -227 | 2,029 | -80 | 8,528 |
| P4 | wasm | 3,288 | 6,033 | 4,531 | -1,255 | 37 | 82 | 131 | 1,085 | 6,457 | 20,391 |

## Derivation and limits

The CPU profiles cover three complete repetitions with Node --cpu-prof --cpu-prof-interval=200. Only samples between the test body marks are included. Setup and wrapper are assigned once at their measured thread CPU time. The remaining thread CPU is split by sample fractions. In WASM the API column includes wasm-to-js, the generated SDK binding file, externref helpers and Web host adapter methods. Rust includes other wasm frames, allocator and glue. In TS and WASM, self samples for SDK modules, fixture plus assertion code, GC and identified task or timer functions get their own columns.

Native V8 profiles charge time in an addon to the JS caller, (program), anonymous task_queues callbacks or runMicrotasks. Those frames alone cannot distinguish JS scheduling from a poll running Rust. A second run used perf record --clockid mono -g --call-graph dwarf,12288 -e cycles:u -F 797 with node --perf-basic-prof. Perf script selected only the test process main TID, with --no-inline and clock marks in the same monotonic domain. Initial symbolization with inline expansion was stopped after addr2line stalled. The existing capture was decoded again. Native and addon symbols are present. Profiling dumps were removed after reducing the tables.

A leaf to root walk stops at the first visible API, addon, JS or unknown boundary. A napi_* or node_api_* frame under a V8 callee counts as API, including the callee. A nearer JS frame prevents charging a user callback to the older N-API invocation. Addon hits in napi-rs and the native JS adapter are included in the API estimate. Other addon hits, including Rust allocation callees, are in Rust. These shares of user cycles estimate shares of CPU time. Truncated stacks undercount transitions. The other native CPU time after measured API, Rust and sampled GC is prorated over non-idle, non-GC JS profile categories. Anonymous task_queues and runMicrotasks self samples are treated as unattributed on all lanes. SDK JS and scheduling in particular are estimates because native callbacks may still be charged to their parent. The residual includes Node host APIs, V8 and uncertain attribution.

| Non-setup perf samples | Total | N-API and callees | Native adapter | Other Rust | N-API µs | Adapter µs | Named property | Bulk define | Named set | Allocation/copy | JSON | Regex build | Lazy init |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| P23 | 5543 | 956 | 511 | 1423 | 4568 | 2442 | 399 | 91 | 67 | 462 | 178 | 1 | 1 |
| P41 | 3187 | 593 | 282 | 673 | 2379 | 1131 | 236 | 68 | 36 | 215 | 108 | 1 | 0 |
| P4 | 2649 | 452 | 233 | 625 | 1976 | 1019 | 196 | 50 | 34 | 179 | 92 | 3 | 2 |

The last seven columns are drill-downs and may overlap. P23 alone had 161 API leaf samples in V8 StringTable::LookupKey and 78 in LookupIterator. The most frequent assignable Rust owner outside setup was executor::Running, with 278, 125 and 143 samples respectively. This is inclusive by nearest recognizable core owner, so it is not another additive bucket. On WASM P23, 4,323 self samples landed in anonymous sdk.js imports, 1,302 in wasm-to-js and 326 in Web::property_key. These results support eliminating intermediate host data transfers and their allocations.

The setup profile repeatedly enters defineWireProtocol, copilotGlue, policy, createRuntimeHttpProvider and snapshotConfiguration. For P23 V8 assigned them 369, 279, 203, 184 and 143 setup samples respectively, including native callees. The sampled catalog and validator work is included in its caller phase. Neither schema compilation nor TextEncoder or TextDecoder construction emerged as a major setup frame. A missing sampled frame gives no proof of zero work. The Rust lanes create fewer promises and reactions than TS but schedule extra explicit microtasks. P23 adds 50.33 explicit microtasks per operation. Those queue entries are a place to remove unnecessary host round trips while respecting cancellation. P4 and P41 have no retry backoff to explain their slowdown.

## First candidate and follow-up

The first candidate kept provider limits in Rust, admitted the live HTTP fields in one capture, retained prepared configuration handles, used a guarded plain protocol dialect snapshot and resumed successful local HTTP transitions without an intervening JavaScript wake when no other effect or emission was pending. The replay passed. Inspection found that plain JSON materialization produced ordinary objects for a dialect, while the descriptor path and 65bdc1d produce null-prototype dictionaries. I discarded that version. The replacement requests a dictionary materializer for protocol definitions and tests both the root and objects inside arrays.

For audit, here are five pairs from that discarded version, with the same optimized profiles as the baseline. Each pair column gives the median of candidate time divided by control time within each round. The two times are independent medians of the whole test bodies in milliseconds. The last rows sum test times within each round before calculating ratios.

| Case | Native ms | Pair | WASM ms | Pair |
| --- | ---: | ---: | ---: | ---: |
| Provider exchange | 76 → 87 | 1.122× | 268 → 205 | 0.727× |
| P41 error parity | 1801 → 1705 | 0.964× | 2414 → 2319 | 0.936× |
| P41 message | 1021 → 958 | 0.946× | 1084 → 1248 | 1.176× |
| P41 reclassification | 665 → 679 | 1.021× | 734 → 769 | 1.019× |
| Catalog and routing | 95 → 80 | 0.755× | 184 → 184 | 1.024× |
| Reasoning opt-in | 29 → 25 | 0.867× | 31 → 29 | 0.967× |
| P1 origin | 1416 → 1249 | 0.882× | 1931 → 1825 | 0.972× |
| P1 cleartext | 1367 → 1234 | 0.925× | 1682 → 1488 | 0.861× |
| P2 required headers | 1092 → 1055 | 0.965× | 1194 → 1107 | 1.003× |
| P3 override | 736 → 680 | 0.924× | 802 → 759 | 0.951× |
| P4 HTTP 400 | 828 → 744 | 0.934× | 919 → 879 | 0.956× |
| P23 credential reads | 2269 → 2132 | 0.936× | 2326 → 2067 | 0.912× |
| P26 options | 610 → 587 | 0.980× | 709 → 525 | 0.750× |
| P51 dispatch | 1910 → 1999 | 1.011× | 2889 → 2689 | 0.928× |
| P51 ledger | 4434 → 4611 | 1.006× | 5066 → 4920 | 0.988× |
| P51 getter order | 4 → 6 | 1.250× | 5 → 7 | 1.400× |
| Pre-dispatch | 5 → 6 | 1.200× | 8 → 8 | 1.000× |
| P44 span parenting | 1042 → 989 | 0.933× | 1348 → 1379 | 0.963× |
| P44 rejected | 6 → 6 | 0.833× | 9 → 8 | 0.889× |
| P45 privacy | 2076 → 2044 | 0.985× | 2599 → 2353 | 0.905× |
| P45 failure | 1 → 1 | 1.000× | 1 → 1 | 1.000× |
| Three profiled cases | 4101 → 3866 | 0.955× | 4341 → 4312 | 0.930× |
| All paired tests | 21694 → 21359 | 0.986× | 26069 → 25304 | 0.964× |

P41 message in WASM went in the opposite direction from the combined measurement. I repeated that one assertion group in new Vitest processes alternating old-first and new-first. Ten pairs gave a wall ratio of 1.077, with medians 1,865 and 2,062.5 ms. In a separate twelve-pair run adding only main-thread CPU stamps around the body, elapsed ratios had median 1.026 and CPU ratios 1.030. CPU medians were 1,769 and 1,891 ms, with respective ranges 1,387–2,203 and 1,420–2,286. There was considerable spread even in CPU time. This is insufficient evidence to dismiss the difference as idle wait. These runs predate the dictionary fix and are excluded from the final gate.
