# Runtime C2

Historical results for c102e895. C3 removes the binary publication experiment described here. See [runtime-c3.md](runtime-c3.md) for the retained work and final measurements.

Base d8f01c26 (int23c), pure TypeScript 65bdc1d, Linux x64, Node 24.13.0. All provider streams were scripted locally. The direct program workload opens a fresh journal and runs one turn. The stream workload opens one session, makes three turns with four ordinary tools each, then closes it.

## Measurements

The phase runner was a disposable copy of scripts/perf/p1-agent-ab.mts. It used performance.now at public operations, adapter entry and exhaustion, tool callbacks, awaited port calls and event delivery. Separate probes timed the binding methods. Each process warmed up 120 iterations. The tables give milliseconds per iteration, using the median of ten consecutive 25-iteration means. Each parenthesized estimate is JS self time. I ran the V8 Inspector profiler separately at 150 µs over another 220 iterations and weighted the wall times by the JS self-sample share of each phase. The JS category includes Node JS and the probes. It excludes samples during instrumented binding calls, WASM frames, native builtins, GC and unclassified frames. Constructor internals and nested JS callbacks during binding calls cannot be fully separated this way. Tiny phases have few samples. Totals and groups are computed independently.

Program opening runs until step-start. Each request continues up to adapter entry. Each adapter interval includes yields and consumer work until the generator exhausts. Decode runs until the tool call or the final step end. Launch runs until the first nested call. Each child interval includes validation, admission, execution, result publication and resume. Settlement runs from return of the fourth call until the next step. The program ends when the turn-end event returns the result and the iterator closes.

For the attached stream, open measures the synchronous session.stream call. Request 1 includes deferred opening. Delivery can lag execution, so the tool window starts at the first observable tool activity and request 2 starts at the last tool callback's return. That interval includes outstanding settlement. The public step and turn boundaries cannot isolate encoding inside the same Rust call. The tool and agent definitions are outside the streaming loop. Each streaming row sums all three turns except one-time setup and close.

## Implementation

- Child admission and completion now carry descriptor facts. The host still walks descriptors at the original point and withholds unsafe values from stringify and rendering. Rust uses the graph policy to admit arguments and project the original invalid-result code and diagnostic. Each child still has a generation check on each side of the user callback.
- A model projection pins the current message vector through catalog capture and delivery. Journal edits use copy-on-write. Actual corrections, memory prefixes and user projections still materialize their own rows. The pairing plan still runs when needed. Journal and request byte checks use a counting writer with ECMAScript number widths. Protected UTF-16 and exceptional numeric or raw representations use exact fallback accounting.
- The direct turn opts in to a structural token stream. Rust encodes queue batches directly, joins them without parsing and splices them into the publication. Tags replace delimiters byte for byte. When a bound needs exact accounting Rust recovers the original spelling. The JS reader materializes each node once, protects inherited keys and unquotes escaped scalars only. A replay of identical hot packets showed the first prototype took about 0.15 ms vs 0.07 ms for V8 JSON parsing. It would be misleading to infer a speedup from replacing the parser alone.
- Direct low-level callers without the opt-in, attached sessions and shared history sidebands retain their original formats. Child control packets and inbound receipts still use JSON. The direct tape does not eliminate attached stream parsing. The portable formatters require serde_json's std writer interface. The built core WASM grew from 27,882,840 to 28,351,624 bytes (+1.68%). No Node-only decoder was introduced.
- Rust retains the serialized default ModelRegistry and History admission plans. Each owner still receives a distinct parsed plan. Tool definition capture avoids intermediate key/value pair arrays. Turn injection retains state in the existing weak map without allocating separate dispatch closures.

## Phase tables

Each cell gives elapsed ms (estimated JS self ms). A dash means that the phase is inside a wider interval or outside measurement. Totals for a whole group are followed by its component rows. The JS sampling pass uses matching phase labels on both builds.

### program-4

| Phase | TS | Native before | WASM before | Native C2 | WASM C2 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Setup | 0.404 (0.339) | 0.722 (0.263) | 0.826 (0.286) | 0.778 (0.310) | 0.815 (0.312) |
| ToolRegistry | 0.004 (0.000) | 0.008 (0.006) | 0.009 (0.003) | 0.009 (0.005) | 0.009 (0.002) |
| defineTool twice | 0.089 (0.073) | 0.134 (0.083) | 0.130 (0.088) | 0.139 (0.078) | 0.117 (0.074) |
| Register both tools | 0.006 (0.006) | 0.008 (0.000) | 0.008 (0.006) | 0.008 (0.008) | 0.008 (0.008) |
| ModelRegistry | 0.017 (0.017) | 0.101 (0.040) | 0.122 (0.045) | 0.083 (0.059) | 0.079 (0.060) |
| Register adapter | 0.063 (0.062) | 0.100 (0.057) | 0.096 (0.056) | 0.115 (0.065) | 0.100 (0.062) |
| History | 0.011 (0.011) | 0.028 (0.005) | 0.034 (0.011) | 0.029 (0.017) | 0.029 (0.015) |
| createTextMessage | 0.147 (0.103) | 0.179 (0.001) | 0.226 (0.005) | 0.203 (0.002) | 0.236 (0.001) |
| First append | 0.069 (0.063) | 0.157 (0.071) | 0.204 (0.078) | 0.192 (0.089) | 0.229 (0.086) |
| Open | 1.238 (1.089) | 0.812 (0.450) | 1.011 (0.525) | 1.042 (0.594) | 1.201 (0.634) |
| Model 1 | 1.379 (1.219) | 0.566 (0.309) | 0.638 (0.327) | 0.701 (0.364) | 0.685 (0.350) |
| Request 1 | 0.119 (0.107) | 0.166 (0.145) | 0.171 (0.154) | 0.224 (0.185) | 0.183 (0.164) |
| Adapter 1 | 0.091 (0.085) | 0.040 (0.038) | 0.036 (0.036) | 0.046 (0.020) | 0.038 (0.038) |
| Decode 1 | 1.163 (1.021) | 0.343 (0.124) | 0.426 (0.141) | 0.430 (0.175) | 0.465 (0.155) |
| Tool work | 2.557 (2.180) | 1.473 (0.727) | 1.920 (0.927) | 1.889 (1.008) | 1.879 (0.896) |
| Launch | 0.107 (0.104) | 0.312 (0.173) | 0.432 (0.228) | 0.418 (0.251) | 0.448 (0.245) |
| Child 1 | 0.298 (0.248) | 0.227 (0.111) | 0.301 (0.128) | 0.301 (0.159) | 0.298 (0.129) |
| Child 2 | 0.178 (0.158) | 0.082 (0.032) | 0.122 (0.045) | 0.119 (0.053) | 0.127 (0.045) |
| Child 3 | 0.138 (0.111) | 0.058 (0.024) | 0.082 (0.031) | 0.077 (0.040) | 0.080 (0.029) |
| Child 4 | 0.125 (0.108) | 0.058 (0.023) | 0.078 (0.031) | 0.070 (0.023) | 0.074 (0.022) |
| Settle | 1.701 (1.444) | 0.677 (0.340) | 0.815 (0.420) | 0.845 (0.454) | 0.887 (0.447) |
| Model 2 | 0.690 (0.599) | 0.728 (0.356) | 0.842 (0.386) | 0.851 (0.433) | 0.963 (0.462) |
| Request 2 | 0.114 (0.101) | 0.213 (0.144) | 0.221 (0.158) | 0.266 (0.194) | 0.238 (0.175) |
| Adapter 2 | 0.130 (0.100) | 0.058 (0.053) | 0.057 (0.056) | 0.060 (0.055) | 0.059 (0.052) |
| Decode 2 | 0.426 (0.383) | 0.429 (0.163) | 0.569 (0.178) | 0.526 (0.190) | 0.664 (0.240) |
| End and close | 0.852 (0.823) | 0.136 (0.120) | 0.189 (0.142) | 0.167 (0.157) | 0.201 (0.148) |
| End and accounting | 0.852 (0.823) | 0.136 (0.120) | 0.189 (0.142) | 0.167 (0.157) | 0.201 (0.148) |
| **Total** | 6.972 (6.108) | 4.548 (2.277) | 5.455 (2.601) | 5.425 (2.863) | 5.680 (2.768) |

The three largest native overruns before C2, relative to a third of each TS group, were tool work (+0.621 ms), setup (+0.587 ms), model 2 (+0.498 ms). The three largest WASM overruns before C2, relative to a third of each TS group, were tool work (+1.067 ms), setup (+0.691 ms), model 2 (+0.612 ms).

These binding timings are included above. Each row gives time in one method across the entire iteration. A child binding total covers four calls.

| Binding | Native before | WASM before | Native C2 | WASM C2 |
| --- | ---: | ---: | ---: | ---: |
| startTurn | 0.144 | 0.190 | 0.169 | 0.210 |
| resumeTurn | 0.864 | 1.217 | 1.060 | 1.302 |
| startProgramChild | 0.079 | 0.134 | 0.105 | 0.144 |
| resumeProgramChild | 0.075 | 0.122 | 0.096 | 0.127 |
| jsonGraph | 0.011 | 0.006 | 0.003 | 0.002 |

### agent-stream-3x4

| Phase | TS | Native before | WASM before | Native C2 | WASM C2 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Setup | 0.254 (0.216) | 1.379 (0.284) | 1.575 (0.350) | 1.251 (0.301) | 1.149 (0.300) |
| ModelRegistry | 0.016 (0.016) | 0.167 (0.069) | 0.157 (0.074) | 0.105 (0.080) | 0.084 (0.066) |
| Register adapter | 0.074 (0.072) | 0.150 (0.089) | 0.125 (0.073) | 0.136 (0.077) | 0.102 (0.069) |
| createSession | 0.166 (0.129) | 1.045 (0.126) | 1.285 (0.213) | 1.010 (0.140) | 0.964 (0.170) |
| Open | 0.677 (0.571) | 0.667 (0.326) | 0.669 (0.351) | 0.618 (0.305) | 0.509 (0.285) |
| Model 1 | 10.099 (8.821) | 4.030 (1.759) | 4.042 (1.785) | 3.783 (1.612) | 3.153 (1.360) |
| Request 1 | 7.333 (6.416) | 2.448 (1.167) | 2.353 (1.220) | 2.272 (1.041) | 1.834 (0.924) |
| Adapter 1 | 0.491 (0.443) | 0.220 (0.189) | 0.214 (0.176) | 0.211 (0.183) | 0.161 (0.130) |
| Decode 1 | 2.346 (2.028) | 1.343 (0.398) | 1.466 (0.389) | 1.302 (0.382) | 1.153 (0.310) |
| Tool work | 6.799 (5.770) | 2.152 (0.868) | 2.258 (0.997) | 1.748 (0.811) | 1.470 (0.630) |
| Model 2 | 9.802 (8.593) | 3.817 (1.485) | 3.766 (1.595) | 3.595 (1.571) | 3.210 (1.404) |
| Request 2 | 7.334 (6.421) | 1.795 (0.745) | 1.562 (0.768) | 1.663 (0.744) | 1.128 (0.558) |
| Adapter 2 | 0.571 (0.508) | 0.220 (0.187) | 0.209 (0.119) | 0.214 (0.177) | 0.172 (0.143) |
| Decode 2 | 1.804 (1.582) | 1.809 (0.580) | 1.967 (0.684) | 1.714 (0.651) | 1.590 (0.557) |
| End and close | 5.365 (4.720) | 1.100 (0.529) | 0.954 (0.542) | 1.036 (0.500) | 0.773 (0.416) |
| End and accounting | 5.268 (4.622) | 0.498 (0.472) | 0.509 (0.480) | 0.484 (0.437) | 0.415 (0.394) |
| Close | 0.109 (0.107) | 0.589 (0.060) | 0.451 (0.074) | 0.551 (0.056) | 0.364 (0.044) |
| **Total** | 33.341 (28.986) | 13.472 (5.370) | 13.377 (5.631) | 12.260 (5.210) | 10.308 (4.394) |

The three largest native overruns before C2, relative to a third of each TS group, were setup (+1.295 ms), model 1 (+0.664 ms), model 2 (+0.550 ms). The three largest WASM overruns before C2, relative to a third of each TS group, were setup (+1.491 ms), model 1 (+0.675 ms), model 2 (+0.499 ms).

These binding timings are included above. Each row gives time in one method across the entire iteration. A child binding total covers four calls.

| Binding | Native before | WASM before | Native C2 | WASM C2 |
| --- | ---: | ---: | ---: | ---: |
| startAttached | 0.864 | 0.875 | 0.857 | 0.713 |
| resume | 3.492 | 3.826 | 3.327 | 2.972 |
| closedCheckpoint | 0.379 | 0.225 | 0.360 | 0.189 |
| jsonGraph | 0.034 | 0.016 | 0.000 | 0.000 |

## Paired release results

The uninstrumented P1 runner made two passes with P1_AGENT_WARMUPS=90 and P1_AGENT_ROUNDS=5, rotating TS, native and WASM three times per pass. The table reports medians [Q1, Q3] across six process medians and the six corresponding TS/backend ratios. The companion runtime benchmark used six rotations of 200 measured turns at concurrency one after 100 warmups, checking all 38 events. Timing in the phase tables is diagnostic and not interchangeable with these results.

| Workload | TS ms | Native ms | WASM ms | Native speedup | WASM speedup |
| --- | ---: | ---: | ---: | ---: | ---: |
| program-4 | 7.409 [6.840, 8.339] | 6.328 [5.330, 7.516] | 7.497 [6.872, 8.103] | 1.27× [1.15, 1.38] | 0.96× [0.88, 1.30] |
| agent-stream-3x4 | 40.915 [31.433, 48.730] | 15.421 [11.834, 17.558] | 17.603 [14.419, 21.070] | 2.89× [2.47, 3.43] | 2.36× [1.96, 2.81] |
| runtime turn p50 | 9.833 [8.412, 10.692] | 3.482 [2.954, 3.537] | 4.343 [4.168, 4.510] | 3.02× [2.96, 3.09] | 2.28× [1.91, 2.52] |

The host-pair runner also loaded the archived int23c distribution and its matching carriers alongside C2. Six runs per backend alternated load order and each took ten interleaved pairs after 90 warmups per build. These are the median [Q1, Q3] changes in elapsed time across 60 pairs. Positive values mean slower. All output checks matched, including P1 digests starting 96799a7abde9 and 9b0e77cf28dc.

| Workload | Native change | WASM change |
| --- | ---: | ---: |
| program-4 | 4.51% [-3.35, 10.21] | 5.56% [-6.29, 17.53] |
| agent-stream-3x4 | -4.68% [-12.31, 5.53] | 2.68% [-5.20, 14.86] |

## Crossings and interpretation

Counts include binding construction and all SDK binding calls from the P1 diagnostic pass. They exclude imported JS functions inside WASM and user callbacks.

| Workload | Native before → C2 | WASM before → C2 | Standalone jsonGraph before → C2 |
| --- | ---: | ---: | ---: |
| program-4, one turn | 42 → 33 | 44 → 35 | 10 → 1 |
| agent-stream-3x4, three turns | 73 → 61 | 75 → 63 | 12 → 0 |

- A nested call went from four crossings to two. The argument graph travels with startProgramChild and the result graph travels with resumeProgramChild. Removing the parent tool's separate result validation saved one additional call. One history check remains. The direct engine still starts once and resumes six times. The attached engine starts three times, resumes 18 times and checkpoints at close.
- The crossing target was met. Native program-4 missed 2×, native agent-stream missed 3×, and both WASM elapsed medians rose against int23c. All four change intervals span zero. The paired release comparisons are the better measure of the effect than subtracting separate instrumented process times under shared load.
- The ten original graph checks consumed only 0.011 ms of measured native program binding time. The bigger costs sit around them. Launch and settlement together already consumed about 0.99 ms before C2. In the final V8 profiles the old publication decoder accounted for 309/4,796 native and 338/5,183 WASM samples. The new wrapper, field reader and recursive decoder together took 455/5,533 and 456/5,767 respectively. Materializing every field in JS costs more even when the queue can avoid re-parsing. Six resumeTurn calls also rose from 0.864 to 1.060 ms native and 1.217 to 1.302 ms WASM. Sharing a projection does not remove its emission, the receipt decode or the pending effect processing.
- The registry cache helped both workloads. For direct native setup, the message and first append still cost about 0.395 ms together. For attached streams, session construction alone accounted for 1.010 ms of 1.251 ms native setup after C2. The program constructor measurements include creating the adapter class and fixture arrays in their respective rows.
- I would hold the direct tape out of performance integration pending a smaller publication. The next experiment should omit repeated journal and effect fields and pass retained references where the host already has the value. Moving the same complete tree into the JS reader did not pay off.

## Verification and integration

- Formatting, strict workspace all-target/all-feature Clippy and strict wasm32 Clippy passed. Core tests with js-glue and decision passed 481 tests. The test configuration emitted two unused import warnings in unchanged wire codec files.
- Boundaries, TypeScript, generated public types and API parity against 65bdc1d passed across 32 packages. P1 getter checks and 275 tests in 27 focused files passed per backend. One full forced-native run passed 7,736 tests with four skips before the last JS reader tuning. The final reader received both focused runs and getter checks. No full WASM, default, packed Edge or live run.
- A disposable offline comparison matched TS byte for byte on cyclic and accessor arguments, invalid BigInt output, inherited key names, control characters and a lone surrogate. No benchmark probes are shipped.
- Hand-written TypeScript changed by +141/−154 lines (−13 net, −147 bytes). No shared host executor or VM edits. The session overlap is limited to session.rs, session/publication.rs and session/shared_history.rs for the opt-in format and shared message storage. The Rust model and checkpoint effect fields now use Messages wrapping Arc<Vec<Message>>, a source change for direct Rust constructors. The JS API passed parity. The serde_json std feature is shared, so companion artifact sizes should be checked at integration. After the initial complete build, only the native and core WASM carriers were rebuilt for the Rust changes before rebuilding the workspace and CLI.
