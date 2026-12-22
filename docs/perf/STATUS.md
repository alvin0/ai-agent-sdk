# Migration status

Updated at each integration. Rules: [WORKFLOW.md](WORKFLOW.md). Log: [progress.md](progress.md).

## Current base (2026-12-22)

| | |
|---|---|
| Last committed integration | int53 = int33h plus the history and model-stream fix `a63e6747` (core TS 6,451, debt 1,984), on top of int50 `632be638` |
| Next candidate | step 2 (agent/team loop) and the step 3 batches d1–d3 (debt 1,626 in a worktree, not integrated); see the plan below |
| Debt (primary) | **1,984** (int50: 2,677). Target: ≤571. The fix added 111 lines of row and delta readers in TypeScript; step 3 reviews them. |
| Handwritten core TS (secondary) | 6,451 (int50: 8,202; int32y: 11,976) |
| Core ABI | 981 (int33h) |

## Plan: one lane, in sequence

| Step | Content | State |
|---|---|---|
| 0 | Stop the parallel lanes. opt-3 kept as a WIP bundle; runtime-10 cancelled; opt-1c reduced to the template-clone record and the helper packaging | done |
| 1 | Close int33h: opt-1c, the abandoned-run retention fix (runtime-10a), 20 s timeouts for tests that only fail under load, quiet smoke, full gate, local commit | done: gate int53 |
| 2 | Speed up the agent/team loop, at most 2 days. Stop point after 1 day if agent-3x4 crossings are not down 35% | |
| 3 | Convert the remaining debt in batches of 300–400 lines, until debt ≤571 ([classification](slices/step3-classification.md)) | the reviewer started on files that step 2 does not own |
| 4 | Final benchmarks, documentation, clean-up | |

## Quiet smoke of int53 (2026-12-23)

Median of 3 loops on the committed tree, quiet machine, before the gate. The gate's own loops run after the commit; their numbers go in the next update.

| Workload | Native vs int32y | WASM vs int32y | Native vs int50 | WASM vs int50 |
|---|---:|---:|---:|---:|
| agent-3x4 | 1.75× | 1.66× | 1.02× | 1.05× |
| team-3 | 1.92× | 1.65× | 1.04× | 1.14× |
| program-4 | 1.69× | 1.40× | 1.06× | 1.13× |
| tool-dispatch | 1.00× | 1.01× | 1.03× | 1.13× |
| history-128 | 0.88× | 1.14× | 1.05× | 0.98× |
| embedMany | 0.94× | 1.01× | 1.02× | 1.08× |
| append-128 | 1.21× | 1.13× | 1.04× | 1.09× |
| batch-2048 | 0.97× | 0.98× | 0.97× | 0.98× |
| stream-2000 | 1.72× | 1.34× | 1.07× | 1.13× |

- Everything is within 1.15× of int50 and 2.0× of int32y. The 1.157× exception accepted for int33h is no longer needed.
- **Regression found by the gate:** the first run of int53 (int33h) failed `suite-default` on two real slowdowns. Reading a history of many rows and a model stream of many deltas cost several crossings for each row or delta. `a63e6747` reads rows, blocks and deltas in one crossing. The test timeouts did not change.
- **New smoke workloads:** append-128, batch-2048 and stream-2000 cover those loops.
- **Outside the smoke set (busy machine, native vs int32y):** small-row append-128 3.88×, schema-16 3.19×, turns-24 2.64×. These exceed 2.0× and are added to the targets of steps 2 and 4.
- int33g passed every functional step of gate int52: release steps, packed 28/28, live 63/64. The one live failure was the marker assertion; rerunning that file three times passed 3/3, 36/36 tests each, so live counts as passed.

## Gate int53 (2026-12-23)

| Part | Result |
|---|---|
| Release steps | 19/19: fmt, clippy, wasm-clippy, artifacts, workspace, cli, tsc, boundaries, generated, api, wire and companion bindings, native, WASM and default suites, edge, node, cargo tests, deny |
| Packed | 28/28 |
| Live (gpt-6-luna, text-embedding-3-small) | 64 passed, 3 skipped (document-input needs a PDF fixture) |

## Held work

| Work | Where | Why it is held |
|---|---|---|
| opt-3 (slot cache, typed state, shared entries in run_effects/engine) | codex/perf-arch/m5b-opt-3-wip.bundle | WIP; input for step 2 |
| runtime-9 + opt-2 (session engine conversion, call-site histogram) | codex/perf-runtime/m5b-opt-2-blocked.bundle, `0f10d70d` | Up to 2.05× int32y on native team-3. Only its retention fix goes into step 1 |
| opt-1 items 2 and 3 (no hashing of static keys, arena pages) | codex/perf-wire, `fc45610e` | Moved to step 2 |

## Decisions

- 2026-12-22: the maintainer accepted 1.157× int50 on WASM tool-dispatch and program-4 for int33h only. Not used: `a63e6747` is within the limit.
- 2026-12-22: the reviewer decides narrow misses and other small questions, records them here and reports them. Only large plan changes go to the maintainer.
- 2026-12-22: the reviewer also writes code, on files that the Codex lane does not own, until half of its 5-hour quota is used. After that it only coordinates until the next quota window.
- 2026-12-22: one lane, in sequence. Debt is the primary metric. The plan replaces the three parallel lanes.
- 2026-12-21, option B: crossing ceilings are warnings; time is the blocking limit (≤2.0× int32y, ≤1.15× the previous integration).
- 2026-12-20, direction B: Rust drives live JS handles on cold paths.

## Needs redesign (stop-loss reached; reopen only with an approved design note)

- Provider/adapter setup speed (M2 / M2R-1): four attempts. Not part of the current plan.
- program-4 setup cost: repeated attempts without reaching the class target. Not part of the current plan.
