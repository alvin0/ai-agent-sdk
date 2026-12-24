# Final benchmark: int55 against the original TypeScript and int32y

> **Being replaced (2026-12-25).** These numbers describe int55. int57 changed the build, and int58 measures it again. The text on this page about generated TypeScript and about the goal is out of date: see [STATUS.md](STATUS.md).

Measured on 2026-12-23 and 2026-12-24 on a quiet machine with Node 24.13.0, on the build that passed gate int55. "TS" is the published TypeScript at `65bdc1d`. "int32y" (`223ad99f`) is the reference of the migration goal.

- **vs TS** is TS time divided by the new time. Above 1 is faster.
- **vs int32y** is the new time divided by int32y time. Below 1 is faster.
- **✗** marks a value outside the class target in [WORKFLOW.md § D3](WORKFLOW.md#d3--performance). That table is a reference. It does not block the migration.

## Goal

| Condition | Result |
|---|---|
| Debt ≤571 lines | **537** |
| agent-3x4 ≤1.5× int32y (quiet smoke) | native **1.39×**, WASM **1.44×** |
| team-3 ≤1.5× int32y (quiet smoke) | native **1.43×**, WASM **1.39×** |
| Every other workload ≤2.0× int32y | met, but a few rows have no margin; see [What is left](#what-is-left) |
| Release gate, packed gate, live suite | 19/19, 28/28, 64 passed and 3 skipped |
| Same behavior on npm, Cargo and Edge (D1) | the native, WASM, Edge, Node and Cargo suites pass. Four read-only Codex reviews covered steps 2–4. The differences they proved are fixed or listed in [progress.md](progress.md) |

The tables below come from other scripts than the smoke. The pair benchmark puts team-3 on WASM at 1.51× (median of 8 runs, single runs 1.38–1.61×). The smoke gives 1.39×, and a third script that alternates both builds for 40 rounds gives 1.34× and 1.40×. The smoke is the acceptance measure.

The raw count of calls between Rust and JS in int55 is at or below int54 on every counted workload. agent-3x4 needs 10,966 on native and 6,172 on WASM (int54: 11,290 and 6,424), team-3 needs 12,247 and 7,011 (12,247 and 7,044).

## Core workloads

Steady state: 40 warm-up runs, then 15 rounds. The int32y columns come from runs of both hosts in one process, in both orders.

| Workload | TS ms | Native ms | WASM ms | Native vs TS | WASM vs TS | Native vs int32y | WASM vs int32y |
|---|---:|---:|---:|---:|---:|---:|---:|
| agent-3x4 | 16.6 | 5.70 | 7.04 | 2.91× ✗ | 2.35× | 1.44× | 1.45× |
| agent-stream-3x4 | 16.1 | 7.73 | 8.77 | 2.08× ✗ | 1.84× | 1.46× | 1.41× |
| agent-8x12 | 94.7 | 19.3 | 21.7 | 4.90× | 4.36× | 1.41× | 1.43× |
| history-128 | 0.0176 | 0.0217 | 0.0189 | 0.81× ✗ | 0.93× ✗ | 1.64× | 1.72× |
| history-4096 | 4.42 | 0.5997 | 0.6544 | 7.38× | 6.76× | 1.24× | 1.49× |
| schema-16 | 0.0186 | 0.0339 | 0.0289 | 0.55× ✗ | 0.64× ✗ | 1.92× | 1.37× |
| schema-768 | 0.4398 | 0.3777 | 0.3331 | 1.16× ✗ | 1.32× | 1.07× | 1.03× |
| team-3 | 13.4 | 5.78 | 6.65 | 2.31× ✗ | 2.01× | 1.45× | 1.51× |
| team-3-factory | 13.3 | 5.95 | 6.42 | 2.24× ✗ | 2.07× | 1.42× | 1.40× |
| program-4 | 4.64 | 4.53 | 5.13 | 1.02× ✗ | 0.90× ✗ | 1.39× | 1.37× |
| team-12 | 36.2 | 11.4 | 11.7 | 3.19× | 3.10× | 1.63× | 1.48× |

## Stress

| Stress case | Unit | TS | Native | WASM | Native vs int32y | WASM vs int32y |
|---|---|---:|---:|---:|---:|---:|
| 100 concurrent agents | turns/s | 461 | 829 | 407 | 1.86× | 1.86× |
| 1,000 sessions opened at once, one turn each | ms | — | — | — | 1.92× | 2.00× |
| 1,000 sessions held at once | peak RSS MiB | 292 | 190 | 223 | 1.08× | 1.10× |
| 10,000 single appends | ms | 148 | 130 | 139 | 1.61× | 1.46× |
| Project 10,000 entries | ms | 5.65 | 4.29 | 4.41 | 1.26× | 1.38× |
| Compact 10,000 entries | ms | 192 | 193 | 233 | 1.98× | 1.42× |
| Tool loop, 1,000 calls | ms | 641 | 172 | 369 | 1.59× | 1.66× |
| 20 MiB stream | ms | 1208 | 723 | 1236 | 1.14× | 1.17× |
| 20 MiB stream | peak RSS MiB | 352 | 296 | 309 | 1.08× | 1.01× |
| 20 MiB stream | peak linear MiB | — | — | 62.3 | — | — |

## Setup and first use

Five fresh processes per backend for the int32y columns, three for TS.

| Setup and first use | TS ms | Native ms | WASM ms | Native / TS time | WASM / TS time | Native vs int32y | WASM vs int32y |
|---|---:|---:|---:|---:|---:|---:|---:|
| defineAgent, first use | 1.01 | 0.7198 | 1.65 | 0.71× | 1.64× | 0.89× | 1.13× |
| First session: open, run, close | 24.6 | 9.93 | 61.0 | 0.40× | 2.48× ✗ | 0.92× | 1.42× |
| First turn with definition and registry | 26.2 | 11.6 | 70.3 | 0.44× | 2.68× ✗ | 0.91× | 1.42× |
| Import, install and first turn | 230 | 93.7 | 242 | 0.41× | 1.05× | 1.01× | 1.06× |
| appendBatch, 10,000 entries | 144 | 140 | 154 | 0.97× | 1.07× | 0.95× | 0.96× |
| Provider setup P4 | 0.2638 | 0.4113 | 0.7335 | 1.56× ✗ | 2.78× ✗ | 0.93× | 1.04× |
| Provider body P4 | 241 | 444 | 690 | 1.84× ✗ | 2.86× ✗ | 0.92× | 1.01× |
| Provider setup P23 | 0.1909 | 0.4583 | 0.4907 | 2.40× ✗ | 2.57× ✗ | 0.93× | 1.06× |
| Provider body P23 | 583 | 1101 | 1222 | 1.89× ✗ | 2.10× ✗ | 0.91× | 1.03× |
| Provider setup P41 | 0.1102 | 0.4228 | 0.4728 | 3.84× ✗ | 4.29× ✗ | 0.81× | 1.00× |
| Provider body P41 | 139 | 462 | 543 | 3.33× ✗ | 3.91× ✗ | 0.80× | 1.02× |

## Wire protocols, JSON and companion packages

| Wire and companion packages | TS ms | Native ms | WASM ms | Native vs TS | WASM vs TS | Native vs int32y | WASM vs int32y |
|---|---:|---:|---:|---:|---:|---:|---:|
| sse-typical | 1.25 | 1.20 | 1.24 | 1.04× | 1.01× | 0.92× | 1.03× |
| stream-typical | 4.30 | 2.42 | 3.08 | 1.78× | 1.39× | 0.87× | 1.02× |
| request-typical | 0.1329 | 0.0319 | 0.0334 | 4.16× | 3.98× | 0.51× | 0.79× |
| request-frozen-typical | 0.1292 | 0.0501 | 0.0282 | 2.58× | 4.58× | 0.86× | 0.78× |
| request-cold-typical | 0.0578 | 0.0924 | 0.0631 | 0.63× | 0.92× | 1.13× | 1.08× |
| request-body-typical | 0.3188 | 0.1375 | 0.2095 | 2.32× | 1.52× | 1.00× | 0.95× |
| request-body-frozen-typical | 0.4051 | 0.1412 | 0.2126 | 2.87× | 1.91× | 0.98× | 1.00× |
| request-body-cold-typical | 0.4912 | 0.4070 | 0.3262 | 1.21× | 1.51× | 0.91× | 0.97× |
| request-session-typical | 14.2 | 11.3 | 14.6 | 1.25× | 0.97× | 1.18× | 1.28× |
| embedMany-typical | 3.32 | 13.7 | 10.6 | 0.24× | 0.31× | 0.88× | 0.98× |
| json-typical | 4.76 | 23.9 | 14.8 | 0.20× | 0.32× | 0.72× | 0.91× |
| bounded-json-typical | 0.2752 | 0.1732 | 0.1742 | 1.59× | 1.58× | 0.90× | 0.90× |
| sse-stress | 4.84 | 4.69 | 4.48 | 1.03× | 1.08× | 0.86× | 1.01× |
| stream-stress | 19.9 | 10.5 | 11.8 | 1.90× | 1.69× | 0.91× | 0.99× |
| request-stress | 0.4469 | 0.2364 | 0.2397 | 1.89× | 1.86× | 1.03× | 1.04× |
| request-frozen-stress | 0.4148 | 0.1732 | 0.1782 | 2.39× | 2.33× | 0.88× | 0.81× |
| request-cold-stress | 0.4063 | 0.2357 | 0.2625 | 1.72× | 1.55× | 0.92× | 1.00× |
| request-body-stress | 2.11 | 0.9714 | 0.9785 | 2.18× | 2.16× | 0.99× | 1.04× |
| request-body-frozen-stress | 2.73 | 1.03 | 1.00 | 2.64× | 2.72× | 0.96× | 0.98× |
| request-body-cold-stress | 3.27 | 1.96 | 1.91 | 1.67× | 1.71× | 0.98× | 0.96× |
| request-session-stress | 34.6 | 21.1 | 24.6 | 1.64× | 1.41× | 1.08× | 1.06× |
| embedMany-stress | 36.4 | 179 | 114 | 0.20× | 0.32× | 0.80× | 0.95× |
| json-stress | 114 | 428 | 267 | 0.27× | 0.43× | 0.83× | 0.90× |
| bounded-json-stress | 3.68 | 2.11 | 2.06 | 1.75× | 1.79× | 1.00× | 1.03× |
| sandbox-policy/8 | 0.5365 | 0.0747 | 0.0702 | 7.18× | 7.64× | 0.99× | 1.02× |
| sandbox-policy-cold/8 | 0.5537 | 0.1939 | 0.3044 | 2.85× | 1.82× | 0.77× | 0.86× |
| sandbox-policy/256 | 29.8 | 0.1841 | 0.1655 | 161.83× | 180.07× | 0.95× | 0.96× |
| sandbox-policy-cold/256 | 31.2 | 4.14 | 5.15 | 7.52× | 6.05× | 0.98× | 0.95× |
| mcp-catalog-calls/12 | 1.75 | 2.12 | 3.10 | 0.83× | 0.57× | 1.18× | 1.62× |
| mcp-catalog-calls-cold/12 | 1.36 | 2.24 | 2.53 | 0.61× | 0.54× | 1.36× | 1.44× |
| mcp-catalog-calls/160 | 7.57 | 11.7 | 12.6 | 0.65× | 0.60× | 1.67× | 1.56× |
| mcp-catalog-calls-cold/160 | 7.17 | 10.6 | 11.5 | 0.68× | 0.62× | 1.56× | 1.59× |
| a2a-request/4 | 0.3666 | 0.2745 | 0.4178 | 1.34× | 0.88× | 0.95× | 1.02× |
| a2a-stream/4 | 1.00 | 2.82 | 2.93 | 0.35× | 0.34× | 0.89× | 1.01× |
| a2a-request/96 | 1.63 | 1.59 | 1.90 | 1.02× | 0.86× | 0.86× | 1.05× |
| a2a-stream/96 | 15.3 | 52.4 | 41.7 | 0.29× | 0.37× | 0.87× | 0.96× |
| journal-write/16 | 5.94 | 3.38 | 3.67 | 1.75× | 1.62× | 1.11× | 1.06× |
| journal-write/256 | 79.0 | 19.1 | 21.0 | 4.14× | 3.76× | 1.20× | 1.00× |
| quickjs-program/2 | 78.5 | 87.0 | 84.6 | 0.90× | 0.93× | 1.00× | 1.00× |
| quickjs-program/32 | 84.5 | 93.9 | 91.6 | 0.90× | 0.92× | 1.01× | 0.99× |

## Soak

One hour, 100,000 turns per backend. The slopes are fitted from turn 10,000 on.

| Backend | JS heap, first → last MiB | Heap slope, KiB per 1,000 turns | RSS, first → last MiB | RSS slope, KiB per 1,000 turns | WASM memory MiB |
|---|---:|---:|---:|---:|---:|
| TypeScript | 12.5 → 12.6 | −1.1 | 245 → 255 | 49 | — |
| Native | 12.7 → 12.8 | 0.7 | 246 → 246 | 6.6 | — |
| WASM | 10.3 → 10.6 | 1.0 | 274 → 275 | 6.8 | 2.19 → 2.19 |

No backend shows a leak: the heap grows by 0.1–0.3 MiB in 90,000 turns, and WASM memory does not grow. Other benchmarks ran on the machine during this hour, so its times are not used.

## What is left

**No margin against int32y.** A single run can land on either side of 2.0×.

| Row | Native | WASM | Source |
|---|---:|---:|---|
| 1,000 sessions opened at once | 1.92× | 2.00× | 21 runs |
| 100 concurrent agents | 1.65–1.86× | 1.86–1.98× | series of 5, 11 and 21 runs |
| schema-16 (about 0.03 ms per call) | 1.92× | 1.37× | pair benchmark. The script with 40 alternating rounds gives 2.01–2.02× on native and 1.62–1.64× on WASM |
| Compact 10,000 entries | 1.98× | 1.42× | 5 runs |
| turns-24 (one session, 24 turns) | 1.90–1.94× | 1.76–1.79× | 40 alternating rounds. With 7 rounds, warm-up included, native is at 1.98–2.05× |

Single phases inside a passing workload can be above 2.0×: registering a tool (7.5 → 61 µs), launching a run, defining an agent and one append.

**Slower than the published TypeScript.**

- JSON through the wire codecs (0.2–0.4×), embedMany (0.2–0.3×), the A2A stream (0.3–0.4×) and MCP catalogs (0.5–0.8×). Except for MCP, they are as fast as int32y or faster.
- Provider setup and bodies take 1.6–4.3× the TS time. The speed equals int32y.
- program-4 (1.02× native, 0.90× WASM), history-128 and schema-16 (microseconds per call), QuickJS programs (0.9×).
- WASM first session and first turn take 2.5–2.7× the TS time, 36–44 ms more, once per process. See [arch17-setup-profile.md](arch17-setup-profile.md).
- WASM runs 100 concurrent agents at 0.88× the TS throughput.
- Native agent-3x4, agent-stream-3x4 and team-3 are 2.1–2.9× as fast as TS. The class target is 3×.

**Warm-up.** agent-3x4 on WASM is at 1.70× int32y while a process starts, and at 1.44× after that.

**Not attempted.** The 1.25× mark against int32y for agent-3x4 and team-3.

**Logic in generated TypeScript.** Three generated files contain logic and are not counted as debt: `internal/rust-host/run-receipts.ts` (154 lines), `primitives/graph-flags.ts` (33) and `embedding/item-scan.ts` (28). Their source is Rust, in `scripts/rust-typegen`. `node scripts/measure-core-debt.mjs --json` lists the 537 lines of debt.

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
