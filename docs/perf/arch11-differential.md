# Arch11 compaction differential before the second implementation

The probe used the checked P1 compaction workloads with archived 0ff0225a and the int25-based arch11 release from the first implementation. Each process ran 2,000 fresh sessions, with three setup turns for manual. I ran Node --cpu-prof --cpu-prof-interval=50 separately from perf record -g -F 499 -e cycles:u with --perf-basic-prof. Profiles include process setup. Raw elapsed times across processes include machine load, so the deltas below are attribution estimates. Adjacent A/B samples remain the acceptance metric.

I checked the minified columns with profcol.mjs and mapped them with the respective bundle source maps. Times are sums of sample timeDeltas divided by 2,000, in µs per operation. A sample counts once per distinct ancestor in inclusive time. Inclusive columns overlap and stop at async boundaries. A zero for a new VM function does not mean the old implementation did no equivalent work. Source line labels identify unnamed functions.

## Empty, top 15 positive self-time differences

| Function | Arch9 self | Arch11 self | Δ self | Arch9 inclusive | Arch11 inclusive | Δ incl. |
|---|---:|---:|---:|---:|---:|---:|
| host-vm.ts:perform | 0.0 | 394.6 | 394.6 | 0.0 | 1264.3 | 1264.3 |
| host-vm.ts:exchange | 0.0 | 255.1 | 255.1 | 0.0 | 255.1 | 255.1 |
| (garbage collector) | 60.5 | 123.7 | 63.1 | 60.5 | 123.7 | 63.1 |
| agent-session-options.ts:captureSessionOptions | 83.7 | 143.5 | 59.8 | 97.7 | 163.2 | 65.5 |
| definition.ts:createSession | 171.2 | 224.9 | 53.7 | 1055.2 | 1492.0 | 436.9 |
| host-vm.ts:arena | 0.0 | 52.0 | 52.0 | 0.0 | 52.0 | 52.0 |
| (program) | 25.9 | 75.7 | 49.9 | 25.9 | 75.7 | 49.9 |
| randomFillSync | 106.2 | 154.0 | 47.7 | 108.2 | 156.5 | 48.3 |
| host-vm.ts:resume | 0.0 | 41.4 | 41.4 | 0.0 | 787.5 | 787.5 |
| run-engine-session.ts:enter | 0.0 | 32.8 | 32.8 | 0.0 | 677.2 | 677.2 |
| session.ts:constructor | 65.0 | 97.6 | 32.6 | 309.3 | 466.6 | 157.3 |
| host-vm.ts:reply | 0.0 | 31.0 | 31.0 | 0.0 | 32.5 | 32.5 |
| policy.ts:invoke | 61.3 | 92.3 | 31.0 | 158.7 | 241.4 | 82.7 |
| run-engine-session.ts:ownedSessionSystem | 30.3 | 61.1 | 30.8 | 71.4 | 130.6 | 59.2 |
| session.ts:end | 42.3 | 73.0 | 30.7 | 42.3 | 73.1 | 30.7 |

## Manual, top 15 positive self-time differences

| Function | Arch9 self | Arch11 self | Δ self | Arch9 inclusive | Arch11 inclusive | Δ incl. |
|---|---:|---:|---:|---:|---:|---:|
| host-vm.ts:perform | 0.0 | 1435.4 | 1435.4 | 0.0 | 6488.8 | 6488.8 |
| host-vm.ts:exchange | 0.0 | 959.9 | 959.9 | 0.0 | 959.9 | 959.9 |
| catalog-window.ts:admit | 39.7 | 357.9 | 318.2 | 62.9 | 511.9 | 449.0 |
| model-call-handle.ts:createModelCallHandle | 13.9 | 289.1 | 275.1 | 680.8 | 669.2 | -11.6 |
| host-vm.ts:arena | 0.0 | 134.0 | 134.0 | 0.0 | 134.0 | 134.0 |
| host-vm.ts:reply | 0.0 | 127.7 | 127.7 | 0.0 | 128.7 | 128.7 |
| (garbage collector) | 373.2 | 482.1 | 108.9 | 373.2 | 482.1 | 108.9 |
| host-vm.ts:drain | 0.0 | 98.1 | 98.1 | 0.0 | 4923.2 | 4923.2 |
| host-vm.ts:resume | 0.0 | 87.4 | 87.4 | 0.0 | 3296.8 | 3296.8 |
| run-engine-session.ts:enter | 0.0 | 67.5 | 67.5 | 0.0 | 857.8 | 857.8 |
| run-engine-model.ts:L192 | 0.0 | 61.0 | 61.0 | 0.0 | 325.4 | 325.4 |
| run-channels.ts:start | 536.8 | 569.2 | 32.4 | 647.1 | 688.3 | 41.2 |
| (program) | 911.9 | 936.9 | 25.0 | 911.9 | 936.9 | 25.0 |
| run-engine-effects.ts:L574 | 21.9 | 46.8 | 24.8 | 63.3 | 60.4 | -2.9 |
| call-config.ts:callConfigEquals | 47.5 | 60.4 | 12.9 | 47.5 | 60.4 | 12.9 |

## Differential controls

| Workload | sdk.node | node | JIT | libc | serde symbols | Megamorphic and CallWithArrayLike |
|---|---:|---:|---:|---:|---:|---:|
| Empty arch9 | 19.29% | 65.32% | 3.95% | 9.01% | 4.71% | 0.42% |
| Empty arch11 | 22.34% | 60.31% | 5.71% | 11.55% | 4.66% | 2.62% |
| Manual arch9 | 23.20% | 57.03% | 5.00% | 14.54% | 7.96% | 0.56% |
| Manual arch11 | 26.52% | 55.26% | 6.09% | 13.94% | 7.17% | 2.08% |

These are rounded perf self shares by DSO. The last two columns overlap DSO totals and are lower bounds from symbol names. Rust session host symbols account for 3.20% and 2.98% respectively. JS carrier exchange uses binary receipts, no serde. The new VM performs loads and calls from shared dynamic sites. V8 attributes native calls without separate JS frames to the invoking JS function. Consequently the full perform self-time cannot be treated as pure interpreter time.

The 146-probe napi-count treatment used 25 operations with a matching zero-iteration load. All eight child exit codes were zero. Empty arch9 was (40,185 − 2,299)/25 = 1,515.44 calls, arch11 (35,273 − 1,988)/25 = 1,331.40. Manual arch9 was (142,028 − 2,299)/25 = 5,589.16, arch11 (139,826 − 1,988)/25 = 5,513.52. There is no overall increase in N-API call counts.

async_hooks over 30 operations counted 20 promises and 16 promise reactions for empty on each build, zero timers. Manual went from 190 promises and 110 reactions to 184 and 107, with three timers on each build. Neither workload scheduled immediates. No new model call was introduced in empty compaction. Both versions returned an empty summary and history.

For a diagnostic control only, I recorded a real execution's carrier replies, replaced just the machine with a linear tape for the same inputs, and ran all host operations including model callbacks. Slot and ticket order, response projections and trace consumption were asserted. This is deliberately incapable of making decisions on fresh inputs and is never shipped. Twelve alternating blocks of 60 empty or 10 manual invocations gave the following median paired time removed by bypassing the machine, including constructors and binding calls, net of tape overhead.

| Carrier | Empty | Manual |
|---|---:|---:|
| Native | 290 µs | 1,009 µs |
| WASM | 620 µs | 1,633 µs |

The uninstrumented adjacent regressions cannot be subtracted directly from this instrumented control. The control shows how poorly the two persistent-port microbenchmarks predict cold, heterogeneous batches. Empty has 19 inline strings in 134 tokens and manual 78 in 557. A fresh empty operation creates three machines, and manual including the setup turns creates fifteen. The next implementation targets redundant materialization of internal records, capability setup and cold packet costs together.


## Rankings by inclusive increase

These use the same profiles as the self-time tables. The synthetic root and benchmark harness frames are excluded. The label host-vm.ts:return is the anonymous trampoline mapped to a return expression. A positive inclusive change at a new caller includes pre-existing work that previously appeared below another parent. These values must not be added together.

### Compact empty

| Function | Arch9 µs | Arch11 µs | Δ µs |
|---|---:|---:|---:|
| host-vm.ts:perform | 0.0 | 1264.3 | 1264.3 |
| host-vm.ts:resume | 0.0 | 787.5 | 787.5 |
| run-engine-session.ts:enter | 0.0 | 677.2 | 677.2 |
| host-vm.ts:return | 0.0 | 553.2 | 553.2 |
| host-vm.ts:drain | 0.0 | 523.7 | 523.7 |
| host-vm.ts:hostTask | 0.0 | 468.0 | 468.0 |
| definition.ts:createSession | 1055.2 | 1492.0 | 436.9 |
| session.ts:compact | 264.4 | 682.1 | 417.7 |
| run-engine-compaction.ts:performRuntimeCompaction | 217.6 | 475.8 | 258.2 |
| host-vm.ts:hostPort | 0.0 | 257.7 | 257.7 |
| host-vm.ts:exchange | 0.0 | 255.1 | 255.1 |
| session.ts:close | 113.0 | 290.0 | 177.0 |
| session.ts:constructor | 309.3 | 466.6 | 157.3 |
| run-engine-session.ts:begin | 226.5 | 346.9 | 120.4 |
| run-engine-session.ts:experimentalSessionCompact | 67.8 | 173.1 | 105.4 |

### Compact manual

| Function | Arch9 µs | Arch11 µs | Δ µs |
|---|---:|---:|---:|
| host-vm.ts:perform | 0.0 | 6488.8 | 6488.8 |
| host-vm.ts:drain | 0.0 | 4923.2 | 4923.2 |
| host-vm.ts:resume | 0.0 | 3296.8 | 3296.8 |
| host-vm.ts:return | 0.0 | 2880.4 | 2880.4 |
| host-vm.ts:hostTask | 0.0 | 1807.9 | 1807.9 |
| run-engine-session.ts:L517 | 0.0 | 1284.9 | 1284.9 |
| host-vm.ts:exchange | 0.0 | 959.9 | 959.9 |
| run-engine-session.ts:enter | 0.0 | 857.8 | 857.8 |
| session.ts:run | 277.8 | 754.8 | 477.0 |
| catalog-window.ts:admit | 62.9 | 511.9 | 449.0 |
| run-engine-model.ts:L192 | 0.0 | 325.4 | 325.4 |
| run-model-cursor.ts:L55 | 0.0 | 294.5 | 294.5 |
| run-engine-session.ts:drive | 1683.4 | 1821.6 | 138.2 |
| session.ts:compact | 18.9 | 153.6 | 134.6 |
| host-vm.ts:arena | 0.0 | 134.0 | 134.0 |
