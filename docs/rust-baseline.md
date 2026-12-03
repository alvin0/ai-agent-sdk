# Rust migration baseline

The original implementation is SDK 0.1.18 at commit
`50bf1500f0144602574e32d6882fc44b44488040`. The baseline used a detached worktree with a frozen pnpm
install. Build artifacts and the original lockfile came from that worktree.

## Compatibility surface

The original package graph has 29 packages and 48 workspace dependency edges. [Package graph check](../scripts/check-package-graph.mts)

| Manifest runtime | Published package suffixes under `@alvin0/ai-agent-sdk-` |
| --- | --- |
| Universal (20) | `core`, `decision-adapter`, `mcp`, `mcp-server`, `observability-fetch`, `observability-otel`, `protocol-anthropic-messages`, `protocol-gemini-interactions`, `protocol-openai-chat-completions`, `protocol-responses`, `provider-anthropic`, `provider-antigravity`, `provider-codex`, `provider-copilot`, `provider-gemini`, `provider-http`, `provider-openai`, `provider-typesafe`, `sandbox`, `testkit` |
| Node (8) | `a2a`, `auth-node`, `instructions-node`, `mcp-node`, `mcp-node-server`, `observability-node`, `sandbox-node`, `skill-filesystem` |
| Browser (1) | `observability-browser` |

The core manifest exports eight module entry points alongside `./package.json`. The compiled baseline
exposes 144 runtime exports at the root, 111 under `./agent`, 12 under `./memory`, 11 under
`./provider`, 27 under `./skills`, 38 under `./tools`, 16 under `./embedding`, and 8 under
`./observability`. Each module entry has a TypeScript declaration target. Compare the actual
published declarations and export names when migrating an entry point, since matching counts cannot
establish API compatibility. [Core package](../packages/core/package.json)

The API parity run matched 49 JavaScript entry points and 49 TypeScript type entry
points across all 29 original packages. It matched 934 runtime export names across 100 distinct
runtime export-target variants, 222 recursive declaration pairs, and 29 package JSON exports.
Declaration differences were restricted to class-private members in `BlockAssembler`, `History`,
`AgentMemory`, `AgentTeam`, `ContextCompactor`, and `McpClientConnection`. The three consumer
declaration barrel hashes matched the original.
The workerd facade's export checks use static resolution. Its execution is covered by the packed
runtime contracts. [API parity check](../scripts/check-public-api.mjs)

The existing packed core fixtures exercise the JavaScript and declaration entry points in a
standards-only host, Node.js, Chromium, and Cloudflare's local Worker runtime. They assert provider
registration, admission, completion, cancellation, compaction, optimizations, accounting, and
runtime isolation. Existing contract tests cover package identity, provider conformance, embedding,
and SSE equivalence. [Packed tests](../packages/core/scripts/test-packed.mts) · [Contract tests](../tests/contract)

The baseline uses strict TypeScript and dependency boundary checks for package direction, circular
dependencies, agent internals, and runtime imports. ESLint rejects inline overrides and enforces
limits on function length, module length, nesting, and complexity. The CI workflow also tests
boundary rejection with invalid fixtures and checks packed artifacts and the supply chain.
[ESLint policy](../eslint.config.mjs) · [Dependency policy](../.dependency-cruiser.cjs) · [CI workflow](../.github/workflows/ci.yml)

## Original quality gates

The gate runs used macOS arm64 and pnpm 11.25.0. Dependency-cruiser requires a supported Node line.
The host's pnpm initially resolved Homebrew Node 25.6.1 in child processes. Putting Node 24.9.0 first
on `PATH` allowed the original boundary gate to finish.

| Original gate | Result |
| --- | --- |
| Frozen install, workspace build, CLI build | Passed |
| Workspace typecheck and root `tsc --noEmit` | Passed |
| ESLint configuration and package lint | 19 configuration tests passed. Package lint passed. |
| Package graph, source dependency graph, agent and runtime boundaries | Passed |
| Negative boundary fixtures | Seven invalid workspaces rejected and one valid workspace accepted |
| Documentation and human coverage | 29 package READMEs and 25 commands checked. Website build passed. |
| Root Vitest unit and contract run | 379 files passed, with 5,003 tests passed and two QuickJS tests skipped. Both skipped tests passed in a targeted rerun with the pinned optional QuickJS fixture. |
| Package-owned tests | Passed, including 1,311 tests in 90 core files |
| Packed workspace | `publint`, ESM declaration checks, and every package runtime fixture passed. The core matrix covered standards-only, Node.js, Chromium, local workerd, and declaration checks. |
| Portable no-follow | Node.js, Chromium, local workerd, and Deno 2.9.6 passed. [Deno release](https://github.com/denoland/deno/releases/tag/v2.9.6) |
| Generation oracle | All 32 stored cases matched |
| Production advisory audit | Failed on one critical advisory in `cross-spawn@7.0.6` through `@modelcontextprotocol/client@2.4.0` in MCP and MCP Node. [GitHub advisory](https://github.com/advisories/GHSA-ghv9-86vm-4v8m) |

## Migration verification

| Gate | Result |
| --- | --- |
| Public contract | 29 original packages, 49 JS and 49 declaration entry points, 934 runtime export names, 100 conditional targets and 222 recursive declaration pairs matched. |
| Test suites | The default, forced Native, and forced WASM root runs each passed 5,173 tests in 410 files. All 28 package Vitest suites passed 2,742 tests in 203 files. The browser observability package passed its packed Chromium fixture. |
| Packed workspace | All 29 original packages passed the normal packed release checks, including `publint`, ESM declaration checks and installed runtime fixtures. |
| Eight Rust-backed packages | The packed matrix selected Native in Node and Bun and exercised real WASM in Chromium and local workerd. A2A retained its Node-only surface, with a WASM fallback. The four codecs passed with both the archived and current core. |
| Direct Rust | The extracted Cargo archive passed 158 unit tests and three async host integration tests offline with all seven optional features. A separate application passed three downstream tests and ran an async turn plus all three companion policies offline. |
| Bindings | 113 binding contracts passed, covering core, four wire codecs, three companions, and backend version checks. Generated WASM declaration type checks also passed. |
| Architecture and supply chain | TypeScript lint and type checks passed. The runtime scan checked 1,687 files across 21 portable packages. The source dependency graph passed. Rustfmt, strict host and wasm32 Clippy, crate dependency policy, Cargo advisories and the production npm audit passed. |
| Runtime isolation | Installed packages passed the redirect tests in Node, Deno 2.9.6, Chromium and local workerd. Wrangler's deployment dry run included WASM and excluded the native addon and loader. |

The default suite passed using `VITEST_MAX_WORKERS=2` after two original deadline tests timed
out during concurrent Docker compilation. The 47 sandbox kernel acceptance checks passed on
macOS with the standard addon loader and with `--no-addons`.

The tested direct-use Cargo archive was 80,849 bytes with SHA-256
`b512a1b85a3be67938f8139629f5dbccd527358ab3a508d224d3bd32e6c7fd31`.

With Wrangler 4.127.1 and `preserve_file_names: true`, a Worker importing the core and all four
protocols returned HTTP 200 in source preview before the fix. The deployment output contained
one `sdk_bg.wasm` shared by five imports. Running that output with `--no-bundle` failed at
startup with a WebAssembly `LinkError`. The corrected output contained five distinct modules
whose SHA-256 digests matched the installed packages. The W8 Worker ran the core, four wire
codecs, MCP, and Sandbox against seven package-specific WASM modules. Both workerd registry
modes passed with their hashes matching the installed packages.
Wrangler measured 3,175.90 KiB uncompressed and 759.27 KiB gzipped, compared with 2,137.84 and
527.38 KiB for the W7 fixture that covered five packages. One W8 local startup profile recorded
28.6 ms active CPU in a 63.5 ms window, including 8.0 ms of garbage collection.
[Combined fixture](../scripts/test-packed-worker-matrix.mts) · [Wrangler startup](https://developers.cloudflare.com/workers/wrangler/commands/workers/#startup)

The Worker matrix also drives two streams over HTTP on a loopback socket. The client
receives the first assistant delta while the provider is waiting. In the first run the
client releases the provider, observes one tool call and its paired result, then receives
the second model response. In the second run the client aborts the HTTP request. The
test polls an independent status route until the provider has observed cancellation,
the runtime has closed and the tool execution count is zero. The fixture sends blank
NDJSON keepalives during the pause, with one pending SDK iterator read. Its September
2026 compatibility date opts in to request disconnect signals. Both module registries
passed on the ABI 2 archives with Node 24.9 and 22.22 as HTTP clients.
[HTTP client](../scripts/contracts/worker-stream.mts) · [Worker](../scripts/fixtures/packed-worker-matrix/http-stream.mjs) · [Cloudflare request signal](https://developers.cloudflare.com/workers/configuration/compatibility-flags/#enable-requestsignal-for-incoming-requests)

Provider wire and tool tests use deterministic inputs, including streamed tool calls and
cancellation. MCP and A2A also exercised their existing clients and servers over local transports.
No live model generation was needed for these comparisons.

Hosted Cloudflare deployment remains pending until an approved account and disposable Worker
destination are available. Actual Windows OS checks on the configured GitHub-hosted x64 and
arm64 runners also remain pending. The local evidence covers Wrangler's emitted bundle in
workerd, Windows MSVC cross-builds, and the Windows x64 binary running under Wine. [CI](../.github/workflows/ci.yml) · [Next.js Edge findings](rust-next-edge.md)

## Benchmark method

[The benchmark script](../scripts/benchmark-rust-runtime.mjs) uses the public SDK to run two
offline provider rounds per turn. The first round emits a tool call fulfilled by an asynchronous
JavaScript callback. The second emits 16 text chunks. The script compares the observed text with the
fixture, checks callback timing, and records the event count. Sequential and 16-at-a-time runs use
fresh sessions. Turn latency runs from `stream()` through the settled result. Throughput and
CPU time include session and registry construction. Peak RSS, heap growth, and RSS growth are
process metrics. Growth is sampled after a loop turn and explicit GC. Timing arrays are
allocated before the memory baseline. First-turn latency and import time come from fresh Node
processes, with elapsed timings based on a monotonic clock.

Use the same Node executable and operating system for all variants to measure the binding
difference without changing the JavaScript engine. A Node-hosted WASM measurement describes its
binding cost in Node. The packed Worker suite supplies separate Edge runtime evidence.

```sh
git worktree add --detach /tmp/ai-agent-sdk-rust-baseline-50bf150 50bf150
pnpm --dir /tmp/ai-agent-sdk-rust-baseline-50bf150 install --frozen-lockfile
pnpm --dir /tmp/ai-agent-sdk-rust-baseline-50bf150 --filter @alvin0/ai-agent-sdk-core build
node --expose-gc scripts/benchmark-rust-runtime.mjs \
  /tmp/ai-agent-sdk-rust-baseline-50bf150/packages/core/dist/index.js typescript - 1000 1
```

Repeat each configuration with concurrency `1` and `16`. The command accepts optional paths to
packed archives or binaries and reports their sizes in bytes. A Rust run requires the backend
marker path in place of `-` and asserts that the public entry activated the expected backend.
To compare a packaged candidate, put the candidate SDK and the matching native carrier into the
same consumer `node_modules`. Run both entry points with the same Node executable.

```sh
sdk=/path/to/consumer/node_modules/@alvin0/ai-agent-sdk-core
marker="$sdk/dist/internal/rust-runtime/index.js"
node --expose-gc scripts/benchmark-rust-runtime.mjs "$sdk/dist-node/index.js" native "$marker" 1000 1
node --expose-gc scripts/benchmark-rust-runtime.mjs "$sdk/dist-web/index.js" wasm "$marker" 1000 1
```

On macOS arm64, the candidate packed SDK also resolved its WASM entry from a bare npm package
import in Deno 2.9.6. The fixture completed a scripted turn with asynchronous tool approval,
callback execution, output replacement, streaming, report identity, and malformed approval
rejection. It passed with the matching macOS native carrier installed, using only the consumer
directory read permission.
[Packed tool fixture](../packages/core/fixtures/shared/tool-stream.js)

## Measured results

Node 24.9.0 on macOS arm64, Apple M4. Each cell is the median of five fresh processes that
completed 100 warm-up turns and 1,000 measured turns. Cold import and first-turn figures use the
sequential runs. The run order rotated among the archived TypeScript, W7 Native and WASM, and
final W8 Native and WASM. All 50,000 measured turns emitted 38 events, including 16 text deltas,
and passed the callback and result checks. Outside the timed intervals, each of the 40 Rust
processes recorded nine calls to the active Rust turn driver on a separate fixture turn.

| Cold startup | Original TypeScript | Native | WASM |
| --- | ---: | ---: | ---: |
| Import time, ms | 52.4 | 82.2 | 82.9 |
| First turn, ms | 11.5 | 12.4 | 13.9 |

| Warm metric | TypeScript ×1 | Native ×1 | WASM ×1 | TypeScript ×16 | Native ×16 | WASM ×16 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Turns per second | 1,118 | 973 | 1,023 | 1,153 | 1,124 | 1,172 |
| CPU seconds per 1,000 turns | 1.154 | 1.308 | 1.280 | 1.131 | 1.164 | 1.163 |
| End-to-end turn p50 / p95, ms | 0.788 / 1.182 | 0.898 / 1.325 | 0.851 / 1.283 | 13.047 / 16.688 | 13.975 / 16.323 | 13.586 / 16.118 |
| Tool emission to callback entry p50 / p95, ms | 0.106 / 0.152 | 0.131 / 0.189 | 0.123 / 0.181 | 1.527 / 2.640 | 1.786 / 3.666 | 1.673 / 3.096 |
| Async callback body p50 / p95, ms | 0.001 / 0.002 | 0.002 / 0.003 | 0.002 / 0.002 | 0.017 / 0.029 | 0.021 / 0.039 | 0.017 / 0.033 |
| Turn start to first text p50 / p95, ms | 0.527 / 0.743 | 0.585 / 0.814 | 0.562 / 0.815 | 8.173 / 11.673 | 8.396 / 11.037 | 8.134 / 10.704 |
| Provider text to consumer p50 / p95, ms | 0.011 / 0.017 | 0.013 / 0.019 | 0.012 / 0.018 | 0.160 / 0.215 | 0.169 / 0.252 | 0.154 / 0.220 |
| Peak RSS, MiB | 296.7 | 316.3 | 307.6 | 288.9 | 306.3 | 300.1 |
| Heap growth after GC, MiB | 8.4 | 9.6 | 10.6 | 8.4 | 9.6 | 10.8 |
| RSS growth after GC, MiB | 189.0 | 203.8 | 179.7 | 181.0 | 194.2 | 171.4 |

At 16-way concurrency, W8 used about 3% more CPU than the archived TypeScript on both Rust
backends. Sequential peak RSS rose by 19.6 MiB on Native and 10.9 MiB on WASM. W7-to-W8 Native
throughput moved from 1,123 to 1,124 turns/s in the same rotation and p95 from 16.834 to 16.323 ms.
WASM throughput moved from 1,195 to 1,172 turns/s and p95 from 15.466 to 16.118 ms. The provider
and the tool were offline fixtures.

The cold deltas below use the unrounded medians. The import timer covers the SDK and agent
entries in a fresh Node process. The first-turn timer starts after import.

| W8 cold delta | Against archived TypeScript | Against same-backend W7 |
| --- | ---: | ---: |
| Native import | +29.85 ms (+57.0%) | +13.15 ms (+19.0%) |
| WASM import | +30.55 ms (+58.4%) | +3.21 ms (+4.0%) |
| Native first turn | +0.85 ms (+7.4%) | −0.02 ms (−0.2%) |
| WASM first turn | +2.39 ms (+20.8%) | +0.26 ms (+1.9%) |

The earlier pre-audit versus W6 rotation measured 16-way p95 of 15.785 to 16.198 ms on Native
and 15.433 to 15.716 ms on WASM. These rotations sampled different host conditions. The focused
W6 bundled loader comparison recorded a Native import/first-turn median change from
67.2/14.3 to 63.5/13.8 ms and a WASM change from 78.5/13.5 to 79.9/14.9 ms.


<details>
<summary>Earlier W7 rotation against the archival TypeScript packages</summary>

| Cold startup | Original TypeScript | Native | WASM |
| --- | ---: | ---: | ---: |
| Import time, ms | 53.7 | 75.7 | 82.0 |
| First turn, ms | 11.3 | 13.5 | 13.8 |

| Warm metric | TypeScript ×1 | Native ×1 | WASM ×1 | TypeScript ×16 | Native ×16 | WASM ×16 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Turns per second | 1,094 | 856 | 967 | 1,176 | 1,060 | 1,104 |
| CPU seconds per 1,000 turns | 1.188 | 1.462 | 1.343 | 1.134 | 1.246 | 1.230 |
| End-to-end turn p50 / p95, ms | 0.811 / 1.248 | 0.969 / 2.092 | 0.867 / 1.625 | 13.040 / 15.862 | 14.374 / 17.569 | 13.951 / 17.043 |
| Tool emission to callback entry p50 / p95, ms | 0.109 / 0.157 | 0.141 / 0.256 | 0.124 / 0.212 | 1.548 / 2.578 | 1.871 / 2.780 | 1.751 / 4.362 |
| Async callback body p50 / p95, ms | 0.001 / 0.002 | 0.002 / 0.003 | 0.002 / 0.003 | 0.017 / 0.030 | 0.022 / 0.044 | 0.018 / 0.033 |
| Turn start to first text p50 / p95, ms | 0.540 / 0.763 | 0.635 / 1.269 | 0.572 / 0.997 | 8.106 / 10.858 | 8.889 / 12.165 | 8.632 / 11.841 |
| Provider text to consumer p50 / p95, ms | 0.011 / 0.018 | 0.014 / 0.024 | 0.012 / 0.021 | 0.159 / 0.218 | 0.184 / 0.264 | 0.169 / 0.242 |
| Peak RSS, MiB | 294.2 | 311.4 | 308.8 | 289.3 | 303.7 | 299.9 |
| Heap growth after GC, MiB | 8.4 | 9.6 | 10.7 | 8.4 | 9.5 | 10.7 |
| RSS growth after GC, MiB | 187.0 | 200.2 | 175.9 | 181.6 | 192.2 | 167.5 |

</details>

## Focused benchmarks

The tool text benchmark measured the production truncation and fingerprint wrappers in fresh
Node 24.9.0 processes on macOS arm64. It compares a common mixed UTF-16 input, including a lone
surrogate, on all three backends and checks output parity using UTF-16 digests. Each figure is the
median of three warmed samples. Run `node scripts/benchmark-rust-tool-text.mjs` after building both
Rust artifacts and core. [Tool text benchmark](../scripts/benchmark-rust-tool-text.mjs)

| Input UTF-16 units / preview tokens | Truncation in µs, TS / native / WASM | Fingerprint in µs, TS / native / WASM |
| --- | ---: | ---: |
| 128 / 8 | 1.044 / 0.513 / 0.552 | 1.194 / 0.246 / 0.678 |
| 8,192 / 64 | 46.750 / 1.080 / 14.684 | 60.691 / 8.735 / 27.554 |
| 262,144 / 512 | 1,242.481 / 10.710 / 464.556 | 1,144.892 / 306.879 / 745.953 |

On the largest truncation input, peak process RSS was 81.3 MiB for TypeScript, 82.8 MiB for native,
and 128.8 MiB for WASM. Those figures include the runtime and buffers.

The `BlockAssembler` getter benchmark kept the same mix of block kinds across the original,
migration compatibility path, native, and WASM. It ran 17 interleaved samples after five warmups
with explicit GC before each sample. All four outputs matched. These are getter costs in
Node 24.9.0 on macOS arm64.

| Projection and block count | Original TS, ns | Compatibility TS, ns | Native, ns | WASM, ns |
| --- | ---: | ---: | ---: | ---: |
| Text, 2 | 142 | 161 | 996 | 302 |
| Truncated, 2 | 38 | 39 | 703 | 177 |
| Interrupted, 2 | 46 | 137 | 1,206 | 341 |
| Text, 32 | 1,259 | 1,141 | 2,927 | 1,246 |
| Truncated, 32 | 802 | 959 | 2,446 | 1,009 |
| Interrupted, 32 | 885 | 1,982 | 3,542 | 1,878 |
| Text, 128 | 5,053 | 6,595 | 8,844 | 6,829 |
| Truncated, 128 | 1,885 | 2,245 | 4,046 | 3,243 |
| Interrupted, 128 | 2,046 | 3,237 | 4,786 | 4,635 |

Native getter calls were slower at every measured size than the corresponding original JavaScript
getter. The largest relative penalty was the two-block interrupted projection. WASM approached
the original text projection cost at 32 blocks, while the two-block projections remained slower.

The stream admission microbenchmark repeatedly delivered equal-size deltas, block closures, and a
terminal event to the admission adapter. The original column models the original scalar counters
and `Set` updates. Each row is the median of 17 rotating samples after five warmups, with 1,000
streams per sample. The measurement covers admission only.

| Deltas / blocks per stream | Original counter model, ns/chunk | Compatibility TS | Native | WASM |
| --- | ---: | ---: | ---: | ---: |
| 64 / 1 | 15 | 6 | 544 | 20 |
| 64 / 4 | 14 | 10 | 627 | 62 |
| 1,024 / 1 | 14 | 18 | 487 | 10 |
| 1,024 / 4 | 6 | 10 | 372 | 30 |

The native per-chunk boundary adds hundreds of nanoseconds in this probe. WASM admission
approached the counter model with one long block.

The memory benchmark uses the actual original SDK and matches outputs across both Rust backends.
The results are medians of five warm samples under Node 24.9.0 on macOS arm64. The benchmark script
accepts the backend and its release addon or WASM artifact paths.
[Memory benchmark](../scripts/benchmark-rust-memory.mjs)

| Memory workload | Original TS, ms | Native, ms | WASM, ms |
| --- | ---: | ---: | ---: |
| 20,000 snapshot, update and forget cycles | 133.758 | 198.396 | 160.564 |
| 100 compaction prefixes of 50,000 messages | 35.985 | 38.865 | 39.338 |
| History projection of 50,000 messages with 1,000 exact replacements | 336.830 | 2.305 | 2.656 |

The memory cycles took 48.3% longer in native and 20.0% longer in WASM. The compaction prefix
took 8.0% and 9.3% longer, respectively. Indexed history projection ran 146× faster in native
and 127× faster in WASM for the measured input.

Embedding batching was measured in the same Node process with five alternating baseline and
candidate sample pairs. The harness checks the complete item-order digest, one-item lookahead,
and exact custom estimator callback counts. The numbers are candidate time divided by the
original TypeScript time. Lower values indicate shorter runs.
[Embedding benchmark](../scripts/benchmark-rust-embedding.mjs)

| Embedding workload | Compatibility TS | Native | WASM |
| --- | ---: | ---: | ---: |
| 76,800 ordinary inputs | 0.648× | 1.154× | 0.661× |
| 16,384 large inputs | 0.522× | 0.556× | 0.525× |
| 76,800 inputs with a custom estimator | 1.105× | 1.128× | 1.160× |

## Output validation and image retention

Captured child-output schemas used integer and UTF-16 length bounds. The warm static schema
benchmark ran 15 interleaved samples after five warmups in Node 24.9.0 on macOS arm64.

| Rows per validation | Original TS, µs | Compatibility TS, µs | Native, µs | WASM, µs |
| --- | ---: | ---: | ---: | ---: |
| 1 | 4.54 | 4.67 | 3.43 | 2.07 |
| 128 | 176.06 | 188.53 | 163.31 | 139.67 |
| 4,096 | 4,646.49 | 5,496.59 | 3,429.58 | 2,572.54 |

The differential checks exercised 2,448 comparisons, including the original
error and visit-limit ordering. Uncaptured JavaScript schemas use the accessor-sensitive host
implementation. [Schema validation](../packages/core/src/agent/tool/output-schema-validation.ts)

A warm image-retention workload repeatedly projected 200 cached images, preserving the latest
four. Five alternating, same-process samples measured 2,500 projections per sample. In the
Native comparison the original took 68.98 ms and the Rust-backed projection took 95.72 ms.
In the WASM comparison they took 78.92 ms and 166.50 ms. Each retained identical content and
accounted for duplicated tool-receipt bytes. The benchmark uses cached placeholder objects,
so little work is available to amortize the transfer of byte counts.
[Image retention](../packages/core/src/agent/history/image-retention.ts)

The embedding concurrency test used 8,192 synchronous batches at concurrency four with no
provider I/O. Across 31 samples in Node 24.9, medians were 26.19 ms for the original, 10.13 ms
for the TypeScript compatibility path, 93.85 ms for Native and 9.44 ms for WASM. Native took
8.26 µs more per batch than the original. This measures scheduler overhead. Real provider calls
also spend time on transport and inference. [Embedding limiter](../packages/core/src/composition/embedding/limiter.ts)

Diagnostic evidence selection on a 16,384-line log took 4.16 ms in the original, 3.50 ms in the
compatibility path, 3.45 ms in Native and 3.45 ms in WASM. On 64 lines, the medians were
32.1, 22.6, 24.0 and 39.5 µs respectively. The measurements retained the original JavaScript
text matching and compared the selected lines. [Evidence reducer](../packages/core/src/agent/tool/evidence-reducer.ts)

## Follow-up policy benchmarks

The managed synthesis guard benchmark ran 100,000 guards per sample with five warmed samples
per path in fresh Node 24.9.0 processes on macOS arm64. Each guard processed three observations,
five wake checks, and a final state read. The four paths produced the same checksum and each
passed 136 semantic tests. The median cost was 0.0220 µs per guard in the archived TypeScript,
0.0196 µs in the compatibility path, 2.7992 µs in Native, and 0.2723 µs in WASM.
Native added about 2.78 µs per guard in this synchronous workload.
[Managed synthesis integration](../packages/core/src/agent/team/managed-join.ts)

The history tool-pairing benchmark matched the full projected history from the archived TypeScript
implementation. It used five alternating paired rounds on macOS arm64 with Node 24.9.0. Ratios
divide candidate elapsed time by the corresponding original TypeScript sample.
[History pairing benchmark](../scripts/benchmark-history-tool-pairing.mjs)

| History projection | Repetitions per sample | Native ratio | WASM ratio |
| --- | ---: | ---: | ---: |
| 188 input messages and 10 synthetic results | 2,000 | 1.166× | 1.287× |
| 23,440 input messages and 1,288 synthetic results | 10 | 1.068× | 1.106× |
| 4,000 text-only messages | 200 | 0.529× | 0.461× |

Text-only histories use the host fast path. The mixed histories exercised Rust's tool-pairing
plan with bounded metadata batches.

The observation bus benchmark sent 2,000 public capture calls of mixed priority to a 256-slot
queue. Across three fresh Node 24.9.0 processes per configuration, each with 10 warm-ups and 20
measured captures per sample, median capture workload time moved from 28.734 to 28.309 ms in
Native and from 27.401 to 27.365 ms in WASM. Both changes were within run-to-run variation. A
separate original TypeScript process took 25.913 ms. Every path rejected 977 events, exported
256, and matched the health counters and export order. The accessor reentry case also retained
the same two events in the original order. [Observation bus](../packages/core/src/observability/bus.ts)

The duplicate tool-call ID benchmark seeded 15,000 history entries with 5,000 assistant tool
IDs. It alternated duplicate and all-new queries across five samples of 250 queries, after
100 warm-ups, with one fresh Node 24.9.0 process per backend on macOS arm64. The outputs and
unchanged-array identity matched. The indexed path cut each lookup from about 400 µs to under
1 µs. Setup timings cover the full history paths and include other migration changes.
[Duplicate tool-call handling](../packages/core/src/agent/loop/turn/content.ts)

| History input | Archived TypeScript | Compatibility | Native | WASM |
| --- | ---: | ---: | ---: | ---: |
| Live lookup, µs | 405.572 | 0.264 | 0.617 | 0.681 |
| Restored lookup, µs | 412.952 | 0.116 | 0.793 | 0.327 |
| Append setup, ms | 147.264 | 171.593 | 193.594 | 191.405 |
| Snapshot restore setup, ms | 69.887 | 85.817 | 87.617 | 177.855 |

The model context token estimator matched every archived TypeScript result. On macOS arm64 with
Node 24.9.0, the median of five alternating candidate-to-original elapsed-time ratios was
3.066× Native and 1.832× WASM for 2,000 runs over 64 mixed rows, 1.242× and 0.957× for 30 runs
over 16,384 mixed rows, and 1.104× and 1.801× for 30 runs over 16,384 text rows. Concurrent
builds made the large mixed samples particularly variable. [Context cost benchmark](../scripts/benchmark-context-token-cost.mjs)

The embedding admission benchmark made 30 `embedMany` requests with 2,048 declared token
estimates each. All paths rejected index 1,024 with zero provider calls. Across three alternating
Node 24.9.0 process medians on macOS arm64, the Native batch moved from 7.324 to 7.289 ms and
WASM from 7.301 to 5.942 ms, with wide sample variation. A separate original TypeScript sample
took 5.755 ms. [Embedding admission](../packages/core/src/embedding/request-policy.ts)

In the same benchmark setup, 100,000 default failover eligibility and cooldown pairs moved from
2.343 to 19.204 ms on Native and from 2.618 to 13.150 ms on WASM. Every result matched. An original
TypeScript sample took 1.903 ms. Moving the policy adds about 169 ns per pair on Native and 105 ns
on WASM in this synchronous fixture. [Failover](../packages/core/src/runtime/with-failover.ts)

### Final policy review

These benchmarks compare the post-audit W6 snapshot with the subsequent W7 Rust policy snapshot.

The compaction pruning benchmark used matched Native and WASM release bindings. Seven alternating
measured samples followed warm-up on macOS arm64 with Node 25.6.1. Each path matched the original
output, budget, and pruning events. The same run found slower replay in both Rust paths.

| Compaction case | Native before / after, ms | WASM before / after, ms |
| --- | ---: | ---: |
| Ordinary pruning | 0.363 / 0.171 | 0.400 / 0.194 |
| Large pruning | 50.595 / 33.323 | 55.676 / 35.572 |
| Wide pruning | 35.331 / 27.058 | 36.756 / 29.133 |
| Ordinary replay | 16.870 / 22.318 | 16.691 / 19.800 |
| Wide replay | 28.133 / 29.767 | 26.907 / 28.319 |

The registry benchmark used 12 provider declarations, 48 routes, and five warmed trials on
macOS arm64 with Node 25.6.1. All four paths passed 71 focused parity tests. The retention case
kept one live key after 10,000 successful register-and-dispose operations and 10,000 rejected
names while holding 400 disposer functions. [Model registry](../packages/core/src/runtime/registry.ts)

| Registry operation, µs | Prior release | Compatibility | Native | WASM |
| --- | ---: | ---: | ---: | ---: |
| Live retry-policy lookup | 0.012 | 0.012 | 0.202 | 0.032 |
| Two four-route replacements, full provider list, and lookup | 4.506 | 4.372 | 10.794 | 8.755 |
| Public agent configuration with mixed explicit and default selections | 3.939 | 3.938 | 4.171 | 4.633 |

Skill discovery refreshed equivalent locator snapshots with fixed activated skills. Three
alternating Node 25.6.1 processes on macOS arm64 each ran five timed rounds. With one skill and
four locator records, 1,000 refreshes took 24.80 to 25.77 ms on Native and 24.29 to 24.05 ms on
WASM. With eight skills and 32 records per skill, 120 refreshes took 56.05 to 53.00 ms on Native
and 60.20 to 52.43 ms on WASM. The timings apply to those two fixtures.
[Skill discovery](../packages/core/src/agent/skill/catalog-discovery.ts)

The delivery and ledger benchmark used three alternating Node 24.9.0 processes per backend
on macOS arm64, with eight warm-ups and 17 measured samples per process. A 1,000-event public
flush took 1.310 to 1.335 ms on Native and 1.143 to 1.198 ms on WASM. Finalizing a 64-report
ledger took 0.292 to 0.307 ms on Native and 0.318 to 0.246 ms on WASM. These changes were within
the observed process spread. Each backend passed 82 tests, including parity on usage totals,
getters, exporter acknowledgment errors, and the delivery window under concurrent capture.
[Observability bus](../packages/core/src/observability/bus.ts)

The trace benchmark rotated four fixtures over nine same-process samples on macOS arm64 with
Node 24. Every exported trace matched the prior release. The WASM stress run explicitly freed
162 of 162 handles, including failing getter cases. Linear memory moved from 18 to 19 pages on
the first pass and stayed at 19 pages on the next. [Trace export](../packages/core/src/agent/trace/trace-index.ts)

| Trace fixture | Native before / after, µs | WASM before / after, µs |
| --- | ---: | ---: |
| One ASCII span | 2.51 / 3.78 | 2.51 / 3.22 |
| One Unicode span | 2.46 / 3.77 | 2.54 / 3.27 |
| 256 ASCII spans | 407.09 / 542.27 | 402.75 / 509.43 |
| 256 Unicode spans | 422.65 / 556.12 | 404.50 / 500.82 |

The same rotation compared the per-observation privacy cache with an uncached candidate and W6.
Every output matched. Nested observations improved with caching in nine of nine paired runs on
each backend, with median reductions of 25.6% on Native and 9.2% on WASM against the uncached
candidate. Single-observation timings increased 13.1% and 8.7% against W6.
[Observation privacy](../packages/core/src/observability/privacy.ts)

| Privacy fixture | Native W6 / uncached / cached, µs | WASM W6 / uncached / cached, µs |
| --- | ---: | ---: |
| Single observation | 10.24 / 12.56 / 11.59 | 9.95 / 10.88 / 10.85 |
| Nested observations | 212.00 / 280.68 / 209.01 | 217.10 / 237.68 / 218.55 |

## WASM resource ownership

The isolated resource audit used Node 24.9.0 on macOS arm64 with the Worker condition and explicit
GC. It compared the same packed WASM binaries with the old and repaired TypeScript adapters.
When `FinalizationRegistry` was unavailable at import, the old adapters explicitly freed all
30,000 protocol handles per codec whose iterators called `return()`. The next 30,000 iterations
abandoned each iterator after its first chunk and performed no further frees. The repaired
adapters use their compatibility drivers in that environment.

| Wire codec | Before, start to post-abandon bytes | After, start to post-abandon bytes |
| --- | ---: | ---: |
| Responses | 1,179,648 to 2,555,904 | 1,114,112 to 1,114,112 |
| Anthropic Messages | 1,179,648 to 3,801,088 | 1,114,112 to 1,114,112 |
| Chat Completions | 1,179,648 to 2,818,048 | 1,179,648 to 1,179,648 |
| Gemini Interactions | 1,179,648 to 11,010,048 | 1,179,648 to 1,179,648 |

These are WASM linear-memory sizes. The first sampled chunk had already allocated a page in the
original Responses and Anthropic runs. With the global restored after import, 100,000 old
`BlockAssembler` projections reached Rust and grew from 1,114,112 to 5,963,776 bytes. The
repaired adapter kept the compatibility path active, with zero Rust commits and 1,114,112 bytes.

With finalizers available at import, a throwing Chat Completions options getter previously
registered 30,000 WASM handles and grew linear memory from 1,114,112 to 2,818,048 bytes. The
repair performed zero registrations and kept memory at 1,114,112 bytes. The getter order, error
identity, and first ordinary chunk matched the original. Both variants allocated and freed
exactly 1,000 policy handles when normal callers started and returned their iterators. The final
packed release reproduced the repaired linear-memory sizes and handle counts.

## Provider wire benchmark

The wire harness measures request serialization through JSON and response translation from JSON
SSE frames. Every protocol receives conversation history with a tool call and result. Every
stream includes text, reasoning, split tool arguments, usage, and finish. The benchmark asserts
the selected backend for the core and each protocol and probes a Rust stream method outside the
timed samples. It matches request JSON and complete ordered stream outputs against the original
packed TypeScript packages. The digest normalizes object key order and preserves array order.

Pack core and the four protocol packages from the archived and migration worktrees. Install or
unpack them in two independent consumer directories, with the matching native carrier in the
candidate consumer. Each sample runs in a fresh Node process after 100 warm-up operations.
[Wire benchmark](../scripts/benchmark-rust-wire.mjs)

```sh
node scripts/benchmark-rust-wire.mjs /path/to/original/consumer /path/to/candidate/consumer 1000 5
```

These are medians of five samples under Node 24.9.0 on macOS arm64, with 1,000 requests
and complete streams per protocol and configuration. The run interleaved original TypeScript,
W7 and W8 on Native and WASM, for 100,000 total request and stream pairs. All digests matched.
Both W8 paths increased serialization and translation time in every case relative to the
original. The largest stream increase was 6.33 µs for Native Gemini.

| Wire protocol | SSE frames / SDK chunks | Request in µs, TS / Native / WASM | Stream in µs, TS / Native / WASM |
| --- | ---: | ---: | ---: |
| OpenAI Responses | 11 / 12 | 2.38 / 5.96 / 4.71 | 11.81 / 15.08 / 13.84 |
| Anthropic Messages | 13 / 14 | 2.16 / 3.74 / 2.46 | 12.10 / 16.02 / 13.94 |
| OpenAI Chat Completions | 7 / 11 | 2.13 / 5.90 / 3.74 | 9.02 / 14.53 / 11.69 |
| Gemini Interactions | 12 / 12 | 2.22 / 5.44 / 3.63 | 11.08 / 17.41 / 13.23 |

From W7 to W8, the stream medians changed by at most 0.71 µs. Request serialization
regressions reached 2.38 µs for Native Gemini and 2.35 µs for WASM Responses in this rotation.
[Provider request-plan measurements](./rust-wire-request-plans.md)

## Packed artifact sizes

The five SDK archives in the earlier benchmark totaled 1,425,783 bytes in the archived
TypeScript implementation, 1,979,544 in W7, and 2,015,681 in W8. Including A2A, MCP, and Sandbox
brings the W8 total to 2,326,077 bytes, compared with 1,587,608 for the same eight archived
TypeScript packages. The final W8 total including one macOS arm64 native carrier is 2,950,842
bytes. The pre-audit five archives totaled 1,886,148 bytes, plus 514,972 bytes for the carrier.

| Package | Original archive, bytes | W8 archive, bytes | Raw WASM, bytes |
| --- | ---: | ---: | ---: |
| SDK core | 1,292,957 | 1,709,608 | 390,018 |
| Responses | 30,903 | 66,382 | 26,672 |
| Anthropic Messages | 30,900 | 67,006 | 28,107 |
| Chat Completions | 54,723 | 106,478 | 41,227 |
| Gemini Interactions | 16,300 | 66,207 | 42,565 |
| A2A | 49,372 | 68,987 | 20,857 |
| MCP | 47,271 | 94,761 | 38,461 |
| Sandbox | 65,182 | 146,648 | 92,375 |
| Native carrier, macOS arm64 | | 624,765 | |

The raw macOS arm64 addon is 1,791,424 bytes. The browser core's base64 WASM module is
520,042 bytes. The A2A measurement counts the bytes decoded from the Node fallback's embedded
WASM module. A clean rebuild reproduced all eight SDK archives byte for byte. The measured
core archive has SHA-256 `181b6de48e08718d7d0b88242250fdde91dcac3b115fd044315ad5aaaad389e7`.
The macOS arm64 carrier has SHA-256
`81e043e3499fb5657cfbacd4abf7e731182934689a833f5ae95c5befb6b4101e`.
The SHA-256 manifest of all nine measured archives hashes to
`09c94590279372a2bb86185c683d29f577013f69677d11577dcc414bfa978dc0`.

## Native carrier canaries

The packaged canary installs each tarball with lifecycle scripts disabled and exercises the
core turn driver, four provider wire drivers, and A2A, MCP, and Sandbox policies. The final
carrier builds use the W8 Cargo sources after Chat moved to ABI revision 2.
[Carrier canary](../scripts/test-native-carrier.mts)

| Carrier | Local execution evidence |
| --- | --- |
| macOS arm64 | The public checks for all eight Rust-backed packages passed under Node and Bun. The 113 direct ABI checks also passed. |
| macOS x64 | Offline public checks for all eight Rust-backed SDK packages, plus 113 direct ABI checks, passed through Rosetta with x64 Node 22.18.0 |
| Linux arm64 and x64, glibc and musl | All four carriers passed the public consumer checks with both Node 22.18.0 and Bun 1.4.4 in matching Debian glibc and Alpine musl containers |
| Windows x64 MSVC | Passed in Wine 11.22 Staging on Docker Desktop LinuxKit, using Windows x64 Node 22.18.0 |
| Windows arm64 MSVC | Cross-compiled and packed. Earlier local Wine attempts stayed at startup. |

Both Windows targets were built with Rust 1.99.1 and cargo-xwin 0.24.2 from the same frozen
release source. The outputs were PE32+ DLLs for their respective architectures. The x64 public
consumer ran on Windows Node under Wine with networking disabled. Windows npm used an empty cache
for core and the four codecs and a separate cache of lock-verified upstream dependencies for
the three companions. Checkout and archive paths contained spaces. The test exercised async
approval, tool execution, streaming, all four wire codecs, and A2A, MCP, and Sandbox policy.
All 113 direct Native and WASM ABI checks passed in serial runs. A parallel raw test run hit a
Rosetta xsave assertion after the public package checks had passed.
[Public consumer test](../scripts/test-packed-native-sdk.mts) · [cargo-xwin](https://github.com/rust-cross/cargo-xwin)

The final Debian Bullseye arm64 consumer used Node 22.18.0 and glibc 2.31. The carrier failed
to load and all eight public checks passed on WASM. All eight also passed on WASM when the
carrier was absent. With an older carrier of the same npm version, Anthropic Messages kept its
compatible Native ABI and the other seven packages selected WASM. The Chat loader requires
ABI revision 2.

On arm64 LinuxKit, Debian Wine 10 stayed in prefix startup. A retry with Node's `--jitless`
flag timed out. The alternate arm64 container's Wine 11.22 installation contained only
`i386-windows/ntdll.dll` and rejected a 64-bit prefix. No Windows OS guest or host was
available locally. The CI matrix now builds, packages, and exercises each Windows carrier on a
matching Windows runner before its deterministic gate can pass. Those hosted jobs are pending.
[CI workflow](../.github/workflows/ci.yml) · [GitHub-hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)

[W8 policy benchmarks](./rust-policy-performance.md)
