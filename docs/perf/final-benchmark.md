# Final benchmark: int59 against the original TypeScript and int32y

Measured on 2026-12-25 on a quiet machine with Node 24.13.0, on the build that passed gate int59 (`fea0ddfc`). "TS" is the published TypeScript at `65bdc1d`. "int32y" (`223ad99f`) is the reference of the migration goal.

- **vs TS** is TS time divided by the new time. Above 1 is faster.
- **vs int32y** is the new time divided by int32y time. Below 1 is faster.
- **✗** marks a value outside the class target in [WORKFLOW.md § D3](WORKFLOW.md#d3--performance). That table is a reference. It does not block the migration.

## Goal

| Condition | Result |
|---|---|
| Debt ≤571 lines | **566** |
| agent-3x4 ≤1.5× int32y (quiet smoke) | native **1.37×**, WASM **1.35×** |
| team-3 ≤1.5× int32y (quiet smoke) | native **1.40×**, WASM **1.39×** |
| Every other workload ≤2.0× int32y | met. The highest row is 100 concurrent agents on WASM, see [What is left](#what-is-left) |
| CI checks, release gate, packed gate | 28/28, 20/20, 28/28 |
| Live suite | 63 passed, 3 skipped. One test failed on the wording of the model, and passed in 3 of 3 repeats |
| Same behavior on npm, Cargo and Edge (D1) | the native, WASM, Edge, Node and Cargo suites pass. Native and WASM agree in 20,391 generated cases of callbacks, options and option pairs. [callback-parity.md](callback-parity.md) lists the known differences from TypeScript |

The calls between Rust and JS fall again: agent-3x4 needs 7,969 on native and 5,026 on WASM (int58: 9,266 and 5,866), team-3 needs 9,333 and 6,072 (10,502 and 6,769).

**Rows that were above 2.0× in int58**, or close to it. All are medians, on the same scripts:

| Row | int58 native | int58 WASM | int59 native | int59 WASM |
|---|---:|---:|---:|---:|
| turns-24 (one session, 24 turns) | up to 2.04× | — | 1.71–1.75× | 1.50–1.58× |
| 1,000 sessions opened at once | — | up to 2.05× | 1.65–1.73× | 1.76–1.87× |
| 100 concurrent agents | — | up to 2.05× | 1.46–1.66× | 1.88–1.97× |
| Compact 10,000 entries | up to 2.01× | — | 0.78–0.82× | 1.06–1.11× |
| Single appends | up to 2.04× | — | 0.77–1.44× | 0.93–1.32× |
| schema-16 | up to 1.87× | — | 1.42–1.52× | 1.38–1.50× |

## Core workloads

Steady state: 40 warm-up runs, then 15 rounds. The int32y columns come from runs of both hosts in one process, in both orders, 8 runs per backend.

| Workload | TS ms | Native ms | WASM ms | Native vs TS | WASM vs TS | Native vs int32y | WASM vs int32y |
|---|---:|---:|---:|---:|---:|---:|---:|
| agent-3x4 (inherits `resolveModel`) | 16.3 | 5.37 | 6.86 | 3.04× | 2.38× | 1.36× | 1.39× |
| agent-stream-3x4 | 16.1 | 7.22 | 8.50 | 2.23× ✗ | 1.90× | 1.37× | 1.37× |
| agent-8x12 | 92.0 | 18.4 | 20.8 | 4.99× | 4.43× | 1.31× | 1.37× |
| history-128 | 0.0169 | 0.0149 | 0.0229 | 1.13× ✗ | 0.74× ✗ | 1.60× | 1.62× |
| history-4096 | 4.54 | 0.7940 | 0.6213 | 5.72× | 7.31× | 1.11× | 1.40× |
| schema-16 | 0.0192 | 0.0281 | 0.0254 | 0.68× ✗ | 0.75× ✗ | 1.42× | 1.38× |
| schema-768 | 0.3171 | 0.3378 | 0.3203 | 0.94× ✗ | 0.99× ✗ | 1.04× | 1.03× |
| team-3 | 12.8 | 6.00 | 6.45 | 2.13× ✗ | 1.98× | 1.38× | 1.40× |
| team-3-factory | 12.6 | 6.10 | 6.16 | 2.06× ✗ | 2.04× | 1.42× | 1.37× |
| program-4 | 4.56 | 4.73 | 5.01 | 0.96× ✗ | 0.91× ✗ | 1.40× | 1.36× |
| team-12 | 35.5 | 11.0 | 10.8 | 3.22× | 3.28× | 1.53× | 1.41× |

**Correction, 2026-12-29.** The 3.04× result applies to the P1 adapter that inherits `ModelAdapter.resolveModel`. One session runs three times with four tool calls per run. In a repeat on int59, native took **5.245 ms** with the inherited method and **11.605 ms** with an override that only forwarded to `super.resolveModel`. The override sends all six model calls through the general registry path. Metadata and output were identical. The corresponding npm 0.1.19 medians were 15.701 and 15.636 ms. The [product benchmark](../../scripts/perf/product/README.md) keeps both cases as `session-3x4` and `session-3x4-resolver`.

## Stress

| Stress case | Unit | TS | Native | WASM | Native vs int32y | WASM vs int32y |
|---|---|---:|---:|---:|---:|---:|
| 100 concurrent agents | turns/s | 460 | 950 | 394 | 1.52× | 1.97× |
| 1,000 sessions opened at once, one turn each | ms | — | — | — | 1.73× | 1.87× |
| 100 concurrent agents, 11 alternating runs | ms | — | — | — | 1.66× | 1.89× |
| 1,000 sessions held at once | peak RSS MiB | 290 | 193 | 212 | 1.03× | 1.03× |
| 10,000 single appends | ms | 144 | 101 | 116 | 1.32× | 1.32× |
| Project 10,000 entries | ms | 5.18 | 3.82 | 3.53 | 1.12× | 1.30× |
| Compact 10,000 entries | ms | 193 | 80.4 | 168 | 0.82× | 1.11× |
| Tool loop, 1,000 calls | ms | 609 | 174 | 365 | 1.60× | 1.56× |
| 20 MiB stream | ms | 1194 | 681 | 1281 | 1.10× | 1.18× |
| 20 MiB stream | peak RSS MiB | 352 | 298 | 312 | 1.09× | 1.02× |
| 20 MiB stream | peak linear MiB | — | — | 62.3 | — | — |

## Setup and first use

Five fresh processes per backend for the int32y columns, three for TS.

| Setup and first use | TS ms | Native ms | WASM ms | Native / TS time | WASM / TS time | Native vs int32y | WASM vs int32y |
|---|---:|---:|---:|---:|---:|---:|---:|
| defineAgent, first use | 0.9343 | 0.7252 | 1.66 | 0.78× | 1.77× | 0.94× | 1.17× |
| First session: open, run, close | 24.3 | 10.7 | 62.9 | 0.44× | 2.59× ✗ | 0.99× | 1.39× |
| First turn with definition and registry | 25.8 | 12.5 | 72.6 | 0.48× | 2.81× ✗ | 0.98× | 1.42× |
| Import, install and first turn | 232 | 91.7 | 237 | 0.40× | 1.02× | 0.94× | 1.09× |
| appendBatch, 10,000 entries | 147 | 147 | 152 | 1.00× | 1.03× | 0.91× | 0.93× |
| Provider setup P4 | 0.2458 | 0.4097 | 0.7066 | 1.67× ✗ | 2.87× ✗ | 0.88× | 1.04× |
| Provider body P4 | 242 | 441 | 675 | 1.82× ✗ | 2.79× ✗ | 0.86× | 1.00× |
| Provider setup P23 | 0.1858 | 0.4273 | 0.4616 | 2.30× ✗ | 2.48× ✗ | 1.06× | 1.01× |
| Provider body P23 | 566 | 1062 | 1156 | 1.88× ✗ | 2.04× ✗ | 0.91× | 0.97× |
| Provider setup P41 | 0.1288 | 0.4221 | 0.4700 | 3.28× ✗ | 3.65× ✗ | 0.83× | 1.02× |
| Provider body P41 | 141 | 466 | 529 | 3.31× ✗ | 3.75× ✗ | 0.85× | 1.01× |

## Wire protocols, JSON and companion packages

| Wire and companion packages | TS ms | Native ms | WASM ms | Native vs TS | WASM vs TS | Native vs int32y | WASM vs int32y |
|---|---:|---:|---:|---:|---:|---:|---:|
| sse-typical | 1.38 | 1.49 | 1.58 | 0.93× | 0.88× | 1.15× | 1.36× |
| stream-typical | 4.32 | 2.55 | 2.82 | 1.69× | 1.53× | 0.93× | 0.93× |
| request-typical | 0.1312 | 0.0483 | 0.0486 | 2.71× | 2.70× | 0.71× | 1.21× |
| request-frozen-typical | 0.1281 | 0.0413 | 0.0422 | 3.10× | 3.04× | 0.64× | 1.17× |
| request-cold-typical | 0.0637 | 0.0587 | 0.0686 | 1.09× | 0.93× | 0.62× | 0.70× |
| request-body-typical | 0.3372 | 0.1404 | 0.1448 | 2.40× | 2.33× | 1.00× | 0.67× |
| request-body-frozen-typical | 0.4160 | 0.1373 | 0.1383 | 3.03× | 3.01× | 0.97× | 0.90× |
| request-body-cold-typical | 0.4816 | 0.2585 | 0.2841 | 1.86× | 1.69× | 0.57× | 0.89× |
| request-session-typical | 12.7 | 11.1 | 14.0 | 1.15× | 0.90× | 1.16× | 1.23× |
| embedMany-typical | 3.52 | 13.0 | 10.3 | 0.27× | 0.34× | 0.83× | 0.97× |
| json-typical | 4.52 | 23.0 | 14.5 | 0.20× | 0.31× | 0.68× | 0.91× |
| bounded-json-typical | 0.2708 | 0.1704 | 0.1737 | 1.59× | 1.56× | 0.95× | 0.98× |
| sse-stress | 4.90 | 5.05 | 4.74 | 0.97× | 1.03× | 0.94× | 1.05× |
| stream-stress | 20.1 | 10.4 | 12.0 | 1.93× | 1.68× | 0.91× | 1.00× |
| request-stress | 0.4130 | 0.1805 | 0.1822 | 2.29× | 2.27× | 0.74× | 0.77× |
| request-frozen-stress | 0.3969 | 0.1725 | 0.1788 | 2.30× | 2.22× | 1.08× | 1.06× |
| request-cold-stress | 0.4059 | 0.2280 | 0.2721 | 1.78× | 1.49× | 0.94× | 1.04× |
| request-body-stress | 2.06 | 0.9694 | 0.9502 | 2.13× | 2.17× | 1.05× | 1.00× |
| request-body-frozen-stress | 2.71 | 1.00 | 0.9977 | 2.71× | 2.72× | 1.02× | 1.05× |
| request-body-cold-stress | 3.17 | 1.86 | 1.87 | 1.71× | 1.69× | 0.95× | 0.99× |
| request-session-stress | 33.5 | 20.5 | 24.4 | 1.63× | 1.37× | 1.07× | 1.07× |
| embedMany-stress | 35.7 | 168 | 111 | 0.21× | 0.32× | 0.78× | 0.96× |
| json-stress | 106 | 406 | 258 | 0.26× | 0.41× | 0.81× | 0.89× |
| bounded-json-stress | 3.65 | 2.12 | 1.94 | 1.72× | 1.88× | 1.08× | 0.95× |
| sandbox-policy/8 | 0.5325 | 0.0717 | 0.0658 | 7.43× | 8.09× | 0.96× | 0.98× |
| sandbox-policy-cold/8 | 0.5435 | 0.2118 | 0.3180 | 2.57× | 1.71× | 1.06× | 1.02× |
| sandbox-policy/256 | 29.8 | 0.2473 | 0.2274 | 120.53× | 131.12× | 1.19× | 1.40× |
| sandbox-policy-cold/256 | 30.7 | 4.24 | 5.31 | 7.24× | 5.78× | 1.02× | 0.99× |
| mcp-catalog-calls/12 | 1.58 | 2.16 | 2.64 | 0.73× | 0.60× | 1.24× | 1.43× |
| mcp-catalog-calls-cold/12 | 1.20 | 1.92 | 2.38 | 0.62× | 0.50× | 1.25× | 1.33× |
| mcp-catalog-calls/160 | 7.59 | 11.0 | 12.6 | 0.69× | 0.60× | 1.60× | 1.61× |
| mcp-catalog-calls-cold/160 | 6.86 | 10.5 | 11.2 | 0.65× | 0.61× | 1.57× | 1.55× |
| a2a-request/4 | 0.3605 | 0.2937 | 0.4315 | 1.23× | 0.84× | 1.04× | 1.14× |
| a2a-stream/4 | 0.9878 | 2.70 | 2.69 | 0.37× | 0.37× | 0.86× | 0.92× |
| a2a-request/96 | 1.68 | 1.57 | 1.88 | 1.07× | 0.89× | 0.97× | 1.01× |
| a2a-stream/96 | 14.5 | 49.9 | 41.2 | 0.29× | 0.35× | 0.83× | 0.96× |
| journal-write/16 | 4.99 | 2.70 | 2.96 | 1.85× | 1.69× | 0.96× | 0.99× |
| journal-write/256 | 69.9 | 16.2 | 20.2 | 4.31× | 3.46× | 0.97× | 1.01× |
| quickjs-program/2 | 74.6 | 83.7 | 83.0 | 0.89× | 0.90× | 1.01× | 1.02× |
| quickjs-program/32 | 81.4 | 91.2 | 87.6 | 0.89× | 0.93× | 0.97× | 0.93× |

## Soak

One hour, 100,000 turns per backend. Each number is the median of ten samples: turns 20,000–29,000 and 91,000–100,000. The slopes are fitted from turn 20,000 on.

| Backend | JS heap, start → end MiB | Heap slope, KiB per 1,000 turns | RSS, start → end MiB | RSS slope, KiB per 1,000 turns | WASM memory MiB |
|---|---:|---:|---:|---:|---:|
| TypeScript | 12.4 → 12.5 | −0.8 | 245 → 246 | 12.1 | — |
| Native | 12.9 → 12.9 | 1.1 | 239 → 240 | 13.8 | — |
| WASM | 11.0 → 11.0 | 1.1 | 283 → 284 | 6.2 | 2.19 → 2.19 |

No backend shows a leak: the heap and the RSS stay level for 80,000 turns, and WASM memory does not grow. Other work ran on the machine during this hour, so its times are not used.

## What is left

**The row with the smallest margin** is 100 concurrent agents on WASM. The run lasts about 0.2 s in a new process, so V8 still compiles the code while it runs. In int59 V8 optimizes 65 functions during this time, in int32y 48, and the functions are larger. Without this step the row takes 156 ms instead of 225 ms. After the start of the process an agent run is at 1.35× int32y. Five series of 5 to 61 alternating runs have medians of 1.88–1.97×, and the longest one gives 1.91×. A single run can still reach 2.06×.

A trial shows a way to more margin: three dispatch functions of the glue contain the code of everything they call, up to 54 KB in one function. When they call their targets through a function pointer instead, this row falls from 1.88× to 1.69×, and 1,000 sessions opened at once from 1.76× to 1.69×. The change is on the local branch `int60-dispatch`. It is not part of int59, because it needs its own gate.

**Slower than the published TypeScript.**

- JSON through the wire codecs (0.2–0.4×), embedMany (0.2–0.3×), the A2A stream (0.3–0.4×) and MCP catalogs (0.5–0.7×). Except for MCP, they are as fast as int32y or faster.
- Provider setup and bodies take 1.7–3.8× the TS time. The speed equals int32y.
- program-4 (0.96× native, 0.91× WASM), history-128 on WASM and schema-16 (microseconds per call), QuickJS programs (0.9×).
- WASM first session and first turn take 2.6–2.8× the TS time, 39–47 ms more, once per process. See [arch17-setup-profile.md](arch17-setup-profile.md).
- WASM runs 100 concurrent agents at 0.86× the TS throughput. Native runs them at 2.1×.
- Native agent-stream-3x4 and team-3 are 2.1–2.2× as fast as TS. The class target is 3×. agent-3x4 reaches it.

**Warm-up.** agent-3x4 on WASM is at 1.51× int32y while a process starts, and at 1.35× after that.

**Not attempted.** The 1.25× mark against int32y for agent-3x4 and team-3.

**TypeScript that is left.** `node scripts/measure-core-debt.mjs --json` lists the 566 lines of debt. Generated TypeScript holds no decisions. The gate step `scripts/check-generated-logic.mjs` checks that.

## How to repeat it

Run each command from the repository root on a quiet machine, after `pnpm rust:artifacts` and `pnpm workspace:build`. The TS baseline must exist at `/tmp/sdk-baseline-65bdc1d`.

| Part | Command |
|---|---|
| Core workloads | `P1_AGENT_ROUNDS=15 P1_AGENT_WARMUPS=40 node scripts/perf/p1-agent-ab.mts` |
| Against another build | `node --expose-gc scripts/perf/p1-agent-ab.mts --host-pair <native or wasm> <archive> <before or after>` |
| Stress, soak | `node scripts/perf/arch16/run.mjs stress`, `node scripts/perf/arch16/run.mjs smoke` |
| Setup and first use | `node --expose-gc --experimental-transform-types scripts/perf/reset-probe.mjs <lane> <group>` |
| Wire, JSON, companions | `node --experimental-transform-types scripts/perf/p2-wire-ab.mts`, `... scripts/perf/p3-boundary-ab.mts` |

The arch16 and probe scripts wait for a grant file in `ARCH16_QUIET_DIR`. [baseline-reset.md](baseline-reset.md) describes the method of each workload.
