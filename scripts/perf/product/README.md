# Offline product benchmarks

Use Node 24, the workspace Rust toolchain and a quiet machine. Prepare a new, empty baseline directory once. The npm lock pins 0.1.19 and its dependencies with registry URLs and SHA-512 integrity hashes.

```sh
pnpm install --frozen-lockfile
CARGO_BUILD_JOBS=4 pnpm rust:artifacts
pnpm workspace:build
node scripts/perf/product/prepare.mjs /tmp/sdk-npm-0.1.19
node scripts/perf/product/run.mjs native /tmp/sdk-npm-0.1.19 . native.json
node scripts/perf/product/run.mjs wasm /tmp/sdk-npm-0.1.19 . wasm.json
```

Both input directories contain `node_modules` with core and provider-openai. Append workload names after the output path to select rows. The runner verifies the active backend, disables native addons for WASM and blocks global fetch. HTTP uses an in-memory Responses stream.

## How to read a run

Each steady-state workload has four blocks. Each block starts a fresh process per version, alternating npm first, workspace first, npm first, workspace first. Each process warms up 40 times and records 25 operations. JSON includes the block, side and round, with negative rounds for warm-up. Each process checks deterministic outputs, including tool receipts, events, HTTP bodies or vectors as applicable. SHA-256 digests must agree across versions, blocks and diagnostic probes. A difference stops the run.

- CPU is mean process user plus system time in ms. Elapsed is mean wall time including mock time. Mock ms count HTTP response creation and pulls or simulated waits in the 600-delta stream. Other rows have zero mock time. Ranges show the lowest and highest block means.
- p50/p95/p99 use nearest ranks across individual elapsed times. With 100 observations p99 is the second slowest, close to the worst sample. JSON includes CPU and mock percentiles. Throughput is operations per second over total elapsed time. The batch of 100 agents counts as one operation.
- Cold start measures 16 fresh processes per side, from immediately before launch through the first simple reply, including Node startup and core import. There is no warm-up. Each block contributes one sample, so p95 and p99 are both the maximum. The environment records core WASM bytes raw and gzipped, and the host's `sdk.node` bytes when available.
- Memory runs in separate processes. `v8AllocatedBytes` estimates V8 allocations per operation from heap growth between collections, including reclaimed objects. Negative deltas from consecutive collections are kept. It excludes the native Rust heap and WASM linear memory. RSS covers the whole process. We report RSS after import, growth over five operations after three warm-ups, process peak RSS, and WASM linear bytes across loaded modules. Cold diagnostics include the import and one operation. Timing processes never force GC.
- A separate WASM probe counts calls to JS imports and Rust exports for one operation. JSON also reports `toRustWithoutGlue`, excluding allocator, exception, initialization and reference helpers.
- Ratios divide workspace by npm. Lower CPU and peak RSS and higher throughput are better. [targets.json](targets.json) distinguishes the [maintainer's native targets](../../../docs/plans/rust-core-first.md#performance) from proposed extensions. Peak RSS checks one aspect of memory. All targets are advisory. WASM establishes a separate baseline.

A valid run requires the printed limits on peak sampled one-minute load and mean other busy cores, estimated from system and process CPU deltas. Invalid runs save samples with `valid: false` and exit 2. Windows lacks load averages.

`steps-3x4` and `steps-8x12` each use one run. `session-3x4` reuses the P1 fixture with three runs of four calls. `session-3x4-resolver` forwards `resolveModel` to its base implementation, exercising the general registry path with identical metadata. Setup rows include close. The team awaits three workers and runs the lead.

## Earlier runners

For overlapping product measurements this replaces `scripts/perf/p1-smoke.mjs`, `p1-agent-ab.mts`, `p2-wire-ab.mts`, `p3-boundary-ab.mts`, `arch16/run.mjs`, `arch17-first-session.mjs`, `arch17-setup.mjs`, `arch18-provider/run.mjs` and `crossings.mjs`. These remain for historical, engineering and specialist comparisons. The old smoke compares two engineering builds.
