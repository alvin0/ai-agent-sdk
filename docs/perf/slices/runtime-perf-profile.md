# Runtime recovery profile · a1a7f798

The largest named contributor on every workload is runEffects. Its own low-level calls exceed the entire workload budget on both carriers. The runtime lane can reduce worker and session cost but cannot meet the global ceiling independently. Start with managed spawn, initialization and the session run path. Keep the per-member engine selection and the worker promise checkpoints from the correctness fix.

## Attribution

Instrumented the wire crossings probe at named entry and exit. Rows show means per operation, subtracting nested named entries. The last row of each workload includes async continuations outside exported calls and other unlabelled host work. Named entry time includes synchronous callbacks. Counts use three checked operations after warmup, a separately linked native counter and wrapped WASM imports. Native attribution omits one harness call on some workloads. Use the unified slice report for gate counts.

Time comes from a separate forty-operation run with Node --cpu-prof and named entry instrumentation, without low-level counters. The native samples largely resolve to the anonymous JS binding call and cannot identify Rust self time. WASM team profiles show JS/WASM transitions, property writes, key reads and function calls. These timings locate work and include probe overhead. The paired experiment uses uninstrumented builds.

| Carrier | Workload | Entry | Entries/op | Low/op | ms/op |
|---|---|---|---:|---:|---:|
| native | agent-3x4 | glue.runEffects | 35.0 | 5212.0 | 4.673 |
| native | agent-3x4 | glue.descriptorGraph | 12.0 | 660.0 | 0.287 |
| native | agent-3x4 | session.run | 3.0 | 436.0 | 0.535 |
| native | agent-3x4 | tool.execute | 12.0 | 336.0 | 0.494 |
| native | agent-3x4 | tool.prepareCall | 12.0 | 288.0 | 0.194 |
| native | agent-3x4 | session.invocation | 3.0 | 186.0 | 0.174 |
| native | agent-3x4 | glue.registryRoutes | 2.0 | 185.0 | 0.183 |
| native | agent-3x4 | AgentSessionEngine.resumeTurn | 18.0 | 144.0 | 2.418 |
| native | agent-3x4 | glue.instanceGlue | 2.0 | 126.0 | 0.094 |
| native | agent-3x4 | glue.memoryRecords | 2.0 | 89.0 | 0.049 |
| native | agent-3x4 | session.retain | 3.0 | 44.0 | 0.021 |
| native | agent-3x4 | glue.sessionSetup | 1.0 | 43.0 | 0.023 |
| native | agent-3x4 | session.close | 1.0 | 41.0 | 0.056 |
| native | agent-3x4 | session.running | 3.0 | 39.0 | 0.030 |
| native | agent-3x4 | session.options | 1.0 | 30.0 | 0.074 |
| native | agent-3x4 | glue.historyHost | 1.0 | 28.0 | 0.041 |
| native | agent-3x4 | session.observe | 3.0 | 12.0 | 0.010 |
| native | agent-3x4 | session.instructions | 1.0 | 10.0 | 0.006 |
| native | agent-3x4 | session.broker | 1.0 | 8.0 | 0.005 |
| native | agent-3x4 | session.skills | 1.0 | 8.0 | 0.005 |
| native | agent-3x4 | session.maintenance | 1.0 | 7.0 | 0.005 |
| native | agent-3x4 | outside named entries | 0.0 | 2546.0 | 3.757 |
| native | program-4 | glue.runEffects | 11.0 | 3791.0 | 3.170 |
| native | program-4 | glue.descriptorGraph | 9.0 | 495.0 | 0.167 |
| native | program-4 | tool.programStart | 4.0 | 455.0 | 0.364 |
| native | program-4 | tool.authoritySource | 8.0 | 232.0 | 0.082 |
| native | program-4 | glue.hostHelpers | 2.0 | 210.0 | 0.104 |
| native | program-4 | glue.registryRoutes | 2.0 | 186.0 | 0.145 |
| native | program-4 | tool.authorityPlain | 4.0 | 128.0 | 0.046 |
| native | program-4 | tool.execute | 5.0 | 118.0 | 0.119 |
| native | program-4 | tool.authorityPlainBody | 4.0 | 112.0 | 0.160 |
| native | program-4 | glue.historyHost | 1.0 | 29.0 | 0.093 |
| native | program-4 | outside named entries | 0.0 | 1157.0 | 2.264 |
| native | reuse | glue.runEffects | 5.0 | 596.0 | 0.688 |
| native | reuse | session.run | 1.0 | 86.0 | 0.119 |
| native | reuse | session.invocation | 1.0 | 77.0 | 0.041 |
| native | reuse | session.running | 1.0 | 14.0 | 0.011 |
| native | reuse | session.retain | 1.0 | 14.0 | 0.005 |
| native | reuse | session.observe | 1.0 | 4.0 | 0.003 |
| native | reuse | outside named entries | 0.0 | 463.0 | 0.850 |
| native | team-12 | glue.runEffects | 55.0 | 7964.0 | 6.539 |
| native | team-12 | managed.spawn | 12.0 | 2268.0 | 1.733 |
| native | team-12 | managed.awaitWorker | 12.0 | 600.0 | 0.461 |
| native | team-12 | managed.init | 1.0 | 509.0 | 0.957 |
| native | team-12 | session.surface | 12.0 | 348.0 | 0.188 |
| native | team-12 | session.system | 12.0 | 276.0 | 0.219 |
| native | team-12 | session.attach | 1.0 | 198.0 | 0.406 |
| native | team-12 | glue.registryRoutes | 2.0 | 185.0 | 0.275 |
| native | team-12 | composeSessionSystem | 13.0 | 141.0 | 0.147 |
| native | team-12 | session.instructions | 13.0 | 137.0 | 0.095 |
| native | team-12 | glue.instanceGlue | 2.0 | 126.0 | 0.100 |
| native | team-12 | managed.dispose | 1.0 | 116.0 | 0.297 |
| native | team-12 | session.broker | 13.0 | 104.0 | 0.067 |
| native | team-12 | callConfigProjection | 13.0 | 104.0 | 0.062 |
| native | team-12 | session.compaction | 12.0 | 96.0 | 0.067 |
| native | team-12 | glue.memoryRecords | 2.0 | 89.0 | 0.058 |
| native | team-12 | session.run | 1.0 | 84.0 | 0.118 |
| native | team-12 | managed.run | 1.0 | 81.0 | 0.167 |
| native | team-12 | session.invocation | 2.0 | 68.0 | 0.162 |
| native | team-12 | session.expose | 1.0 | 55.0 | 0.069 |
| native | team-12 | session.running | 4.0 | 53.0 | 0.050 |
| native | team-12 | session.inherit | 12.0 | 48.0 | 0.057 |
| native | team-12 | session.select | 12.0 | 48.0 | 0.026 |
| native | team-12 | session.close | 1.0 | 41.0 | 0.051 |
| native | team-12 | session.options | 1.0 | 30.0 | 0.058 |
| native | team-12 | glue.historyHost | 1.0 | 28.0 | 0.050 |
| native | team-12 | session.teamCatalog | 1.0 | 15.0 | 0.022 |
| native | team-12 | session.synthesis | 1.0 | 11.0 | 0.014 |
| native | team-12 | session.skills | 1.0 | 8.0 | 0.005 |
| native | team-12 | session.inputs | 1.0 | 8.0 | 0.012 |
| native | team-12 | session.maintenance | 1.0 | 7.0 | 0.005 |
| native | team-12 | session.retain | 1.0 | 7.0 | 0.004 |
| native | team-12 | session.observe | 1.0 | 4.0 | 0.003 |
| native | team-12 | outside named entries | 0.0 | 5872.0 | 6.703 |
| native | team-3 | glue.runEffects | 19.0 | 2663.0 | 2.748 |
| native | team-3 | managed.spawn | 3.0 | 567.0 | 0.623 |
| native | team-3 | managed.init | 1.0 | 509.0 | 0.968 |
| native | team-3 | session.attach | 1.0 | 198.0 | 0.410 |
| native | team-3 | glue.registryRoutes | 2.0 | 185.0 | 0.234 |
| native | team-3 | managed.awaitWorker | 3.0 | 150.0 | 0.118 |
| native | team-3 | glue.instanceGlue | 2.0 | 126.0 | 0.106 |
| native | team-3 | managed.dispose | 1.0 | 116.0 | 0.292 |
| native | team-3 | glue.memoryRecords | 2.0 | 89.0 | 0.059 |
| native | team-3 | session.surface | 3.0 | 87.0 | 0.057 |
| native | team-3 | session.run | 1.0 | 84.0 | 0.130 |
| native | team-3 | managed.run | 1.0 | 81.0 | 0.148 |
| native | team-3 | session.system | 3.0 | 69.0 | 0.071 |
| native | team-3 | session.invocation | 2.0 | 68.0 | 0.291 |
| native | team-3 | session.expose | 1.0 | 55.0 | 0.071 |
| native | team-3 | session.running | 4.0 | 53.0 | 0.051 |
| native | team-3 | session.instructions | 4.0 | 47.0 | 0.056 |
| native | team-3 | session.close | 1.0 | 41.0 | 0.055 |
| native | team-3 | session.broker | 4.0 | 32.0 | 0.026 |
| native | team-3 | session.options | 1.0 | 30.0 | 0.057 |
| native | team-3 | glue.historyHost | 1.0 | 28.0 | 0.048 |
| native | team-3 | session.compaction | 3.0 | 24.0 | 0.019 |
| native | team-3 | session.teamCatalog | 1.0 | 15.0 | 0.019 |
| native | team-3 | session.inherit | 3.0 | 12.0 | 0.020 |
| native | team-3 | session.select | 3.0 | 12.0 | 0.008 |
| native | team-3 | session.synthesis | 1.0 | 11.0 | 0.015 |
| native | team-3 | session.skills | 1.0 | 8.0 | 0.005 |
| native | team-3 | session.inputs | 1.0 | 8.0 | 0.012 |
| native | team-3 | session.maintenance | 1.0 | 7.0 | 0.005 |
| native | team-3 | session.retain | 1.0 | 7.0 | 0.004 |
| native | team-3 | session.observe | 1.0 | 4.0 | 0.003 |
| native | team-3 | outside named entries | 0.0 | 1957.0 | 3.538 |
| wasm | agent-3x4 | glue.runEffects | 35.0 | 4279.0 | 5.381 |
| wasm | agent-3x4 | glue.descriptorGraph | 12.0 | 684.0 | 0.415 |
| wasm | agent-3x4 | session.run | 3.0 | 579.0 | 0.659 |
| wasm | agent-3x4 | tool.execute | 12.0 | 348.0 | 0.620 |
| wasm | agent-3x4 | tool.prepareCall | 12.0 | 192.0 | 0.286 |
| wasm | agent-3x4 | session.invocation | 3.0 | 171.0 | 0.189 |
| wasm | agent-3x4 | glue.registryRoutes | 2.0 | 160.0 | 0.192 |
| wasm | agent-3x4 | glue.instanceGlue | 2.0 | 110.0 | 0.126 |
| wasm | agent-3x4 | glue.memoryRecords | 2.0 | 72.0 | 0.074 |
| wasm | agent-3x4 | session.retain | 3.0 | 65.0 | 0.023 |
| wasm | agent-3x4 | session.close | 1.0 | 47.0 | 0.064 |
| wasm | agent-3x4 | session.running | 3.0 | 46.0 | 0.029 |
| wasm | agent-3x4 | glue.sessionSetup | 1.0 | 43.0 | 0.025 |
| wasm | agent-3x4 | session.options | 1.0 | 34.0 | 0.077 |
| wasm | agent-3x4 | session.observe | 3.0 | 27.0 | 0.016 |
| wasm | agent-3x4 | glue.historyHost | 1.0 | 19.0 | 0.043 |
| wasm | agent-3x4 | session.instructions | 1.0 | 14.0 | 0.008 |
| wasm | agent-3x4 | session.skills | 1.0 | 11.0 | 0.006 |
| wasm | agent-3x4 | session.maintenance | 1.0 | 11.0 | 0.005 |
| wasm | agent-3x4 | session.broker | 1.0 | 10.0 | 0.007 |
| wasm | agent-3x4 | outside named entries | 0.0 | 2317.0 | 4.443 |
| wasm | program-4 | glue.runEffects | 11.0 | 3071.0 | 5.328 |
| wasm | program-4 | glue.descriptorGraph | 9.0 | 513.0 | 0.470 |
| wasm | program-4 | tool.programStart | 4.0 | 340.0 | 0.975 |
| wasm | program-4 | glue.hostHelpers | 2.0 | 168.0 | 0.186 |
| wasm | program-4 | glue.registryRoutes | 2.0 | 160.0 | 0.247 |
| wasm | program-4 | tool.authoritySource | 8.0 | 160.0 | 0.189 |
| wasm | program-4 | tool.execute | 5.0 | 129.0 | 0.295 |
| wasm | program-4 | tool.authorityPlain | 4.0 | 116.0 | 0.114 |
| wasm | program-4 | glue.historyHost | 1.0 | 19.0 | 0.059 |
| wasm | program-4 | outside named entries | 0.0 | 819.0 | 4.195 |
| wasm | reuse | glue.runEffects | 5.0 | 504.0 | 1.351 |
| wasm | reuse | session.run | 1.0 | 115.0 | 0.317 |
| wasm | reuse | session.invocation | 1.0 | 64.0 | 0.078 |
| wasm | reuse | session.retain | 1.0 | 20.0 | 0.011 |
| wasm | reuse | session.running | 1.0 | 16.0 | 0.022 |
| wasm | reuse | session.observe | 1.0 | 9.0 | 0.010 |
| wasm | reuse | outside named entries | 0.0 | 461.0 | 1.773 |
| wasm | team-12 | glue.runEffects | 55.0 | 6629.0 | 4.817 |
| wasm | team-12 | managed.spawn | 12.0 | 2280.0 | 2.128 |
| wasm | team-12 | managed.init | 1.0 | 858.0 | 1.043 |
| wasm | team-12 | managed.awaitWorker | 12.0 | 504.0 | 0.242 |
| wasm | team-12 | session.surface | 12.0 | 408.0 | 0.153 |
| wasm | team-12 | session.system | 12.0 | 384.0 | 0.209 |
| wasm | team-12 | session.attach | 1.0 | 232.0 | 0.420 |
| wasm | team-12 | session.instructions | 13.0 | 188.0 | 0.098 |
| wasm | team-12 | glue.registryRoutes | 2.0 | 160.0 | 0.179 |
| wasm | team-12 | managed.dispose | 1.0 | 133.0 | 0.311 |
| wasm | team-12 | session.broker | 13.0 | 130.0 | 0.049 |
| wasm | team-12 | session.compaction | 12.0 | 120.0 | 0.073 |
| wasm | team-12 | session.run | 1.0 | 115.0 | 0.132 |
| wasm | team-12 | glue.instanceGlue | 2.0 | 110.0 | 0.094 |
| wasm | team-12 | managed.run | 1.0 | 106.0 | 0.192 |
| wasm | team-12 | session.inherit | 12.0 | 96.0 | 0.066 |
| wasm | team-12 | session.select | 12.0 | 96.0 | 0.029 |
| wasm | team-12 | session.invocation | 2.0 | 90.0 | 0.174 |
| wasm | team-12 | glue.memoryRecords | 2.0 | 72.0 | 0.049 |
| wasm | team-12 | session.running | 4.0 | 62.0 | 0.042 |
| wasm | team-12 | session.expose | 1.0 | 59.0 | 0.073 |
| wasm | team-12 | session.close | 1.0 | 47.0 | 0.047 |
| wasm | team-12 | session.options | 1.0 | 34.0 | 0.060 |
| wasm | team-12 | session.teamCatalog | 1.0 | 27.0 | 0.021 |
| wasm | team-12 | session.synthesis | 1.0 | 25.0 | 0.019 |
| wasm | team-12 | glue.historyHost | 1.0 | 19.0 | 0.047 |
| wasm | team-12 | session.retain | 1.0 | 13.0 | 0.005 |
| wasm | team-12 | session.skills | 1.0 | 11.0 | 0.005 |
| wasm | team-12 | session.maintenance | 1.0 | 11.0 | 0.005 |
| wasm | team-12 | session.inputs | 1.0 | 11.0 | 0.011 |
| wasm | team-12 | session.observe | 1.0 | 9.0 | 0.003 |
| wasm | team-12 | outside named entries | 0.0 | 4343.0 | 5.866 |
| wasm | team-3 | glue.runEffects | 19.0 | 2192.0 | 2.903 |
| wasm | team-3 | managed.init | 1.0 | 858.0 | 1.413 |
| wasm | team-3 | managed.spawn | 3.0 | 570.0 | 0.725 |
| wasm | team-3 | session.attach | 1.0 | 232.0 | 0.556 |
| wasm | team-3 | glue.registryRoutes | 2.0 | 160.0 | 0.208 |
| wasm | team-3 | managed.dispose | 1.0 | 133.0 | 0.384 |
| wasm | team-3 | managed.awaitWorker | 3.0 | 126.0 | 0.114 |
| wasm | team-3 | session.run | 1.0 | 115.0 | 0.161 |
| wasm | team-3 | glue.instanceGlue | 2.0 | 110.0 | 0.116 |
| wasm | team-3 | managed.run | 1.0 | 106.0 | 0.217 |
| wasm | team-3 | session.surface | 3.0 | 102.0 | 0.070 |
| wasm | team-3 | session.system | 3.0 | 96.0 | 0.080 |
| wasm | team-3 | session.invocation | 2.0 | 90.0 | 0.239 |
| wasm | team-3 | glue.memoryRecords | 2.0 | 72.0 | 0.066 |
| wasm | team-3 | session.running | 4.0 | 62.0 | 0.054 |
| wasm | team-3 | session.instructions | 4.0 | 62.0 | 0.069 |
| wasm | team-3 | session.expose | 1.0 | 59.0 | 0.087 |
| wasm | team-3 | session.close | 1.0 | 47.0 | 0.061 |
| wasm | team-3 | session.broker | 4.0 | 40.0 | 0.039 |
| wasm | team-3 | session.options | 1.0 | 34.0 | 0.072 |
| wasm | team-3 | session.compaction | 3.0 | 30.0 | 0.020 |
| wasm | team-3 | session.teamCatalog | 1.0 | 27.0 | 0.026 |
| wasm | team-3 | session.synthesis | 1.0 | 25.0 | 0.022 |
| wasm | team-3 | session.inherit | 3.0 | 24.0 | 0.028 |
| wasm | team-3 | session.select | 3.0 | 24.0 | 0.011 |
| wasm | team-3 | glue.historyHost | 1.0 | 19.0 | 0.053 |
| wasm | team-3 | session.retain | 1.0 | 13.0 | 0.006 |
| wasm | team-3 | session.skills | 1.0 | 11.0 | 0.005 |
| wasm | team-3 | session.maintenance | 1.0 | 11.0 | 0.013 |
| wasm | team-3 | session.inputs | 1.0 | 11.0 | 0.011 |
| wasm | team-3 | session.observe | 1.0 | 9.0 | 0.005 |
| wasm | team-3 | outside named entries | 0.0 | 1589.0 | 3.779 |

## Interleaved control before recovery

Archive /tmp/w75/b1base versus the verified runtime-4b build. Each carrier loaded both SDKs together. Three blocks each alternated seven measured rounds after warmup with alternating order within rounds. Medians are milliseconds per operation and median paired ratios. Fixture assertions ran outside each timed call.

| Carrier | Workload | int32y | runtime-4b | Ratio |
|---|---|---:|---:|---:|
| native | agent-3x4 | 11.386 | 22.638 | 2.11× |
| native | team-3 | 7.002 | 13.548 | 1.91× |
| native | program-4 | 4.774 | 8.030 | 1.71× |
| native | team-12 | 8.401 | 17.822 | 2.17× |
| native | reuse | 0.811 | 1.749 | 2.14× |
| wasm | agent-3x4 | 8.817 | 17.594 | 1.83× |
| wasm | team-3 | 7.168 | 12.081 | 1.63× |
| wasm | program-4 | 5.682 | 8.579 | 1.52× |
| wasm | team-12 | 10.176 | 17.457 | 1.83× |
| wasm | reuse | 0.877 | 1.625 | 1.80× |
