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

Each workload except cold start has two plans. Each plan runs four blocks with a fresh process per version and block, alternating npm first, workspace first, npm first, workspace first.

- `young` warms up for 40 operations. `steady` warms up for at least 40 operations and at least three seconds. The latter yields to the event loop every 128 warm-up operations so finalizers can run.
- Each process records 25 measured operations. JSON groups samples by plan and records the side, block and round. Negative rounds hold the first 40 warm-ups. Each block records the total warm-up count, elapsed ms and peak sampled load.
- Each process checks deterministic outputs, including tool receipts, events, HTTP bodies or vectors as applicable. SHA-256 digests must agree across versions, plans, blocks and diagnostic probes. A difference stops the run.

- CPU is mean process user plus system time in ms. Elapsed is mean wall time including mock time. Mock ms count HTTP response creation and pulls or simulated waits in the 600-delta stream. Other rows have zero mock time. Ranges show the lowest and highest block means.
- p50/p95/p99 use nearest ranks across individual elapsed times. With 100 observations p99 is the second slowest, close to the worst sample. JSON includes CPU and mock percentiles. Throughput is operations per second over total elapsed time. The batch of 100 agents counts as one operation.
- Cold start measures 16 fresh processes per side, from immediately before launch through the first simple reply, including Node startup and core import. There is no warm-up. Each block contributes one sample, so p95 and p99 are both the maximum. The environment records core WASM bytes raw and gzipped, and the host's `sdk.node` bytes when available.
- On Linux, `anonBytes` and `fileBytes` come from `RssAnon` and `RssFile` in `/proc/self/status`. Timing blocks take snapshots after import and at the end. Anonymous memory ratios use mean end snapshots, including Node and the heap. File-backed pages include mapped libraries. Cold start samples only the end during timing and gets the import split in the memory probe.
- Each workload also has a separate memory probe per version, shared by both plans. `v8AllocatedBytes` estimates V8 allocations per operation from heap growth between collections, including reclaimed objects. Negative deltas from consecutive collections are kept. It excludes the native Rust heap and WASM linear memory. RSS covers the whole process. We report RSS after import, growth over five operations after three warm-ups, process peak RSS, and WASM linear bytes across loaded modules. Growth uses RSS before the final collection. The memory probe takes its final Linux split after that collection. Cold diagnostics include the import and one operation. Timing processes never force GC.
- A separate WASM probe counts calls to JS imports and Rust exports for one operation. JSON also reports `toRustWithoutGlue`, excluding allocator, exception, initialization and reference helpers.
- Ratios divide workspace by npm using pooled means. Brackets give the minimum and maximum of the paired block ratios. Throughput uses inverse elapsed time. Lower CPU and peak RSS and higher throughput are better. [targets.json](targets.json) distinguishes the [maintainer's native targets](../../../docs/plans/rust-core-first.md#performance) from proposed extensions. Peak RSS checks one aspect of memory. All targets are advisory. WASM establishes a separate baseline.

For `agents-100` on WASM, the runner waits five seconds after each timing process exits. This spaces out the CPU-intensive workers. It records one load reading per second in these gaps. The gaps count toward total duration and the validity check, outside operation timings.

A valid run requires the printed limits on peak sampled one-minute load and mean other busy cores, estimated from system and process CPU deltas. Invalid runs save samples with `valid: false` and exit 2. Windows lacks load averages.

`steps-3x4` and `steps-8x12` each use one run. `session-3x4` reuses the P1 fixture with three runs of four calls. `session-3x4-resolver` forwards `resolveModel` to its base implementation, exercising the general registry path with identical metadata. Setup rows include close. The team awaits three workers and runs the lead.

## Earlier runners

For overlapping product measurements this replaces `scripts/perf/p1-smoke.mjs`, `p1-agent-ab.mts`, `p2-wire-ab.mts`, `p3-boundary-ab.mts`, `arch16/run.mjs`, `arch17-first-session.mjs`, `arch17-setup.mjs`, `arch18-provider/run.mjs` and `crossings.mjs`. These remain for historical, engineering and specialist comparisons. The old smoke compares two engineering builds.
