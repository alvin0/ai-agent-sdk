# Product benchmark

## Latest: release build of a479c303 (2026-12-31, 12:06 to 13:43 UTC+7)

Commit `a479c303`, release builds of the native add-on (54.4 MB) and of the core WASM (26.8 MB, 8.9 MB gzipped), against 0.1.19 from npm. Same machine and rules as before: linux x64, AMD Ryzen 3 PRO 4350G, 8 logical CPUs, Node v24.13.0, rustc 1.99.1. Every number is the median of **three valid runs**, with the smallest and the largest run in brackets. A run is valid when the one-minute load stays at or below 2.0 and other programs use at most 0.5 cores. 5 of 58 runs were invalid. They were repeated and are not part of any number. All ratios are new version divided by 0.1.19. The team store and the task board (`67a0463a`, `307cb530`) are newer than this build.

### Four subjects after warm-up

One fresh process per workload and subject. It runs until three windows in a row agree within 10%, then 100 single operations are measured.

| Workload | Subject | CPU | Throughput | p95 latency | Peak RSS |
|---|---|---:|---:|---:|---:|
| simple | native | 0.50 [0.47–0.79] | 1.53 [1.35–1.72] | 0.58 [0.33–0.77] | 0.90 [0.89–0.90] |
| simple | WASM | 0.72 [0.71–0.87] | 1.18 [0.92–1.32] | 0.71 [0.46–1.22] | 0.96 [0.94–1.11] |
| one-tool | native | 0.57 [0.57–0.65] | 1.60 [1.39–1.62] | 0.67 [0.61–0.86] | 0.92 [0.89–1.03] |
| one-tool | WASM | 0.91 [0.88–0.97] | 1.15 [1.08–1.20] | 1.00 [0.90–1.20] | 0.95 [0.89–1.05] |
| stream-reader | native | 1.05 [0.98–1.15] | 0.93 [0.87–0.97] | 1.01 [0.87–1.04] | 0.86 [0.84–1.19] |
| stream-reader | WASM | 1.15 [1.07–1.20] | 0.87 [0.87–0.94] | 1.02 [0.91–1.16] | 1.09 [1.08–1.53] |
| create-session | native | 0.75 [0.72–0.95] | 1.34 [1.05–1.41] | 0.86 [0.83–1.32] | 1.17 [1.17–1.17] |
| create-session | WASM | 0.77 [0.72–0.92] | 1.33 [1.10–1.42] | 0.85 [0.66–0.91] | 1.26 [1.26–1.26] |
| runtime-http | native | 1.24 [1.10–1.48] | 0.83 [0.78–0.87] | 1.06 [0.84–1.19] | 0.85 [0.84–0.86] |
| runtime-http | WASM | 1.25 [1.17–1.48] | 0.74 [0.73–0.77] | 1.04 [0.94–1.09] | 1.14 [0.80–1.16] |
| start-runtime | native | 1.85 [1.79–2.01] | 0.49 [0.49–0.50] | 2.13 [1.96–2.56] | 0.94 [0.91–0.99] |
| start-runtime | WASM | 2.16 [1.88–3.18] | 0.45 [0.36–0.49] | 2.18 [1.84–3.11] | 1.02 [0.97–1.02] |
| steps-3x4 | native | 0.43 [0.40–0.50] | 2.27 [1.97–2.36] | 0.28 [0.26–0.42] | 1.17 [1.07–1.18] |
| steps-3x4 | WASM | 0.57 [0.56–0.62] | 1.73 [1.56–1.73] | 0.44 [0.40–0.46] | 1.04 [1.02–1.07] |
| team-2 | native | 0.56 [0.52–0.63] | 1.63 [1.47–1.76] | 0.43 [0.35–0.62] | 0.90 [0.85–0.97] |
| team-2 | WASM | 0.80 [0.78–0.81] | 1.28 [1.23–1.37] | 0.68 [0.53–0.69] | 0.95 [0.91–0.99] |

The Rust SDK alone, without Node.js, N-API or WebAssembly, in absolute numbers next to the others:

| Workload | 0.1.19 CPU ms | Native CPU ms | WASM CPU ms | **Rust CPU ms** | Rust operations per s | Rust p95 ms | Rust peak RSS MB | Rust allocations |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| simple | 2.50 | 1.29 | 1.77 | 0.076 | 13,310 | 0.080 | 12 | 363 |
| one-tool | 3.43 | 1.99 | 3.15 | 0.143 | 7,053 | 0.149 | 13 | 635 |
| stream-reader | 10.8 | 11.5 | 12.6 | 2.89 | 347 | 3.07 | 13 | 9,401 |
| create-session | 0.026 | 0.021 | 0.020 | 0.005 | 255,866 | 0.004 | 9 | 32 |
| runtime-http | 7.13 | 8.86 | 9.34 | 0.778 | 1,640 | 0.699 | 16 | 1,165 |
| start-runtime | 1.31 | 2.33 | 2.82 | 0.169 | 7,101 | 0.155 | 9 | 420 |
| steps-3x4 | 10.2 | 4.32 | 5.81 | 0.469 | 2,138 | 0.478 | 13 | 2,445 |
| team-2 | 9.88 | 5.94 | 7.92 | 0.489 | 2,049 | 0.545 | 14 | 2,121 |

The peak RSS of the three JavaScript subjects is 159 to 330 MB here. The workloads have the same shape in all subjects, but the model and the tools of the Rust subject are written in Rust. `runtime-http` uses a real TCP connection in Rust and a simulated `fetch` in JavaScript. So the Rust column shows what a Rust application pays. It is no measure of how fast the same code would be in the other language.

### Paired plan, young and steady processes

Four alternating pairs of fresh processes per run, 25 samples per process. "Young" is a process after 40 operations, "steady" one that has run the operation for at least 3 seconds. Peak RSS is from a separate process with 8 operations. This is the first plan with three valid runs for every workload on both backends.

| Workload | Backend | CPU young | CPU steady | Throughput young | Throughput steady | Peak RSS |
|---|---|---:|---:|---:|---:|---:|
| simple | native | 0.56 [0.53–0.59] | 0.58 [0.57–0.77] | 1.54 [1.49–1.67] | 1.51 [1.30–1.78] | 1.24 [1.23–1.24] |
| simple | WASM | 2.70 [2.54–2.90] | 0.86 [0.69–0.93] | 0.84 [0.79–0.92] | 1.14 [1.13–1.28] | 1.71 [1.70–1.71] |
| one-tool | native | 0.57 [0.52–0.60] | 0.69 [0.55–0.84] | 1.61 [1.50–1.77] | 1.56 [1.35–1.60] | 1.20 [1.19–1.20] |
| one-tool | WASM | 1.86 [1.78–1.93] | 0.84 [0.73–0.97] | 0.90 [0.89–0.94] | 1.15 [1.14–1.27] | 1.62 [1.61–1.63] |
| stream-reader | native | 0.96 [0.88–1.10] | 0.92 [0.91–0.97] | 0.98 [0.86–1.08] | 0.97 [0.95–0.99] | 1.34 [1.33–1.37] |
| stream-reader | WASM | 1.39 [1.39–1.43] | 1.08 [1.04–1.09] | 0.87 [0.84–0.87] | 0.92 [0.91–0.95] | 1.75 [1.74–1.76] |
| steps-3x4 | native | 0.61 [0.52–0.70] | 0.39 [0.37–0.43] | 1.94 [1.61–2.28] | 2.45 [2.28–2.48] | 1.13 [1.13–1.13] |
| steps-3x4 | WASM | 1.43 [1.36–1.44] | 0.61 [0.55–0.66] | 1.33 [1.33–1.42] | 1.71 [1.57–1.81] | 1.48 [1.48–1.49] |
| steps-8x12 | native | 0.28 [0.26–0.30] | 0.22 [0.22–0.23] | 3.51 [3.27–3.73] | 4.05 [3.98–4.21] | 1.02 [1.02–1.02] |
| steps-8x12 | WASM | 0.44 [0.43–0.44] | 0.27 [0.27–0.29] | 2.78 [2.74–2.81] | 3.33 [3.18–3.38] | 1.40 [1.39–1.40] |
| create-session | native | 0.31 [0.24–0.48] | 1.01 [0.67–1.02] | 1.92 [1.40–2.35] | 0.99 [0.98–1.53] | 1.19 [1.19–1.20] |
| create-session | WASM | 0.22 [0.22–0.29] | 0.79 [0.75–0.94] | 2.08 [2.07–2.45] | 1.27 [1.08–1.36] | 1.78 [1.77–1.79] |
| runtime-http | native | 0.96 [0.90–0.99] | 1.08 [0.84–1.12] | 1.04 [1.00–1.11] | 0.97 [0.84–1.13] | 1.28 [1.27–1.28] |
| runtime-http | WASM | 3.38 [3.25–3.40] | 1.56 [1.43–1.64] | 0.60 [0.59–0.61] | 0.76 [0.72–0.78] | 1.53 [1.52–1.54] |
| start-runtime | native | 1.72 [1.61–1.83] | 1.44 [1.41–1.57] | 0.56 [0.52–0.60] | 0.64 [0.55–0.71] | 1.26 [1.26–1.27] |
| start-runtime | WASM | 4.27 [4.07–4.36] | 2.29 [2.25–2.53] | 0.38 [0.37–0.39] | 0.44 [0.42–0.47] | 1.69 [1.67–1.71] |
| direct | native | 1.27 [1.09–1.34] | 1.29 [1.23–1.37] | 0.76 [0.72–0.89] | 0.75 [0.68–0.77] | 1.22 [1.21–1.22] |
| direct | WASM | 3.12 [3.04–3.20] | 1.92 [1.86–1.95] | 0.52 [0.50–0.53] | 0.59 [0.53–0.67] | 1.64 [1.61–1.65] |
| observation | native | 0.89 [0.83–0.93] | 0.62 [0.56–0.73] | 1.16 [1.12–1.25] | 1.09 [1.03–1.30] | 1.18 [1.18–1.19] |
| observation | WASM | 1.62 [1.61–1.63] | 1.23 [1.13–1.50] | 0.77 [0.76–0.78] | 0.75 [0.69–0.75] | 1.60 [1.59–1.61] |
| team-3 | native | 0.51 [0.47–0.54] | 0.61 [0.60–0.66] | 1.84 [1.71–1.96] | 1.60 [1.48–1.68] | 1.17 [1.17–1.18] |
| team-3 | WASM | 1.50 [1.49–1.53] | 0.99 [0.92–1.01] | 1.21 [1.16–1.22] | 1.26 [1.19–1.29] | 1.43 [1.42–1.45] |
| embedMany-3 | native | 0.52 [0.49–0.65] | 0.56 [0.56–0.64] | 1.78 [1.35–1.83] | 1.70 [1.52–1.79] | 1.21 [1.21–1.22] |
| embedMany-3 | WASM | 0.96 [0.93–0.97] | 0.75 [0.74–0.84] | 1.20 [1.15–1.25] | 1.26 [1.24–1.37] | 1.69 [1.69–1.71] |
| embedMany-256 | native | 0.65 [0.60–0.69] | 0.61 [0.56–0.62] | 1.56 [1.53–1.62] | 1.52 [1.52–1.68] | 1.17 [1.17–1.18] |
| embedMany-256 | WASM | 1.05 [1.03–1.08] | 0.71 [0.70–0.77] | 1.22 [1.19–1.25] | 1.32 [1.29–1.34] | 1.60 [1.59–1.61] |
| agents-100 | native | 0.40 [0.38–0.41] | 0.41 [0.41–0.42] | 2.34 [2.29–2.45] | 2.34 [2.34–2.39] | 0.62 [0.62–0.63] |

Native cold start, a process that runs one operation: CPU 0.64 [0.62–0.66], throughput 1.52 [1.49–1.57], peak RSS 1.23 [1.23–1.24].

`steps-3x4` in a young native process was measured again with five more valid runs, because the median was just under the target. They gave 0.56 [0.55–0.61] for the CPU and 2.08 [1.91–2.14] for the throughput. Over all eight runs the throughput is 2.06 [1.61–2.28].

### Against the targets

The [targets](../../scripts/perf/product/targets.json) apply to the native binding and did not change.

| Target | Result |
|---|---|
| CPU at most 1.1: simple, one tool, streaming | **met** in both plans, 0.50 to 1.05 |
| Throughput at least 2: 8 steps × 12 tools | **met**, 3.51 / 4.05 |
| Throughput at least 2: 3 steps × 4 tools | **met** in a steady process (2.45, and 2.27 in the plan with four subjects). At the limit in a young one: 1.94 in the planned runs, 2.06 with the five extra runs |
| CPU at most 1.1: request through a runtime over HTTP | met in the paired plan (0.96 / 1.08), **not met** in the plan with four subjects (1.24) |
| CPU at most 1.1: start of a runtime (proposed) | **not met**, 1.72 / 1.44 |
| Peak RSS at most 1.0 | **not met** after a few operations, 1.02 to 1.34, except for 100 agents (0.62). In a long-running process 0.85 to 1.17 |

### What it means

- **Regressions against 0.1.19, native:** start of a runtime (2.3 ms instead of 1.3 ms), direct runs (1.27 / 1.29), HTTP requests in one of the two plans, memory after a few operations.
- **WASM** is slower at the start of a process, because V8 compiles 27 MB of code: 1.4 to 4.3 times the CPU of 0.1.19, except for creating a session, embeddings and 8 steps with 12 tools. After some seconds it is faster than 0.1.19 for a simple request, one tool, steps with tools, embeddings and creating a session, equal for a team, and slower for streaming (1.08), observation (1.23), HTTP (1.56), direct runs (1.92) and the start (2.29).
- **Rust alone** starts a runtime in 0.17 ms now, 2.4 ms before, because the providers share one certificate store.
- **Compared with `3b7e32cb`**, 210 ratios of both reports. Most changes are within the range of the runs. Better outside of it: the start of a runtime in Rust alone, and on WASM (4.74 to 4.27 in a young process). Worse outside of it: creating a session, in a young native process (0.19 to 0.31) and in Rust alone (0.003 to 0.005 ms), one tool in Rust alone (7,997 to 7,053 operations per second), native streaming (0.88 to 0.92), and on WASM one tool in a young process (1.64 to 1.86) and streaming (1.01 to 1.08). A simple request in Rust alone needs 363 allocations instead of 328. The features that were added since then are the likely cause, this is not proven yet.

### How to repeat it

```sh
node scripts/perf/product/repeat.mjs 3 subjects <npm 0.1.19> <workspace> subjects.json \
  --profile=bench --native-profile=release --wasm-profile=wasm-release
node scripts/perf/product/repeat.mjs 3 native <npm 0.1.19> <workspace> native.json simple one-tool …
node scripts/perf/product/repeat.mjs 3 wasm <npm 0.1.19> <workspace> wasm.json simple one-tool
```

The workloads ran in groups of one to four. All samples of all runs, the comparisons and the logs are in [raw/2026-12-31-a479c303.tar.xz](raw/2026-12-31-a479c303.tar.xz).

## Before: release build of 3b7e32cb (2026-12-30, 02:53 to 04:59 UTC+7)

Commit `3b7e32cb`, release builds of the native add-on (54.1 MB) and of the core WASM (26.7 MB, 8.9 MB gzipped), against 0.1.19 from npm. linux x64, AMD Ryzen 3 PRO 4350G, 8 logical CPUs, Node v24.13.0, rustc 1.99.1. Every number is the median of **three valid runs**, with the smallest and the largest run in brackets. A run is valid when the one-minute load stays at or below 2.0 and other programs use at most 0.5 cores. Invalid runs were repeated and are not part of any number. All ratios are new version divided by 0.1.19.

### Four subjects after warm-up

One fresh process per workload and subject. It runs until three windows in a row agree within 10%, then 100 single operations are measured.

| Workload | Subject | CPU | Throughput | p95 latency | Peak RSS |
|---|---|---:|---:|---:|---:|
| simple | native | 0.78 [0.51–0.79] | 1.41 [1.35–1.56] | 0.60 [0.55–0.73] | 0.89 [0.89–0.90] |
| simple | WASM | 0.71 [0.70–0.77] | 1.23 [1.21–1.26] | 0.77 [0.75–0.78] | 0.94 [0.93–0.94] |
| one-tool | native | 0.63 [0.59–0.68] | 1.48 [1.46–1.67] | 0.83 [0.54–0.84] | 0.93 [0.90–1.05] |
| one-tool | WASM | 0.98 [0.74–1.02] | 1.11 [1.01–1.35] | 0.99 [0.72–1.31] | 0.89 [0.83–0.92] |
| stream-reader | native | 0.97 [0.96–1.00] | 0.98 [0.93–0.99] | 0.94 [0.88–1.05] | 1.19 [0.79–1.23] |
| stream-reader | WASM | 1.09 [1.06–1.09] | 0.94 [0.87–0.94] | 1.03 [0.90–1.24] | 1.50 [0.98–1.51] |
| create-session | native | 0.73 [0.53–0.78] | 1.39 [1.29–1.92] | 0.53 [0.41–0.76] | 1.17 [1.17–1.18] |
| create-session | WASM | 0.72 [0.56–0.87] | 1.40 [1.17–1.83] | 0.63 [0.45–0.84] | 1.26 [1.25–1.26] |
| runtime-http | native | 1.12 [0.83–1.12] | 0.87 [0.87–1.02] | 0.84 [0.72–1.20] | 0.86 [0.86–1.02] |
| runtime-http | WASM | 1.27 [1.23–1.28] | 0.74 [0.71–0.74] | 1.13 [1.06–1.15] | 0.84 [0.82–1.06] |
| start-runtime | native | 2.14 [1.56–2.53] | 0.48 [0.43–0.58] | 2.01 [1.69–2.68] | 0.95 [0.93–1.20] |
| start-runtime | WASM | 2.12 [1.94–2.59] | 0.45 [0.41–0.49] | 2.38 [1.81–2.45] | 1.05 [0.95–1.15] |
| steps-3x4 | native | 0.40 [0.39–0.43] | 2.37 [2.26–2.49] | 0.30 [0.27–0.37] | 1.05 [1.02–1.16] |
| steps-3x4 | WASM | 0.55 [0.53–0.61] | 1.79 [1.55–1.85] | 0.38 [0.36–0.58] | 1.07 [0.98–1.22] |
| team-2 | native | 0.62 [0.62–0.77] | 1.49 [1.32–1.53] | 0.58 [0.53–0.68] | 0.89 [0.89–0.91] |
| team-2 | WASM | 0.82 [0.82–0.86] | 1.22 [1.17–1.22] | 0.82 [0.59–0.97] | 0.96 [0.95–1.01] |

The Rust SDK alone, without Node.js, N-API or WebAssembly, in absolute numbers next to the others:

| Workload | 0.1.19 CPU ms | Native CPU ms | WASM CPU ms | **Rust CPU ms** | Rust operations per s | Rust p95 ms | Rust peak RSS MB | Rust allocations |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| simple | 2.30 | 1.75 | 1.60 | 0.067 | 15,177 | 0.083 | 11 | 328 |
| one-tool | 3.53 | 2.11 | 3.39 | 0.126 | 7,997 | 0.130 | 11 | 600 |
| stream-reader | 11.6 | 11.3 | 12.6 | 2.88 | 348 | 3.31 | 11 | 9,366 |
| create-session | 0.026 | 0.019 | 0.020 | 0.003 | 447,045 | 0.002 | 8 | 28 |
| runtime-http | 7.94 | 8.82 | 10.1 | 0.715 | 1,808 | 0.645 | 13 | 1,139 |
| start-runtime | 1.33 | 2.58 | 2.69 | 2.43 | 418 | 2.57 | 8 | 1,340 |
| steps-3x4 | 10.5 | 4.37 | 5.62 | 0.506 | 1,985 | 0.535 | 11 | 2,419 |
| team-2 | 9.36 | 5.79 | 7.74 | 0.426 | 2,356 | 0.436 | 11 | 2,024 |

The peak RSS of the three JavaScript subjects is 135 to 307 MB here. The workloads have the same shape in all subjects, but the model and the tools of the Rust subject are written in Rust. `runtime-http` uses a real TCP connection in Rust and a simulated `fetch` in JavaScript. So the Rust column shows what a Rust application pays. It is no measure of how fast the same code would be in the other language.

### Paired plan, young and steady processes

Four alternating pairs of fresh processes per run, 25 samples per process. "Young" is a process after 40 operations, "steady" one that has run the operation for at least 3 seconds. Peak RSS is from a separate process with 8 operations.

| Workload | Backend | CPU young | CPU steady | Throughput young | Throughput steady | Peak RSS |
|---|---|---:|---:|---:|---:|---:|
| simple | native | 0.54 [0.53–0.55] | 0.63 [0.62–0.63] | 1.61 [1.60–1.63] | 1.43 [1.41–1.43] | 1.23 [1.22–1.24] |
| simple | WASM | 2.80 [2.60–2.83] | 0.65 [0.58–0.71] | 0.82 [0.81–0.87] | 1.33 [1.21–1.36] | 1.69 [1.68–1.70] |
| one-tool | native | 0.55 [0.51–0.57] | 0.56 [0.44–0.66] | 1.67 [1.63–1.81] | 1.66 [1.62–1.92] | 1.19 [1.18–1.19] |
| one-tool | WASM | 1.64 [1.56–1.69] | 0.72 [0.72–0.85] | 1.00 [0.96–1.05] | 1.28 [1.20–1.44] | 1.61 [1.60–1.62] |
| stream-reader | native | 0.95 [0.92–1.01] | 0.88 [0.87–0.89] | 1.01 [0.94–1.05] | 1.00 [0.99–1.03] | 1.37 [1.33–1.39] |
| stream-reader | WASM | 1.31 [1.28–1.36] | 1.01 [0.99–1.02] | 0.88 [0.86–0.91] | 0.98 [0.97–1.00] | 1.73 [1.72–1.74] |
| steps-3x4 | native | 0.56 [0.56–0.58] | 0.41 [0.39–0.46] | 2.08 [2.04–2.08] | 2.28 [2.12–2.31] | 1.14 [1.14–1.15] |
| steps-3x4 | WASM | 1.41 [1.39–1.45] | 0.61 [0.58–0.62] | 1.33 [1.31–1.36] | 1.71 [1.68–1.77] | 1.48 [1.48–1.49] |
| steps-8x12 | native | 0.28 [0.27–0.29] | 0.22 [0.21–0.23] | 3.49 [3.36–3.69] | 4.17 [4.00–4.38] | 1.02 [1.02–1.03] |
| steps-8x12 | WASM | 0.42 [0.41–0.42] | 0.28 [0.26–0.28] | 2.83 [2.80–2.84] | 3.30 [3.26–3.62] | 1.39 [1.39–1.40] |
| create-session | native | 0.19 [0.17–0.20] | 0.96 [0.58–1.01] | 2.85 [2.58–2.93] | 1.04 [0.99–1.76] | 1.18 [1.18–1.19] |
| create-session | WASM | 0.18 [0.18–0.24] | 0.79 [0.75–0.89] | 2.85 [2.34–2.92] | 1.29 [1.12–1.34] | 1.75 [1.74–1.76] |
| runtime-http | native | 0.95 [0.89–1.00] | 1.19 [1.12–1.20] | 1.04 [1.00–1.13] | 0.91 [0.91–0.94] | 1.27 [1.26–1.28] |
| runtime-http | WASM | 3.09 [2.98–3.35] | 1.54 [1.32–1.65] | 0.63 [0.57–0.65] | 0.72 [0.72–0.82] | 1.54 [1.54–1.55] |
| start-runtime | native | 1.50 [1.42–1.78] | 1.60 [1.18–1.83] | 0.62 [0.54–0.64] | 0.56 [0.55–0.70] | 1.27 [1.26–1.27] |
| start-runtime | WASM | 4.74 [4.67–4.92] | 2.04 [1.78–2.26] | 0.37 [0.36–0.38] | 0.48 [0.47–0.49] | 1.69 [1.69–1.71] |
| direct | native | 1.19 [1.18–1.23] | 1.35 [1.16–1.72] | 0.82 [0.80–0.82] | 0.75 [0.63–0.79] | 1.22 [1.21–1.22] |
| direct | WASM | 3.24 [3.24–3.50] | 1.80 [1.77–2.44] | 0.50 [0.47–0.51] | 0.62 [0.55–0.63] | 1.62 [1.61–1.63] |

Native, one valid run only (young / steady): `observation` CPU 0.84 / 0.62, `team-3` 0.54 / 0.56, `embedMany-3` 0.57 / 0.69, `embedMany-256` 0.73 / 0.67, `agents-100` 0.42 / 0.42 with 2.3 times the throughput. Peak RSS of the cold start 1.23. Six more runs of this group were above the load limit. There is no valid WASM run of it yet.

### Against the targets

The [targets](../../scripts/perf/product/targets.json) apply to the native binding and did not change.

| Target | Result |
|---|---|
| CPU at most 1.1: simple, one tool, streaming | **met** in both plans |
| Throughput at least 2: 3 steps × 4 tools, 8 steps × 12 tools | **met** in both plans, 2.08 / 2.28 and 3.49 / 4.17 |
| CPU at most 1.1: request through a runtime over HTTP | met in a young process (0.95), **not met** in a steady one (1.19, and 1.12 in the plan with four subjects) |
| CPU at most 1.1: start of a runtime (proposed) | **not met**, 1.50 / 1.60 |
| Peak RSS at most 1.0 | **not met** after a few operations, 1.02 to 1.37. In a long-running process 0.86 to 1.19 |

### What it means

- **Regressions against 0.1.19, native:** start of a runtime (2.6 ms instead of 1.3 ms), direct runs (1.19 / 1.35), HTTP requests in a steady process, memory after a few operations.
- **WASM** is slower at the start of a process, because V8 compiles 27 MB of code: 1.3 to 4.7 times the CPU of 0.1.19, except for creating a session and 8 steps with 12 tools. After some seconds it is faster than 0.1.19 for a simple request, one tool, steps with tools and creating a session, equal for streaming and slower for HTTP, start and direct runs.
- **Rust alone** starts a runtime as slowly as the bindings (2.4 ms). The likely cause is the certificate store, which each HTTP provider reads again. This is being checked.

### How to repeat it

```sh
node scripts/perf/product/repeat.mjs 3 subjects <npm 0.1.19> <workspace> subjects.json \
  --profile=bench --native-profile=release --wasm-profile=wasm-release
node scripts/perf/product/repeat.mjs 3 native <npm 0.1.19> <workspace> native.json simple one-tool …
node scripts/perf/product/repeat.mjs 3 wasm <npm 0.1.19> <workspace> wasm.json simple one-tool
```

The WASM workloads ran in groups of one or two, because the background compilation of V8 alone brings the load of this machine near the limit. All samples of the valid runs, the comparisons and the logs are in [raw/2026-12-30-3b7e32cb.tar.xz](raw/2026-12-30-3b7e32cb.tar.xz).

## First full run (2026-12-29)

2026-12-29 (UTC+7). [Runner](../../scripts/perf/product/README.md) trees before this report were `f5cb3be7bd1e255c34714d3d24dc1d5968780d46` for native and `e65c4a6fdbdf471e68c70bf92a7ea66ab6b64e96` for WASM. Workspace tree `20b2aa95ef6be0800d08819d74aff9c78bc5febe`. Both installations declare 0.1.19. The baseline uses the [npm lockfile](../../scripts/perf/product/baseline/package-lock.json).

linux x64, AMD Ryzen 3 PRO 4350G with Radeon Graphics, 8 logical CPUs (8 available), Node v24.13.0. Native addon 59,247,800 bytes. Core WASM 28,727,661 bytes raw and 9,559,352 bytes gzipped.

**The native run was valid. The full WASM run was invalid.** The one-minute load exceeded 2.0 during the two embedding workloads. The last two rows are a separate run. They do not replace any samples in the full run.

- native started 2026-12-28T22:59:40.269Z. Load (1/5/15 min) 0.59/4.85/8.17 → 1.24/1.74/4.51. Peak sampled 1 min 1.98, mean other busy cores 0.219, 730.1 s, valid.
- wasm started 2026-12-28T23:38:31.228Z. Load (1/5/15 min) 0.4/1.11/1.84 → 1.87/1.68/1.69. Peak sampled 1 min 2.17, mean other busy cores 0.240, 864.5 s, **invalid**.
- WASM repeat started 2026-12-28T23:54:15.001Z. Load (1/5/15 min) 0.73/1.37/1.58 → 1.13/1.37/1.56. Peak sampled 1 min 1.20, mean other busy cores 0.204, 68.3 s, valid.

Workspace / npm, with the range of paired block ratios in brackets. CPU is mean user plus system time. Throughput is operations per elapsed second. Anon is mean end-of-block Linux `RssAnon`. Each plan has four alternating pairs of fresh processes and 25 samples per process. Young warms up 40 times. Steady warms up for at least 40 operations and three seconds. Cold start uses 16 fresh pairs with no warm-up and appears in the first column of each pair.

| Workload | Backend | CPU young | CPU steady | Throughput young | Throughput steady | Anon young | Anon steady |
|---|---|---:|---:|---:|---:|---:|---:|
| cold-start | native | 0.59 [0.52–0.66] | — | 1.70 [1.52–2.14] | — | 1.18 [1.12–1.23] | — |
| cold-start | WASM (invalid) | 1.85 [1.53–2.07] | — | 0.76 [0.67–0.89] | — | 2.33 [2.25–2.37] | — |
| simple | native | 0.76 [0.66–0.87] | 0.92 [0.59–1.17] | 1.12 [0.97–1.29] | 0.98 [0.85–1.29] | 1.01 [1.00–1.02] | 0.61 [0.61–0.61] |
| simple | WASM (invalid) | 3.63 [3.45–4.05] | 1.85 [1.50–2.59] | 0.57 [0.52–0.62] | 0.65 [0.56–0.74] | 2.40 [2.39–2.41] | 0.77 [0.75–0.79] |
| one-tool | native | 0.99 [0.85–1.07] | 1.30 [1.17–1.64] | 0.96 [0.86–1.07] | 0.77 [0.61–0.90] | 0.98 [0.96–1.02] | 0.62 [0.60–0.71] |
| one-tool | WASM (invalid) | 1.98 [1.92–2.04] | 1.26 [0.97–1.78] | 0.72 [0.68–0.74] | 0.81 [0.66–1.02] | 2.17 [2.05–2.44] | 0.83 [0.79–0.87] |
| stream-listener | native | 0.92 [0.86–0.98] | 0.87 [0.83–0.94] | 1.02 [0.93–1.11] | 1.08 [1.06–1.11] | 1.23 [1.22–1.24] | 0.81 [0.71–1.06] |
| stream-listener | WASM (invalid) | 1.31 [1.22–1.36] | 1.02 [0.85–1.14] | 0.93 [0.88–0.99] | 0.99 [0.89–1.12] | 2.02 [1.99–2.05] | 1.46 [1.45–1.46] |
| stream-reader | native | 1.03 [0.99–1.08] | 0.92 [0.88–0.95] | 0.91 [0.86–0.95] | 0.96 [0.92–1.00] | 1.23 [1.22–1.25] | 1.15 [1.13–1.18] |
| stream-reader | WASM (invalid) | 1.62 [1.56–1.69] | 1.04 [1.02–1.06] | 0.75 [0.73–0.79] | 0.92 [0.89–0.94] | 2.13 [2.12–2.15] | 1.72 [1.70–1.73] |
| steps-3x4 | native | 0.71 [0.63–0.76] | 0.70 [0.61–0.85] | 1.50 [1.40–1.68] | 1.30 [1.07–1.45] | 0.74 [0.73–0.75] | 0.69 [0.68–0.70] |
| steps-3x4 | WASM (invalid) | 1.58 [1.44–1.70] | 0.86 [0.76–0.96] | 1.07 [1.00–1.16] | 1.23 [1.15–1.39] | 1.60 [1.58–1.63] | 0.90 [0.88–0.92] |
| steps-8x12 | native | 0.37 [0.35–0.40] | 0.31 [0.30–0.32] | 2.55 [2.32–2.68] | 2.90 [2.87–2.96] | 0.51 [0.51–0.52] | 0.91 [0.87–0.93] |
| steps-8x12 | WASM (invalid) | 0.51 [0.50–0.53] | 0.42 [0.40–0.44] | 2.21 [2.13–2.28] | 2.35 [2.31–2.41] | 0.78 [0.78–0.78] | 1.05 [1.03–1.08] |
| session-3x4 | native | 0.37 [0.35–0.38] | 0.36 [0.34–0.39] | 2.55 [2.37–2.77] | 2.62 [2.53–2.66] | 0.54 [0.53–0.54] | 0.77 [0.76–0.78] |
| session-3x4 | WASM (invalid) | 0.77 [0.73–0.81] | 0.52 [0.45–0.59] | 1.89 [1.77–1.96] | 2.12 [1.92–2.27] | 0.98 [0.97–0.99] | 0.87 [0.87–0.88] |
| session-3x4-resolver | native | 0.53 [0.51–0.55] | 0.73 [0.62–0.82] | 1.76 [1.72–1.85] | 1.50 [1.34–1.76] | 0.62 [0.62–0.62] | 0.80 [0.79–0.81] |
| session-3x4-resolver | WASM (invalid) | 0.95 [0.93–0.98] | 0.75 [0.64–0.82] | 1.38 [1.33–1.42] | 1.45 [1.31–1.73] | 1.07 [1.05–1.08] | 0.87 [0.86–0.87] |
| observation | native | 1.21 [1.13–1.31] | 1.39 [0.97–2.02] | 0.78 [0.74–0.83] | 0.60 [0.53–0.70] | 0.85 [0.84–0.86] | 0.60 [0.57–0.62] |
| observation | WASM (invalid) | 2.09 [1.96–2.26] | 1.76 [1.26–2.88] | 0.56 [0.53–0.59] | 0.48 [0.38–0.57] | 1.89 [1.85–1.91] | 0.69 [0.67–0.71] |
| create-session | native | 1.25 [1.23–1.27] | 8.06 [7.60–8.59] | 0.44 [0.42–0.44] | 0.12 [0.11–0.13] | 1.20 [1.19–1.22] | 1.06 [1.03–1.12] |
| create-session | WASM (invalid) | 3.96 [2.27–11.61] | 9.10 [6.05–17.01] | 0.17 [0.08–0.28] | 0.13 [0.10–0.16] | 2.22 [2.20–2.24] | 1.32 [1.25–1.36] |
| direct | native | 1.51 [1.50–1.54] | 2.75 [2.22–3.22] | 0.60 [0.59–0.61] | 0.41 [0.37–0.44] | 1.23 [1.21–1.26] | 0.62 [0.62–0.63] |
| direct | WASM (invalid) | 3.25 [3.03–3.38] | 3.21 [3.09–3.52] | 0.42 [0.40–0.45] | 0.40 [0.38–0.41] | 2.57 [2.54–2.62] | 0.90 [0.89–0.92] |
| agents-100 | native | 0.82 [0.78–0.83] | 0.81 [0.78–0.83] | 0.99 [0.96–1.03] | 1.00 [0.96–1.06] | 0.98 [0.95–1.00] | 0.98 [0.95–1.00] |
| agents-100 | WASM (invalid) | 0.87 [0.77–0.98] | 0.83 [0.78–0.86] | 0.97 [0.85–1.11] | 1.00 [0.94–1.06] | 0.80 [0.80–0.81] | 0.80 [0.78–0.81] |
| team-3 | native | 0.61 [0.60–0.62] | 0.86 [0.69–0.94] | 1.42 [1.39–1.46] | 1.13 [1.09–1.18] | 0.57 [0.56–0.58] | 0.71 [0.65–0.76] |
| team-3 | WASM (invalid) | 1.39 [1.34–1.45] | 0.96 [0.85–1.18] | 1.06 [1.03–1.09] | 1.06 [0.89–1.18] | 1.19 [1.16–1.20] | 0.67 [0.65–0.68] |
| runtime-http | native | 1.33 [1.24–1.40] | 1.73 [1.57–1.81] | 0.71 [0.67–0.76] | 0.58 [0.56–0.61] | 1.00 [0.99–1.02] | 0.75 [0.73–0.76] |
| runtime-http | WASM (invalid) | 3.67 [3.36–3.82] | 2.16 [2.00–2.32] | 0.47 [0.45–0.52] | 0.50 [0.48–0.53] | 2.25 [2.19–2.32] | 1.10 [1.08–1.11] |
| start-runtime | native | 3.40 [3.21–3.79] | 7.71 [7.22–7.99] | 0.25 [0.23–0.26] | 0.17 [0.17–0.17] | 1.27 [1.26–1.28] | 1.00 [0.99–1.02] |
| start-runtime | WASM (invalid) | 8.47 [8.13–9.01] | 5.83 [5.59–6.16] | 0.20 [0.19–0.20] | 0.19 [0.19–0.20] | 3.00 [2.91–3.09] | 1.00 [0.98–1.04] |
| embedMany-3 | native | 1.53 [1.49–1.58] | 2.64 [2.24–3.33] | 0.50 [0.49–0.51] | 0.34 [0.29–0.41] | 0.97 [0.97–0.98] | 1.03 [0.98–1.06] |
| embedMany-3 | WASM (invalid) | 3.75 [3.60–3.84] | 3.58 [2.72–4.32] | 0.35 [0.33–0.37] | 0.29 [0.22–0.36] | 2.47 [2.40–2.50] | 1.20 [1.19–1.24] |
| embedMany-256 | native | 3.58 [2.86–4.14] | 4.92 [4.52–5.43] | 0.22 [0.21–0.24] | 0.19 [0.18–0.21] | 1.34 [1.33–1.35] | 0.73 [0.72–0.75] |
| embedMany-256 | WASM (invalid) | 3.23 [2.52–3.66] | 3.18 [2.85–3.50] | 0.31 [0.29–0.33] | 0.30 [0.28–0.33] | 2.49 [2.45–2.57] | 1.22 [1.19–1.24] |
| embedMany-3 | WASM repeat | 3.81 [3.61–4.34] | 3.45 [3.26–3.77] | 0.33 [0.30–0.34] | 0.31 [0.30–0.31] | 2.42 [2.35–2.49] | 1.19 [1.16–1.22] |
| embedMany-256 | WASM repeat | 3.11 [2.44–3.58] | 3.13 [2.85–3.47] | 0.32 [0.30–0.35] | 0.29 [0.28–0.30] | 2.53 [2.46–2.57] | 1.23 [1.18–1.27] |

All table rows used Node defaults. WASM measured agents-100 first with 5 s after each of its 16 timing processes. These 80 seconds count toward the total duration. Earlier WASM attempts exceeded the 2.0 load limit at 2.42, 2.19 and 2.60. Raw samples are in `/tmp/claude-0/s/208457560084/scratchpad/codex/ci1/out/steady-native.json`, `/tmp/claude-0/s/208457560084/scratchpad/codex/ci1/out/steady-wasm.json` and `/tmp/claude-0/s/208457560084/scratchpad/codex/ci1/out/wasm-embeddings.json` on the measurement host.

## After the embedding slice (2026-12-29, 11:05 UTC+7)

Commit `e5168068`, release build, six workloads, native, same baseline and machine. The run is valid: peak one-minute load 1.57, mean other busy cores 0.27, 188.7 s. A WASM run right after it is invalid (peak load 5.5, another user's browser tests), so it has no numbers here.

| Workload | CPU young | CPU steady | Throughput young | Throughput steady | Anon steady |
|---|---:|---:|---:|---:|---:|
| simple | 0.91 [0.84–1.00] | 0.92 [0.67–1.48] | 0.95 [0.86–1.03] | 0.91 [0.68–1.07] | 0.62 [0.61–0.64] |
| one-tool | 0.99 [0.86–1.10] | 1.06 [0.83–1.53] | 0.98 [0.93–1.03] | 0.84 [0.66–0.96] | 0.63 [0.60–0.71] |
| embedMany-3 | 0.76 [0.67–0.90] | 1.23 [0.92–1.51] | 1.07 [0.90–1.18] | 0.84 [0.78–1.01] | 0.96 [0.95–0.98] |
| embedMany-256 | 0.83 [0.77–0.93] | 0.90 [0.81–0.96] | 1.24 [1.14–1.34] | 1.07 [1.03–1.13] | 0.73 [0.72–0.75] |
| create-session | 1.67 [1.25–6.39] | 7.70 [6.40–8.27] | 0.35 [0.14–0.45] | 0.13 [0.12–0.15] | 1.12 [1.11–1.13] |
| runtime-http | 1.37 [1.28–1.42] | 1.65 [1.50–1.87] | 0.68 [0.66–0.73] | 0.60 [0.54–0.66] | 0.75 [0.72–0.76] |

- The slice changed `embedMany`: 256 texts went from 4.92 to 0.90 times the CPU of 0.1.19 in a steady process, 3 texts from 2.64 to 1.23. The other rows should be equal to the run above. They are, within the spread of the blocks, except one-tool (1.30 before, 1.06 now). Only small shared rules changed there, so read it as noise until the next run.
- Peak RSS stays above 0.1.19: 1.22 to 1.39 times in these six rows.
- Raw samples are in `/tmp/claude-0/s/763907077471/scratchpad/bench5/native.json` on the measurement host.

## Release build of 046cac90 (2026-12-30, 00:11 UTC+7)

Commit `046cac90`, release build of all binaries, same baseline and machine. The Rust SDK alone was measured as a separate subject for the first time. It uses no Node.js, N-API or WebAssembly.

**Native against 0.1.19, valid run**: 8 workloads, peak one-minute load 1.91, mean other busy cores 0.37.

| Workload | CPU young | CPU steady | Throughput young | Throughput steady | p95 ms young | p95 ms steady | Peak RSS |
|---|---:|---:|---:|---:|---:|---:|---:|
| simple | 0.50 [0.44–0.56] | 0.74 [0.45–1.00] | 1.75 [1.61–1.95] | 1.12 [0.72–1.63] | 3.76 → 1.66 | 1.96 → 2.96 | 1.24 |
| one-tool | 0.56 [0.50–0.60] | 0.56 [0.47–0.65] | 1.63 [1.52–1.83] | 1.58 [1.46–1.77] | 6.21 → 3.84 | 3.28 → 2.31 | 1.20 |
| stream-reader | 1.01 [0.98–1.04] | 0.88 [0.83–0.93] | 0.93 [0.90–0.96] | 1.01 [0.95–1.06] | 12.50 → 14.17 | 12.76 → 12.26 | 1.29 |
| steps-3x4 | 0.58 [0.55–0.61] | 0.40 [0.38–0.43] | 2.00 [1.87–2.15] | 2.21 [2.03–2.37] | 13.96 → 8.51 | 16.61 → 5.10 | 1.08 |
| create-session | 0.31 [0.19–0.76] | 0.77 [0.51–1.11] | 1.94 [1.06–2.75] | 1.33 [0.91–2.03] | 0.08 → 0.04 | 0.04 → 0.03 | 1.14 |
| direct | 1.18 [1.09–1.24] | 1.46 [1.26–1.65] | 0.81 [0.78–0.89] | 0.66 [0.63–0.72] | 3.91 → 4.71 | 1.90 → 3.31 | 1.18 |
| runtime-http | 0.96 [0.94–0.99] | 1.20 [1.07–1.33] | 1.04 [1.01–1.08] | 0.89 [0.81–0.98] | 8.67 → 8.17 | 6.29 → 8.76 | 1.21 |
| start-runtime | 1.84 [1.69–2.02] | 2.44 [1.52–4.19] | 0.53 [0.50–0.58] | 0.48 [0.38–0.68] | 2.02 → 3.74 | 1.57 → 3.38 | 1.21 |

p95 is the elapsed time of one operation, 0.1.19 → workspace.

- Within the [targets](../../scripts/perf/product/targets.json) in both plans: simple request, one tool, streaming, 3 steps with 4 tools. The 2.00 of 3 steps with 4 tools in the young plan is exactly the limit.
- Not settled: `runtime-http`. This run gives 0.96 young and 1.20 steady against a limit of 1.10. The blocks of the steady plan range from 1.07 to 1.33.
- Outside: `start-runtime`, and the peak RSS of every row. `direct` has no target and is slower than 0.1.19.
- p95 got worse in the steady plan for the simple request (1.96 → 2.96 ms), `runtime-http` and `direct`, although the mean of the simple request is better.
- The steady plan spreads widely, because a single garbage collection moves the mean of a block. Medians of several runs come with the next harness.

**Two runs before it were invalid** and have no numbers here: all 18 native workloads and all 18 WASM workloads, both with a peak load of 2.24 against the limit of 2.0. Therefore there is no valid WASM measurement of this commit yet, and none of `steps-8x12`, `observation`, `team-3`, `agents-100`, embedding and cold start on native.

**The Rust SDK alone**: `cargo bench --bench product` of [rust/consumer](../../rust/consumer/README.md), three runs, each workload in its own process, at least 40 operations and 3 s of warm-up, 25 batches.

| Workload | CPU µs per operation, median [runs] | Operations per s | p95 µs of the batch means | Peak RSS MB | Allocations per operation |
|---|---:|---:|---:|---:|---:|
| simple | 53.6 [53.5–53.7] | 18,657 | 54.1 | 6.8 | 311 |
| one-tool | 110.9 [110–111.4] | 9,017 | 113.4 | 7 | 572 |
| stream-reader | 2494.3 [2466.3–2569.2] | 401 | 2618 | 7 | 9,347 |
| steps-3x4 | 416.7 [412.4–418.8] | 2,399 | 428.9 | 7.2 | 2,369 |
| steps-8x12 | 2600.5 [2514.3–2732.1] | 385 | 3099.1 | 7.8 | 14,853 |
| create-session | 2 [2–2] | 500,000 | 2.1 | 5.3 | 28 |

The model and the tools are mocks in Rust, on one Tokio thread. The shapes are those of the TypeScript harness, but the mocks are different programs, so the two tables are not divided by each other. `runtime-http`, start and teams are not part of this benchmark yet.

Commands:

```sh
node scripts/perf/product/run.mjs native <npm 0.1.19> <release build of 046cac90> native.json \
  simple one-tool stream-reader steps-3x4 create-session direct runtime-http start-runtime
cargo bench --locked --manifest-path rust/consumer/Cargo.toml --bench product
```

Raw samples of the valid runs: [raw/2026-12-30-046cac90](raw/2026-12-30-046cac90).
