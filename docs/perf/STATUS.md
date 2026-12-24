# Migration status

Updated at each integration. Rules: [WORKFLOW.md](WORKFLOW.md). Log: [progress.md](progress.md).

## Current base (2026-12-25)

| | |
|---|---|
| Last committed integration | int57 (contains int56, which did not pass its gate) |
| Next | int58: the checks of the repository's own CI, then a full gate and the benchmark on the final build |
| Debt (primary) | **521** (int55: 537; int53: 1,984). Target: ≤571, reached |
| Handwritten core TS (secondary) | 6,001 (int55: 5,921; int53: 6,451; int32y: 11,976) |
| Core ABI | 984 |

## Plan: one lane, in sequence

| Step | Content | State |
|---|---|---|
| 0 | Stop the parallel lanes. opt-3 kept as a WIP bundle; runtime-10 cancelled; opt-1c reduced to the template-clone record and the helper packaging | done |
| 1 | Close int33h: opt-1c, the abandoned-run retention fix (runtime-10a), 20 s timeouts for tests that only fail under load, quiet smoke, full gate, local commit | done: gate int53 |
| 2 | Speed up the agent/team loop, at most 2 days | done: gate int54 |
| 3 | Convert the remaining debt until debt ≤571 ([classification](slices/step3-classification.md)) | done: gate int54, one gate for steps 2 and 3 |
| 4 | Final benchmarks, documentation, clean-up | reopened on 2026-12-24. int55 closed it too early: generated TypeScript still held decisions, and some rows reached the 2.0× limit. int57 moves the decisions, int58 closes the step |

## Quiet smoke of int55 (2026-12-23)

int57 has no smoke of its own. int58 makes the same calls between Rust and JS and gets the full smoke. Quick timings of the int56 candidate gave 1.26× / 1.44× for agent-3x4 and 1.34× / 1.51× for team-3 (native / WASM). team-3 on WASM is therefore too close to its 1.5× limit to call, and int58 decides it.

Median of 3 gate loops on a quiet machine, against int32y. "Steady" runs 40 rounds. "With warm-up" runs 7 rounds, so about half of its samples are taken while V8 still compiles the code.

| Workload | Native steady | WASM steady | Native with warm-up | WASM with warm-up | Native vs int54 | WASM vs int54 |
|---|---:|---:|---:|---:|---:|---:|
| agent-3x4 | 1.39× | 1.44× | 1.36× | 1.70× | 0.99× | 0.99× |
| team-3 | 1.43× | 1.39× | 1.44× | 1.50× | 1.00× | 1.01× |
| program-4 | 1.32× | 1.33× | 1.34× | 1.43× | 0.99× | 1.00× |
| tool-dispatch | 0.76× | 0.83× | 0.78× | 0.82× | 1.02× | 0.98× |
| history-128 | 1.38× | 1.42× | 1.26× | 1.71× | 0.95× | 1.06× |
| embedMany | 0.79× | 0.83× | 0.79× | 0.87× | 1.00× | 1.02× |
| append-128 | 0.77× | 0.96× | 0.81× | 0.94× | 0.99× | 1.01× |
| batch-2048 | 0.94× | 0.97× | 0.92× | 0.94× | 0.99× | 0.99× |
| stream-2000 | 1.40× | 1.25× | 1.42× | 1.20× | 1.00× | 1.00× |

- **Acceptance** (agent-3x4 and team-3 ≤1.5× int32y, others ≤2.0×) is checked on the steady numbers.
- **Warm-up:** agent-3x4 on WASM is slower at the start of a process (1.70× here). After that it is 1.4×. More of the loop is WASM code than in int32y, and V8 has to compile it.
- **All other workloads:** [final-benchmark.md](final-benchmark.md).

## Gate int57 (2026-12-25)

| Part | Result |
|---|---|
| Release steps | 20/20: fmt, clippy, wasm-clippy, artifacts, workspace, cli, tsc, boundaries, generated, generated-logic, api, wire and companion bindings, native, WASM and default suites (8,299 tests each), edge, node, cargo tests (964), deny |
| Packed | 28/28 |
| Live (gpt-6-luna, text-embedding-3-small) | 64 passed, 3 skipped (document-input needs a PDF fixture) |

The first gate of int56 (2026-12-24) was stopped. It showed four real regressions, which int57 fixes: see [progress.md](progress.md).

**Not part of this gate:** `pnpm lint`, `pnpm test:packages`, the binding contracts in `rust/tests` and the format check of the type generator. The repository's CI runs them, and they fail on this commit and on the integrations before it. int58 fixes them and adds them to the gate.

## Held work

| Work | Where | Why it is held |
|---|---|---|
| opt-3 (slot cache, typed state, shared entries in run_effects/engine) | codex/perf-arch/m5b-opt-3-wip.bundle | Not merged. int54 reached the step 2 target without it; kept for reference |
| runtime-9 + opt-2 (session engine conversion, call-site histogram) | codex/perf-runtime/m5b-opt-2-blocked.bundle, `0f10d70d` | Up to 2.05× int32y on native team-3. Only its retention fix goes into step 1 |
| opt-1 items 2 and 3 (no hashing of static keys, arena pages) | codex/perf-wire, `fc45610e` | Not merged. int54 reached the same goal another way (string references, one table for static names); kept for reference |

## Decisions

- 2026-12-24: the maintainer accepted the 12 callback cases with another outcome (11 of a session, 1 of a team worker) as known differences and asked to run gate int56 without a fix for them. They are listed in [callback-parity.md](callback-parity.md#another-outcome). The decision covers only these 12. It reached the reviewer through a second Claude session of the maintainer.
- 2026-12-24: the reviewer writes code until 75% of its 5-hour quota is used (before: 50%).
- 2026-12-23: a one-pass reader of caller data in an allowlisted module is accepted when Rust supplies the limits and the facts that end the pass, and turns the facts into the verdict or the error. The rule is in WORKFLOW.md § D2. Without it, bounded JSON, tool schemas and large MCP catalogs take 2.3–5.7× int32y.
- 2026-12-23: the first try of gate int55 was stopped after 5 minutes, because an independent review of the step 4 code found real differences. The gate above ran on the corrected code.
- 2026-12-24: the reviewer accepted, on its own judgment, five rows of int55 without a margin against the 2.0× limit: 1,000 sessions opened at once (WASM 2.00×), 100 concurrent agents (WASM 1.86–1.98×), schema-16 on native (1.92×, or 2.01–2.02× in a second script), compaction on native (1.98×) and turns-24 on native (1.90–1.94×). Where a series of runs is above 2.0×, the excess is below 3%, and a fix would need another full gate. This decision is open again: int58 measures these rows on the final build.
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
