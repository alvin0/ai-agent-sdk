# Migration status

Updated at each integration. Rules: [WORKFLOW.md](WORKFLOW.md). Log: [progress.md](progress.md).

## Current base (2026-12-23)

| | |
|---|---|
| Last committed integration | int54 = steps 2 and 3 of the plan, on top of int53 `dad667fd` |
| Next | step 4: full benchmark against the original TypeScript and int32y, documentation, clean-up |
| Debt (primary) | **537** (int53: 1,984). Target: ≤571, reached |
| Handwritten core TS (secondary) | 5,733 (int53: 6,451; int32y: 11,976) |
| Core ABI | 982 |

## Plan: one lane, in sequence

| Step | Content | State |
|---|---|---|
| 0 | Stop the parallel lanes. opt-3 kept as a WIP bundle; runtime-10 cancelled; opt-1c reduced to the template-clone record and the helper packaging | done |
| 1 | Close int33h: opt-1c, the abandoned-run retention fix (runtime-10a), 20 s timeouts for tests that only fail under load, quiet smoke, full gate, local commit | done: gate int53 |
| 2 | Speed up the agent/team loop, at most 2 days | done: gate int54 |
| 3 | Convert the remaining debt until debt ≤571 ([classification](slices/step3-classification.md)) | done: gate int54, one gate for steps 2 and 3 |
| 4 | Final benchmarks, documentation, clean-up | |

## Quiet smoke of int54 (2026-12-23)

Median of 3 gate loops on a quiet machine. "Steady" runs 40 rounds. "With warm-up" runs 7 rounds, so about half of its samples are taken while V8 still compiles the code; int53 was measured that way.

| Workload | Native steady | WASM steady | Native with warm-up | WASM with warm-up | Native vs int53 | WASM vs int53 |
|---|---:|---:|---:|---:|---:|---:|
| agent-3x4 | 1.40× | 1.41× | 1.37× | 1.46× | 0.73× | 0.88× |
| team-3 | 1.42× | 1.40× | 1.38× | 1.49× | 0.78× | 0.85× |
| program-4 | 1.33× | 1.36× | 1.31× | 1.37× | 0.80× | 0.93× |
| tool-dispatch | 0.77× | 0.85× | 0.77× | 0.86× | 0.77× | 0.86× |
| history-128 | 1.44× | 1.41× | 1.36× | 1.63× | 1.64× | 1.87× |
| embedMany | 0.77× | 0.82× | 0.76× | 0.91× | 0.81× | 0.89× |
| append-128 | 0.78× | 0.95× | 0.84× | 0.93× | 0.68× | 0.80× |
| batch-2048 | 0.94× | 0.96× | 0.94× | 0.96× | 0.99× | 1.00× |
| stream-2000 | 1.40× | 1.25× | 1.41× | 1.18× | 0.81× | 0.91× |

- **Acceptance** (agent-3x4 and team-3 ≤1.5× int32y, others ≤2.0×) is checked on the steady numbers.
- **Warm-up:** agent-3x4 on WASM is slower at the start of a process. Single 7-round runs reached 1.66× here, and a separate measurement of the first 36 runs gave 1.6–1.8×. After that it is 1.4×. More of the loop is WASM code than in int32y, and V8 has to compile it.
- **history-128** is slower than int53 (1.64× native, 1.87× WASM, about 10 µs per call) but still faster than the 2.0× limit against int32y. See Decisions.
- **Outside the smoke set (native vs int32y):** schema-16 2.3× (tool arguments that fail validation; V8 captures a longer stack for the user's error) and turns-24 2.0×. Step 4 reports the full set.

## Gate int54 (2026-12-23)

| Part | Result |
|---|---|
| Release steps | 19/19: fmt, clippy, wasm-clippy, artifacts, workspace, cli, tsc, boundaries, generated, api, wire and companion bindings, native, WASM and default suites, edge, node, cargo tests, deny |
| Packed | 28/28 |
| Live (gpt-6-luna, text-embedding-3-small) | 64 passed, 3 skipped (document-input needs a PDF fixture) |

- **First run:** 18/19 release steps. `cargo deny` failed because crates.io withdrew serde 1.0.229, which the SDK pinned exactly. The pin is now 1.0.230, and the release, packed and live parts were all run again on the final tree.

## Held work

| Work | Where | Why it is held |
|---|---|---|
| opt-3 (slot cache, typed state, shared entries in run_effects/engine) | codex/perf-arch/m5b-opt-3-wip.bundle | Not merged. int54 reached the step 2 target without it; kept for reference |
| runtime-9 + opt-2 (session engine conversion, call-site histogram) | codex/perf-runtime/m5b-opt-2-blocked.bundle, `0f10d70d` | Up to 2.05× int32y on native team-3. Only its retention fix goes into step 1 |
| opt-1 items 2 and 3 (no hashing of static keys, arena pages) | codex/perf-wire, `fc45610e` | Not merged. int54 reached the same goal another way (string references, one table for static names); kept for reference |

## Decisions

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
