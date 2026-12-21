# M0 · Performance and ownership baseline

Across the 47 checks, including diagnostics and the historical soak, **16 pass on native and 18 on WASM**. Agent and team pass on both. Program-4 misses native (1.359×) and passes WASM (1.035×). The 20 MiB stream misses both limits.

This is the before-state for [the direction reset](../plans/perf-direction-reset.md). It compares the offline TypeScript distribution at `65bdc1d` with release native and WASM at `e433736b` (int31b). The C1 experiment is excluded. Brackets show the minimum and maximum across fresh processes for new measurements. Each backend cell gives **measurement / crossings · ratio and verdict**. A crossing here is one Node-API call or one WASM import. These counts include runtime glue, differ from JS→Rust binding entries and are not interchangeable across backends. Zero does not imply no Rust work.

- **S** steady state and **Q** short operation show speedup, TS time divided by backend time. Throughput uses backend rate divided by TS rate. **C** setup shows the inverse, backend time divided by TS time. Targets are native/WASM in that order. Compare unrounded medians, even for small misses. These are absolute class checks. The independent parent regression check for implementation work remains three runs of 24 adjacent pairs with a +3% ceiling.
- **M** measures the 20 MiB stream against native peak process RSS relative to TS and WASM linear memory relative to input size. **H** checks held capacity. **F** is stability. Do not add linear memory to RSS. A pass on the memory criterion says nothing about latency.
- **R** is a new Arch16 run, **X** a new supplemental measurement, **17** a reused Arch17 count, **P** a reused provider PR0 time and **A** the historical hour-long soak. For combined codes the first is the timing or memory source and the second supplies counters.
- P51, P1 and MCP supplement the named D3 rows. Apply the setup ceiling to the two additional Copilot properties and the short-operation threshold to a single MCP refresh and its calls as diagnostic comparisons. These classifications are proposed for tracking, not new maintainer requirements.

| Workload | Source | Class | Target N/W | Unit | TS | Native / calls · result | WASM / imports · result |
|---|---|---|---|---|---|---|---|
| agent-3x4 | R | S | ≥3/1× | ms | 17.537 [16.510–17.754] | 3.894 [3.656–5.238] / 1,124 · 4.504× pass | 6.731 [6.629–9.055] / 640 · 2.605× pass |
| agent-stream-3x4 | R | S | ≥3/1× | ms | 18.377 [17.599–18.407] | 4.946 [4.810–5.029] / 1,130 · 3.716× pass | 7.707 [7.650–7.997] / 640 · 2.384× pass |
| agent-8x12 | R | S | ≥3/1× | ms | 107.311 [101.947–121.512] | 12.123 [11.794–12.898] / 2,086 · 8.852× pass | 16.816 [15.347–17.184] / 655 · 6.381× pass |
| history-128 | R | S | ≥3/1× | ms | 0.0177 [0.0172–0.0204] | 0.0129 [0.0117–0.0153] / 4 · 1.371× **FAIL** | 0.0124 [0.0122–0.0147] / 0 · 1.424× pass |
| history-4096 | R | S | ≥3/1× | ms | 4.325 [4.324–4.426] | 0.286 [0.255–0.320] / 4 · 15.140× pass | 0.253 [0.247–0.264] / 0 · 17.085× pass |
| schema-16 | R | Q | ≥1.5/1× | ms | 0.0158 [0.0154–0.0161] | 0.0154 [0.0153–0.0156] / 0 · 1.028× **FAIL** | 0.0160 [0.0155–0.0162] / 0 · 0.987× **FAIL** |
| schema-768 | R | Q | ≥1.5/1× | ms | 0.2997 [0.2981–0.3039] | 0.3064 [0.3002–0.3072] / 0 · 0.978× **FAIL** | 0.3050 [0.3049–0.3082] / 0 · 0.982× **FAIL** |
| team-3 | R | S | ≥3/1× | ms | 14.198 [13.935–17.258] | 3.633 [3.594–3.759] / 1,188 · 3.908× pass | 5.516 [5.352–6.169] / 643 · 2.574× pass |
| team-3-factory | R | S | ≥3/1× | ms | 13.147 [12.575–13.770] | 3.775 [3.377–4.638] / 1,188 · 3.482× pass | 5.699 [5.345–7.513] / 643 · 2.307× pass |
| program-4 | R | Q | ≥1.5/1× | ms | 3.923 [3.486–4.041] | 2.886 [2.476–3.077] / 349 · 1.359× **FAIL** | 3.792 [3.761–4.430] / 46 · 1.035× pass |
| team-12 | R | S | ≥3/1× | ms | 34.899 [34.279–36.038] | 5.858 [5.746–6.212] / 1,728 · 5.957× pass | 9.611 [8.463–10.651] / 670 · 3.631× pass |
| program-mixed | R | Q | ≥1.5/1× | ms | 3.553 [3.430–4.280] | 2.275 [2.258–2.463] / 349 · 1.562× pass | 3.557 [3.437–3.582] / 46 · 0.999× **FAIL** |
| program-minimal | R | Q | ≥1.5/1× | ms | 3.453 [3.232–3.474] | 2.295 [2.282–3.361] / 349 · 1.505× pass | 4.082 [3.523–4.422] / 46 · 0.846× **FAIL** |
| Tool loop · 1,000 calls | R+X | S | ≥3/1× | ms | 716.077 [673.109–731.805] | 113.997 [105.510–164.240] / 35,461 · 6.282× pass | 214.489 [213.899–234.571] / 15 · 3.339× pass |
| 100 concurrent agents | R+X | S | ≥3/1× | turns/s | 442.136 [345.249–445.146] | 1372.860 [1288.656–1396.545] / 877 · 3.105× pass | 606.497 [563.504–655.309] / 628 · 1.372× pass |
| 10,000 individual appends | R+X | Q | ≥1.5/1× | ms | 153.328 [145.864–171.783] | 551.887 [547.998–553.755] / 2,040,105 · 0.278× **FAIL** | 462.389 [462.335–464.327] / 1,800,141 · 0.332× **FAIL** |
| Project 10,000 entries | R+X | S | ≥3/1× | ms | 3.464 [3.177–5.406] | 4.024 [3.267–5.389] / 4 · 0.861× **FAIL** | 3.937 [3.423–4.040] / 0 · 0.880× **FAIL** |
| Compact 10,000 entries | R+X | Q | ≥1.5/1× | ms | 208.757 [193.271–211.815] | 262.299 [257.978–262.715] / 123,175 · 0.796× **FAIL** | 297.809 [295.161–317.719] / 82,587 · 0.701× **FAIL** |
| Import + first turn | R+X | C | ≤1/2× | ms | 198.646 [188.473–897.505] | 86.712 [76.965–475.251] / 3,004 · 0.437× pass | 207.565 [202.461–319.328] / 2,174 · 1.045× pass |
| First turn incl. definition + registry | R+X | C | ≤1/2× | ms | 26.890 [24.843–29.053] | 14.949 [13.095–307.789] / 2,089 · 0.556× pass | 67.945 [65.019–74.554] / 2,135 · 2.527× **FAIL** |
| 20 MiB SSE | R+X | M | RSS ≤1.5× / linear ≤80 | ms · peak MiB | 1227.490 [1205.190–1261.480] · 352.97 | 1307.492 [1271.984–1316.478] · 672.17 / 29,715 · 1.90× **FAIL** | 1870.562 [1870.474–1880.213] · 1,305.16 RSS, 1,026.88 linear / 256 · 51.34× **FAIL** |
| 1,000 held sessions | R+X | H | RSS ≤1.5× / hold 1k | held · peak RSS MiB | 289.707 [289.051–291.086] · 322.75 | 183.465 [183.105–184.602] · 207.75 / 793.54 · 0.64× pass | 223.891 [220.402–224.871] · 243.82 / 574.72 · 13.69 linear MiB pass |
| 1 h soak · 100k turns | A+X | F | flat / flat | ms · end RSS MiB | 2.463 · 269.32 | 1.199 · 247.11 / 877 · heap +0.00 pass | 1.150 · 278.95 / 628 · linear +0.00 pass |
| appendBatch · 10,000 entries | X | Q | ≥1.5/1× | ms | 143.090 [141.422–149.504] | 138.840 [138.777–139.185] / 1,729 · 1.031× **FAIL** | 155.512 [154.878–172.806] / 1,636 · 0.920× **FAIL** |
| defineAgent · first use | X | C | ≤1/2× | ms | 0.932 [0.929–1.481] | 1.193 [1.178–1.479] / 661 · 1.279× **FAIL** | 16.336 [15.361–16.713] / 774 · 17.521× **FAIL** |
| Open + run + close · first session | X | C | ≤1/2× | ms | 25.584 [23.600–32.939] | 11.842 [11.115–12.210] / 1,413 · 0.463× pass | 47.732 [47.325–48.155] / 1,361 · 1.866× pass |
| P23 · isolated adapter | X+17 | C | ≤1/2× | µs | 89.095 [88.330–100.675] | 339.571 [330.076–348.716] / 933 · 3.811× **FAIL** | 431.496 [391.717–511.342] / 835 · 4.843× **FAIL** |
| createTextMessage | X+17 | C | ≤1/2× | µs | 14.016 [13.456–19.211] | 19.845 [19.757–22.167] / 51 · 1.416× **FAIL** | 22.349 [21.984–33.298] / 31 · 1.595× pass |
| new ModelRegistry | X+17 | C | ≤1/2× | µs | 0.705 [0.624–0.902] | 6.646 [5.295–9.742] / 7 · 9.433× **FAIL** | 4.403 [4.244–8.703] / 0 · 6.250× **FAIL** |
| registerAdapter | X+17 | C | ≤1/2× | µs | 3.964 [3.936–5.736] | 10.539 [10.163–12.575] / 8 · 2.659× **FAIL** | 6.776 [6.345–9.790] / 0 · 1.709× pass |
| defineTool · read | X+17 | C | ≤1/2× | µs | 4.513 [4.483–7.463] | 7.598 [5.829–8.050] / 36 · 1.684× **FAIL** | 6.328 [6.151–6.375] / 0 · 1.402× pass |
| One history.append | X+17 | Q | ≥1.5/1× | µs | 13.563 [12.934–23.266] | 34.310 [32.891–39.350] / 10 · 0.395× **FAIL** | 41.681 [39.282–46.070] / 0 · 0.325× **FAIL** |
| Tool-call → execute | X+17 | Q | ≥1.5/1× | µs | 41.190 [38.365–44.791] | 144.480 [134.441–164.501] / 45 · 0.285× **FAIL** | 169.455 [160.180–206.550] / 15 · 0.243× **FAIL** |
| P23 · construct / seed | X | C | ≤1/2× | ms | 0.2272 [0.1859–0.2690] | 0.6976 [0.6838–0.8856] / 1,192 · 3.071× **FAIL** | 0.6935 [0.6711–0.8300] / 1,092.83 · 3.053× **FAIL** |
| P41 · construct / seed | X | C | ≤1/2× | ms | 0.259 [0.226–0.354] | 1.061 [0.986–1.390] / 1,609.86 · 4.104× **FAIL** | 1.201 [1.012–1.398] / 1,480.47 · 4.645× **FAIL** |
| P4 · construct / seed | X | C | ≤1/2× | ms | 0.275 [0.218–0.374] | 0.688 [0.649–0.858] / 1,122.77 · 2.502× **FAIL** | 1.033 [0.974–1.216] / 1,031.56 · 3.757× **FAIL** |
| P4 · header body | X | C | ≤1/2× | ms | 255.779 [227.274–303.348] | 543.258 [520.515–640.047] / 603,362 · 2.124× **FAIL** | 747.557 [728.781–883.111] / 500,982 · 2.923× **FAIL** |
| P51 dispatch | P+X | C | ≤1/2× | ms | 478.275 | 1121.272 / 1,146,232 · 2.344× **FAIL** | 1088.386 / 1,011,776 · 2.276× **FAIL** |
| P51 ledger | P+X | C | ≤1/2× | ms | 1161.648 | 2878.630 / 2,945,075 · 2.478× **FAIL** | 2660.201 / 2,606,409 · 2.290× **FAIL** |
| P1 origin | P+X | C | ≤1/2× | ms | 246.482 | 704.476 / 954,720 · 2.858× **FAIL** | 685.694 / 788,224 · 2.782× **FAIL** |
| P1 cleartext | P+X | C | ≤1/2× | ms | 225.230 | 723.710 / 991,152 · 3.213× **FAIL** | 657.159 / 845,665 · 2.918× **FAIL** |
| P23 | P+X | C | ≤1/2× | ms | 563.489 | 1298.830 / 1,311,975 · 2.305× **FAIL** | 1255.430 / 1,078,783 · 2.228× **FAIL** |
| P41 message | P+X | C | ≤1/2× | ms | 151.344 | 540.899 / 701,521 · 3.574× **FAIL** | 582.543 / 612,493 · 3.849× **FAIL** |
| MCP warm 12 | P+X | Q | ≥1.5/1× | ms | 1.663 | 2.006 / 425 · 0.829× **FAIL** | 2.320 / 238 · 0.717× **FAIL** |
| MCP cold 12 | P+X | Q | ≥1.5/1× | ms | 1.374 | 1.684 / 428 · 0.816× **FAIL** | 2.286 / 237 · 0.601× **FAIL** |
| MCP warm 160 | P+X | Q | ≥1.5/1× | ms | 8.667 | 9.488 / 1,464 · 0.913× **FAIL** | 11.001 / 311 · 0.788× **FAIL** |
| MCP cold 160 | P+X | Q | ≥1.5/1× | ms | 7.733 | 7.747 / 1,464 · 0.998× **FAIL** | 8.084 / 311 · 0.957× **FAIL** |

## Measurement boundaries and reproduction

The runtime harness and [frozen output digests](../../scripts/perf/arch16/outputs.json) are unchanged. A source comparison with `2325a413` found team board, model-error and binding changes. Reusing that checkout's whole runtime table would hide those differences. The refresh uses the archived clean int31b native and core WASM artifacts built before C1. The [Arch16 protocol](arch16-baseline.md) ran cold, p1, stress and count serially under one reviewer grant, rotating lane order. Only the coordinator's output path, lane identifier and group selection changed. P1 wall time is the median of three child medians, each over five checked samples. The 13 P1 digests matched across lanes and counts. Stress uses three fresh processes and cold uses five. Count-only children use the six-minus-two native uprobe difference divided by four or six measured WASM iterations. The concurrency count is per completed turn. The held count is per admitted session. A history row labeled 10,000 covers all 10,000 entries, and the tool loop covers all 1,000 calls.

The SSE workload runs the public HTTP SSE parser through the agent stream, with the memory sampler and identical 1,280 frames from Arch16. The smaller [P2 wire](../../scripts/perf/p2-wire-ab.mts) decoder fixtures measure a different workload and cannot stand in for process peak memory. Process peak RSS comes from maxRSS, and sampled linear memory comes from the installed instance.

For 1,000 concurrent admissions the held checkpoint is from R. Process high-water RSS across the fixture including release is from X. D3 gives no stream-size denominator for held sessions, so the WASM check here is successful admission of all 1,000, with linear memory reported separately.

The one-hour row reuses the [Arch16 soak](arch16-baseline.md#long-run-design) on 2325a413 for the unchanged successful single-agent scenario. It is historical evidence, not a fresh hour on int31b. RSS values are endpoints because that report did not retain process peaks. The native heap rounded to 13.12 MiB at both checkpoints and the WASM instance stayed at 1.88 MiB. From turn 10,000 to 100,000 the post-collection heap slopes were +8.79, +0.85 and +2.44 KiB per thousand turns respectively, with native and WASM RSS slopes +8.35 and +3.05. The stability verdict uses equal displayed native heap and WASM linear endpoints. It does not imply a zero fitted heap slope. Counts use a separate short block on int31b.
**Additional setup and counts.** Run the [setup harness](../../scripts/perf/arch17-setup.mjs) in `time` mode using the [Arch17 method](arch17-setup-profile.md). Three fresh children per backend, median of child medians, 32 fresh inputs per synchronous sample. The isolated append, message, registry, registration, definition, isolated adapter and launch windows retain the Arch17 instrumented counts. The implementations of those successful windows are unchanged. The measurement excludes creation of inputs. The isolated P23 adapter omits store creation and the retry wrapper. A hot loop of fresh inputs and the first call in a new process answer different questions.

The [supplemental probe](../../scripts/perf/reset-probe.mjs) uses public calls and the original test bodies. With a grant held, export `ARCH16_QUIET_DIR` to its directory. Run `node --expose-gc --experimental-transform-types scripts/perf/reset-probe.mjs LANE GROUP [REGION]` with `typescript`, `native` or `wasm`. The timed first-session runs follow [arch17-first-session](../../scripts/perf/arch17-first-session.mjs), five fresh processes per lane. The batch fixture calls `appendBatch` once on the same 10,000 events as Arch16, checking every event and sequence. Use three rotating lane orders for batch and held capacity.

- For correctness only, use `--check` as REGION for batch, first or provider. This disables clocks and memory reads. Omit REGION to time. For counts supply one region per child. WASM wraps imports only in count mode. On native create two fresh FIFOs named by `PERF_CTL` and `PERF_ACK`. Prefix the child with `perf stat -D -1 --control fifo:$PERF_CTL,$PERF_ACK -x, -e "$events"`, where events is the comma-separated list of registered Node-API uprobes used by `napi-count`. Sum only those event counts. Do not use counter runs as timings.
- Groups and regions are `first` (cold, first, agent, session), `history` (append, project, compact), and the same group and region name for batch, tools, concurrent, active, large and smoke. Cold includes SDK import and backend installation. Session excludes definition and registry. Tool loop counts the call to run. Large counts streaming and close. Smoke counts a separate block of 100 checked turns after the same 100 warmups.
- Provider and MCP timings labeled P come from the [PR0 report](arch18-provider-baseline.md) at the same HEAD. Use its fixture directory for `PR0_FIXTURE` (file URL to `fixtures.mjs`), `SDK_ROOT` for the release tree and relative `CARGO_TARGET_DIR=target`. Provider rows measure the complete 100-seed offline test body, except P51 dispatch with 110. Construction alone divides cumulative setup by 100 generated seeds. P23 includes the store, adapter and retry wrapper. P41 constructs the reference and Copilot adapters for 98 exercised pairs. P4 includes store and adapter. Construction omits the subsequent stream, retries and assertions. Regions are setup23, setup41, setup4 or the PR0 property name, plus P4. P4 runs the repository's header-error property. MCP counts only job.run from [P3](../../scripts/perf/p3-boundary-ab.mts), verified against its in-memory peer. Use `mcp-catalog-calls/12`, `mcp-catalog-calls-cold/12` and their /160 variants. A refresh has three or forty calls respectively.

- P values use ratios of displayed lane medians for consistency across this table. PR0 also reports paired estimates. Provider construction and the P4 body use ten rotating fresh-process observations per lane. The setup regions are measured separately from their counters. Each body runs the original offline assertions, with fixture transport only.

## Defect ownership

M1 owns the agent, team, program, registry, definition and schema checks including first use and launch. M2 owns adapter setup and provider bodies. M3 owns append, projection, replay and compact. M4 owns stream memory. Keep MCP visible to the provider lane as a diagnostic. M5 tracks the ownership denominator below. Every failed class check remains open until the corresponding workload passes.

For M1 the baseline is **1,124 / 640** calls or imports for agent-3x4, **349 / 46** for program-4 and **1,188 / 643** for team-3. Keep the denominator tied to the instrumentation. For example, the 10,000-entry batch uses 1,729 native calls instead of 2,040,105 for the individual loop, but achieves only 1.031× against the TS batch. Fewer calls alone do not establish a latency win.

## D2 · Draft host shell

`node scripts/measure-core-debt.mjs --json` reports every included module and every outstanding path. The draft admits **19 of 158 files, 329 of 11,748 core code lines**. Initial migration debt is **11,419 lines across 139 files**. M1 must reach at most 10,419 lines and M5 at most 570 whole lines. The report-only Rust share is 95.55%.

The counter uses the same source scanner and file set as `node scripts/measure-rust-share.mjs`. It counts nonblank, noncomment lines under `packages/core/src`, including imports, types and braces. It excludes declaration files, generated headers and delimited generated public-type sections. It verifies that the per-file sum equals the reported core total. This is a conservative whole-module metric. For instance, mixed drivers that set timers **and** decide which timeouts apply count in full. The [density inventory](arch13-density.md) estimated portable logic inside such modules and answered a different question.

A module qualifies only for direct host capabilities. The list below is relative to `packages/core/src/`. None of these exemptions authorizes policy branches, defaults, validation, retries, error classification or SDK ordering decisions.

- `agent/loop/turn/model-read-host.ts` (16) — Expose a pending read's rejection continuation to Rust and settle the host promise.
- `agent/team/rust-surface.ts` (21) — Associate a JS owner with its Rust TeamSurface handle and forward dispatch.
- `agent/tool/callback-binding.ts` (5) — Retain receiver identity for user tool methods and a weak brand for captured objects.
- `internal/rust-host/agent-session-observer.ts` (9) — Invoke the observer and await settlement with the caller-supplied timeout.
- `internal/rust-host/async-iterator.ts` (22) — Attach an iterator callback to a Rust task and preserve its live return value.
- `internal/rust-host/bind-handle-methods.ts` (10) — Bind public methods to the owning receiver and Rust-provided slots.
- `internal/rust-host/callback.ts` (14) — Invoke a host callback through a Rust task and preserve result and exception identity.
- `internal/rust-host/companion.ts` (31) — Expose companion bindings and connect Rust tasks to their host callbacks.
- `internal/rust-host/encoded-run-history.ts` (8) — Associate an immutable message array with its existing Rust packet by identity.
- `internal/rust-host/executor.ts` (22) — Allocate deferred promises and forward tasks to the installed backend.
- `internal/rust-host/freeze-packet.ts` (17) — Materialize immutable public values from Rust reply packets.
- `internal/rust-host/history-freeze.ts` (14) — Freeze a detached public history graph without recursion.
- `internal/rust-host/leaf.ts` (19) — Resolve leaf bindings and carry exceptional numeric inputs through the wire format.
- `internal/rust-host/node.ts` (18) — Resolve the Node package binding and attach its host bridge on demand.
- `internal/rust-host/run-abort-scope.ts` (17) — Link abort signals and remove the listener on runtimes without AbortSignal.any.
- `internal/rust-host/run-active-timer.ts` (27) — Arm, pause and dispose a host timer using a supplied duration and wait signal.
- `internal/rust-host/run-ready-mailbox.ts` (36) — Hand off settled callbacks to a pending reader through a microtask.
- `internal/rust-host/tool-identities.ts` (7) — Keep JS tool closure tables associated with their receiver identities.
- `primitives/utf16.ts` (16) — Transport exact JS code units across bindings in bounded call argument arrays.

**Proposed M5 enforcement.** Import the same allowlist and counting operation into `check-rust-boundaries.mjs`. Reject stale or duplicate paths, missing reasons, unreviewed shell changes, and a debt total above the milestone budget. Retain per-file deltas for review. Require an owner review of changes inside the shell, including defaults hidden in destructuring and SDK decisions in callbacks. A syntactic ban on every conditional would also flag the feature detection needed for abort listeners. Detecting policy requires reading the branches. Keep the fixed M0 denominator and reclassify a whole file as debt if it acquires policy.
