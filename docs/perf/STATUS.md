# Migration status

Rules: [WORKFLOW.md](WORKFLOW.md). Goal and phases: [rust-core-first.md](../plans/rust-core-first.md). Audit: [architecture-audit.md](architecture-audit.md). Log: [progress.md](progress.md).

## State on 2026-12-30

The Rust SDK runs agents, sessions, teams, embeddings and model calls over HTTP without JavaScript, and most of the runtime is decided in the core. On 2026-12-29 the maintainer put six findings before any further migration: token accounting, Rust CI, streaming under backpressure, a complete team in Rust, performance evidence and the documents. Their state is in [rust-core-first.md](../plans/rust-core-first.md#findings-that-come-first). One lane works on them, the second lane is paused.

| Module | Rust independent | JS dependency | Parity with 0.1.19 | Native CPU, young / steady | WASM CPU | Remaining work |
|---|---|---|---|---|---|---|
| Runs and turns | **yes** | the binding performs effects | kept | simple 0.50 / 0.74×, one tool 0.56 / 0.56× | no valid run | peak memory |
| Streaming of a run | **yes** with a mock model, in part over HTTP | the binding performs effects | two differences found: chunks after the expiry of an attempt, missed idle expiry while the reader pauses | 1.01 / 0.88× | no valid run | finding 3 |
| Direct run | engine only | the binding performs effects | kept | 1.18 / 1.46× | no valid run | cost |
| Tools, permission, approval | **yes** | durable operations and the spill store are in `js_glue` | kept, one invalid tool list is accepted (fixed, in the merge check) | 3×4 0.58 / 0.40× | no valid run | spill store for Rust |
| Sessions | **yes**: snapshot, restore, store, hooks | the binding performs effects | kept | create 0.31 / 0.77× | no valid run | – |
| History, memory, compaction | in part: compaction on request | public classes keep their own rows | kept | see final-benchmark.md | – | compaction that starts by itself for Rust |
| Teams | **yes** with a mock model | linked and remote members use `js_glue` | kept, bursts of more than 8 refused spawns can differ | no valid run | no valid run | finding 4: workers with tools, usage of the team, a team over HTTP |
| Model call, retry, failover | **yes** for four wire formats | the binding performs the request | kept | – | – | finding 3 |
| Token accounting | **yes** since `adb1002b` | none in a decision | kept, 28 cases on one fixture | – | – | – |
| Protocol codecs | yes, JSON in and out | – | kept | – | – | typed request and chunks |
| Providers, login, registry | in part: installation and prepared calls are rules of the core | logins, catalog | kept | – | – | logins (paused) |
| Embedding | **yes** | none in a decision | kept, except for [two getters](callback-parity.md#embeddings) | no valid run of this commit | no valid run | – |
| `AgentRuntime` | **yes** | start reads caller objects | kept | request 0.96 / 1.20×, start 1.84 / 2.44× | no valid run | cost of the start |
| Observation, journals | in part: observer with spans for runs, model and tool calls | advanced journal | kept | no valid run of this commit | no valid run | one journal (paused) |
| MCP, A2A, sandbox, skills, decision, code mode | parts | session pool, catalog swap, admission of skills | kept | – | – | phase 3 and 4 (paused) |

CPU is the new version divided by 0.1.19, below 1 is faster. Source: the valid native run of `046cac90` in [product-benchmark.md](product-benchmark.md#release-build-of-046cac90-2026-12-30-0011-utc7). "Young" is a process after 40 operations, "steady" one that has run the operation for at least 3 seconds. "Rust independent" means that a Rust application can use it today.

| Number | Value |
|---|---|
| Scenarios of the [acceptance](../plans/rust-standalone-acceptance.md) | 8 of 11 pass, 3 in part (3, 9, 10) |
| Tests of the Rust host that no CI job ran | 9 files until finding 2, 0 after it |
| Upgrade tests that also pass on 0.1.19 | 957 of 957 at `adb1002b`, native, optimized build without the release profile. 907 of 907 on the release build of `046cac90` |
| Full suites on the release build of `046cac90` | 9,372 of 9,387 pass, 11 fail, 4 are skipped, the same on native and WASM. One failure is a real difference (a tool list with a wrong type is accepted), two are robustness of a snapshot of declarations, eight test internals that have changed. The fixes are in the merge check |
| Core ABI | 1035 since `f703fd0e` |
| Lines of `js_glue` (information) | 122,752 (150,819 before the new direction) |

**Against the targets** (≤1.1× the CPU, ≥2× the throughput, memory not above 0.1.19, native, valid run of `046cac90`):

| Target | Young | Steady |
|---|---|---|
| Simple request ≤1.1× | 0.50×, met | 0.74×, met |
| One tool ≤1.1× | 0.56×, met | 0.56×, met |
| Streaming ≤1.1× | 1.01×, met | 0.88×, met |
| `AgentRuntime` over HTTP ≤1.1× | 0.96×, met | 1.20×, **not met** |
| Several steps, 3 steps × 4 tools ≥2× | 2.00×, met without a margin | 2.21×, met |
| Many tools, 8 steps × 12 tools ≥2× | no valid run of this commit (2.6× before) | no valid run of this commit (2.9× before) |
| Memory ≤1.0×: peak RSS | 1.08–1.29×, **not met** in 8 of 8 workloads | – |

One valid run is not enough for a release gate. The harness gets repeated runs and medians, and the Rust SDK as a fourth subject.

**Rust alone:** 54 µs of CPU for a simple request, 111 µs with one tool, 0.42 ms for 3 steps with 4 tools, 2 µs to create a session, about 7 MB of peak memory. Three runs of these rows agree within 2%, of 8 steps with 12 tools within 9%. The mocks differ from those of the Node.js harness, so this is no speed-up against 0.1.19.

**Open regressions against 0.1.19, native:** start of a runtime (1.84 / 2.44×), direct runs (1.18 / 1.46×), a request through a runtime in a long-running process (1.20×), p95 of a simple request in a long-running process (1.96 → 2.96 ms), peak RSS.

**Risks:** see the audit. Nothing is pushed, so CI has not run on GitHub. Tests with a time limit fail now and then on a loaded machine and pass alone.

**Questions to the maintainer:** none that stops the work. For the release: how to publish (proposal: 0.1.19 stays `latest`, the Rust version goes to `next`), the size of the Edge build (about 10 MB compressed), hosts without WebAssembly.

## History of the plan until 2026-12-28

| Step | Content | State |
|---|---|---|
| 0–4 | One lane, less TypeScript, speed of the agent and team loop, final benchmark | done with int59 on 2026-12-25 |
| 5 | int60: equal behaviour found by reviews, see [callback-parity.md](callback-parity.md) | done in the batches up63 to up69 |
| 6 | int61: comparison of the whole SDK with the published 0.1.19 for users who upgrade. The fixes are in the tree. Checks on the release build, the upgrade guide and the final gate belong to phase 5 now | moved to phase 5 |
| C1 | CI builds the Rust artifacts once, each feature compiles alone, benchmark of whole requests | done on 2026-12-29 |
| G1–G4 | Network, events, hooks, tools, observation, model calls and direct runs out of `js_glue`, see [js-glue-plan.md](js-glue-plan.md) | done on 2026-12-29 |

## Quiet smoke of int59 (2026-12-25)

Median of 3 gate loops on a quiet machine, against int32y. "Steady" runs 40 rounds. "With warm-up" runs 7 rounds, so about half of its samples are taken while V8 still compiles the code.

| Workload | Native steady | WASM steady | Native with warm-up | WASM with warm-up | Native vs int58 | WASM vs int58 |
|---|---:|---:|---:|---:|---:|---:|
| agent-3x4 | 1.37× | 1.35× | 1.39× | 1.51× | 0.97× | 0.98× |
| agent-8x12 | 1.31× | 1.33× | 1.35× | 1.34× | 0.96× | 0.96× |
| team-3 | 1.40× | 1.39× | 1.44× | 1.34× | 0.97× | 0.98× |
| program-4 | 1.34× | 1.34× | 1.35× | 1.34× | 0.97× | 1.00× |
| tool-dispatch | 0.77× | 0.82× | 0.74× | 0.88× | 1.01× | 1.03× |
| history-128 | 1.44× | 1.56× | 1.90× | 1.61× | 1.00× | 0.97× |
| embedMany | 0.77× | 0.83× | 0.77× | 0.87× | 1.01× | 1.03× |
| append-128 | 0.77× | 0.93× | 0.74× | 0.91× | 0.92× | 0.96× |
| batch-2048 | 0.95× | 0.95× | 0.92× | 0.94× | 0.99× | 0.98× |
| stream-2000 | 1.41× | 1.22× | 1.40× | 1.22× | 0.98× | 0.98× |

- **Acceptance** (agent-3x4 and team-3 ≤1.5× int32y, others ≤2.0×) is checked on the steady numbers.
- **Warm-up:** agent-3x4 on WASM is slower at the start of a process (1.51× here). After that it is 1.35×. More of the loop is WASM code than in int32y, and V8 has to compile it.
- **All other workloads:** [final-benchmark.md](final-benchmark.md).

## Gate int59 (2026-12-25)

| Part | Result |
|---|---|
| Checks of the repository's CI | 28/28: lint, type checks of every package, import graph, boundaries, docs, supply chain, bindings, package tests, Clippy for each WASM feature |
| Release steps | 20/20: fmt, clippy, wasm-clippy, artifacts, workspace, cli, tsc, boundaries, generated, generated-logic, api, wire and companion bindings, native, WASM and default suites (8,334 tests each), edge, node, cargo tests (966), deny |
| Packed | 28/28 |
| Live (gpt-6-luna, text-embedding-3-small) | 63 passed, 1 failed, 3 skipped (document-input needs a PDF fixture). The failed test needs the model to write a marker in capitals, and the model wrote it as normal text. As the rules ask, the file ran 3 more times and passed each time |

This is the third start of the gate. The first two stopped in the CI checks and the release steps, see [Decisions](#decisions).

## Held work

| Work | Where | Why it is held |
|---|---|---|
| opt-3 (slot cache, typed state, shared entries in run_effects/engine) | codex/perf-arch/m5b-opt-3-wip.bundle | Not merged. int54 reached the step 2 target without it; kept for reference |
| runtime-9 + opt-2 (session engine conversion, call-site histogram) | codex/perf-runtime/m5b-opt-2-blocked.bundle, `0f10d70d` | Up to 2.05× int32y on native team-3. Only its retention fix goes into step 1 |
| opt-1 items 2 and 3 (no hashing of static keys, arena pages) | codex/perf-wire, `fc45610e` | Not merged. int54 reached the same goal another way (string references, one table for static names); kept for reference |

## Decisions

- 2026-12-30: 0.1.19 ends a stream with a timeout when the reader pauses longer than the idle limit, even if the provider has already finished. TypeScript users can see this, so it stays, and Rust applications get the same rule. The documentation of the limit says so.
- 2026-12-29: the maintainer put six findings before more migration (token accounting, CI, streaming, a team in Rust, performance evidence, documents) and reduced the work to one Codex lane. The removal of obsolete `js_glue`, logins, the journal, MCP and skills wait.
- 2026-12-28: the maintainer changed the goal. The Rust core has to work without JavaScript, the TypeScript SDK becomes one binding, and the number of TypeScript lines is no measure any more. Stage G4 was told to close at a consistent point. The prepared stages for the rest of `js_glue` are paused and will be written again as vertical slices. See [rust-core-first.md](../plans/rust-core-first.md).
- 2026-12-28: the maintainer asked for a commit after every part that works.
- 2026-12-25: the decision of 2026-12-24 to accept five rows without a margin is withdrawn. int59 makes these rows faster instead (fewer calls between Rust and the JS host).
- 2026-12-25: the gate builds the seven small WASM packages in two lanes, each with its own cargo target directory. The maintainer asked for a shorter gate. The files are the same as with one lane.
- 2026-12-25: the reviewer stopped the first gate of int59, because a script had found options that Rust did not read (methods of a class) and events that a team sent twice. The fixes were worth another gate: an application gets no error in these cases. The second gate stopped at a format check, and review 22 came in at the same time, so its four fixes went in before the third gate.
- 2026-12-25: after `team.cancel` or the deadline of a message run, a worker is shown as `failed` and its last result is gone. TypeScript keeps both. The reviewer left this as a known difference. It is in [callback-parity.md](callback-parity.md#teams).
- 2026-12-25: the reviewer changed five check rules together with int58. They are listed with their reasons in [progress.md](progress.md). None of them hides a decision in TypeScript, and the debt allowlist did not change.
- 2026-12-24: the maintainer accepted the 12 callback cases with another outcome (11 of a session, 1 of a team worker) as known differences and asked to run gate int56 without a fix for them. They are listed in [callback-parity.md](callback-parity.md#another-outcome). The decision covers only these 12. It reached the reviewer through a second Claude session of the maintainer.
- 2026-12-27: the maintainer hands all implementation to the Codex lane (`gpt-6.3-astra`, `xhigh`). The reviewer writes no code any more: it assigns, reviews, runs the suites and the gate, and commits locally. This replaces the rule of 2026-12-24 that the reviewer codes until 75% of its 5-hour quota is used.
- 2026-12-23: a one-pass reader of caller data in an allowlisted module is accepted when Rust supplies the limits and the facts that end the pass, and turns the facts into the verdict or the error. The rule is in WORKFLOW.md § D2. Without it, bounded JSON, tool schemas and large MCP catalogs take 2.3–5.7× int32y.
- 2026-12-23: the first try of gate int55 was stopped after 5 minutes, because an independent review of the step 4 code found real differences. The gate above ran on the corrected code.
- 2026-12-24: the reviewer accepted, on its own judgment, five rows of int55 without a margin against the 2.0× limit: 1,000 sessions opened at once (WASM 2.00×), 100 concurrent agents (WASM 1.86–1.98×), schema-16 on native (1.92×, or 2.01–2.02× in a second script), compaction on native (1.98×) and turns-24 on native (1.90–1.94×). Where a series of runs is above 2.0×, the excess is below 3%, and a fix would need another full gate. Withdrawn on 2026-12-25, see above.
- 2026-12-23: steps 2 and 3 were integrated as one candidate with one gate and one commit (int54).
- 2026-12-23: the reviewer accepted history-128 at 1.64× (native) and 1.87× (WASM) of int53. It is above the 1.15× limit against the previous integration, but only by microseconds per call, and it stays within 2.0× int32y.
- 2026-12-23: the raw crossing count of agent-3x4 rose (native 9,340 → about 10,400), because one expensive named read became two cheap calls. Its time fell by a quarter. The crossing rule is therefore recorded as not met on the count, and time decided.
- 2026-12-23: the smoke runs 40 rounds to measure the steady state. The 7-round numbers, which include warm-up, are always reported next to it.
- 2026-12-22: the maintainer accepted 1.157× int50 on WASM tool-dispatch and program-4 for int33h only. Not used: `a63e6747` is within the limit.
- 2026-12-22: the reviewer decides narrow misses and other small questions, records them here and reports them. Only large plan changes go to the maintainer.
- 2026-12-22: the reviewer also writes code, on files that the Codex lane does not own, until half of its 5-hour quota is used. After that it only coordinates until the next quota window.
- 2026-12-22: one lane, in sequence. Debt is the primary metric. The plan replaces the three parallel lanes.
- 2026-12-21, option B: crossing ceilings are warnings; time is the blocking limit (≤2.0× int32y, ≤1.15× the previous integration).
- 2026-12-20, direction B: Rust drives live JS handles on cold paths.

## Needs redesign (stop-loss reached; reopen only with an approved design note)

- Provider/adapter setup speed (M2 / M2R-1): four attempts. Not part of the current plan.
- program-4 setup cost: repeated attempts without reaching the class target. Not part of the current plan.
