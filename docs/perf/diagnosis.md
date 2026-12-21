# Agent and team performance diagnosis

The original milestone sequence is paused after M2. The three cases use the same public SDK calls and scripted adapter as the A/B runner. The trace starts after one warmup and stops when a single complete run settles. The output digest is compared across all three backends and against the untraced warmup.

The entry probe wraps carrier exports and configurable carrier prototype methods. Total time includes synchronous reentry. Self time subtracts nested carrier calls. These times include the probe overhead and only describe synchronous entry intervals. M2 supplied the uninstrumented A/B medians. Node async hooks count resource creation and the callbacks Node reports before invocation. Timer resources that were cancelled before firing appear only in the creation column. An async resource label identifies a threadsafe-function wakeup when Node reports one. JSON sizes are UTF-8 bytes. Clone sizes are the V8 serialization size of the already cloned value. These sizes indicate volume and do not represent allocation or memory traffic.

Initial trace from the M2 release binaries found 5,398 native carrier calls for agent-3x4 and 25,357 for agent-8x12. The three-agent team made 5,775 native calls. On agent-3x4, native created 5,715 promises and ran 3,515 promise reactions, compared with 7,536 and 4,267 on TypeScript. Native also ran 1,482 explicitly queued microtasks. No timeout, immediate, threadsafe-function or random-byte callback fired during that run. The traced native synchronous carrier intervals occupied 123 ms, including 52 ms in `coreJsGlue` and 38 ms in `agentJsBridge` in the first sampling pass. The traced WASM entry intervals occupied 176 ms in the second sampling pass. The timing and family rankings below come from the second pass.

The counts rule out a higher total promise count, observed macrotask wakes, and more clone calls as the primary explanation. Clone payload volume grew about 15× from small to large on both implementations, while carrier calls grew 4.7× across 8× as many tool calls and 2.67× as many turns. Two workloads with both variables changing cannot establish a quadratic complexity class. Native/wire and WASM use the same call graph at this level. The diagnosis presently points to the total synchronous cost of Rust driving JavaScript through many small policy calls. The exact Rust call-site rankings still require the instrumented carriers. The initial JSON measurements are a lower bound since modules that captured JSON methods before the probe kept the originals.
## Async resources and binding entries

| Workload | Backend | Entries | Entry self ms | Promises | Promise reactions | Explicit microtasks run | Timeouts created | Timeouts run | Immediates scheduled | Immediates run | Next ticks run | Named TSFN wakeups | RandomBytes wakeups |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| agent-3x4 | typescript | 0 | 0.0 | 7536 | 4267 | 0 | 12 | 0 | 0 | 0 | 0 | 0 | 0 |
| agent-3x4 | native | 5398 | 123.2 | 5715 | 3515 | 1482 | 9 | 0 | 0 | 0 | 0 | 0 | 0 |
| agent-3x4 | wasm | 5503 | 176.2 | 5715 | 3515 | 1482 | 9 | 0 | 0 | 0 | 0 | 0 | 0 |
| agent-8x12 | typescript | 0 | 0.0 | 38257 | 21612 | 0 | 32 | 0 | 0 | 0 | 0 | 0 | 0 |
| agent-8x12 | native | 25357 | 627.8 | 29113 | 17941 | 8176 | 24 | 0 | 0 | 0 | 0 | 0 | 0 |
| agent-8x12 | wasm | 25829 | 675.3 | 29113 | 17941 | 8176 | 24 | 0 | 0 | 0 | 0 | 0 | 0 |
| team-3 | typescript | 0 | 0.0 | 4179 | 2397 | 3 | 16 | 0 | 0 | 0 | 0 | 0 | 0 |
| team-3 | native | 5775 | 117.8 | 3618 | 2202 | 934 | 11 | 0 | 0 | 0 | 0 | 0 | 0 |
| team-3 | wasm | 5860 | 141.2 | 3618 | 2202 | 934 | 11 | 0 | 0 | 0 | 0 | 0 | 0 |

## Encoding and cloning

| Workload | Backend | Operation | Count | Total bytes | Max bytes | Measured ms | Size buckets <256 / 256–1023 / 1024–4095 / 4096+ |
| --- | --- | --- | --- | --- | --- | --- | --- |
| agent-3x4 | typescript | stringify | 342 | 107345 | 6002 | — | 228/99/12/3 |
| agent-3x4 | typescript | structuredClone | 87 | 93318 | 9465 | — | 47/27/5/8 |
| agent-3x4 | typescript | parse | 12 | 132 | 11 | — | 12/0/0/0 |
| agent-3x4 | native | parse | 1265 | 91672 | 281 | — | 1247/18/0/0 |
| agent-3x4 | native | stringify | 1542 | 134032 | 6002 | — | 1419/108/12/3 |
| agent-3x4 | native | structuredClone | 84 | 74358 | 9138 | — | 47/27/4/6 |
| agent-3x4 | wasm | parse | 1265 | 91665 | 281 | — | 1247/18/0/0 |
| agent-3x4 | wasm | stringify | 1542 | 134038 | 6002 | — | 1419/108/12/3 |
| agent-3x4 | wasm | structuredClone | 84 | 74358 | 9138 | — | 47/27/4/6 |
| agent-8x12 | typescript | stringify | 1808 | 706792 | 35180 | — | 1248/496/49/15 |
| agent-8x12 | typescript | structuredClone | 424 | 1402065 | 63402 | — | 250/120/16/38 |
| agent-8x12 | typescript | parse | 96 | 1072 | 12 | — | 96/0/0/0 |
| agent-8x12 | native | parse | 6058 | 466714 | 281 | — | 6010/48/0/0 |
| agent-8x12 | native | stringify | 7824 | 830983 | 35180 | — | 7240/520/49/15 |
| agent-8x12 | native | structuredClone | 416 | 1117005 | 63073 | — | 250/120/16/30 |
| agent-8x12 | wasm | parse | 6058 | 466676 | 281 | — | 6010/48/0/0 |
| agent-8x12 | wasm | stringify | 7824 | 830945 | 35180 | — | 7240/520/49/15 |
| agent-8x12 | wasm | structuredClone | 416 | 1117005 | 63073 | — | 250/120/16/30 |
| team-3 | typescript | stringify | 211 | 76901 | 7198 | — | 126/73/11/1 |
| team-3 | typescript | structuredClone | 120 | 52051 | 2852 | — | 45/70/5/0 |
| team-3 | native | stringify | 1140 | 95287 | 6146 | — | 1062/63/14/1 |
| team-3 | native | parse | 1195 | 71341 | 1151 | — | 1179/13/3/0 |
| team-3 | native | structuredClone | 102 | 42413 | 1868 | — | 40/52/10/0 |
| team-3 | wasm | stringify | 1140 | 95297 | 6146 | — | 1062/63/14/1 |
| team-3 | wasm | parse | 1195 | 71346 | 1151 | — | 1179/13/3/0 |
| team-3 | wasm | structuredClone | 102 | 42413 | 1868 | — | 40/52/10/0 |

## Scaling from agent-3x4 to agent-8x12

| Backend | Measurement | Small | Large | Growth |
| --- | --- | --- | --- | --- |
| typescript | Binding entries | 0 | 0 | — |
| typescript | Promises | 7536 | 38257 | 5.08× |
| typescript | Promise reactions | 4267 | 21612 | 5.06× |
| typescript | Explicit microtasks | 0 | 0 | — |
| typescript | JSON.stringify calls | 342 | 1808 | 5.29× |
| typescript | JSON.stringify bytes | 107345 | 706792 | 6.58× |
| typescript | JSON.parse calls | 12 | 96 | 8.00× |
| typescript | JSON.parse bytes | 132 | 1072 | 8.12× |
| typescript | Clone calls | 87 | 424 | 4.87× |
| typescript | Clone bytes | 93318 | 1402065 | 15.02× |
| native | Binding entries | 5398 | 25357 | 4.70× |
| native | Promises | 5715 | 29113 | 5.09× |
| native | Promise reactions | 3515 | 17941 | 5.10× |
| native | Explicit microtasks | 1482 | 8176 | 5.52× |
| native | JSON.stringify calls | 1542 | 7824 | 5.07× |
| native | JSON.stringify bytes | 134032 | 830983 | 6.20× |
| native | JSON.parse calls | 1265 | 6058 | 4.79× |
| native | JSON.parse bytes | 91672 | 466714 | 5.09× |
| native | Clone calls | 84 | 416 | 4.95× |
| native | Clone bytes | 74358 | 1117005 | 15.02× |
| wasm | Binding entries | 5503 | 25829 | 4.69× |
| wasm | Promises | 5715 | 29113 | 5.09× |
| wasm | Promise reactions | 3515 | 17941 | 5.10× |
| wasm | Explicit microtasks | 1482 | 8176 | 5.52× |
| wasm | JSON.stringify calls | 1542 | 7824 | 5.07× |
| wasm | JSON.stringify bytes | 134038 | 830945 | 6.20× |
| wasm | JSON.parse calls | 1265 | 6058 | 4.79× |
| wasm | JSON.parse bytes | 91665 | 466676 | 5.09× |
| wasm | Clone calls | 84 | 416 | 4.95× |
| wasm | Clone bytes | 74358 | 1117005 | 15.02× |

## Binding and module rankings

### native agent-3x4

| Entry by count | Calls | Entry by inclusive time | Inclusive ms | Calls | Self ms |
| --- | --- | --- | --- | --- | --- |
| coreJsGlue | 1949 | coreJsGlue | 116.19 | 1949 | 50.31 |
| agentJsBridge | 893 | agentJsBridge | 102.19 | 893 | 30.96 |
| RustTask.advanceOne | 738 | agentPolicy | 33.77 | 169 | 18.17 |
| observationPolicy | 321 | runJsRustTask | 18.34 | 99 | 8.65 |
| LoopEventQueue.step | 231 | observationPolicy | 7.14 | 321 | 5.33 |
| agentPolicy | 169 | RustTask.advanceOne | 4.99 | 738 | 4.99 |
| HistoryJournal.length | 160 | RustTask.advance | 0.80 | 99 | 0.80 |
| RustTask.advance | 99 | agentTask | 0.56 | 45 | 0.56 |
| runJsRustTask | 99 | LoopEventQueue.step | 0.49 | 231 | 0.49 |
| RustTask.free | 99 | RustTask.free | 0.34 | 99 | 0.34 |
| RunLedgerLifecycle.charge | 72 | HistoryJournal.length | 0.28 | 160 | 0.28 |
| RunLedgerLifecycle.operationStatus | 66 | toolArgumentPlan | 0.23 | 12 | 0.23 |
| HistoryJournal.generation | 48 | agentRoundTask | 0.21 | 12 | 0.21 |
| agentTask | 45 | agentDefinitionTask | 0.18 | 18 | 0.18 |
| RunLedgerLifecycle.closed | 39 | HistoryJournal.commit | 0.17 | 33 | 0.17 |
| RunLedgerLifecycle.recordOperation | 33 | RunLedgerLifecycle.charge | 0.16 | 72 | 0.16 |
| RunLedgerLifecycle.endOperation | 33 | toolCallback | 0.13 | 12 | 0.13 |
| HistoryJournal.storedBytes | 33 | RunLedgerLifecycle.operationStatus | 0.12 | 66 | 0.12 |
| HistoryJournal.commit | 33 | modelStreamTask | 0.11 | 6 | 0.11 |
| RunLedgerLifecycle.closeOpenOperation | 33 | RunLedgerLifecycle.closed | 0.10 | 39 | 0.10 |

Rust call-site counters are pending the instrumented build.

### native team-3

| Entry by count | Calls | Entry by inclusive time | Inclusive ms | Calls | Self ms |
| --- | --- | --- | --- | --- | --- |
| coreJsGlue | 1641 | agentJsBridge | 154.30 | 1196 | 29.75 |
| agentJsBridge | 1196 | coreJsGlue | 127.76 | 1641 | 54.30 |
| toolSchemaBound | 495 | runJsRustTask | 20.53 | 81 | 8.09 |
| RustTask.advanceOne | 462 | agentPolicy | 19.10 | 231 | 9.28 |
| TeamSurface.dispatch | 285 | TeamSurface.dispatch | 8.27 | 285 | 5.93 |
| observationPolicy | 243 | observationPolicy | 5.92 | 243 | 4.02 |
| agentPolicy | 231 | RustTask.advanceOne | 2.75 | 462 | 2.75 |
| TeamWakeState.pending | 135 | RustTask.advance | 0.55 | 81 | 0.55 |
| LoopEventQueue.step | 132 | TeamRosterState.apply | 0.53 | 125 | 0.53 |
| TeamRosterState.apply | 125 | agentTask | 0.26 | 28 | 0.26 |
| HistoryJournal.length | 111 | agentDefinitionTask | 0.19 | 20 | 0.19 |
| RustTask.advance | 81 | HistoryJournal.length | 0.19 | 111 | 0.19 |
| runJsRustTask | 81 | LoopEventQueue.step | 0.18 | 132 | 0.18 |
| RustTask.free | 81 | RustTask.free | 0.15 | 81 | 0.15 |
| RunLedgerLifecycle.charge | 54 | toolSchemaBound | 0.13 | 495 | 0.13 |
| RunLedgerLifecycle.operationStatus | 50 | memoryConfigPolicy | 0.13 | 4 | 0.13 |
| HistoryJournal.generation | 37 | teamWorkerTask | 0.11 | 16 | 0.11 |
| RunLedgerLifecycle.closed | 29 | TeamWakeState.pending | 0.11 | 135 | 0.11 |
| agentTask | 28 | agentRoundTask | 0.11 | 8 | 0.11 |
| RunLedgerLifecycle.recordOperation | 25 | RunLedgerLifecycle.charge | 0.10 | 54 | 0.10 |

Rust call-site counters are pending the instrumented build.

### wasm agent-3x4

| Entry by count | Calls | Entry by inclusive time | Inclusive ms | Calls | Self ms |
| --- | --- | --- | --- | --- | --- |
| coreJsGlue | 1949 | coreJsGlue | 184.49 | 1949 | 75.12 |
| agentJsBridge | 893 | agentJsBridge | 146.72 | 893 | 41.47 |
| RustTask.advanceOne | 738 | agentPolicy | 48.27 | 169 | 21.04 |
| observationPolicy | 321 | runJsRustTask | 24.90 | 99 | 11.20 |
| LoopEventQueue.step | 231 | observationPolicy | 16.59 | 321 | 13.69 |
| agentPolicy | 169 | RustTask.advanceOne | 7.61 | 738 | 7.61 |
| HistoryJournal.length | 160 | RustTask.advance | 1.26 | 99 | 1.26 |
| RustTask.advance | 99 | agentTask | 0.80 | 45 | 0.80 |
| runJsRustTask | 99 | RustTask.free | 0.60 | 99 | 0.47 |
| RustTask.__destroy_into_raw | 99 | toolArgumentPlan | 0.54 | 12 | 0.54 |
| RustTask.free | 99 | agentRoundTask | 0.26 | 12 | 0.26 |
| RunLedgerLifecycle.charge | 72 | agentDefinitionTask | 0.23 | 18 | 0.23 |
| RunLedgerLifecycle.operationStatus | 66 | LoopEventQueue.step | 0.22 | 231 | 0.22 |
| HistoryJournal.generation | 48 | HistoryJournal.length | 0.18 | 160 | 0.18 |
| agentTask | 45 | modelStreamTask | 0.14 | 6 | 0.14 |
| RunLedgerLifecycle.closed | 39 | modelInputPlan | 0.14 | 6 | 0.14 |
| RunLedgerLifecycle.recordOperation | 33 | modelRuntimePolicy | 0.13 | 4 | 0.13 |
| RunLedgerLifecycle.endOperation | 33 | RustTask.__destroy_into_raw | 0.13 | 99 | 0.13 |
| HistoryJournal.storedBytes | 33 | HistoryJournal.commit | 0.13 | 33 | 0.13 |
| HistoryJournal.commit | 33 | toolCallback | 0.12 | 12 | 0.12 |

Rust call-site counters are pending the instrumented build.

### wasm team-3

| Entry by count | Calls | Entry by inclusive time | Inclusive ms | Calls | Self ms |
| --- | --- | --- | --- | --- | --- |
| coreJsGlue | 1641 | agentJsBridge | 196.12 | 1196 | 41.81 |
| agentJsBridge | 1196 | coreJsGlue | 130.54 | 1641 | 51.68 |
| toolSchemaBound | 495 | agentPolicy | 29.15 | 231 | 15.56 |
| RustTask.advanceOne | 462 | runJsRustTask | 25.73 | 81 | 8.86 |
| TeamSurface.dispatch | 285 | TeamSurface.dispatch | 12.38 | 285 | 9.37 |
| observationPolicy | 243 | observationPolicy | 8.67 | 243 | 6.10 |
| agentPolicy | 231 | RustTask.advanceOne | 3.46 | 462 | 3.46 |
| TeamWakeState.pending | 135 | TeamRosterState.apply | 0.76 | 125 | 0.76 |
| LoopEventQueue.step | 132 | RustTask.advance | 0.62 | 81 | 0.62 |
| TeamRosterState.apply | 125 | toolSchemaBound | 0.52 | 495 | 0.52 |
| HistoryJournal.length | 111 | memoryConfigPolicy | 0.27 | 4 | 0.27 |
| RustTask.advance | 81 | agentTask | 0.21 | 28 | 0.21 |
| runJsRustTask | 81 | RustTask.free | 0.19 | 81 | 0.14 |
| RustTask.__destroy_into_raw | 81 | agentDefinitionTask | 0.16 | 20 | 0.16 |
| RustTask.free | 81 | agentRoundTask | 0.15 | 8 | 0.15 |
| RunLedgerLifecycle.charge | 54 | agentDefinitionError | 0.13 | 6 | 0.13 |
| RunLedgerLifecycle.operationStatus | 50 | teamWorkerTask | 0.09 | 16 | 0.09 |
| HistoryJournal.generation | 37 | HistoryJournal.length | 0.09 | 111 | 0.09 |
| RunLedgerLifecycle.closed | 29 | modelRuntimePolicy | 0.07 | 4 | 0.07 |
| agentTask | 28 | modelInputPlan | 0.07 | 4 | 0.07 |

Rust call-site counters are pending the instrumented build.


## Complete Rust call-site trace

The full instrumented build passed native and WASM Clippy and all three build steps. These traces install the JSON probes before loading the SDK. Rust call-site counters cover the listed adapter operations and group by their trait caller. The counts are logical operations. An adapter operation can require multiple engine calls. The separately counted policy callbacks use the binding callback directly.

Native agent-3x4 issued 126,681 tracked operations, about 10,557 per tool call when normalized by the 12 tool calls. WASM issued 150,241, or 12,520 per tool call on the same normalization. Native team-3 issued 111,530 and WASM issued 133,386. Native executor and executor effect modules accounted for 17,520 of the agent-3x4 operations and the promise adapter for 7,892. The corresponding WASM counts were 19,509 and 7,892. The next largest shared module was the observation port. Its `spanSnapshot` policy called back into JavaScript 588 times in the small agent run, and history admission did so 297 times.

The executor is the largest single call-site group on both backends. The first implementation iteration keeps the owned task and typed step in Rust, eliminating the redundant trip through the JavaScript task wrapper and the JSON step packet. It leaves JavaScript-side effects and scheduling checkpoints in place for parity.
## Async resources and binding entries

| Workload | Backend | Entries | Entry self ms | Sync effect callbacks | Promises | Promise reactions | Explicit microtasks run | Timeouts created | Timeouts run | Immediates scheduled | Immediates run | Next ticks run | Named TSFN wakeups | RandomBytes wakeups |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| agent-3x4 | typescript | 0 | 0.0 | 0 | 7536 | 4267 | 0 | 12 | 0 | 0 | 0 | 0 | 0 | 0 |
| agent-3x4 | native | 5387 | 139.9 | 1477 | 5715 | 3515 | 1482 | 9 | 0 | 0 | 0 | 0 | 0 | 0 |
| agent-3x4 | wasm | 5492 | 197.9 | 1477 | 5715 | 3515 | 1482 | 9 | 0 | 0 | 0 | 0 | 0 | 0 |
| agent-8x12 | typescript | 0 | 0.0 | 0 | 38257 | 21612 | 0 | 32 | 0 | 0 | 0 | 0 | 0 | 0 |
| agent-8x12 | native | 25262 | 621.9 | 6911 | 29113 | 17941 | 8176 | 24 | 0 | 0 | 0 | 0 | 0 | 0 |
| agent-8x12 | wasm | 25734 | 862.4 | 6911 | 29113 | 17941 | 8176 | 24 | 0 | 0 | 0 | 0 | 0 | 0 |
| team-3 | typescript | 0 | 0.0 | 0 | 4179 | 2397 | 3 | 16 | 0 | 0 | 0 | 0 | 0 | 0 |
| team-3 | native | 5779 | 111.4 | 1791 | 3618 | 2202 | 934 | 11 | 0 | 0 | 0 | 0 | 0 | 0 |
| team-3 | wasm | 5864 | 178.2 | 1791 | 3618 | 2202 | 934 | 11 | 0 | 0 | 0 | 0 | 0 | 0 |

## Encoding and cloning

| Workload | Backend | Operation | Count | Total bytes | Max bytes | Measured ms | Size buckets <256 / 256–1023 / 1024–4095 / 4096+ |
| --- | --- | --- | --- | --- | --- | --- | --- |
| agent-3x4 | typescript | stringify | 342 | 107362 | 6002 | 1.34 | 228/99/12/3 |
| agent-3x4 | typescript | structuredClone | 87 | 93318 | 9465 | 2.95 | 47/27/5/8 |
| agent-3x4 | typescript | parse | 12 | 132 | 11 | 0.12 | 12/0/0/0 |
| agent-3x4 | native | stringify | 3518 | 197288 | 6002 | 3.88 | 3373/130/12/3 |
| agent-3x4 | native | parse | 3250 | 156830 | 1134 | 5.64 | 3199/50/1/0 |
| agent-3x4 | native | structuredClone | 84 | 74358 | 9138 | 3.56 | 47/27/4/6 |
| agent-3x4 | wasm | stringify | 3518 | 197302 | 6002 | 4.49 | 3373/130/12/3 |
| agent-3x4 | wasm | parse | 3250 | 156829 | 1134 | 6.40 | 3199/50/1/0 |
| agent-3x4 | wasm | structuredClone | 84 | 74358 | 9138 | 3.55 | 47/27/4/6 |
| agent-8x12 | typescript | stringify | 1808 | 706820 | 35180 | 5.75 | 1248/496/49/15 |
| agent-8x12 | typescript | structuredClone | 424 | 1402065 | 63402 | 35.64 | 250/120/16/38 |
| agent-8x12 | typescript | parse | 96 | 1072 | 12 | 0.49 | 96/0/0/0 |
| agent-8x12 | native | stringify | 16925 | 1095296 | 35180 | 18.00 | 16300/561/49/15 |
| agent-8x12 | native | parse | 15183 | 741547 | 902 | 23.80 | 14983/200/0/0 |
| agent-8x12 | native | structuredClone | 416 | 1117005 | 63073 | 32.96 | 250/120/16/30 |
| agent-8x12 | wasm | stringify | 16925 | 1095274 | 35180 | 19.56 | 16300/561/49/15 |
| agent-8x12 | wasm | parse | 15183 | 741548 | 902 | 25.87 | 14983/200/0/0 |
| agent-8x12 | wasm | structuredClone | 416 | 1117005 | 63073 | 30.32 | 250/120/16/30 |
| team-3 | typescript | stringify | 211 | 76905 | 7198 | 0.65 | 126/73/11/1 |
| team-3 | typescript | structuredClone | 120 | 52051 | 2852 | 1.31 | 45/70/5/0 |
| team-3 | native | stringify | 3722 | 255706 | 6146 | 3.26 | 3524/172/25/1 |
| team-3 | native | parse | 3780 | 176997 | 1848 | 4.16 | 3679/89/12/0 |
| team-3 | native | structuredClone | 102 | 42413 | 1868 | 1.78 | 40/52/10/0 |
| team-3 | wasm | stringify | 3722 | 255713 | 6146 | 4.06 | 3524/172/25/1 |
| team-3 | wasm | parse | 3780 | 176995 | 1848 | 4.99 | 3679/89/12/0 |
| team-3 | wasm | structuredClone | 102 | 42413 | 1868 | 2.20 | 40/52/10/0 |

## Scaling from agent-3x4 to agent-8x12

| Backend | Measurement | Small | Large | Growth |
| --- | --- | --- | --- | --- |
| typescript | Binding entries | 0 | 0 | — |
| typescript | Promises | 7536 | 38257 | 5.08× |
| typescript | Promise reactions | 4267 | 21612 | 5.06× |
| typescript | Explicit microtasks | 0 | 0 | — |
| typescript | JSON.stringify calls | 342 | 1808 | 5.29× |
| typescript | JSON.stringify bytes | 107362 | 706820 | 6.58× |
| typescript | JSON.parse calls | 12 | 96 | 8.00× |
| typescript | JSON.parse bytes | 132 | 1072 | 8.12× |
| typescript | Clone calls | 87 | 424 | 4.87× |
| typescript | Clone bytes | 93318 | 1402065 | 15.02× |
| native | Binding entries | 5387 | 25262 | 4.69× |
| native | Promises | 5715 | 29113 | 5.09× |
| native | Promise reactions | 3515 | 17941 | 5.10× |
| native | Explicit microtasks | 1482 | 8176 | 5.52× |
| native | JSON.stringify calls | 3518 | 16925 | 4.81× |
| native | JSON.stringify bytes | 197288 | 1095296 | 5.55× |
| native | JSON.parse calls | 3250 | 15183 | 4.67× |
| native | JSON.parse bytes | 156830 | 741547 | 4.73× |
| native | Clone calls | 84 | 416 | 4.95× |
| native | Clone bytes | 74358 | 1117005 | 15.02× |
| native | Tracked Js trait operations | 126681 | 639345 | 5.05× |
| wasm | Binding entries | 5492 | 25734 | 4.69× |
| wasm | Promises | 5715 | 29113 | 5.09× |
| wasm | Promise reactions | 3515 | 17941 | 5.10× |
| wasm | Explicit microtasks | 1482 | 8176 | 5.52× |
| wasm | JSON.stringify calls | 3518 | 16925 | 4.81× |
| wasm | JSON.stringify bytes | 197302 | 1095274 | 5.55× |
| wasm | JSON.parse calls | 3250 | 15183 | 4.67× |
| wasm | JSON.parse bytes | 156829 | 741548 | 4.73× |
| wasm | Clone calls | 84 | 416 | 4.95× |
| wasm | Clone bytes | 74358 | 1117005 | 15.02× |
| wasm | Tracked Js trait operations | 150241 | 758828 | 5.05× |

### One-variable controls

| Workload | Backend | Entries | Tracked Js trait operations | Promises | JSON output bytes | Clone bytes |
| --- | --- | --- | --- | --- | --- | --- |
| agent-3x4 | typescript | 0 | 0 | 7536 | 107362 | 93318 |
| agent-3x4 | native | 5387 | 126681 | 5715 | 197288 | 74358 |
| agent-3x4 | wasm | 5492 | 150241 | 5715 | 197302 | 74358 |
| agent-3x12 | typescript | 0 | 0 | 14352 | 200264 | 228521 |
| agent-3x12 | native | 9497 | 230355 | 10923 | 346068 | 181098 |
| agent-3x12 | wasm | 9674 | 274088 | 10923 | 346058 | 181098 |
| agent-8x4 | typescript | 0 | 0 | 20081 | 357015 | 563676 |
| agent-8x4 | native | 14287 | 347291 | 15225 | 596349 | 450135 |
| agent-8x4 | wasm | 14567 | 410906 | 15225 | 596347 | 450135 |
| agent-8x12 | typescript | 0 | 0 | 38257 | 706820 | 1402065 |
| agent-8x12 | native | 25262 | 639345 | 29113 | 1095296 | 1117005 |
| agent-8x12 | wasm | 25734 | 758828 | 29113 | 1095274 | 1117005 |

## Binding and module rankings

### native agent-3x4

| Entry by count | Calls | Entry by inclusive time | Inclusive ms | Calls | Self ms |
| --- | --- | --- | --- | --- | --- |
| coreJsGlue | 1949 | coreJsGlue | 136.56 | 1949 | 57.86 |
| agentJsBridge | 893 | agentJsBridge | 117.41 | 893 | 34.63 |
| RustTask.advanceOne | 738 | agentPolicy | 39.21 | 169 | 20.37 |
| observationPolicy | 321 | runJsRustTask | 21.19 | 99 | 9.82 |
| LoopEventQueue.step | 231 | observationPolicy | 9.14 | 321 | 7.20 |
| agentPolicy | 169 | RustTask.advanceOne | 5.22 | 738 | 5.22 |
| HistoryJournal.length | 157 | RustTask.advance | 0.81 | 99 | 0.81 |
| RustTask.advance | 99 | agentTask | 0.58 | 45 | 0.58 |
| runJsRustTask | 99 | LoopEventQueue.step | 0.52 | 231 | 0.52 |
| RustTask.free | 99 | RustTask.free | 0.36 | 99 | 0.36 |
| RunLedgerLifecycle.charge | 72 | HistoryJournal.length | 0.30 | 157 | 0.30 |
| RunLedgerLifecycle.operationStatus | 66 | HistoryJournal.commit | 0.21 | 33 | 0.21 |
| HistoryJournal.generation | 48 | agentRoundTask | 0.20 | 12 | 0.20 |
| agentTask | 45 | agentDefinitionTask | 0.18 | 18 | 0.18 |
| RunLedgerLifecycle.closed | 39 | RunLedgerLifecycle.charge | 0.15 | 72 | 0.15 |
| RunLedgerLifecycle.recordOperation | 33 | toolCallback | 0.13 | 12 | 0.13 |
| RunLedgerLifecycle.endOperation | 33 | RunLedgerLifecycle.operationStatus | 0.13 | 66 | 0.13 |
| HistoryJournal.storedBytes | 33 | modelStreamTask | 0.12 | 6 | 0.12 |
| HistoryJournal.commit | 33 | RunLedgerLifecycle.closed | 0.11 | 39 | 0.11 |
| RunLedgerLifecycle.closeOpenOperation | 33 | modelRuntimePolicy | 0.10 | 4 | 0.10 |

| Dispatch family | Count | Self ms |
| --- | --- | --- |
| agentPolicy / historyAppend | 33 | 10.37 |
| coreJsGlue / platformAdapter | 394 | 8.68 |
| coreJsGlue / ledgerSupport | 279 | 6.98 |
| coreJsGlue / observationPort | 261 | 6.43 |
| agentJsBridge / toolResultHost | 84 | 5.11 |
| agentPolicy / sessionTraceAccount | 42 | 4.64 |
| agentJsBridge / toolStages | 96 | 4.33 |
| coreJsGlue / messageLeaf | 54 | 3.86 |
| coreJsGlue / historyValidation | 34 | 3.83 |
| coreJsGlue / hostHelpers | 71 | 3.82 |

| Synchronous policy | JS callbacks |
| --- | --- |
| observationPolicy / spanSnapshot | 588 |
| agentPolicy / historyAppend | 297 |
| observationPolicy / coreCorrelation | 171 |
| agentPolicy / modeTurnSetup | 102 |
| agentPolicy / turnToolProgress | 84 |
| agentPolicy / turnRequestSummary | 59 |
| observationPolicy / spanEnd | 42 |
| agentPolicy / sessionTraceAccount | 33 |
| agentPolicy / memoryCaptureObjective | 24 |
| agentPolicy / turnDispatchPrepare | 18 |

| Rust site | Total | get | set | call | new_instance | function | observe_promise | has | copy_defined_field |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| executor | 13074 | 10452 | 0 | 1779 | 744 | 0 | 0 | 99 | 0 |
| promise | 7892 | 5755 | 0 | 2137 | 0 | 0 | 0 | 0 | 0 |
| observation_port | 6600 | 3933 | 1302 | 1365 | 0 | 0 | 0 | 0 | 0 |
| ledger_support | 4815 | 2535 | 1470 | 666 | 144 | 0 | 0 | 0 | 0 |
| host_effects | 4725 | 2283 | 594 | 1848 | 0 | 0 | 0 | 0 | 0 |
| executor/effects | 4446 | 2955 | 0 | 1491 | 0 | 0 | 0 | 0 | 0 |
| ledger | 4074 | 2508 | 417 | 1065 | 84 | 0 | 0 | 0 | 0 |
| binding | 3104 | 787 | 159 | 2158 | 0 | 0 | 0 | 0 | 0 |
| platform_adapter | 2810 | 2193 | 0 | 394 | 223 | 0 | 0 | 0 | 0 |
| ledger/operation | 2448 | 972 | 936 | 540 | 0 | 0 | 0 | 0 | 0 |
| terminal | 2340 | 606 | 510 | 702 | 0 | 0 | 0 | 522 | 0 |
| callback | 2275 | 259 | 259 | 1498 | 259 | 0 | 0 | 0 | 0 |
| history_host | 2085 | 1342 | 109 | 600 | 34 | 0 | 0 | 0 | 0 |
| agent/loop_tools | 1992 | 1110 | 330 | 522 | 30 | 0 | 0 | 0 | 0 |
| agent | 1671 | 366 | 285 | 1020 | 0 | 0 | 0 | 0 | 0 |
| history_validation/content | 1611 | 921 | 0 | 651 | 30 | 0 | 0 | 9 | 0 |
| agent/tool_stages | 1584 | 1068 | 240 | 264 | 12 | 0 | 0 | 0 | 0 |
| observation_context | 1533 | 909 | 6 | 618 | 0 | 0 | 0 | 0 | 0 |
| sync_policy | 1430 | 700 | 0 | 730 | 0 | 0 | 0 | 0 | 0 |
| composition | 1338 | 669 | 0 | 669 | 0 | 0 | 0 | 0 | 0 |

### native team-3

| Entry by count | Calls | Entry by inclusive time | Inclusive ms | Calls | Self ms |
| --- | --- | --- | --- | --- | --- |
| coreJsGlue | 1641 | agentJsBridge | 154.48 | 1196 | 33.23 |
| agentJsBridge | 1196 | coreJsGlue | 103.42 | 1641 | 41.29 |
| toolSchemaBound | 495 | runJsRustTask | 22.27 | 81 | 8.26 |
| RustTask.advanceOne | 462 | agentPolicy | 21.75 | 231 | 10.74 |
| TeamSurface.dispatch | 285 | TeamSurface.dispatch | 8.98 | 285 | 6.46 |
| observationPolicy | 243 | observationPolicy | 6.75 | 243 | 4.79 |
| agentPolicy | 231 | RustTask.advanceOne | 2.83 | 462 | 2.83 |
| TeamWakeState.pending | 135 | RustTask.advance | 0.53 | 81 | 0.53 |
| LoopEventQueue.step | 132 | TeamRosterState.apply | 0.52 | 125 | 0.52 |
| TeamRosterState.apply | 125 | agentTask | 0.23 | 28 | 0.23 |
| HistoryJournal.length | 107 | LoopEventQueue.step | 0.19 | 132 | 0.19 |
| RustTask.advance | 81 | HistoryJournal.length | 0.18 | 107 | 0.18 |
| runJsRustTask | 81 | agentDefinitionTask | 0.16 | 20 | 0.16 |
| RustTask.free | 81 | memoryConfigPolicy | 0.16 | 4 | 0.16 |
| RunLedgerLifecycle.charge | 54 | RustTask.free | 0.16 | 81 | 0.16 |
| RunLedgerLifecycle.operationStatus | 50 | toolSchemaBound | 0.14 | 495 | 0.14 |
| HistoryJournal.generation | 37 | TeamWakeState.pending | 0.13 | 135 | 0.13 |
| RunLedgerLifecycle.closed | 29 | teamWorkerTask | 0.11 | 16 | 0.11 |
| agentTask | 28 | RunLedgerLifecycle.charge | 0.10 | 54 | 0.10 |
| RunLedgerLifecycle.recordOperation | 25 | agentRoundTask | 0.10 | 8 | 0.10 |

| Dispatch family | Count | Self ms |
| --- | --- | --- |
| agentJsBridge / teamHelpers | 247 | 5.33 |
| coreJsGlue / ledgerSupport | 231 | 4.93 |
| coreJsGlue / platformAdapter | 309 | 4.86 |
| coreJsGlue / observationPort | 198 | 3.95 |
| coreJsGlue / hostHelpers | 58 | 3.31 |
| agentPolicy / define | 6 | 3.01 |
| agentJsBridge / teamSupport | 145 | 2.96 |
| observationPolicy / spanSnapshot | 33 | 2.49 |
| agentJsBridge / teamRoster | 76 | 2.42 |
| coreJsGlue / observationContext | 226 | 1.93 |

| Synchronous policy | JS callbacks |
| --- | --- |
| observationPolicy / spanSnapshot | 462 |
| agentPolicy / define | 258 |
| agentPolicy / definitionMerge | 162 |
| observationPolicy / coreCorrelation | 136 |
| agentPolicy / modeTurnSetup | 136 |
| TeamSurface.dispatch / observation.observe | 118 |
| agentPolicy / memoryCaptureObjective | 88 |
| agentPolicy / historyAppend | 81 |
| TeamSurface.dispatch / observation.record | 63 |
| observationPolicy / spanEnd | 33 |

| Rust site | Total | get | set | call | new_instance | function | observe_promise | has | copy_defined_field |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| executor | 8200 | 6463 | 0 | 1187 | 469 | 0 | 0 | 81 | 0 |
| promise | 5288 | 3850 | 0 | 1438 | 0 | 0 | 0 | 0 | 0 |
| observation_port | 5152 | 3069 | 1023 | 1060 | 0 | 0 | 0 | 0 | 0 |
| definition_host | 4914 | 2799 | 1008 | 1107 | 0 | 0 | 0 | 0 | 0 |
| agent/team_support | 4502 | 2889 | 1196 | 417 | 0 | 0 | 0 | 0 | 0 |
| ledger_support | 3953 | 2085 | 1222 | 534 | 112 | 0 | 0 | 0 | 0 |
| ledger | 3382 | 2049 | 404 | 855 | 74 | 0 | 0 | 0 | 0 |
| host_effects | 3128 | 1426 | 486 | 1216 | 0 | 0 | 0 | 0 | 0 |
| terminal | 2556 | 664 | 564 | 756 | 0 | 0 | 0 | 572 | 0 |
| executor/effects | 2488 | 1702 | 0 | 786 | 0 | 0 | 0 | 0 | 0 |
| agent/team_roster | 2367 | 1117 | 359 | 889 | 2 | 0 | 0 | 0 | 0 |
| callback | 2251 | 298 | 298 | 1357 | 298 | 0 | 0 | 0 | 0 |
| platform_adapter | 2200 | 1718 | 0 | 309 | 173 | 0 | 0 | 0 | 0 |
| session | 2170 | 1621 | 148 | 381 | 20 | 0 | 0 | 0 | 0 |
| host_helpers/json | 2131 | 760 | 16 | 1186 | 18 | 0 | 0 | 151 | 0 |
| binding | 2034 | 541 | 111 | 1382 | 0 | 0 | 0 | 0 | 0 |
| ledger/operation | 1845 | 729 | 700 | 416 | 0 | 0 | 0 | 0 | 0 |
| sync_policy | 1572 | 753 | 0 | 819 | 0 | 0 | 0 | 0 | 0 |
| history_host | 1342 | 811 | 118 | 400 | 13 | 0 | 0 | 0 | 0 |
| agent | 1202 | 364 | 106 | 732 | 0 | 0 | 0 | 0 | 0 |

### wasm agent-3x4

| Entry by count | Calls | Entry by inclusive time | Inclusive ms | Calls | Self ms |
| --- | --- | --- | --- | --- | --- |
| coreJsGlue | 1949 | coreJsGlue | 204.03 | 1949 | 86.72 |
| agentJsBridge | 893 | agentJsBridge | 165.80 | 893 | 47.71 |
| RustTask.advanceOne | 738 | agentPolicy | 53.65 | 169 | 25.60 |
| observationPolicy | 321 | runJsRustTask | 28.82 | 99 | 12.89 |
| LoopEventQueue.step | 231 | observationPolicy | 16.85 | 321 | 12.43 |
| agentPolicy | 169 | RustTask.advanceOne | 7.31 | 738 | 7.31 |
| HistoryJournal.length | 157 | RustTask.advance | 1.10 | 99 | 1.10 |
| RustTask.advance | 99 | agentTask | 0.73 | 45 | 0.73 |
| runJsRustTask | 99 | RustTask.free | 0.59 | 99 | 0.48 |
| RustTask.__destroy_into_raw | 99 | agentDefinitionTask | 0.30 | 18 | 0.30 |
| RustTask.free | 99 | LoopEventQueue.step | 0.22 | 231 | 0.22 |
| RunLedgerLifecycle.charge | 72 | agentRoundTask | 0.22 | 12 | 0.22 |
| RunLedgerLifecycle.operationStatus | 66 | HistoryJournal.length | 0.16 | 157 | 0.16 |
| HistoryJournal.generation | 48 | modelInputPlan | 0.16 | 6 | 0.16 |
| agentTask | 45 | modelRuntimePolicy | 0.15 | 4 | 0.15 |
| RunLedgerLifecycle.closed | 39 | modelStreamTask | 0.12 | 6 | 0.12 |
| RunLedgerLifecycle.recordOperation | 33 | HistoryJournal.commit | 0.11 | 33 | 0.11 |
| RunLedgerLifecycle.endOperation | 33 | RustTask.__destroy_into_raw | 0.11 | 99 | 0.11 |
| HistoryJournal.storedBytes | 33 | RunLedgerLifecycle.charge | 0.10 | 72 | 0.10 |
| HistoryJournal.commit | 33 | RunLedgerLifecycle.operationStatus | 0.10 | 66 | 0.10 |

| Dispatch family | Count | Self ms |
| --- | --- | --- |
| coreJsGlue / platformAdapter | 394 | 13.14 |
| coreJsGlue / observationPort | 261 | 10.53 |
| coreJsGlue / ledgerSupport | 279 | 10.07 |
| agentPolicy / historyAppend | 33 | 9.43 |
| agentPolicy / sessionTraceAccount | 42 | 7.25 |
| observationPolicy / spanSnapshot | 42 | 6.28 |
| agentJsBridge / toolResultHost | 84 | 6.07 |
| coreJsGlue / historyValidation | 34 | 6.03 |
| coreJsGlue / hostHelpers | 71 | 5.84 |
| agentJsBridge / toolStages | 96 | 5.67 |

| Synchronous policy | JS callbacks |
| --- | --- |
| observationPolicy / spanSnapshot | 588 |
| agentPolicy / historyAppend | 297 |
| observationPolicy / coreCorrelation | 171 |
| agentPolicy / modeTurnSetup | 102 |
| agentPolicy / turnToolProgress | 84 |
| agentPolicy / turnRequestSummary | 59 |
| observationPolicy / spanEnd | 42 |
| agentPolicy / sessionTraceAccount | 33 |
| agentPolicy / memoryCaptureObjective | 24 |
| agentPolicy / turnDispatchPrepare | 18 |

| Rust site | Total | get | set | call | new_instance | function | observe_promise | has | copy_defined_field |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| executor | 14016 | 11394 | 0 | 1779 | 744 | 0 | 0 | 99 | 0 |
| observation_port | 7923 | 5256 | 1302 | 1365 | 0 | 0 | 0 | 0 | 0 |
| promise | 7892 | 5755 | 0 | 2137 | 0 | 0 | 0 | 0 | 0 |
| executor/effects | 5493 | 4002 | 0 | 1491 | 0 | 0 | 0 | 0 | 0 |
| ledger_support | 5289 | 3009 | 1470 | 666 | 144 | 0 | 0 | 0 | 0 |
| host_effects | 5121 | 2679 | 594 | 1848 | 0 | 0 | 0 | 0 | 0 |
| ledger | 4665 | 3099 | 417 | 1065 | 84 | 0 | 0 | 0 | 0 |
| binding | 3714 | 1839 | 159 | 1716 | 0 | 0 | 0 | 0 | 0 |
| callback | 3262 | 1246 | 259 | 1498 | 259 | 0 | 0 | 0 | 0 |
| terminal | 3042 | 1308 | 510 | 702 | 0 | 0 | 0 | 522 | 0 |
| ledger/operation | 2955 | 1479 | 936 | 540 | 0 | 0 | 0 | 0 | 0 |
| platform_adapter | 2810 | 2193 | 0 | 394 | 223 | 0 | 0 | 0 | 0 |
| history_host | 2685 | 1942 | 109 | 600 | 34 | 0 | 0 | 0 | 0 |
| agent | 2683 | 1378 | 285 | 1020 | 0 | 0 | 0 | 0 | 0 |
| agent/loop_tools | 2514 | 1632 | 330 | 522 | 30 | 0 | 0 | 0 | 0 |
| sync_policy | 2160 | 1430 | 0 | 730 | 0 | 0 | 0 | 0 | 0 |
| composition | 2007 | 1338 | 0 | 669 | 0 | 0 | 0 | 0 | 0 |
| history_validation/content | 1959 | 1269 | 0 | 651 | 30 | 0 | 0 | 9 | 0 |
| agent/tool_stages | 1848 | 1332 | 240 | 264 | 12 | 0 | 0 | 0 | 0 |
| observation_context | 1785 | 1161 | 6 | 618 | 0 | 0 | 0 | 0 | 0 |

### wasm team-3

| Entry by count | Calls | Entry by inclusive time | Inclusive ms | Calls | Self ms |
| --- | --- | --- | --- | --- | --- |
| coreJsGlue | 1641 | agentJsBridge | 241.27 | 1196 | 51.49 |
| agentJsBridge | 1196 | coreJsGlue | 158.62 | 1641 | 62.82 |
| toolSchemaBound | 495 | agentPolicy | 43.76 | 231 | 20.62 |
| RustTask.advanceOne | 462 | runJsRustTask | 32.89 | 81 | 10.87 |
| TeamSurface.dispatch | 285 | TeamSurface.dispatch | 13.55 | 285 | 10.20 |
| observationPolicy | 243 | observationPolicy | 10.71 | 243 | 7.85 |
| agentPolicy | 231 | memoryConfigPolicy | 7.21 | 4 | 7.21 |
| TeamWakeState.pending | 135 | RustTask.advanceOne | 3.06 | 462 | 3.06 |
| LoopEventQueue.step | 132 | TeamRosterState.apply | 0.80 | 125 | 0.80 |
| TeamRosterState.apply | 125 | RustTask.advance | 0.58 | 81 | 0.58 |
| HistoryJournal.length | 107 | toolSchemaBound | 0.49 | 495 | 0.49 |
| RustTask.advance | 81 | RustTask.free | 0.20 | 81 | 0.15 |
| runJsRustTask | 81 | agentTask | 0.19 | 28 | 0.19 |
| RustTask.__destroy_into_raw | 81 | agentDefinitionTask | 0.16 | 20 | 0.16 |
| RustTask.free | 81 | agentDefinitionError | 0.15 | 6 | 0.15 |
| RunLedgerLifecycle.charge | 54 | agentRoundTask | 0.10 | 8 | 0.10 |
| RunLedgerLifecycle.operationStatus | 50 | teamWorkerTask | 0.08 | 16 | 0.08 |
| HistoryJournal.generation | 37 | modelInputPlan | 0.07 | 4 | 0.07 |
| RunLedgerLifecycle.closed | 29 | modelRuntimePolicy | 0.07 | 4 | 0.07 |
| agentTask | 28 | HistoryJournal.length | 0.07 | 107 | 0.07 |

| Dispatch family | Count | Self ms |
| --- | --- | --- |
| agentJsBridge / teamHelpers | 247 | 8.09 |
| coreJsGlue / platformAdapter | 309 | 6.84 |
| coreJsGlue / ledgerSupport | 231 | 6.78 |
| agentJsBridge / teamSupport | 145 | 6.37 |
| agentPolicy / define | 6 | 6.36 |
| coreJsGlue / observationPort | 198 | 6.12 |
| coreJsGlue / hostHelpers | 58 | 5.05 |
| agentJsBridge / teamRoster | 76 | 4.45 |
| agentPolicy / definitionMerge | 6 | 4.35 |
| observationPolicy / spanSnapshot | 33 | 4.32 |

| Synchronous policy | JS callbacks |
| --- | --- |
| observationPolicy / spanSnapshot | 462 |
| agentPolicy / define | 258 |
| agentPolicy / definitionMerge | 162 |
| observationPolicy / coreCorrelation | 136 |
| agentPolicy / modeTurnSetup | 136 |
| TeamSurface.dispatch / observation.observe | 118 |
| agentPolicy / memoryCaptureObjective | 88 |
| agentPolicy / historyAppend | 81 |
| TeamSurface.dispatch / observation.record | 63 |
| observationPolicy / spanEnd | 33 |

| Rust site | Total | get | set | call | new_instance | function | observe_promise | has | copy_defined_field |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| executor | 8831 | 7094 | 0 | 1187 | 469 | 0 | 0 | 81 | 0 |
| observation_port | 6179 | 4096 | 1023 | 1060 | 0 | 0 | 0 | 0 | 0 |
| definition_host | 6021 | 3906 | 1008 | 1107 | 0 | 0 | 0 | 0 | 0 |
| promise | 5288 | 3850 | 0 | 1438 | 0 | 0 | 0 | 0 | 0 |
| agent/team_support | 4919 | 3306 | 1196 | 417 | 0 | 0 | 0 | 0 | 0 |
| ledger_support | 4326 | 2458 | 1222 | 534 | 112 | 0 | 0 | 0 | 0 |
| ledger | 3849 | 2516 | 404 | 855 | 74 | 0 | 0 | 0 | 0 |
| host_effects | 3452 | 1750 | 486 | 1216 | 0 | 0 | 0 | 0 | 0 |
| terminal | 3312 | 1420 | 564 | 756 | 0 | 0 | 0 | 572 | 0 |
| callback | 3302 | 1349 | 298 | 1357 | 298 | 0 | 0 | 0 | 0 |
| agent/team_roster | 3253 | 2002 | 359 | 890 | 2 | 0 | 0 | 0 | 0 |
| executor/effects | 3134 | 2348 | 0 | 786 | 0 | 0 | 0 | 0 | 0 |
| host_helpers/json | 2822 | 1451 | 16 | 1186 | 18 | 0 | 0 | 151 | 0 |
| session | 2442 | 1893 | 148 | 381 | 20 | 0 | 0 | 0 | 0 |
| sync_policy | 2391 | 1572 | 0 | 819 | 0 | 0 | 0 | 0 | 0 |
| binding | 2364 | 1182 | 111 | 1071 | 0 | 0 | 0 | 0 | 0 |
| ledger/operation | 2236 | 1120 | 700 | 416 | 0 | 0 | 0 | 0 | 0 |
| platform_adapter | 2200 | 1718 | 0 | 309 | 173 | 0 | 0 | 0 | 0 |
| agent | 1886 | 1048 | 106 | 732 | 0 | 0 | 0 | 0 | 0 |
| history_host | 1742 | 1211 | 118 | 400 | 13 | 0 | 0 | 0 | 0 |


## Interpretation of the controls

At four tools per turn, increasing turns from three to eight raised native tracked operations from 126,681 to 347,291 (2.74× for 2.67× as many turns). At twelve tools per turn the same change raised operations from 230,355 to 639,345 (2.78×). Tripling tools per turn at fixed turns increased total calls by 1.82× at three turns and 1.84× at eight turns. The extra operations per added tool rose from about 4,320 at three turns to 4,563 at eight turns. These controls show high roughly linear per-turn and per-tool overhead with a smaller growth component in this tested range.

In the small native agent trace, the 3,518 stringify calls and 3,250 parse calls took 9.52 ms in their JavaScript entry intervals. The 84 clones took 3.56 ms. Clone time rose in the large run, but TypeScript cloned more bytes and spent a comparable 35.64 ms on that work versus native's 32.96 ms. The primary excess is the volume of remaining synchronous host operations, including the executor's redundant Rust-task round trip. The JSON measurement covers the JavaScript JSON operations and does not include serde time.

## Call-site probe correction

The original probe matched a Rust signature up to its first semicolon. Array types in the adapter signatures for function creation and promise observation contain internal semicolons, so those signatures were skipped. The first diagnosis, iteration 1, and slices 1 and 2 therefore count property reads, writes, calls, constructor calls, and presence checks. Their totals are lower bounds for the full boundary budget. Empty function and promise-observation columns in those reports indicate missing instrumentation.

The corrected probe treats a semicolon as a declaration terminator only at the end of a line. Diagnostic reports from the corrected probe show function creation and promise observation alongside the existing categories. The progress comparisons retain the earlier categories as a subtotal when comparing slices across this change. The acceptance gate uses the corrected total.

### Residual setup after the owned engine

The ABI 130 run traced 99 native entries and 1,619 Js operations on agent-3x4. Agent-8x12 used 233 entries and 2,688 operations. The larger workload executes eight times as many tool calls, while tracked operations increased by 66%. The native small-run count included 214 operations in callback setup, 162 in the session façade, 115 in the model registry, and 113 in synchronous policy. Their WASM counts were 294, 179, 125, and 171. This code runs outside the effect machine.

Team-3 used 105 native entries and 1,616 operations, with 232 in callback setup and 209 in the session façade. WASM used 107 entries and 1,931 operations, with 318 and 226 in those modules. In the instrumented process, the broad core glue entry accounted for 1.33 ms of self time on native and 1.89 ms on WASM. The batched coordinator entry accounted for 0.52 ms and 0.86 ms respectively. The trace timings include instrumentation. The separate uninstrumented A/B medians and spread remain in the progress table.

The same ABI 130 trace records 7,536 promise creations in the TypeScript agent-3x4 workload and 288 on each Rust carrier. Team-3 falls from 4,179 to 232. The public stream workload records 567 on each Rust carrier and 90 queued microtasks. The stream reader and event iterator are separate from the ordinary run path, and their additional scheduling accompanies the extra event delivery work.

### Remaining compatibility admissions

The ABI 130 full compatibility replay recorded 1,849 legacy session runs on native and 1,847 on WASM. Native also recorded 1,854 legacy inline-agent calls, 1,853 legacy turn deliveries, 585 managed team calls, and 36 direct legacy turns. The WASM counts were 1,852, 1,851, 585, and 36. These categories cover nested operations within the same workload. The 360-test direct-turn replay in ABI 131 recorded 30 direct legacy admissions and zero legacy session runs per carrier.

The largest native per-file counts were 1,152 in the research soak fixture, 504 in team push/join races, 355 in the lean tool surface, 264 in team parity, and 222 in team progress. The research soak uses deep sessions with compaction, context sections, approvals, spill storage, observers, skills, and worker lifecycle capabilities together. It reached 364 legacy inline-agent calls and 364 legacy turn deliveries. The push/join fixture explicitly requests the public legacy tool catalog shape and calls its tools directly. Both workloads need the corresponding capabilities on the owned coordinator before removing compatibility admission.

## Reused around-tool slots

The full native replay passed 7,503 tests and failed 17, with four skipped. Fifteen failing checks were in the offline multi-agent benchmark files. The owned single-agent code-change trace failed on native and WASM after two model requests. The tool dispatch log already held `list_files` and `write_file`, and the run raised `Unknown tool argument capability` before the second tool body ran. The native legacy trace for the same inputs completed with five requests, four tool calls and a passing grade.

The scheduler correctly reused slot zero for the next model round. During the next wave's start, the host closed the previous wave and looked up that slot's current argument handle. The current handle already belonged to the next wave. The corrective slice scopes cleanup to the original argument handle recorded by the wave. The new offline fixture uses the same slot in two successive waves and checks that both tool bodies execute with their own arguments.

The other two full-native failures have different causes. The lazy team model request includes both spawn tools, but the scoped `effectiveCatalog()` call still sees application tools only. The architecture snapshot's core declaration hash also changed. Sorting the single-line imports yields the same core declaration hash, including the separately read `RuntimeAgentSession` declaration, on the baseline and the candidate (`2729c47026da57ab7c0184e84b2211c23140689b68ca453a4150989b6927a4c6`). The ordinary public API parity check passed.

An in-memory diagnostic substituted only the corrected cleanup into the built ABI 133 JavaScript. The same offline code-change run then completed on both backends, with five model requests, the same four tool calls as the legacy trace, the same final text and a passing grade. The diagnostic changed no files under package build outputs.

### Remaining engine coverage by workload

The ABI 133 per-file replay found 1,794 native and 1,795 WASM legacy session admissions. The seven files with the most admissions account for 896 and 897 respectively, almost half the totals. Every file exercises multi-member coordination.

| Suite | Native legacy session admissions | WASM legacy session admissions |
| --- | ---: | ---: |
| Chat-agent research soak | 363 | 364 |
| Team push/join races | 152 | 152 |
| Team lean tool surface | 104 | 104 |
| Team Rust parity | 84 | 84 |
| Chat-agent lead synthesis | 69 | 69 |
| Team batch spawn | 63 | 63 |
| Team progress integration | 61 | 61 |

The same replay recorded 576 legacy managed-team initializations on each backend. These initialize a coordinator and can contribute several session admissions, so the counts overlap. The direct-turn replay recorded 30 direct legacy admissions and zero legacy session runs per backend. Managed batch admission and the public tool catalog share the same Rust roster and disclosure state. Push/join settlement, worker configuration and progress delivery need paired replay before the coordinator can take over the remaining team cases.

### Direct-turn routing counters in ABI 135

The 360 direct-turn caller tests passed on each backend. The headline
`legacy runs` counted only `legacy-agent-run`. The per-entry counters found
30 separate `runTurn` compatibility admissions on each backend. This was
also the direct-turn count in ABI 131 and ABI 134.

| Test file | Native | WASM |
| --- | ---: | ---: |
| `tool-loop.spec.ts` | 15 | 15 |
| `model-stream-teardown.spec.ts` | 12 | 12 |
| `code-mode-visibility.spec.ts` | 2 | 2 |
| `no-default-limits.spec.ts` | 1 | 1 |
| **Total** | **30** | **30** |

The accounting and program-tool paths still need direct engine coverage.
The admission labels list the options present at the call rather than the
particular condition that rejected the call.
