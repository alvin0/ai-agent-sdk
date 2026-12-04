# Rust runtime refinement

The matching TypeScript baseline is SDK 0.1.19 at `65bdc1d43e39`. The starting Rust
baseline is the merge at `2cc2176cbe24`. Both were built in separate worktrees with their
frozen lockfiles. SDK 0.1.18 at `50bf1500f014` remains the historical benchmark reference.
Comparisons below use the matching source release unless specified.

The package layouts and public TypeScript entry points still select the same SDK backends.
Provider payloads, streams, callbacks, and application-owned objects stay with the JS host.
Core's internal Native ABI advanced from 3 to 6 as its private contracts evolved.
The version check admits carriers that implement the required contract.

## Execution and binding cost

Stream admission now asks Rust for an allowance of up to 64 events and 65,535 serialized
bytes. The host settles usage when an allowance is insufficient and invalidates the active
allowance at the terminal chunk. Rust still decides rejection precedence. Fractional limits
accepted by the low-level compactor use the scalar Rust check. Admission never queues extra
chunks or inspects payload getters ahead of the existing publication boundary.

The public two-round fixture runs a real async tool callback and streams 16 text deltas. Each
turn emitted all 38 expected events and verified the tool result and terminal outcome. The
isolated turn changes reduced stream-budget calls from 20 to 2 per turn in both Rust backends.
The fixture records turn-driver calls, cold startup, throughput, CPU, per-turn latency, and
memory. Use the same Node executable and rotate fresh processes to compare latency.
[Public turn benchmark](../scripts/benchmark-rust-runtime.mjs)

The turn also reuses scalar budget totals for append-only lists of SDK-owned immutable
reports and preserves the public outcome projection. Custom accounting reports still use
the existing evaluation path. Turn work sends the fields each phase needs.

The follow-up comparison used Apple arm64 and Node 24.9.0. Each cell is the median of
five fresh processes after the other verification jobs completed. Each process warmed 100 turns
and timed 1,000. The harness rotated original TypeScript and the starting Rust, first sealed Rust,
and follow-up Rust builds at concurrency 1 and 16. All 70,000 measured turns matched the fixture.
Cold observations in the table come from the sequential runs.

| Metric | Original TypeScript | Native, starting → first seal → follow-up | WASM, starting → first seal → follow-up |
| --- | ---: | ---: | ---: |
| Cold import, ms | 51.23 | 67.55 → 66.98 → 69.35 | 84.54 → 67.43 → 70.22 |
| Cold first turn, ms | 11.66 | 12.13 → 11.90 → 11.97 | 13.64 → 13.49 → 13.50 |
| Sequential turns/s | 1,142 | 981 → 1,056 → 1,113 | 1,024 → 1,092 → 1,147 |
| Sequential p50 / p95, ms | 0.771 / 1.145 | 0.898 / 1.312 → 0.823 / 1.191 → 0.776 / 1.189 | 0.838 / 1.276 → 0.794 / 1.220 → 0.747 / 1.209 |
| Sequential CPU ms per 1,000 turns | 1,137.2 | 1,300.5 → 1,224.7 → 1,177.7 | 1,287.7 → 1,208.3 → 1,158.2 |
| Sequential peak RSS, MiB | 300.9 | 319.5 → 316.8 → 317.8 | 316.4 → 316.7 → 317.5 |
| 16-concurrent turns/s | 1,285 | 1,136 → 1,216 → 1,303 | 1,194 → 1,273 → 1,356 |
| 16-concurrent p50 / p95, ms | 12.203 / 14.395 | 13.946 / 16.066 → 12.696 / 15.415 → 12.022 / 14.718 | 13.237 / 15.799 → 12.313 / 14.748 → 11.645 / 13.885 |
| 16-concurrent CPU ms per 1,000 turns | 1,041.6 | 1,159.5 → 1,086.7 → 1,048.7 | 1,147.0 → 1,072.7 → 1,023.9 |

The follow-up improved sequential throughput by 13.4% on Native and 12.1% on WASM against
starting Rust. Sequential throughput was within 2.6% of TypeScript on Native and within 0.5%
on WASM. Concurrency-16 throughput exceeded TypeScript by 1.4% and 5.5%. Cold import still
took roughly 18–19 ms longer than TypeScript, and peak sequential RSS remained about 17 MiB
higher. An earlier rotation during forced tests and package installs showed more timing variation.
The turn-driver count remained nine and the refined stream-budget count remained two in every
Rust lane.
[Follow-up turn samples](/tmp/sdk-refine-evidence/followup/turn-benchmark.jsonl) ·
[Contended first-seal samples](/tmp/sdk-refine-evidence/turn-sealed.jsonl)

The final stream archives repeated the benchmark after the verification jobs finished. All
70,000 turns matched the 38-event fixture. Sequential throughput was 1,133 turns/s in original
TypeScript, 983 → 1,113 on Native, and 1,020 → 1,148 on WASM. At concurrency 16 it was 1,285
turns/s in TypeScript, 1,093 → 1,277 on Native, and 1,186 → 1,341 on WASM. Each pair compares
starting Rust and the final archive. The intermediate follow-up packaged source measured 1,120
and 1,147 turns/s sequentially and 1,226 and 1,331 at concurrency 16. The final WASM
concurrency-16 samples included one 638 turns/s outlier. The separate rotation that overlapped
the Windows compile checks had lower medians throughout.
[Final turn samples](/tmp/sdk-refine-evidence/final-stream/turn-benchmark.jsonl) ·
[Overlapping rotation](/tmp/sdk-refine-evidence/final-stream/turn-benchmark-overlap.jsonl)

## Team receipts and round projection

Rust owns the receipt ledger. Scoped numeric identities remove per-lookup string-array
conversion while TypeScript retains recipient and worker names and outcome objects. A
release is still conditional on the outcome that reserved it. A worker eviction or a
recipient's final receipt removal also drops the retired recipient identity. A churn test
retained 257 identities after 1,000 unique senders, including 256 archived claims and one
active recipient. Round policy returns a scalar cutoff, and the host handles provider
objects and duplicate tool IDs without a round-trip array of classifications.

These focused release-build samples used Node 24.9.0 on macOS arm64, five rotating fresh
processes per lane, and the median of five measured samples in each process. The receipt
timing predates the cold-path identity retirement fix. The measured claim and lookup paths
were unchanged by that fix.

| Matched workload | Original TypeScript | Starting → refined Native | Starting → refined WASM |
| --- | ---: | ---: | ---: |
| 2,000 eight-worker receipt batches with duplicate lookups, ms | 12.058 | 37.441 → 9.668 | 15.880 → 4.881 |
| Five-block round classification, deduplication and text selection, µs | 0.232 | 3.097 → 0.236 | 0.977 → 0.186 |
| Canonical text projection with a native tool call, µs | 0.175 | 0.893 → 0.230 | 0.331 → 0.170 |

The remaining 55 ns in Native canonical projection includes its scalar cutoff binding.
[Team and round benchmark](../scripts/benchmark-rust-team-round.mjs)

## Follow-up measurements

The turn follow-up narrows the state assembled for dispatch, reuses tool fingerprints already
computed for admission, and forwards unchanged immutable text events. Completion still invokes
custom history snapshot methods, including when no turn-end hook consumes the snapshot. A
five-process rotation of 1,000 sequential turns per lane produced the following medians with
Node 24.9.0 on macOS arm64. All 35,000 turns passed the same tool and 38-event assertions.

| Throughput, turns/s | Original TypeScript | Starting Rust | First sealed build | Turn follow-up alone |
| --- | ---: | ---: | ---: | ---: |
| Native | 1,142 | 991 | 1,072 | 1,130 |
| WASM | 1,142 | 1,043 | 1,110 | 1,170 |

The turn-only p95 moved from 1.206 to 1.102 ms on Native and 1.199 to 1.126 ms on WASM.
The follow-up used only TypeScript changes around the existing Rust driver.

Compaction admission now interns exact compaction IDs as local scalar handles. Rust owns the
state behind those handles and the visible-sequence index. Each compaction group in the fixture
replaces seven UTF-16 ID transfers with scalar calls and saves a lifecycle call and a visibility
update call. Seven rotating comparisons checked output equality for nine batches or snapshots of
385 entries per sample. The isolated history changes won every matched repeat against the first
sealed build. JavaScript retains exact string identity, including lone surrogates. Rust retains
lifecycle and visibility state across batch forks.

| History workload, ms | Original TypeScript | Starting Rust | First sealed build | History follow-up alone |
| --- | ---: | ---: | ---: | ---: |
| Native append | 14.77 | 21.35 | 20.44 | 18.56 |
| Native restore | 12.45 | 17.39 | 16.48 | 14.86 |
| WASM append | 14.94 | 17.38 | 17.40 | 16.87 |
| WASM restore | 12.31 | 14.09 | 13.95 | 13.43 |

Native append and restore remained 26% and 19% slower than TypeScript in this compaction-heavy
fixture. Host cloning, size checks, and metadata validation still surround the indexed Rust
operations. [History validation](../packages/core/src/agent/history/validation-index.ts) ·
[Raw isolated measurements](/tmp/sdk-history-ablate.lEJrlD)

The exact follow-up repeated the mixed fixture. In TypeScript → starting Rust → follow-up order,
Native append measured 15.20 → 21.89 → 18.72 ms and restore measured 12.46 → 17.95 → 15.13 ms.
WASM append measured 15.06 → 17.52 → 16.98 ms and restore measured 12.37 → 14.37 → 13.78 ms.
Both runs checked full output equality. [Native samples](/tmp/sdk-refine-evidence/followup/benchmarks/history-mixed-native.jsonl) ·
[WASM samples](/tmp/sdk-refine-evidence/followup/benchmarks/history-mixed-wasm.jsonl)

Context estimation reuses the immutable UTF-16 transport for bounded Native programs. Programs
with wider values use an exact Float64 encoding through the same channel. Both backends avoid
intermediate schema and result arrays on the ordinary path and preserve host reducers. The
benchmark invokes the full capture and policy on every call. Each figure is the median of three
rotating processes, with each process taking five measured samples and comparing exact totals with
the original TypeScript estimator. The source of the original estimator is identical in `50bf150`
and `65bdc1d`.

| Context workload, ms per sample | First sealed Native → transport prototype | First sealed WASM → host changes |
| --- | ---: | ---: |
| 2,000 estimates of a 64-message mixed context | 31.49 → 13.21 | 9.27 → 8.59 |
| Same context with unknown document sizes | 32.62 → 16.14 | 8.93 → 8.34 |
| 30 estimates of a 16,384-message mixed context | 117.41 → 57.54 | 35.00 → 34.16 |
| 30 estimates of a 16,384-message text context | 65.96 → 24.06 | 17.16 → 14.50 |

The final Native estimator still takes additional time to collect and transport the host facts.
The ordinary and wide Native prototype timings were 2.67× and 3.26× TypeScript in the paired
samples, equivalent to about four and six extra microseconds per estimate. Raw evidence includes
the original TypeScript times and starting Rust samples in
`/tmp/sdk-refine-evidence/context-next-transport.jsonl`.

The exact follow-up repeated the existing context, pairing, memory, usage, text, and assembly
benchmarks. Native context estimation measured 13.22 ms for the ordinary sample, 49.47 ms for the
large mixed sample, and 15.08 ms for the large text-only sample, down from 31.57, 116.60, and
53.27 ms in starting Rust. The paired gaps to TypeScript were 2.66×, 2.54×, and 1.71×. Native
ordinary history pairing measured 79.54 ms against 125.53 ms in starting Rust, and WASM measured
73.41 ms against 91.16 ms. The paired gaps to TypeScript were 1.10× and 1.00×. Trusted 32-row
usage took 6.78 µs on Native and 5.06 µs on WASM, down from 14.08 and 9.12 µs in starting Rust.
Original TypeScript took 8.43 µs. [Exact-seal benchmark summary](/tmp/sdk-refine-evidence/followup/benchmarks/summary.txt)

## History, typed inputs, and WASM

Append-only history projection eliminates intermediate nodes. History admission batches
sequence updates and transfers compact scalar metadata. Pairing uses a dense Rust table with
a sparse path for wide handles, and a bounded UTF-16 carrier for narrow Native metadata.
The focused tests found large improvements in repeated history reads and tool pairing.
Compaction-heavy writes are still slower than the TypeScript baseline, with per-lifecycle
validation and persistent ID indexing on the timed path.
[History evidence](rust-policy-performance.md#history-processing)

Native compaction reads the Rust planner's required suffix through the JS engine. The
40,000-estimate fixture retaining 400 reduced indexed reads from 40,000 to 400. Large usage
aggregations send immutable code units in bounded groups and reuse the shared Rust accounting
logic. Untrusted inputs preserve fail-fast getter order, which still incurs row-by-row
validation. Tests cover shared, offset, and detached typed-array storage.
[Typed-array evidence](rust-policy-performance.md#typed-array-transfers)

The WASM release profile uses one code-generation unit and fat LTO at the existing optimization
level. Each package retains a distinct artifact for the Worker bundler. In the integrated build,
aggregate raw WASM fell from 741,543 to 628,611 bytes in the first seal and 629,888 bytes in the
follow-up, a 15.1% reduction against starting Rust. Core fell from 451,440 to 369,529 bytes in the
follow-up. The seven companion and protocol binaries are byte-identical between the two seals.
Aggregate initial linear memory remained 8,912,896 bytes across both seals.
In a 21-pair rotation of fresh Node processes, the median for compiling all eight modules
fell from 1.238 to 1.159 ms. The median for reading, importing, and instantiating all eight
fell from 6.344 to 5.794 ms. The observed startup ranges overlapped.
The follow-up's separate 21-pair rotation measured aggregate startup at 5.073 → 4.770 ms
against starting Rust, also with overlapping ranges.
The legacy base64 decoder in the Web loader writes directly into one typed array. A matched
451,440-byte test reduced its transient V8 heap growth from 20.05 MB to 0.58 MB. The packed
Chromium fixture exercises both decoder paths, and the standards path also tests runtime
lifecycle hooks without `FinalizationRegistry`.
[WASM evidence](rust-policy-performance.md#wasm-build-profile-and-browser-decoding)

## Runtime verification

| Runtime | Sealed archive result |
| --- | --- |
| macOS arm64 and x64 | Both Native carriers passed the Node 22.18 ABI canary and public checks for eight packages. The x64 run used Rosetta. |
| Linux arm64 and x64, glibc 2.36 and musl | All four Native carriers passed the Node 22.18 canary and public checks for eight packages in Linux containers. |
| Linux arm64, glibc 2.31 | The starting and final GNU carriers both failed to load on missing `GLIBC_2.33`. Both installed public fixtures passed on the WASM fallback. |
| Windows x64 and arm64 | Both MSVC carriers linked. The installed x64 carrier and eight public fixtures passed under Wine. Actual Windows execution for Native and Sandbox remains open on both architectures. |
| Workerd | Both module registries loaded seven packaged WASM modules together. Both passed the streamed HTTP tool result and provider cancellation after client disconnect. |
| Next.js 16.4.5 `edge-light` | Turbopack and webpack production deployments passed the public block contract. The full turn reached the same missing `AbortSignal.any` in original TypeScript and the candidate. |
| Standards, Chromium, Bun, and Deno | The sealed Core passed Native Node and Bun and WASM standards, Chromium and workerd. No-follow passed in Node, Deno 2.9.6, Chromium and workerd. |

The reusable Native workflow builds and verifies the eight supported carriers. The
release workflow reuses the carrier build and canaries. CI adds the packed public checks
on every carrier row. [Native workflow](../.github/workflows/native-carriers.yml) ·
[Windows compile evidence](/tmp/sdk-refine-evidence/final-stream/windows-msvc-compile-summary.txt) ·
[Latest Windows verification](#sparse-context-operands-whitespace-redaction-and-live-gates) ·
[Next Edge verification](rust-next-edge.md)

The exact Next production stack maps the failing Edge call to
`consumeModelStream`, before the provider stream starts. Original TypeScript
and `stream-redaction-final` both reproduce it under webpack and Turbopack.
Existing single-signal helpers serve different contracts. A listener-based
relay would change cancellation when a caller suppresses the public abort
event.
[Exact builds and source-map attribution](/tmp/sdk-edge-exact-stack.FDKILD/report.md)

The current packages and the original TypeScript 0.1.19 packages are paired in both directions
for protocol compatibility. The older 0.1.18 archives reproduced npm `ERESOLVE` with the
current `^0.1.19` peer range. The mixed-backend gate uses the original 0.1.19 artifacts and
retains strict npm peer resolution.

The exact TypeScript comparison covered 32 packages, 52 JavaScript entries, 52 type entries,
103 runtime variants, 953 runtime exports, 232 recursive declaration pairs, and 32 JSON
entries. The original TypeScript root suite passed 5,261 tests with two skips. The follow-up
seal's default, forced Native, and forced WASM root suites each passed 5,478 tests with two
skips. Both forced runs recorded binding calls in all eight domains. The 32 package-owned
suites passed 2,932 tests with three skips and exercised Chromium observability recovery.
The workspace-wide packed gate passed, including package metadata, declarations, and the
new Code Mode and QuickJS consumer. The sealed Core fixture also loaded the installed Native
carrier from Node and Bun and exercised the standalone WASM path from Node, Chromium and
workerd. All four mixed-version protocol fixtures and three companion fixtures passed.

Workspace build and typecheck, root TypeScript, existing TypeScript lint and boundary gates,
the 32-case generation oracle, npm production advisories, and Cargo dependency checks passed.
Rust formatting and strict host and WASM Clippy passed, including every individual WASM
feature. All individual WASM builds compiled their test targets. The follow-up passed 186 Rust
host tests, all generated interface checks, 134 raw Core, wire and companion contracts on Node,
and 126 raw Core contracts on Bun.

The follow-up Native archives passed full Seatbelt on macOS arm64 and x64 under Rosetta
with Node 22.18.0, and full Bubblewrap 0.12.0 on LinuxKit arm64 and emulated x64 with Node
22.23.5. Each of the four exact-archive runs asserted Native dispatch, passed acceptance,
and passed 20,000 algebra plus 150 kernel-backed fuzz trials under seed `20261203`. The first
seal also passed restricted Bubblewrap on both Linux architectures. The hosted Sandbox workflow
now verifies Native dispatch and repeats acceptance and fuzzing on its existing host matrix
when shared Rust or runtime build inputs change. Those hosted runs remain pending, including
both Windows fence-only rows. The connected GitHub CLI identity reported read-only repository
access. [Sandbox workflow](../.github/workflows/sandbox.yml) ·
[Runtime logs](/tmp/sdk-refine-evidence/followup/runtime-matrix-summary.txt) ·
[Sandbox logs](/tmp/sdk-refine-evidence/followup/sandbox-matrix-summary.txt)

The follow-up passed the primary 15 live Codex cases on installed Native and WASM. The broader
live suites retain the previously observed provider failures and skips.
[Live provider evidence](rust-live-providers.md#sdk-0119-refinement-baselines)

The 33 archive hashes were verified before and after the follow-up checks. The manifest SHA-256
is `c0bbee2a1a6fd73c5fabe4ee5e5c416f1d6230ddf8c24b7090a21edbedc74ff4`.
[Archive manifest](/tmp/sdk-refine-evidence/followup/archives.sha256) ·
[Rust architecture check](../scripts/check-rust-boundaries.mjs) ·
[Public API comparison](../scripts/check-public-api.mjs)

The final stream seal contains the assembler and Gemini follow-ups below. Its 33 verified
archives contain byte-identical Rust binaries and bindgen outputs compared with the follow-up
seal. Node and Bun each repeated 134 raw contracts from the archive-derived artifacts. All 15
packaged Web and Edge glue variants initialized on both hosts. All generated TypeScript
interface checks passed. The Sandbox and Sandbox Node archives also match byte for byte.

All six available Native rows repeated their public checks with the final SDK archives and
the same Native carriers. The final Edge and no-follow runs repeated the runtime checks above
against those exact archives. Exact TypeScript 0.1.19 API parity, the strict mixed Gemini suite,
and the installed Core and package-owned suites passed. The 32 package suites counted 2,933
passes and three Windows-only skips. The default root suite and both forced Rust suites each
passed 5,479 tests with two skips. Each forced run exercised all eight Rust binding domains.
The workspace-wide packed gate passed. Fresh npm consumers passed all 15 live Codex cases on
each of Native and WASM with `gpt-6-luna`.

The final archive manifest SHA-256 is
`082cd6d2778402934e910fb7f7bae4e0e2ccfc166d49696a3b39ab55dcd3fb73`.
[Final archive manifest](/tmp/sdk-refine-evidence/final-stream/archives.sha256) ·
[Rust identity and contract evidence](/tmp/sdk-refine-evidence/final-stream/rust-artifact-proof.log) ·
[Starting and final glibc 2.31 parity](/tmp/sdk-refine-evidence/final-stream/old-glibc-2.31-parity.log)

## Existing benchmark suite

Node 24.9.0 on macOS arm64 ran the existing offline fixtures while two forced-backend test workers were active. The wire workload rotated all five lanes over five fresh processes with 1,000 requests and complete streams per protocol in each process. It used unpacked npm archives and verified actual dispatch plus identical request and stream digests for all four protocols. The other fixtures used their built-in warmups and assertions. The memory oracle came from TypeScript 0.1.19 at `65bdc1d`. The embedding planner, context estimator, and history pairing oracle use the existing scripts’ archived TypeScript implementations, which are byte-for-byte unchanged between `50bf150` and `65bdc1d`. [Wire benchmark](../scripts/benchmark-rust-wire.mjs) · [Memory benchmark](../scripts/benchmark-rust-memory.mjs)

| Timed workload | Original TS | Starting Native | First sealed Native | Starting WASM | First sealed WASM |
| --- | ---: | ---: | ---: | ---: | ---: |
| Select 100 prefixes from 50,000 messages, ms | 33.459 | 167.428 | 40.409 | 37.804 | 36.701 |
| Project 50,000 messages with 1,000 replacements, ms | 322.104 | 3.868 | 3.988 | 2.765 | 2.767 |
| Run 20,000 memory snapshot, update and forget cycles, ms | 126.467 | 207.960 | 204.712 | 149.160 | 153.654 |
| History tool pairing, 2,000 runs of ordinary input, ms | 78.659 | 134.219 | 87.776 | 100.836 | 78.050 |
| History tool pairing, 10 runs of large input, ms | 59.988 | 93.870 | 62.247 | 69.436 | 57.224 |
| Assemble 3,000 streams of 128 blocks, ms | 40.447 | 101.293 | 103.186 | 49.320 | 50.127 |
| Estimate context 2,000 times for 64 mixed messages, ms | 5.508 | 33.969 | 33.458 | 10.140 | 10.398 |
| Truncate 262,144 UTF-16 units, µs | 1,049.585 | 10.131 | 9.861 | 459.068 | 473.954 |
| Fingerprint 262,144 UTF-16 units, µs | 1,075.069 | 277.565 | 274.029 | 690.861 | 695.604 |
| Responses complete wire stream, µs | 11.953 | 15.539 | 15.374 | 15.140 | 13.838 |
| Chat Completions complete wire stream, µs | 9.530 | 15.423 | 15.697 | 12.117 | 13.303 |

History pairing’s paired first-seal-to-TypeScript ratios were 1.097× and 1.029× on Native for the ordinary and large inputs, and 0.989× and 0.951× on WASM. Text-only pairing remained about 11.7 ms on both Rust paths versus 22.1 ms on TypeScript. Embedding’s first-seal-to-TypeScript paired ratios changed by at most 2.1 percentage points across its ordinary, large and custom-estimator workloads. The custom Native workload remained about 1.84× the TypeScript time. The first sealed estimator encoded every captured block and used an element-by-element Native snapshot. The follow-up replaces that snapshot for eligible inputs. [History pairing benchmark](../scripts/benchmark-history-tool-pairing.mjs) · [Context cost benchmark](../scripts/benchmark-context-token-cost.mjs) · [Context estimator](../packages/core/src/agent/memory/token-estimator.ts) · [Embedding benchmark](../scripts/benchmark-rust-embedding.mjs) · [Tool text benchmark](../scripts/benchmark-rust-tool-text.mjs)

All five lanes passed the 69 offline Code Mode cases and five source probes. The fake multi-agent smoke cohort also passed all 12 fixtures per lane with identical result, score, and raw and weighted token counts. Child markers confirmed actual Rust dispatch in all 48 Rust smoke processes. Node used `--no-addons` for the WASM Code Mode and fake smoke lanes, preserving the Node QuickJS worker loader. The seven fresh QuickJS worker starts took medians of 41.36 ms on original TypeScript, 49.16 → 40.94 ms on Native, and 46.34 → 41.50 ms on WASM, with about 7.72 MB of worker V8 heap after initialization in every lane. QuickJS code was unchanged and the apparent timing differences do not establish a QuickJS speedup. Twenty single-code-point spill reads took 0.436 ms in TypeScript and 0.402 and 0.490 ms in final Native and WASM. [Code Mode benchmark](../test-human/benchmarks/code-mode/README.md) · [Multi-agent benchmark](../test-human/multi-agent-bench/README.md) · [Spill benchmark](../test-human/context-optimization/spill-benchmark.ts)

A quieter Chat Completions repeat isolated the WASM module from the host loader. Nine rotating fresh-process samples timed 5,000 requests and streams each. Complete-stream medians were 9.546 µs for starting WASM, 9.630 µs for final WASM, and 9.627 µs with the final JavaScript and starting Chat WASM module. Request medians were 3.306, 3.245, and 3.286 µs respectively. All timed stream ranges overlapped and all request and stream digests matched. The shorter, contended rotation’s 1.186 µs increase did not reproduce in this comparison. [Wire benchmark](../scripts/benchmark-rust-wire.mjs)

The memory loop uses the public `AgentMemory` API, creating and restoring a two-record store
in each of 20,000 cycles. The exact same JavaScript and fixture took 211.10 ms with the Native
capacity tracker and 125.44 ms with its compatible host path. Original TypeScript took 127.52 ms.
All three matched generated IDs in five rotating samples. A separate counter recorded 16
crossings per cycle on Native, including tracker allocation, admission, commit, restore, and
forget. The trace leaves clocks, snapshots, and object identity in JavaScript. It places about
4.3 µs of extra time per cycle on the aggregate Native tracker path. This workload has no
persistent storage or turn execution. [Memory fixture](../scripts/benchmark-rust-memory.mjs) ·
[Memory admission](../packages/core/src/agent/memory/memory-capacity.ts)

The final packed Responses fixture uses nine Native and ten WASM calls for its 11 frames.
Text and tool-argument deltas stay on the host. Seven fresh-process rotations with exact
output digests measured 11.09 µs on original TypeScript and 12.95 µs on Native. Using the same
final JavaScript with only usage normalization selected in Rust measured 11.05 µs on Native.
On WASM, full dispatch and usage-only measured 12.39 and 11.42 µs respectively. The retained
stream state path accounts for the gap in this fixture.
[Dispatch counts](/tmp/sdk-refine-evidence/final-stream/responses-diagnostic/dispatch.jsonl) ·
[Paired timings](/tmp/sdk-refine-evidence/final-stream/responses-diagnostic/paired-repeat.json)

## Block assembly

The assembler now updates permission for later deltas with the host-owned block after the same
payload read. The earlier Native and WASM paths committed every accepted close through a Rust
ledger and mirrored the result on the same host object. An instrumented 128-block fixture
recorded 128 close-ledger calls on each previous backend and zero on each new backend. The
packed fixtures preserved the original block references and the getter behavior for duplicates,
throwing closes, and reentrant closes that reopen a partial. The raw ledger ABI remains available.
Shared Rust still decides stream admission and block projection.

Node 24.9.0 on macOS arm64 rotated three fresh processes per lane. Each process ran seven timed
samples of 3,000 assemblies. The final lane ran against unpacked final archives and asserted
the backend. The medians below are milliseconds per sample.

| Fixture | Original TypeScript | Native, starting → follow-up → host closure | WASM, starting → follow-up → host closure |
| --- | ---: | ---: | ---: |
| 2 blocks, 24 deltas each | 3.44 | 5.62 → 6.78 → 3.33 | 4.12 → 4.52 → 3.18 |
| 32 blocks, 12 deltas each | 16.45 | 35.64 → 33.89 → 17.43 | 19.34 → 19.32 → 17.75 |
| 128 blocks, 6 deltas each | 37.29 | 105.72 → 102.79 → 38.15 | 49.81 → 48.78 → 38.48 |

[Assembly benchmark](../scripts/benchmark-rust-block-assembly.mjs) ·
[Exact archived results](/tmp/sdk-refine-evidence/final-stream/paired-assembly-exact.jsonl) ·
[Earlier rotation](/tmp/sdk-refine-evidence/assembly/paired-block-assembly.jsonl)

## Gemini Interactions stream

The codec routes provider IDs directly to host step objects in one map. Rust still allocates
indices and determines finish policy. Delta classification remains in Rust and the codec caches
up to two recognized actions per step kind and binding. Unknown actions retain their existing
classification path. Raw wire bindings remain available. The exact packed Native and WASM
fixtures each went from 27 measured Rust calls to nine on their first ordinary stream and five
after warmup. The 267-frame fixture went from 537 calls to five after warmup. The retained calls
allocate three indices, record a tool call, and determine the finish policy.

The final archives matched original TypeScript request and stream digests on both workloads,
including 27 getter, iterator and yield callbacks across nested streams. Strict peer checks
passed with the current Core and original codec and with original Core and current codec.

Seven fresh-process rotations of the exact packs timed 4,000 ordinary streams and 500
sustained streams per process under Node 24.9.0 on macOS arm64. Medians are µs per stream.

| Fixture | Original TypeScript | Native, starting → follow-up → final | WASM, starting → follow-up → final |
| --- | ---: | ---: | ---: |
| Ordinary, 12 frames | 12.03 | 17.83 → 18.38 → 13.91 | 13.09 → 12.59 → 12.62 |
| Sustained, 267 frames | 228.46 | 301.87 → 300.40 → 218.88 | 222.96 → 227.18 → 221.96 |

[Gemini codec](../packages/protocol-gemini-interactions/src/open-steps.ts) ·
[Paired timings](/tmp/sdk-refine-evidence/final-stream/gemini/paired-repeat.json) ·
[Packed dispatch counts](/tmp/sdk-refine-evidence/final-stream/gemini/dispatch.jsonl) ·
[Getter and reentry evidence](/tmp/sdk-refine-evidence/final-stream/gemini/getter-reentry.log)

## Follow-up against the current Rust build

This comparison uses the original TypeScript SDK (`65bdc1d`), the starting Rust SDK
(`2cc2176`), and the verified Core ABI 6 build as the immediate Rust reference. The package
entry points, compatibility conditions, and Rust state owners stay the same. The turn driver
reuses its host command table. The event buffer skips copying its waiter list for a single
consumer, and byte accounting skips an ASCII prefix before counting the remaining code units.

History admission reuses that byte counter for ordinary serialized values up to 2,048 UTF-16
units. In two matched rotations with unchanged Rust binaries, Native mixed append improved
from 28.40–29.47 ms to 27.32–27.39 ms and restore from 23.05–24.38 ms to 21.06–22.81 ms.
WASM append improved from 27.12–27.53 ms to 24.97–26.75 ms and restore from 19.51–20.93 ms
to 17.98–20.77 ms. Original TypeScript remained faster on most mixed-history rows. The
Rust paths also maintain sequence admission and visibility indexes across batch forks.
[Matched history samples](/tmp/sdk-history-fused.mSk17X/utf8-final-public.jsonl)

CPU profiles put the history JSON byte counter at about 29% of inclusive samples and
structured cloning at 23–26%. The visibility lookup and pending-write flush together
accounted for about 1% of samples. An experiment that fused those calls had inconsistent
results. The history path retains its detach and revalidation behavior.
[History profiles and fusion measurements](/tmp/sdk-history-fused.mSk17X)

The canonical round projection scans the assembler's own order directly and retains the
original block objects. In five rotating fresh processes per lane, Native improved from
0.237 to 0.139 µs and WASM from 0.207 to 0.089 µs. Original TypeScript measured 0.194 µs.
Long receipt reports reuse the first UTF-8 encoding. For 2,000 Unicode reports, median
time fell from 529 to 271 ms against the immediate checkpoint. The test matched 36,000
reference outputs. Ordinary receipt batches had overlapping timings.
[Round and receipt samples](/tmp/sdk-team-round-next-evidence)

The native context plan represents an absent document page count with the existing compact
sentinel. A 64-message fixture transferred 832 bytes instead of 3,328. The 16,384-message
fixture transferred 207,552 instead of 830,208. Both returned the same estimated totals and
per-message estimates used by compaction. A separate WASM input change reduced input size
by the same factor, with worse whole-plan CPU time. It remains outside the build.
[Context transfer samples](/tmp/sdk-context-transfer-evidence)

Support-safe error projection uses an index for large, balanced lists. The 1,024 error and
2,048 candidate fixture went from 11.67 to 0.45 ms with Native loaded and from 10.29 to
0.37 ms with WASM loaded. The projection in both runs operates on host-owned report objects.
Small and highly skewed cases use the original scan. The parity run checked 468 cases per
environment, including the first matching attempt and descriptor read order.
[Paired error projection samples](/tmp/sdk-terminal-port.sHEtPY/bench-paired-final.jsonl)

Long observation text skips the Rust scanner when no lexical marker can begin either
redaction rule. On 160,000 plain UTF-16 units, Native went from 460 to 43 µs and WASM
from 1,199 to 43 µs. Original TypeScript took 80 µs. Mixed credential text still runs
both passes. The added scan took Native from 509 to 556 µs, and WASM stayed near 1,290 µs.
The differential replay matched 1,188 cases per lane, including WASM without finalizers
and Native with an overridden RegExp method before module load.
[Redaction timings and parity](/tmp/sdk-inline-redaction-window-evidence)

The four wire codecs and two companion clients that have no host callbacks reserve 512 KiB
each for the WASM stack. Core and Sandbox retain 1 MiB each. The aggregate declared initial
linear memory fell from 8,912,896 to 5,767,168 bytes across the eight modules. Raw pressure
fixtures retained identical digests. Their largest observed written stack was 4,720 bytes.
The measured startup ranges overlapped. The earlier release optimization profile is retained.
[WASM build and pressure evidence](/tmp/sdk-wasm-optimize-current)

The eight-module raw footprint fell from 741,543 bytes in starting Rust and 686,003 bytes
in the immediate checkpoint to 684,720 bytes with this build change. Exact encoded function
bodies shared by more than one module fell from 9,551 to 5,845 bytes against starting Rust,
counting each identical body once per module. The separate package artifacts support the
existing bundler loaders. [WASM size and duplicate-body analysis](/tmp/sdk-wasm-optimize-current/report.md)

### Final execution measurements

Five rotations of seven builds and two concurrency levels measured 70,000 public turns
on Node 24.9.0, macOS arm64. Each fresh process warmed 100 turns and measured 1,000.
Every turn matched the same 38 events, tool result and terminal outcome. The table
reports median throughput and p95 latency. The Rust sequence is starting → immediate
checkpoint → final.

| Workload | Original TypeScript | Native | WASM |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,129 | 966 → 1,082 → 1,109 | 1,019 → 1,120 → 1,139 |
| Sequential p95, ms | 1.202 | 1.334 → 1.212 → 1.172 | 1.277 → 1.196 → 1.187 |
| 16-concurrent turns/s | 1,255 | 1,102 → 1,272 → 1,281 | 1,185 → 1,317 → 1,346 |
| 16-concurrent p95, ms | 14.625 | 16.832 → 14.517 → 14.967 | 15.537 → 14.429 → 14.378 |

The final turn used two stream-budget calls against 20 in starting Rust. Driver calls
remained nine. Cold Core import took about 74 ms on each final Rust path, versus 51 ms
for TypeScript. Peak sequential RSS was about 315 MiB on Native and 318 MiB on WASM,
versus 301 MiB in TypeScript. [Public turn results](/tmp/sdk-refine-evidence/pivot-final/turn-benchmark.jsonl)

The checked-in team benchmark repeated the measurement on final. Values below are the
median of five process medians with output and backend assertions.

| Workload | Original TypeScript | Native, starting → final | WASM, starting → final |
| --- | ---: | ---: | ---: |
| 2,000 eight-worker receipt batches, ms | 10.894 | 34.402 → 9.241 | 14.290 → 4.309 |
| Five-block classification and deduplication, µs | 0.218 | 2.701 → 0.219 | 0.884 → 0.174 |
| Canonical text projection with a native call, µs | 0.159 | 0.769 → 0.116 | 0.300 → 0.060 |

[Exact team and round samples](/tmp/sdk-refine-evidence/pivot-final/team-round-benchmark.json)

In 21 paired fresh-process samples, the median startup for all eight modules was 5.066 ms
on the immediate checkpoint and 5.079 ms on final, with overlapping ranges. The same
checked-in size tool reported 233,268 → 233,068 bytes using Node's default gzip settings,
compared with 232,148 bytes for starting Rust. The legacy Web decoder probe measured
15.360 → 1.095 ms and 20.05 → 0.55 MB of transient JS heap growth against starting Rust,
while decoding binary payloads of 451,440 and 425,644 bytes respectively.
[Current WASM samples](/tmp/sdk-refine-evidence/pivot-final/wasm-current-v-final.json) ·
[Starting WASM samples](/tmp/sdk-refine-evidence/pivot-final/wasm-initial-v-final.json) ·
[Legacy decoder samples](/tmp/sdk-refine-evidence/pivot-final/wasm-decoder.json)

The existing Core model metadata and embedding identity ports retain their local boundary
costs. Resolved model metadata measured 4.99 µs on TypeScript, 7.52 µs on Native and
6.04 µs on WASM. Embedding equality measured about 0.8 µs on TypeScript and 1.8 µs or
2.6 µs on Native or WASM. The higher-volume embedding batch identity experiment remained
isolated after its timing regressed. [Metadata samples](/tmp/sdk-core-model-metadata.OrEnav/bench.jsonl) ·
[Embedding Native samples](/tmp/sdk-core-embedding.qeLE4w/native-bench.json) ·
[Embedding WASM samples](/tmp/sdk-core-embedding.qeLE4w/wasm-bench.json)

The remaining checked-in benchmarks verified matching observable outputs across original
TypeScript, starting Rust and the final build. The 128-block assembly fixture took 35.56 ms
on TypeScript, 96.36 → 35.54 ms on Native and 43.71 → 36.05 ms on WASM. In the large
context-estimation workload, TypeScript took 18.89 ms, Native improved from 115.22 to
49.87 ms, and WASM went from 35.13 to 34.69 ms. The Rust paths still collect the host
message facts and transfer a numeric program. The custom-estimator embedding workload
took 16.50 ms on TypeScript and 32.57 ms on final Native, with one Rust planner call per
input and the host estimator callback. The Native memory update and snapshot cohort took
188.73 ms versus 118.41 ms in TypeScript, with 16 recorded binding calls per cycle.
[Remaining benchmark suite](/tmp/sdk-remaining-benchmarks/final/full/summary.json) ·
[Exact benchmark inputs and raw samples](/tmp/sdk-remaining-benchmarks/final/full)

Ordinary history tool pairing took 70.40 ms on TypeScript, 126.26 → 79.47 ms on Native
and 89.81 → 72.38 ms on WASM. All 15 fresh processes matched observable output and
synthetic receipt counts. A separate nine-process-per-lane repeat investigated the Chat
WASM timing increase in the broad wire rotation. Starting and final medians were
3.416 → 3.246 µs per request and 9.575 → 9.546 µs per stream. Stream ranges overlapped.
[History pairing samples](/tmp/sdk-remaining-benchmarks/final/pairing/full/summary.json) ·
[Chat WASM repeat and ablation](/tmp/sdk-remaining-benchmarks/final/chat-wasm-ablation.json)

### Final archive verification

The 33 archives were verified by SHA-256. The manifest digest is
`c55db15a0eee5fac75d1865c0a1685d2321dea87979540a310e992c58618e347`.
The API comparison against original TypeScript passed all 32 packages, 103 runtime
variants, 953 named values and 232 recursive declaration pairs. The default and both
forced runs each passed 5,517 tests across 432 files. Each forced run called all eight
Rust domains. The two QuickJS worker cases skipped in the default fixture setup passed
separately on both backends using the pinned fixture. The 31 package Vitest suites passed
2,946 tests with three Windows-only hooks cases skipped, and the remaining package passed
its Chromium recovery suite. All 32 packages passed publishing and type checks,
all 31 declared packed runtime checks passed, and the exact Code Mode + QuickJS fixture
passed with Native and WASM. A strict offline npm consumer installed all 33 archives.
[Test and archive logs](/tmp/sdk-refine-evidence/pivot-final) ·
[Forced and packed verification](/tmp/sdk-packed-forced.W78IEN/final)

TypeScript lint and its boundary fixtures, Rust formatting and architecture checks, strict
host Clippy, and all eight WASM feature checks passed. Rust passed 206 unit tests and three
host tests. The raw Core, wire and companion bindings passed 140 contracts each on Node
and Bun. Supply-chain integrity, the production npm advisory audit and cargo-deny passed.
The production npm audit reported zero vulnerabilities at every severity.
[Quality gate logs](/tmp/sdk-refine-evidence/pivot-final)

The supplemental local actionlint 1.7.12 flagged the existing `queue: max` in the release
workflow. The setting is documented in the current GitHub Actions syntax and is present
in the starting Rust workflow. [GitHub workflow syntax](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#concurrency)

Six Native carriers executed 96 public package fixtures on Node 22.18.0 and Bun 1.4.4.
The hosts covered macOS arm64 and x64, and Linux arm64 and x64 with glibc and musl.
The x64 rows ran in emulated user space. The same archives passed 120,000 algebra and
900 backend Sandbox fuzz cases across Seatbelt and full and restricted Bubblewrap. On
arm64 glibc 2.31 both starting and final Native binaries required `GLIBC_2.33`. Both
installed SDKs selected WASM and completed the public fixture. The final Native source
passed Windows x64 and arm64 MSVC `cargo check`. Windows addon loading and execution
still require Windows runners. The GitHub CLI identity has read access.
[Native runs](/tmp/sdk-refine-evidence/pivot-final-native-verification/summary.log) ·
[Sandbox runs](/tmp/sdk-refine-evidence/pivot-final-sandbox-verification/summary.log)

Both workerd registries loaded the seven packaged WASM modules and passed streamed tool
results and provider cancellation following an HTTP disconnect. Packed no-follow passed
in Node, Deno, Chromium and workerd. Next.js 16.4.5 production with Turbopack and webpack
passed public block projection. Full turn execution reached the original TypeScript SDK's
missing `AbortSignal.any` in both bundles. [Exact Edge evidence](/tmp/sdk-refine-evidence/edge-production-qa/pivot-final-node22/verification.md)

Fresh installed Native and WASM consumers passed 15 standard Codex and six medium-steering
cases each. The request audit recorded 44 successful `gpt-6-luna` generations per backend
and one expected HTTP 400 probe for a deliberately invalid model. Historical original
TypeScript coverage used identical standard fixtures. The live integration inventory lists
the additional credential, fixture and model-dependent cohorts.
[Standard Codex request audit](/tmp/sdk-refine-evidence/pivot-final/codex-request-audit) ·
[Medium steering request audit](/tmp/sdk-refine-evidence/pivot-final/steering-medium-audit) ·
[Live gate inventory](/tmp/sdk-codex-request-audit.o12Xc9/live-gates.md)

## Packed context decoding

Native decodes the immutable packed context input as Rust consumes each word. The shared
Rust evaluator still returns the total and all per-message costs through the same binding.
The 16,384-message mixed fixtures used 103,776 numeric words, removing an intermediate
830,208-byte `Float64` allocation per estimate. The narrow and wide packed formats both
use the same planner. The differential corpus checked 5,989 accepted and 6,011 rejected
programs against the prior Native addon, including malformed wide lengths, short groups,
non-finite numbers, and invalid tags.

Five fresh-process rotations on macOS arm64 and Node 24.9.0 checked the public totals and
matched every retained compaction estimate against the TypeScript fallback. Times are in
milliseconds per sample. Original TypeScript and the prior `pivot-final` seal are separate
reference lanes.

| Workload | Original TypeScript | Native, prior → streaming decode |
| --- | ---: | ---: |
| 64 mixed messages, 2,000 estimates | 5.37 | 14.48 → 13.79 |
| 16,384 mixed messages, 30 estimates | 20.57 | 65.20 → 53.96 |
| 16,384 text-only messages, 30 estimates | 10.02 | 17.27 → 15.34 |
| 16,384 messages with wide words, 30 estimates | 21.97 | 69.00 → 63.68 |
| 16,384 mixed messages, 30 compaction estimates retained | — | 55.90 → 51.23 |

[Matched timing samples](/tmp/sdk-ctx-stream.7UPNrh/matched.json) ·
[Packed parity oracle](/tmp/sdk-ctx-stream.7UPNrh/oracle.json)

The 12,000-case oracle produced the same SHA-256 from the freshly installed archive.
In that seal, 31 of 32 SDK tarballs matched the previous one byte for byte. All Edge
loaders also matched. The shared evaluator changed the Core WASM binary by 12 bytes.
Both workerd registries exercised the installed estimator, streaming and cancellation.
Next production and no-follow repeated the previous runtime outcomes.
[New archive manifest](/tmp/sdk-refine-evidence/context-stream-final/archives.sha256) ·
[Exact installed parity oracle](/tmp/sdk-refine-evidence/context-stream-final/context-oracle.json) ·
[Exact Edge results](/tmp/sdk-refine-evidence/edge-production-qa/context-stream-final-node22/verification.md)

The default and both forced suites each passed 5,517 tests in 432 files from the new
seal, with the two pinned QuickJS tests passing separately. The initial forced runs each
timed out in the 150,000-entry history case at concurrent build load. Both full reruns
passed sequentially with the original 20-second cap and assertions. All 32 packages
passed publint and type checks, the 31 declared packed commands passed, and the exact
Code Mode + QuickJS fixture passed. The raw Node and Bun suites each passed 140 contracts.
API parity, Rust and TypeScript checks, and dependency audits passed again.
[Exact build and quality evidence](/tmp/sdk-refine-evidence/context-stream-final) ·
[Full forced reruns and packing](/tmp/sdk-packed-forced.W78IEN/context-stream-final)

The new seal passed all 15 guarded standard Codex cases per installed backend. Native
and WASM each made 27 successful `gpt-6-luna` requests and one expected model-rejection
probe. All 33 archive hashes matched before and after both lanes.
[Exact Native and WASM request audit](/tmp/sdk-refine-evidence/context-stream-final/codex-request-audit)

Both Windows carrier packages now link from the new seal using Rust 1.99.1, Microsoft
Visual C++ libraries 14.44.17.14, and Windows SDK 10.0.26100. The binaries are PE32+ DLLs
for x64 and ARM64 with the Node-API registration export. The packaged binary matches
each linked DLL. The x64 package also passed all eight installed Native fixtures using
Windows Node 22.18.0 under Wine 11.22. Actual Windows host verification remains a
separate gate on both architectures. The six macOS and Linux carriers repeated all
96 public fixture checks on Node and Bun against the new package set.
[Windows carrier hashes](/tmp/sdk-refine-evidence/pivot-final-windows/latest-carriers.sha256) ·
[x64 PE details](/tmp/sdk-refine-evidence/pivot-final-windows/x86_64-pc-windows-msvc.latest.pe.log) ·
[ARM64 PE details](/tmp/sdk-refine-evidence/pivot-final-windows/aarch64-pc-windows-msvc.latest.pe.log) ·
[x64 Wine run](/tmp/sdk-refine-evidence/pivot-final-windows/wine-x64-latest.log) ·
[Refreshed Native matrix](/tmp/sdk-refine-evidence/context-stream-host-carriers/verification/runtime-summary.tsv)

Additional Codex hooks, out-of-process hooks, follow-up and worker-budget suites ran
on the preceding exact `pivot-final` seal. Native and WASM each passed 17 cases and
skipped the hook that needs a second model. Six worker-budget cases per backend failed
the expected three-step assertion. Original TypeScript reproduced the mismatch at all
three efforts. Every run recorded five steps, two budgeted tool calls and a successful
forced report. Deep mode permits two additional self-check steps. All 215 genuine
`gpt-6-luna` requests on the candidate returned HTTP 200.
[Candidate and baseline outcomes](/tmp/sdk-refine-evidence/pivot-final/live-extra/team-budget-outcomes.tsv) ·
[Integration gate details](/tmp/sdk-refine-evidence/pivot-final/live-extra/outcomes.json)

## Embedding admission and history freezing

The Native embedding planner grants a bounded window for exact integer counts. The host
continues to read items and run custom estimators in order. It settles the count and
token and byte totals together with the next item when the window is full. Fractional
or otherwise unsafe measurements return to the original scalar planner. The private
methods are optional, so existing carriers and WASM retain the scalar path.

Five matched rotations merged 79,200 ordinary or integer-custom Native calls into
2,400 calls per workload. The samples measured full planning on Node 24.9.0 and macOS
arm64 rather than the binding alone.

| Workload | Prior Native | Windowed Native | Prior WASM | Candidate WASM |
| --- | ---: | ---: | ---: | ---: |
| Ordinary, ms | 30.60 | 20.69 | 18.94 | 18.95 |
| Integer custom estimator, ms | 30.71 | 21.57 | 20.15 | 19.64 |
| Large, ms | 68.71 | 68.56 | 66.43 | 66.35 |
| Fractional custom estimator, ms | 31.54 | 32.59 | 20.03 | 19.53 |

The original TypeScript integer-custom result was 17.15 ms. Fractional Native kept
the original 79,200 scalar calls and measured 6.1% higher CPU time in the rotation.
The behavioral replay matched 1,805 prior Native transcripts and 1,800 original
TypeScript integer-estimator transcripts.
[Matched embedding samples and parity](/tmp/sdk-embedding-planner-rebase/evidence.md)

Deep freezing now stores one visitation frame per pending object, preserving the order
of accessor reads and the original error, cycle, and abort-signal behavior. Three
rotations of the 150,000-entry history workload matched the full serialized output
digest on Node 24.9.0 and macOS arm64. The Rust binaries were identical for each
before-and-after lane.

| Workload phase | Original TypeScript, ms | Native, prior → new, ms | WASM, prior → new, ms |
| --- | ---: | ---: | ---: |
| Append all entries | 647–652 | 609 → 568 | 574 → 561 |
| Snapshot | 464–466 | 496 → 435 | 459 → 426 |
| Restore all entries | 582–584 | 573 → 514 | 531 → 503 |

For 12 smaller mixed batches, Native append went from 22.63 to 22.19 ms and restore
from 18.90 to 18.21 ms. TypeScript took 20.02 and 16.43 ms, respectively. The WASM lane
measured 20.51 → 20.09 ms for append and 16.69 → 16.25 ms for restore. Direct freezing
of a 75,000-entry snapshot took 71.8 → 50.9 ms in a separate microbenchmark.
[Native history samples](/tmp/sdk-history-freeze.0FJXOq/matched-large-native.json) ·
[WASM history samples](/tmp/sdk-history-freeze.0FJXOq/matched-large-wasm.json) ·
[Freeze microbenchmark](/tmp/sdk-history-freeze.0FJXOq/microbench-final.json)

An isolated metadata prototype reduced 18–35 callbacks to 12–20 and improved median
latency by 0.16–0.91 µs on matched inputs. It also added 1,667 bytes to Core WASM and
introduces a second fact protocol. TypeScript remained faster in all six scenarios.
[Isolated metadata samples](/tmp/sdk-refine-model-hot.VOnti8/optional-matched.jsonl)

The combined archive manifest SHA-256 is
`85c87eec6642ccd55993783da760923eaea9f5abd49a40a1f0e45fe8fd4f48f4`. A replay of
1,805 embedding cases against the installed Core package matched both the prior seal
and the new Core loading the prior ABI 6 carrier. Workerd exercised public batch
ordering, tool-result streaming, and cancellation in both module registries. All
packaged WASM payloads and Edge and Web loaders match the preceding seal byte for
byte. Next Edge repeated the previous two-bundler result and no-follow passed in
Node, Deno, Chromium, and workerd.
[Exact installed embedding replay](/tmp/sdk-refine-evidence/history-embedding-final/embedding-window.log) ·
[Edge and archive evidence](/tmp/sdk-refine-evidence/edge-production-qa/history-embedding-final-node22/verification.md)

Six macOS and Linux Native carriers repeated eight public fixtures on Node 22.18.0
and Bun 1.4.4. Both Windows carriers linked and passed PE and packaging checks with
the refreshed binaries. The x64 carrier also passed its installed canary and eight
public fixtures using Windows Node under Wine 11.22. Execution on Windows hosts
remains open for both architectures. The offline bundle verifies the sealed archives,
two Windows carriers, and 198 fixture files before running the same checks.
[Local Native matrix](/tmp/sdk-refine-evidence/history-embedding-host-carriers/verification/runtime-summary.tsv) ·
[x64 Wine log](/tmp/sdk-refine-evidence/history-embedding-windows/wine-x64-latest.log) ·
[Windows runner bundle](/tmp/sdk-refine-evidence/history-embedding-windows/windows-native-runbook.tar.gz)

The three-step worker-budget fixture now explicitly configures zero extra confirmation
steps. A separate test keeps the default confirmation window and checks the forced report,
two budgeted tool calls, the five-step cap, and successful confirmation. Original
TypeScript passed its two matched cases. The preceding Native and WASM seal
passed all seven cases per backend. This test-only correction appeared after the combined
package build. The fixture SHA-256 is recorded separately from the unchanged archives.
[Matched Codex worker-budget results](/tmp/sdk-team-budget-fixture-correction.S18zjw/results.json)

The final archives passed all 15 standard cases and all seven corrected worker-budget
cases on each installed backend. Each backend made 57 successful `gpt-6-luna` generation
requests. The six report-only runs took three steps each. The default confirmation run
took five steps with two budgeted tool calls and accepted the self-check. The audited
fixture SHA-256 `2042a0302e025905994c8aac93367d424d3311727a20f15bbfb174290862e19a`
and all 33 archive hashes matched before and after the live runs.
[Standard live audit](/tmp/sdk-refine-evidence/history-embedding-final/codex-request-audit) ·
[Worker-budget live audit](/tmp/sdk-refine-evidence/history-embedding-final/team-budget-audit/verified-results.json)

The combined seal passed 5,520 tests across 433 files in each of the default, forced
Native, and forced WASM runs. Both forced runs exercised all eight Rust domains.
The 150,000-entry history test passed on the first run with its original 20-second cap.
Both separately configured QuickJS checks passed. All 32 packages passed publication and
type checks, 31 declared packed runtime checks passed, and the strict install of all
33 archives passed. Raw Node and Bun passed 140 binding contracts each. Rust passed
207 unit and three host tests. Lint, API parity, build, supply-chain, and advisory
checks also passed.
[Combined seal quality results](/tmp/sdk-refine-evidence/history-embedding-final) ·
[Exact packed and forced results](/tmp/sdk-packed-forced.W78IEN/history-embedding-final)

On the exact installed archives, another five rotations covered 70,000 public turns
with matching 38-event sequences. The table compares original TypeScript and the
starting, preceding context-stream, and combined Rust seals on Node 24.9.0.

| Workload | Original TypeScript | Native, starting → preceding → combined | WASM, starting → preceding → combined |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,179 | 1,010 → 1,150 → 1,185 | 1,066 → 1,203 → 1,235 |
| Sequential p95, ms | 1.102 | 1.256 → 1.064 → 1.016 | 1.223 → 1.116 → 1.072 |
| 16-concurrent turns/s | 1,317 | 1,159 → 1,356 → 1,402 | 1,248 → 1,412 → 1,461 |
| 16-concurrent p95, ms | 14.085 | 16.039 → 13.727 → 13.393 | 14.870 → 13.378 → 12.757 |

Cold Core import was 51.5 ms on TypeScript, 70.3 ms on Native, and 71.9 ms on WASM.
The peak sequential RSS was about 300, 315, and 318 MiB respectively.
[Matched installed turn samples](/tmp/sdk-refine-evidence/history-embedding-final/turn-benchmark.jsonl)

The exact team benchmark measured 10.681 ms on original TypeScript for 2,000
eight-worker receipt batches. Native went from 34.266 to 9.072 ms and WASM from
14.195 to 4.256 ms against starting Rust. Canonical text projection measured
0.155 µs in TypeScript, 0.760 → 0.117 µs on Native, and 0.293 → 0.060 µs on WASM.
The eight initialized WASM modules used 5.5 MiB and 684,732 raw bytes in both the
preceding and combined seals. Median startup was 4.879 → 4.861 ms across 21 paired
processes. Starting Rust used 8.5 MiB and 741,543 raw bytes.
[Exact team and round samples](/tmp/sdk-refine-evidence/history-embedding-final/team-round-benchmark.json) ·
[Exact WASM samples](/tmp/sdk-refine-evidence/history-embedding-final/wasm-current-v-final.json) ·
[Starting WASM comparison](/tmp/sdk-refine-evidence/history-embedding-final/wasm-initial-v-final.json)

The complete embedding workload repeated from the combined build. Native measured
19.859 ms ordinary and 20.982 ms custom, compared with 29.563 and 31.313 ms on
starting Rust and 26.547 and 16.756 ms on original TypeScript. This corroborates
the isolated integer-credit measurement and its remaining cost on the custom workload.
[Exact embedding workload](/tmp/sdk-remaining-benchmarks/history-embedding-final/full/embedding.jsonl)

The ten remaining benchmark suites ran 235 processes across the original TypeScript,
starting Rust, and combined build lanes. Ordinary Native history pairing took
127.377 → 77.052 ms against starting Rust and 70.167 ms on TypeScript. The 128-block
assembly fixture took 96.118 → 36.298 ms on Native, 43.985 → 36.493 ms on WASM,
and 35.134 ms on TypeScript. The retained Native memory update and snapshot workload
took 188.185 ms against 117.125 ms on TypeScript with 16 boundary transitions per cycle.
The apparent increase in the short Chat WASM fixture did not reproduce in 27 controlled
processes, which matched all request and stream digests.
[Exact benchmark ledger](/tmp/sdk-remaining-benchmarks/history-embedding-final/ledger.md) ·
[Combined benchmark output](/tmp/sdk-remaining-benchmarks/history-embedding-final/combined-summary.json)

The exact combined Native carriers passed Sandbox acceptance and fuzzing across
macOS Seatbelt arm64/x64 and Linux Bubblewrap arm64/x64 in full and restricted
modes. Each row selected Native and passed 20,000 algebra cases and 150 kernel-backed
cases. The six rows accumulated 120,000 algebra and 900 kernel-backed cases with
zero disagreements. Restricted Bubblewrap reported partial enforcement. Both
x64 host rows used emulation. All 33 archive hashes and all six carrier hashes
matched after verification.
[Exact Sandbox gate ledger](/tmp/sdk-refine-evidence/history-embedding-sandbox-verification/gates.tsv)

## Bundled Core entry points and large contexts

Core now builds its runtime entries with shared JavaScript chunks and emits the existing
declaration layout in a declaration-only pass. The provider entry imports the same exported
symbols from their defining modules, keeping its dependency graph independent of the root barrel.
The existing runtime wrappers and conditions are byte-identical. The JavaScript output dropped
from 507 files to 70, all 191 declarations are byte-identical, and the packed Core archive shrank
from 1,898,603 to 1,758,808 bytes. The build preserves the private paths used by the repository's
tests, benchmarks and evaluation tools. The progress smoke uses the original scheduler location
in source-mapped stacks. The other 31 package archives and the WASM payloads matched
the preceding seal. The 32-package API comparison passed against original TypeScript `65bdc1d`.
Repeated and watch builds produced stable JavaScript and declaration outputs. Browser bundle
gzip deltas across the eight public entries were within 1.12% in the isolated build comparison.
Five installed ESM lanes preserved all 168 shared export references and the Native/WASM
binding singleton. Bundling removed 412 unexported distribution paths from the original
TypeScript build and changed seven sampled minified reflection names. The retained internal
fixture aliases, public declarations, and source-mapped `ModelError` frames passed.
[Build and compatibility evidence](/tmp/sdk-cold-import/ledger.md) ·
[Exact package file comparison](/tmp/sdk-packed-forced.W78IEN/packed-entry-compat/deep-entry-archive-audit.json) ·
[Installed entry identity audit](/tmp/sdk-core-bundle-api-audit/compat/coverage.md)

Eleven rotations of fresh Node 24.9.0 processes imported Core and its agent entry after the
parallel verification jobs settled. Median cold import was 49.33 ms on original TypeScript.
Native measured 63.39 ms on starting Rust, 69.10 ms on the preceding seal, and 23.34 ms on
the replacement. WASM measured 81.16, 71.58, and 25.96 ms respectively. Each Rust process
checked its selected backend. The replacement samples ranged from 22.96 to 36.44 ms on
Native and 25.34 to 27.47 ms on WASM.
[Low-load installed cold-import replay](/tmp/sdk-refine-evidence/packed-entry-compat/cold-import-recheck.jsonl) ·
[Earlier replay during verification](/tmp/sdk-refine-evidence/packed-entry-compat/cold-import-quiet.jsonl)

Native context estimation now uses the same maximum encoded UTF-16 length for both word widths.
The narrow path can carry up to 1,048,576 words. The Float64 path retains its 262,144-word limit.
The matched benchmark used five rotations of fresh Node processes and checked totals against the
original TypeScript estimator. These medians are milliseconds per four 52,000-message estimates.
The two narrow paths now use the packed binding. Wide input continues to use Float64 transfer.

| Input | Original TypeScript | Preceding Native wall / CPU | New Native wall / CPU |
| --- | ---: | ---: | ---: |
| Text | 9.57 | 59.25 / 69.45 | 23.66 / 33.98 |
| Mixed blocks | 16.66 | 78.51 / 91.29 | 38.38 / 51.49 |
| Mixed blocks with a wide system length | 18.77 | 78.43 / 91.43 | 78.97 / 93.96 |
| Mixed blocks with returned per-message estimates | — | 78.12 / 91.10 | 38.66 / 52.55 |

The 16,384-message control used the same binding and took 14.92 → 15.66 ms wall and
21.79 → 22.26 ms CPU. The WASM binding used the existing numeric transfer in all cases.
Both forced backends passed the large-context tests, including equality of per-message estimates.
[Matched Native samples and dispatch](/tmp/sdk-context-cap.tglB6v/matched.json) ·
[Matched WASM samples and dispatch](/tmp/sdk-context-cap.tglB6v/matched-wasm.json)

The Native embedding planner now opens its integer credit window after the first eligible
estimate. Fractional custom estimates measured 32.05 → 30.48 ms wall and 40.19 → 38.56 ms CPU.
Integer custom estimates took 20.71 → 19.74 ms wall, and the ordinary workload took
19.67 → 20.34 ms. A 1,805-case replay preserved batching, callbacks, cancellation and iterator
behavior. A separate model metadata reader experiment was discarded after all six workloads
slowed 3.0–4.9% on unchanged bindings.
[Matched embedding samples](/tmp/sdk-embedding-fractional/evidence.md) ·
[Model metadata measurements](/tmp/sdk-refine-model-hot.VOnti8/no-decoder-matched.jsonl)

The new 33-archive manifest is `1da28e578e484392428b37d4e35b354d7fc40fedcd176ecfe567e036b0133011`.
The exact seal passed the two real workerd registries and the no-follow test in Node,
Deno, Chromium, and workerd. Both Next.js production bundlers passed block projection and
reproduced the original TypeScript full-turn limitation involving `AbortSignal.any`.
All 151 Native build inputs matched the preceding seal. Both cross-linked Windows carriers
verified against the new manifest, and x64 Windows Node under Wine passed the installed addon
canary and eight public fixtures. Actual x64 and ARM64 Windows hosts remain outstanding.
[Exact archives](/tmp/sdk-refine-evidence/packed-entry-compat/archives.sha256) ·
[Exact Edge results](/tmp/sdk-refine-evidence/edge-production-qa/packed-entry-compat-node22/verification.md) ·
[Windows x64 Wine results](/tmp/sdk-refine-evidence/packed-entry-compat-windows/wine-x64-latest.log) ·
[Windows runner bundle](/tmp/sdk-refine-evidence/packed-entry-compat-windows/windows-native-runbook.tar.gz)

The preceding history-embedding seal also ran the sample chat-agent suite with real
`gpt-6-luna` at medium effort. WASM passed the catalog, research, coding, and analysis
cases on the first run. Native passed catalog and research on the first run and passed
coding and analysis on one targeted retry each. The first coding run hit a macOS path
alias in the scratch execution guard. In the first analysis run, the provider returned
todo statuses outside the declared schema. The original TypeScript and sealed Native
tool produced the same normalization on replay. All 123 generation requests returned
HTTP 200. The other six effort cases were outside this medium run.
[Exact sample chat audit](/tmp/sdk-refine-evidence/history-embedding-final/chat-medium-audit)

The first bundled seal passed 15/15 standard live cases on Native and 14/15 on WASM.
The WASM failure involved the final recall after successful compaction. The single
targeted retry passed the unchanged assertions and recorded both facts in the final
request, after the original registration had been removed. The failed request payload
was outside the traced retry.
[First bundled live audit](/tmp/sdk-refine-evidence/packed-entry-context-final/codex-request-audit) ·
[Targeted WASM retry](/tmp/sdk-refine-evidence/packed-entry-context-final/codex-compaction-retry)

The replacement seal passed 15/15 standard cases on each backend, including
compaction and recall. Each lane recorded 27 `gpt-6-luna` generations, 14 catalog
requests, and the expected invalid-model rejection. The six local Native carrier
rows passed 96 public Node/Bun checks and six installed Node-API canaries.
The original Node hooks lifecycle fixture passed on both backends with 18 real
generations per backend, five successful local HTTP hook calls, and the expected
malformed-request response. The two optional model-switch events had no alternate
model configured.
[Replacement live audit](/tmp/sdk-refine-evidence/packed-entry-compat/codex-request-audit) ·
[Native carrier runtime matrix](/tmp/sdk-refine-evidence/packed-entry-compat-host-carriers/verification/runtime-summary.tsv) ·
[Native hooks audit](/tmp/sdk-refine-evidence/packed-entry-compat/hooks-node-native-audit/hooks-node-live.verified.json) ·
[WASM hooks audit](/tmp/sdk-refine-evidence/packed-entry-compat/hooks-node-wasm-audit/hooks-node-live.verified.json)

The existing receipt and round benchmark ran through the restored distribution entries.
For 2,000 receipt batches, original TypeScript took 12.26 ms. Starting Rust and the
replacement measured 36.07 → 9.36 ms on Native and 16.45 → 4.63 ms on WASM.
Round projection measured 0.263 µs on TypeScript, 2.904 → 0.229 µs on Native, and
0.953 → 0.211 µs on WASM. An offline managed-team run found three correctly
source-mapped progress timers and excluded all 28 other timers from the count.
[Exact receipt and round replay](/tmp/sdk-refine-evidence/packed-entry-compat/team-round-benchmark.json) ·
[Source-mapped scheduler check](/tmp/sdk-refine-evidence/packed-entry-compat/progress-source-maps.log)

The replacement passed 5,522 tests across 433 files in each of the default,
forced Native and forced WASM runs. Each forced run exercised all eight Rust domains.
The pinned QuickJS fixture passed 11/11 on each backend, including the two normally skipped
root cases. The package-local suites ran 2,946 tests on each forced backend and skipped
three Windows-only hook tests. All 32 packages passed publication and declaration checks.
All 31 declared packed runtime checks and the strict install of 33 archives passed, with
188 export targets checked. Raw binding tests passed 140 contracts each in Node and Bun. Rust passed 207
unit and three host tests with all-feature Clippy and the WASM feature-matrix checks.
Production dependency audit reported zero vulnerabilities. The six exact Sandbox rows
matched the earlier acceptance results and passed 120,000 algebra and 900 kernel-backed
cases in total. Restricted Bubblewrap reported partial enforcement.
[Replacement quality gates](/tmp/sdk-refine-evidence/packed-entry-compat) ·
[Exact package and forced runs](/tmp/sdk-packed-forced.W78IEN/packed-entry-compat/verification-summary.json) ·
[Exact Sandbox ledger](/tmp/sdk-refine-evidence/packed-entry-compat-sandbox-verification/gates.tsv)

Across eight modules, raw WASM size fell from 741,543 to 684,732 bytes and initialized
linear memory fell from 8.5 to 5.5 MiB against starting Rust. Gzip totaled 232,148 →
233,070 bytes. Module startup medians in this run were 8.865 and 8.866 ms while
other checks were active.
[WASM size and memory replay](/tmp/sdk-refine-evidence/packed-entry-compat/wasm-initial-v-final.json)

All ten ancillary suites completed 235 process samples with their observable parity
checks. The public memory update and restore workload still measured 194.70 ms on
Native versus 122.57 ms on original TypeScript. The instrumented cycle crosses the
binding 16 times. A callback experiment preserved the crossing count and was 18.1%
slower than the same-addon control in the paired median. Fusing the check and commit
would need to preserve the intervening host getters, clock, freezing and reentry.
[Ancillary benchmark ledger](/tmp/sdk-remaining-benchmarks/packed-entry-compat/ledger.md) ·
[Memory callback comparison](/tmp/sdk-memory-capacity-exp/callback-paired-summary.json)

A lower-load replay rotated 105 fresh processes across embedding, context and wire
with the preceding seal included in each rotation. The largest paired increase across
28 Native and WASM comparisons was 4.0% for the Responses WASM stream. Native large
context measured 113.69 → 47.78 → 47.41 ms against starting Rust and the preceding
seal, with 18.58 ms on original TypeScript. Native ordinary embedding measured
29.52 → 19.43 → 19.49 ms across the same three builds. WASM Chat request encoding
measured 3.584 → 4.245 → 3.757 µs, and its complete stream measured
11.035 → 11.564 → 10.975 µs.
[Low-load embedding, context and wire replay](/tmp/sdk-remaining-benchmarks/packed-entry-compat/quiet-embedding-context-wire/ledger.md)

The low-load turn replay covered 70,000 public turns across five rotations, with the same
38 events per turn. One-minute load was 2.31 before and 2.27 after. Sequential throughput
returned to the preceding seal's range in this run. The first run overlapped other gates.

| Workload | Original TypeScript | Native, starting → preceding → replacement | WASM, starting → preceding → replacement |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,183 | 1,032 → 1,203 → 1,211 | 1,083 → 1,245 → 1,261 |
| Sequential p95, ms | 1.088 | 1.190 → 1.002 → 0.985 | 1.219 → 1.060 → 1.041 |
| 16-concurrent turns/s | 1,343 | 1,185 → 1,415 → 1,423 | 1,233 → 1,460 → 1,471 |
| 16-concurrent p95, ms | 13.562 | 15.611 → 13.283 → 13.085 | 15.385 → 13.096 → 12.932 |

Sequential WASM CPU was 1,114.81 ms for 1,000 turns, versus 1,074.69 ms on the
preceding WASM seal and 1,097.10 ms on original TypeScript. With 16 concurrent turns,
WASM CPU fell from 963.49 to 949.00 ms. Both Rust backends preserved the reduction
from 20 to two stream-budget calls against starting Rust.
[Low-load installed turn replay](/tmp/sdk-refine-evidence/packed-entry-compat/turn-benchmark-recheck.jsonl) ·
[Earlier replay during verification](/tmp/sdk-refine-evidence/packed-entry-compat/turn-benchmark.jsonl)

## Additional live steering and binding checks

The `packed-entry-compat` archives passed all six live medium-effort steering cases on
each backend. Both runs preserved the existing assertions and covered final-round
steering, draft reuse, steering during deep confirmation, two team follow-up paths,
and abort followed by reuse. Each lane made 17 `gpt-6-luna` generation requests and
six catalog requests, all HTTP 200. All 33 archive digests matched after the runs.
[Exact steering audit](/tmp/sdk-refine-evidence/packed-entry-compat/steering-medium-audit/combined-summary.json)

Three isolated transfer and ownership experiments remain outside the build:

- Sending small context programs through the existing packed Native binding cut the
  four-message sample from 24.45 to 11.64 ms per 12,000 estimates. The 16,384-message
  sample, measured after the small cases, rose from 23.55 to 32.35 ms per 20 estimates
  with direct Native bindings. Splitting the small and large call sites
  preserved the larger slowdown. [Direct samples](/tmp/sdk-context-transport.YpBTIg/matched-direct.json)
- Reading the UTF-16 tool-pairing program without widening it to a temporary vector
  left the large end-to-end result near 50.3 ms. The raw 108,080-word fixture increased
  from 4.86 to 5.99 ms per 80 calls. [Pairing samples](/tmp/sdk-tool-pairing-narrow/bench.json)
- Avoiding snapshot copies improved the memory update and restore cycle but skipped a
  `structuredClone` hook installed before SDK import. The independent Native receiver
  state experiment passed raw contracts and left the paired cycle effectively flat.
  [Memory samples and compatibility probe](/tmp/sdk-memory-snapshot.ULnnb0)

## Embedded Web WASM and Next.js Node

The Web glue's generated URL pointed to a binary absent from the published Web package.
Default Next.js Node production builds followed that URL from the Native loader's fallback.
The async glue now uses the same embedded decoder as the public Web loader. The eight
decoded payloads and seven raw workerd payloads are byte-identical to the preceding seal.
Exactly 24 Web loader files changed across eight archives, with 551 additional compressed
bytes in total. Direct initialization of all eight modules succeeded with network fetch
disabled. The other 24 SDK archives are byte-identical.
[Exact archive delta](/tmp/sdk-refine-evidence/embedded-web-next/wasm-archive-delta.json) ·
[Eight direct initializers](/tmp/sdk-refine-evidence/embedded-web-next/private-defaults.json)

The final 33-archive manifest is `fc616a7098ce2a6c7f9933be46c33382fcdb7d26ba8b65d98eb3b4fe04662a60`.
Both production Next.js 16.4.5 bundlers passed the full default Node contract using the
exact packages with WASM fallback. The independent Native and no-carrier probes also
passed on Next.js 16.4.5 and 16.5.0. The previous Edge restriction on `AbortSignal.any`
still reproduced on original TypeScript and the new archives. Both workerd registries
and the portable no-follow check passed.
[Exact Next.js and Edge gates](/tmp/sdk-refine-evidence/edge-production-qa/embedded-web-next-node22/verification.md) ·
[Native and WASM production probes](/tmp/sdk-next-abort-contract-audit/report.md)

The standard `gpt-6-luna` suite passed 15/15 cases on Native and 15/15 on WASM with the
exact new archives. The six local Native rows passed 96 public Node/Bun checks and six
installed canaries. Windows x64 Node under Wine passed the installed canary and all eight
packed fixtures. The refreshed Windows bundle verifies both cross-linked carriers, the
SDK archives, and 199 fixture files. Actual Windows hosts remain outstanding.
[Live request audit](/tmp/sdk-refine-evidence/embedded-web-next/codex-request-audit) ·
[Native carrier matrix](/tmp/sdk-refine-evidence/embedded-web-next-host-carriers/verification/runtime-summary.tsv) ·
[Windows runner bundle](/tmp/sdk-refine-evidence/embedded-web-next-windows/windows-native-runbook.tar.gz)

The six Sandbox rows matched all 47 previous acceptance outcomes in each row and
passed 120,000 algebra and 900 kernel cases with the same seed and zero disagreements.
Restricted Bubblewrap reported partial enforcement. The ten ancillary suites completed
235 exact-seal process samples with output and dispatch parity. Load increased while
the concurrent gates ran. The same timing shifts appeared in original TypeScript
controls and workloads using the unchanged raw WASM directly. All mapped Native
executable sections also matched the preceding seal.
[Sandbox verification](/tmp/sdk-refine-evidence/embedded-web-next-sandbox-verification/gates.tsv) ·
[Ancillary benchmarks and attribution](/tmp/sdk-remaining-benchmarks/embedded-web-next/ledger.md)

Median installed cold import across 11 rotations measured 50.23 ms on original TypeScript.
Native measured 64.04 → 23.64 → 23.89 ms across starting Rust, the preceding seal and the
new seal. WASM measured 82.69 → 26.37 → 26.50 ms. Across 70,000 turns, same-round throughput
ratios for the new seal versus its predecessor ranged from 0.997× to 1.015× across sequential
and 16-concurrent Native and WASM. The largest paired CPU increase was 2.7% on sequential
WASM. Core's `atob` decode measured 1.066 → 1.082 ms. Eight-module initialized linear
memory remained 5.5 MiB, and aggregate median startup measured 4.832 → 4.784 ms.
[Cold import](/tmp/sdk-refine-evidence/embedded-web-next/cold-import.jsonl) ·
[Installed turns](/tmp/sdk-refine-evidence/embedded-web-next/turn-benchmark.jsonl) ·
[Decode samples](/tmp/sdk-refine-evidence/embedded-web-next/legacy-decoder-matched.json) ·
[WASM module startup and memory](/tmp/sdk-refine-evidence/embedded-web-next/wasm-artifacts-matched.json)

The canonical receipt fixture took 10.53 ms on original TypeScript,
34.36 → 8.89 ms on Native, and 14.12 → 4.21 ms on WASM against starting Rust. Round projection
measured 0.213 µs on TypeScript, 2.701 → 0.218 µs on Native, and 0.879 → 0.173 µs on WASM.
[Team receipt and round projection](/tmp/sdk-refine-evidence/embedded-web-next/team-round-benchmark.json)

The default, forced Native, and forced WASM root suites each passed 5,522 tests
across 433 files. Both expected QuickJS skips passed separately through the pinned
fixture. The 32 stock package suites passed, and each package-forced run passed 2,946
tests with the three Windows-only hook cases skipped. Publication and declaration
checks passed for all 32 packages. All 31 packed runtime checks, strict installation
of 33 archives, and 188 package entry targets passed. The clean scratch run verified
859 generated files against the immutable archives after its initial copy overlapped
a workspace build. All 42 workspace, security, Rust and raw binding gates passed.
[Full package verification](/tmp/sdk-packed-forced.W78IEN/embedded-web-next/verification-summary.json) ·
[Workspace and archive evidence](/tmp/sdk-refine-evidence/embedded-web-next)

## High-effort steering and Windows Sandbox verification

The `embedded-web-next` Native and WASM archives each passed all six live steering
cases at `high` effort. The account catalog advertised `high` for `gpt-6-luna`.
Each lane made 17 generation requests and six catalog requests with HTTP 200.
All 33 archive hashes and the unchanged fixture matched before and after the run.
[Exact high-effort steering audit](/tmp/sdk-refine-evidence/embedded-web-next/steering-high-audit/combined-summary.json)

The Windows Sandbox supplement adds the five workflow unit files, both packed
fixtures, and fence-only acceptance and fuzzing in WASM and Native to the carrier
runner. Each fuzz invocation requests 20,000 algebra cases and 150 backend cases.
On a fence-only host the shared fuzzer skips backend cases because no process
backend is present. The supplement validates the selected backend independently
and keeps the on-host MSVC build as a separate gate. It verified 59 fixture files
and 1,493 support files, rejected a modified bundle and a non-Windows host, and
passed all 151 staged unit tests and both packed fixtures on macOS. Actual Windows
x64 and ARM64 execution remains open.
[Windows Sandbox supplement](/tmp/sdk-refine-evidence/embedded-web-next-windows-sandbox/windows-sandbox-runbook.tar.gz) ·
[Supplement checksum](/tmp/sdk-refine-evidence/embedded-web-next-windows-sandbox/windows-sandbox-runbook.sha256)

## History projection and short observation values

Native and WASM admitted histories with sparse replacement targets, but then
rejected their normalized views because the typed projection encoded a hole as
sequence zero. The host now leaves holes out of the command and counts only actual
targets. Both view methods preserve original TypeScript behavior for hole-only and
mixed sparse replacements. The exact previous archives reproduced the error in
both Rust backends while the TypeScript lane returned the expected order.
[Before-fix archive replay](/tmp/sdk-history-visible.JnwPVI/sparse-projection-before.jsonl)
[Original TypeScript snapshot replay](/tmp/sdk-refine-evidence/history-projection-final/sparse-projection-original.json)

The messages-only view projects straight from Rust's visible entry indexes to
the original message references. It still returns a fresh frozen array. Native
also accepts bounded narrow command streams as an immutable UTF-16 string. Wider
histories and Native carriers without the optional method retain the numeric
transfer. Both Native paths use the same Rust parser, and WASM continues to use
the numeric transfer. The raw differential checked 8,004 valid and invalid command
streams, including NUL and unpaired surrogate words.
[Raw parser differential](/tmp/sdk-history-visible.JnwPVI/native-oracle.json)

| Matched projection workload | Previous Native | Candidate Native |
| --- | ---: | ---: |
| 300 message views, 512 initial entries | 12.62 ms | 4.24 ms |
| Ten message views, 50,000 initial entries | 39.17 ms | 13.04 ms |
| Ten surface views, 50,000 initial entries | 36.11 ms | 27.85 ms |
| Ten wide surface views, 75,000 initial entries | 53.04 ms | 53.82 ms |

The wide surface's same-round median was 1.003×. The largest increase among the
append-only workloads was 0.5%. The initial messages-only comparison measured 8.82 → 4.00 ms
for the 512-entry WASM workload and 21.66 ms on original TypeScript. It checked
message references, fresh frozen array identity, order and output digests.
[Native matched samples](/tmp/sdk-history-visible.JnwPVI/matched-final.json) ·
[TypeScript, Native and WASM comparison](/tmp/sdk-history-visible.JnwPVI/matched.json)

Native short observation strings now skip the FFI call when they contain no
possible inline redaction marker. Rust still matches candidate strings. The
targeted data workload measured 11.88 → 10.51 µs and 22 → 2 calls, while the full
event measured 18.74 → 17.42 µs and 25 → 3 calls. The actual credential control
stayed near 0.13 µs. A 16-unit synthetic late-colon string added 22 ns.
Native and WASM each matched 268,941 original TypeScript oracle values.
[Redaction timings and parity](/tmp/sdk-observation-short.nIaJ1l)

## Bundled Lambda-style and browser worker checks

Relocated CommonJS and ESM bundles passed the full SDK contract locally with
AWS Lambda's documented Node flags. A real Chromium module worker and page passed
with WASM enabled and with restrictive CSP forcing TypeScript. The proposed
Lambda fallback activation restored WASM in these bundles but reduced
16-concurrent throughput from 1,496 to 1,402 turns/s and increased median import
from 16.67 to 21.78 ms. It remains outside the release.
[Consumer probes](/tmp/sdk-runtime-consumer-audit.uJQAL9/report.md) ·
[Lambda runtime flags](https://docs.aws.amazon.com/lambda/latest/dg/lambda-nodejs.html)

## Final history projection archives

The final manifest is `acf544021425b07cbd4efc46fa0b587c27d4abf2faeb4db9dd9bb1372086c788`.
Focused history declarations and a separate sparse-target encoder satisfy the
existing lint bounds. The release includes the same freshly built Windows carriers
as the preceding history candidate, after verification of all 151 Native inputs.
Native, WASM, and TypeScript packed replays all returned the two messages from the
accepted sparse replacement in order. The two Rust backends also passed the
targeted live session check. Each sent the two synthetic history markers in one
`gpt-6-luna` request and returned the expected receipt. Both standard live suites
passed 15/15, with 27 successful generation requests per backend and the expected
negative model request.
[Packed sparse replay](/tmp/sdk-refine-evidence/history-projection-final/sparse-projection-after.jsonl) ·
[Targeted live sparse history](/tmp/sdk-refine-evidence/history-projection-final/sparse-history-live-audit/combined.json) ·
[Standard live audit](/tmp/sdk-refine-evidence/history-projection-final/codex-request-audit)

Core's raw WASM grew from 425,656 to 426,931 bytes with an identical memory section.
Its compressed package grew from 1,758,863 to 1,760,248 bytes. All other 31 SDK archives
are byte-identical to `embedded-web-next`. Both actual workerd registries passed
the installed projection probe, including malformed command rejection. Both Next.js
production bundlers passed the default Node contract. Both Edge routes reproduced
the original TypeScript `AbortSignal.any` limitation. Packed no-follow passed in
Node, Deno, Chromium, and workerd.
[Exact runtime and digest evidence](/tmp/sdk-refine-evidence/edge-production-qa/history-projection-final-node22/verification.md) ·
[Archive delta](/tmp/sdk-packed-forced.W78IEN/history-projection-final/archive-diff-vs-embedded-web-next.json)

The offline Native and Sandbox Windows bundles were refreshed for both arches and
verified after extraction. Windows x64 Node under Wine passed its canary and all
eight packed fixtures. Actual Windows x64 and ARM64 verification remains open.
[Windows Native bundle](/tmp/sdk-refine-evidence/history-projection-final-windows/windows-native-runbook.tar.gz) ·
[Windows Sandbox bundle](/tmp/sdk-refine-evidence/history-projection-final-windows/windows-sandbox-runbook.tar.gz)

A strict install with the earlier ABI-6 Native carrier kept the new Core package
on Native and exercised the Uint32 projection fallback. Its range and sparse
replacements preserved the expected order. A quiet replay with sealed sources and
carriers reduced ten Native message projections of the 50,000-entry fixture from
40.47 to 13.52 ms.
Ten surface projections dropped from 36.80 to 29.04 ms. Both narrow workloads
used one UTF-16 call instead of one numeric transfer. Wide message projection
improved from 58.33 to 36.55 ms through the numeric transfer on both builds.
Wide surface projection and both append-only controls stayed near their preceding
times. The short observation preflight reduced full-event calls from 25 to 3 and
median time from 19.44 to 17.75 µs. The short late-colon control rose from 0.086 to
0.109 µs with the same single binding call.
[Mixed-carrier installation](/tmp/sdk-packed-forced.W78IEN/history-projection-final/old-carrier-new-core-smoke.log) ·
[Exact projection measurements](/tmp/sdk-remaining-benchmarks/history-projection-final/projection-attribution.json) ·
[Exact redaction measurements](/tmp/sdk-remaining-benchmarks/history-projection-final/redaction-attribution.jsonl)

Across 70,000 public turns, paired throughput moved between −1.3% and +0.6%
against `embedded-web-next`. The largest paired CPU increase was 4.3% for sequential
WASM. Installed cold import medians were 49.94 ms in original TypeScript,
62.96 → 23.74 → 23.27 ms in Native, and 81.30 → 26.31 → 26.02 ms in WASM,
in starting Rust, preceding seal, and final seal order. All ten ancillary suites
completed 235 process samples with output and dispatch parity.
[Turn replay](/tmp/sdk-refine-evidence/history-projection-final/turn-benchmark.jsonl) ·
[Cold-import replay](/tmp/sdk-refine-evidence/history-projection-final/cold-import.jsonl) ·
[Ancillary benchmark ledger](/tmp/sdk-remaining-benchmarks/history-projection-final/ledger.md)

All six local Native carriers passed their installed ABI6 canaries and 96 public
Node/Bun checks. The six exact Sandbox rows matched all 47 earlier acceptance
outcomes and completed 120,000 algebra and 900 kernel cases without disagreements.
Restricted Bubblewrap reported partial enforcement.
[Native carrier matrix](/tmp/sdk-refine-evidence/history-projection-final-host-carriers/verification/runtime-summary.tsv) ·
[Sandbox gates](/tmp/sdk-refine-evidence/history-projection-final-sandbox-verification/gates.tsv)

The default and both forced root runs each passed 5,526 tests across 433 files.
The two expected QuickJS skips passed separately on both backends. Both package
forced runs each passed 2,949 tests across 31 projects and skipped three
Windows-only hook cases. All 32 stock packages passed. All 32 publication and
declaration checks, 31 packed runtime checks, 188 package entry targets and the
strict installation of all 33 archives passed. All 42 workspace, security, Rust
and raw binding gates passed on the same seal.
[Exact package verification](/tmp/sdk-packed-forced.W78IEN/history-projection-final/verification-summary.json) ·
[Workspace and artifact checks](/tmp/sdk-refine-evidence/history-projection-final)

## Vite SSR, retry opening, and smaller WASM modules

Vite 8.2.4 failed to load the previous packed Core when `ssr.noExternal` caused
its ESM module runner to evaluate the CommonJS fallback shim. Original TypeScript
passed the same consumer. The shim now checks for the CommonJS module object and
the loader handles an absent fallback. Bundlers can still follow the literal
Web dependency. The packed Core suite now exercises the regular Node smoke
against Vite's real SSR runner, alongside the existing Node bundle, browser
and worker checks.
[Original and patched Vite consumer results](/tmp/sdk-vite-consumer-audit.uNjAfY/report.md) ·
[Packed regression replay](/tmp/sdk-vite-permanent-regression.FX3Z3t)

Retry opening has 12 possible input combinations after the host classifies a
chunk. The host now reuses each decision computed by Rust for the active binding
and callable. A 128-fragment reasoning prefix used 131 opening calls before the
change. It now uses two on the first attempt and zero once those decisions are
cached. Each chunk still goes through the existing TypeScript classifier. In
the exact matched replay, the fixture took 91.12 → 84.19 µs on Native and
67.48 → 63.10 µs on WASM. Original TypeScript took 52.12 and 54.03 µs in the
two runs. Hold and reverse-queue calls stayed at 131 and 139 per stream in both
backends. The held-failure case went from 14.27 to 13.18 µs on Native and 9.80
to 9.48 µs on WASM.
[Exact Native paired samples](/tmp/sdk-remaining-benchmarks/vite-wasm-leaves-final/retry-opening-native.jsonl) ·
[Exact WASM paired samples](/tmp/sdk-remaining-benchmarks/vite-wasm-leaves-final/retry-opening-wasm.jsonl)

The A2A, MCP and four wire-codec release modules omit the WASM custom function-name
section. Core and Sandbox retain it. The six modules have the same executable
bytes, public exports, generated JavaScript and declarations. Internal leaf
frames in traps can now show function indexes. Aggregate raw WASM fell from
686,007 to 651,103 bytes (5.09%). Compressing each module separately with gzip
fell from 232,190 to 223,995 bytes (3.53%). The 33 packed archives together fell
from 4,119,393 to 4,097,547 bytes. The manifest SHA-256 is
`9e4e96c7dea99a1bc50dcfda822976b729eab1681cf4206617a5acf2dea86abc`.
[Exact module and archive delta](/tmp/sdk-refine-evidence/vite-wasm-leaves-final/archive-and-wasm-delta.json) ·
[WASM section verification](/tmp/sdk-refine-evidence/edge-production-qa/vite-wasm-leaves-final-byte-proof/wasm-name-sections.tsv)

The 42 workspace, Rust, raw binding, and security gates passed on these archives'
source. The public-API check matched 32 packages, 52 JS and 52 type entries,
103 JS target variants, 953 exported value names, 232 recursive declaration
pairs, and 32 JSON exports against TypeScript `65bdc1d43e39`. Seven files
changed private declarations. The production dependency audit reported zero
advisories.
[API report](/tmp/sdk-refine-evidence/vite-wasm-leaves-final/api-parity.log) ·
[Gate records](/tmp/sdk-refine-evidence/vite-wasm-leaves-final)

Both workerd registries exercised seven SDK WASM modules, streamed a tool result,
and cancelled the provider after client disconnect. Next.js 16.4.5 passed the
full Node contract using installed WASM under webpack and Turbopack. Both Edge
routes passed the block contract and reproduced original TypeScript's missing
`AbortSignal.any` on the full turn. Packed no-follow passed in Node, Deno,
Chromium and workerd.
[Exact Edge and no-follow runs](/tmp/sdk-refine-evidence/edge-production-qa/vite-wasm-leaves-final-node22/verification.md)

All 151 Native build inputs matched the earlier locked MSVC builds. Both
offline Windows bundles include the corresponding carriers and passed
post-extraction digest checks. Windows x64 Node 22.18.0 under Wine passed the
installed carrier canary and eight public fixtures. The real Windows x64 and
ARM64 Native and Sandbox runtime rows remain open.
[Wine compatibility results](/tmp/sdk-refine-evidence/vite-wasm-leaves-final-windows/wine-x64-latest.log) ·
[Windows Native bundle](/tmp/sdk-refine-evidence/vite-wasm-leaves-final-windows/windows-native-runbook.tar.gz) ·
[Windows Sandbox bundle](/tmp/sdk-refine-evidence/vite-wasm-leaves-final-windows/windows-sandbox-runbook.tar.gz)

The installed Native and forced WASM archives each passed all 15 standard live
tests. Each made 27 successful `gpt-6-luna` generation requests and received the
expected HTTP 400 for the deliberate nonexistent-model request. Both suites
ran without retries, and all 33 archive hashes matched before and after.
[Exact live audit](/tmp/sdk-refine-evidence/vite-wasm-leaves-final/codex-request-audit/combined-summary.json)

The six macOS and Linux Native rows passed all 96 Node and Bun public checks
and six ABI canaries. The six Sandbox matrix rows each matched all 47 prior
acceptance outcomes and completed a combined 120,000 algebra and 900 kernel
cases without discrepancies. Restricted Bubblewrap reported its expected
partial enforcement. On glibc 2.31 the GNU arm64 carrier still requires
`GLIBC_2.33`, matching the starting Rust carrier. The ordinary packed Core
and four protocol fixtures selected WASM and passed on that host.
[Exact Native carrier checks](/tmp/sdk-refine-evidence/vite-wasm-leaves-final-host-carriers/verification/runtime-summary.tsv) ·
[Exact Sandbox checks](/tmp/sdk-refine-evidence/vite-wasm-leaves-final-sandbox-verification/gates.tsv) ·
[glibc 2.31 fallback](/tmp/sdk-refine-evidence/vite-wasm-leaves-final-old-glibc/old-glibc-2.31-parity.log)

All 70,000 measured public turns matched the expected 38 events. Five rotations
of fresh Node 24.9 processes on macOS arm64 compared original TypeScript,
starting Rust, the preceding seal and these exact archives. The largest
same-round throughput change against the preceding seal was 0.62%. The
candidate still used nine turn-driver calls and two stream-budget calls per
turn. Starting Rust used nine and 20. Sequential peak RSS was 314.4 MiB on
Native and 315.1 MiB on WASM, compared with 300.6 MiB on original TypeScript.

| Workload | Original TypeScript | Starting Native → preceding → candidate | Starting WASM → preceding → candidate |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,183 | 1,028 → 1,209 → 1,202 | 1,068 → 1,248 → 1,241 |
| 16-concurrent turns/s | 1,333 | 1,165 → 1,412 → 1,411 | 1,244 → 1,460 → 1,476 |
| Cold import, ms | 50.43 | 64.24 → 23.78 → 23.69 | 82.13 → 26.38 → 26.13 |

| Workload | Original TypeScript | Starting → candidate Native | Starting → candidate WASM |
| --- | ---: | ---: | ---: |
| 2,000 eight-worker receipt batches, ms | 10.62 | 34.23 → 8.85 | 14.27 → 4.22 |
| Five-block round projection, µs | 0.214 | 2.693 → 0.219 | 0.879 → 0.174 |
| Canonical block projection, µs | 0.154 | 0.764 → 0.116 | 0.292 → 0.060 |

The eight raw WASM modules used 5.5 MiB of initial linear memory, compared with
8.5 MiB in starting Rust and 5.5 MiB in the preceding seal. Raw module startup
hovered around 5 ms in 21 fresh-process pairs. The size reduction produced no
reproducible change in startup time.
[Turn samples](/tmp/sdk-refine-evidence/vite-wasm-leaves-final/turn-benchmark.jsonl) ·
[Cold import](/tmp/sdk-refine-evidence/vite-wasm-leaves-final/cold-import.jsonl) ·
[Team receipt and projection samples](/tmp/sdk-refine-evidence/vite-wasm-leaves-final/team-round-benchmark.json) ·
[Raw WASM memory and startup](/tmp/sdk-refine-evidence/vite-wasm-leaves-final/wasm-artifacts-v-start.json)

All ten ancillary suites completed 235 samples with output and dispatch parity.
The full rotation overlapped tests on the same machine. A quiet 30-sample
rotation compared the exact preceding and candidate builds on embedding and
context estimation. Same-round timing ratios across both backends ranged from
0.974× to 1.029×. Candidate large mixed context measured 48.94 ms on Native
and 34.32 ms on WASM, against 47.85 and 34.00 ms in the preceding seal.
[Full ancillary ledger](/tmp/sdk-remaining-benchmarks/vite-wasm-leaves-final/ledger.md) ·
[Quiet matched ancillary data](/tmp/sdk-remaining-benchmarks/vite-wasm-leaves-final/quiet-matched-source)

The default, forced Native and forced WASM root suites each passed 5,526 tests
across 433 files. The QuickJS suite ran separately with its optional fixture
installed and passed 11 tests on each forced backend, including both cases
skipped by the root suite. Both forced package runs passed 2,949 tests across
31 projects. Each skipped three Windows-only hook cases on macOS. All 32 stock
package suites passed, and strict npm installation loaded all 33 archives.
All 32 publication and 32 declaration checks, 31 packed runtime checks, and 188
package entry targets passed. The packed matrix covered the earlier ABI 6
carrier with the current Core, Vite SSR, and mixed-version protocol and
companion fixtures. All 33 archive hashes matched after testing.
[Exact package gate summary](/tmp/sdk-packed-forced.W78IEN/vite-wasm-leaves-final/verification-summary.json)

## History capacity and provider registration

When a detached append would exceed the cumulative history byte limit, the
validator now checks a fork of the committed indexes. This keeps validation
errors ahead of the byte-limit error and avoids replaying all committed history
after the rejection. A regression test checks that an invalid duplicate still
reports its original error and that a valid replacement can subsequently
replace the same visible sequence.

| Twelve rejected appends to an 8,000-entry history | Original TypeScript | Starting Rust | Preceding seal | Candidate |
| --- | ---: | ---: | ---: | ---: |
| Native replay, ms | 16.77 | 32.75 | 21.67 | 1.19 |
| WASM replay, ms | 16.64 | 19.28 | 18.86 | 1.24 |

The replay used the installed archives and compared error class and text,
committed entries, and the next successful replacement. A separate successful
control timed 6,144 appends per sample. Its same-round wall-time ratios were
1.002× on Native and 1.011× on WASM, with CPU ratios of 1.005× and 0.983×.
[Native rejection samples](/tmp/sdk-refine-evidence/history-registry-final/history-budget-bench-native.json) ·
[WASM rejection samples](/tmp/sdk-refine-evidence/history-registry-final/history-budget-bench-wasm.json) ·
[Native append control](/tmp/sdk-refine-evidence/history-registry-final/history-append-control-native.json) ·
[WASM append control](/tmp/sdk-refine-evidence/history-registry-final/history-append-control-wasm.json)

Provider registrations now use the same TypeScript map for membership, order and
adapter identity in every backend. This removes redundant Rust occupancy
lookups from the host's adapter store. The Rust binding surface and configured
model selection remain available. The instrumented ordinary stream and turn
each dropped from three topology binding calls to zero while keeping the host's
separate lookup points.

| Registration benchmark, µs | Preceding Native → candidate | Preceding WASM → candidate |
| --- | ---: | ---: |
| Lookup | 0.193 → 0.008 | 0.033 → 0.008 |
| Snapshot of 512 routes | 24.13 → 4.96 | 23.16 → 5.15 |
| Replace and dispose | 9.98 → 5.97 | 5.36 → 4.18 |

Original TypeScript looked up a route in about 0.008 µs and listed 512 routes
in 4.99–5.16 µs. The ordinary stream measured 32.82 → 32.49 µs on Native
and 30.73 → 30.25 µs on WASM. Prepared streams and whole turns had little
timing change.
[Native registration samples](/tmp/sdk-refine-evidence/history-registry-final/registry-exact-native.jsonl) ·
[WASM registration samples](/tmp/sdk-refine-evidence/history-registry-final/registry-exact-wasm.jsonl)

The preceding seal's terminal error index was also measured using records
produced by the SDK run ledger. At the 1,024-error cap, the full record measured
6.80 → 4.37 ms in the Native consumer and 6.47 → 4.13 ms in the WASM consumer
against original TypeScript. An instrumented parity replay counted
466,147 → 0 linear candidate visits. The below-threshold control stayed at
945 visits on both versions. All 26 ordered output and property-access replays
matched in each backend.
[Terminal timing and fixtures](/tmp/sdk-terminal-exact.N61Nzn)

The exact artifact manifest SHA-256 is
`962be24ae7c3729811c46423903b35350f15857ad4ba831b9d931f162bee06d5`.
Core is the only SDK archive with a different hash. All eight WASM modules
and the Native addon's mapped sections match the preceding seal. All 42
workspace, Rust, raw binding and security gates passed. Public API parity
matched original TypeScript across all 32 packages. The 46 focused tests
passed on the default and both forced backends.
[API parity](/tmp/sdk-refine-evidence/history-registry-final/api-parity.log) ·
[Focused regression runs](/tmp/sdk-refine-evidence/history-registry-final/history-registry-focused.log) ·
[Artifact comparison](/tmp/sdk-remaining-benchmarks/history-registry-final/immediate-seal-diff.json)

In both workerd registries the installed SDK passed streaming and cancellation.
Both Next.js production bundlers passed the full Node contract and the Edge
block contract. The full Edge turn reproduced the missing `AbortSignal.any`
error from original TypeScript. Native and WASM installed consumers each
passed all 15 live Codex tests with 27 successful `gpt-6-luna` generations.
[Runtime results](/tmp/sdk-refine-evidence/edge-production-qa/history-registry-final-node22/verification.md) ·
[Live results](/tmp/sdk-refine-evidence/history-registry-final/codex-request-audit/combined-summary.json)

Both refreshed offline Windows bundles passed checksum and extraction checks.
Windows x64 Node under Wine passed the installed carrier canary and eight
public fixtures. Real Windows x64 and ARM64 Native and Sandbox rows still
require execution on Windows.
[Native bundle](/tmp/sdk-refine-evidence/history-registry-final-windows/windows-native-runbook.tar.gz) ·
[Sandbox bundle](/tmp/sdk-refine-evidence/history-registry-final-windows/windows-sandbox-runbook.tar.gz)

Five matched rotations on Node 24.9.0 checked all 38 events in each of 70,000
public turns. The largest paired throughput change from the preceding seal
was 0.95%. The largest paired CPU increase was 1.22% on sequential WASM.
The 77 fresh-process cold-import samples also included the two Rust baselines.

| Metric | Original TypeScript | Starting Native → preceding → candidate | Starting WASM → preceding → candidate |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,191 | 1,024 → 1,221 → 1,223 | 1,083 → 1,262 → 1,260 |
| 16-concurrent turns/s | 1,343 | 1,185 → 1,422 → 1,421 | 1,246 → 1,483 → 1,497 |
| Cold import, ms | 50.99 | 64.49 → 23.64 → 23.56 | 82.55 → 26.14 → 25.93 |

[Turn samples](/tmp/sdk-refine-evidence/history-registry-final/turn-benchmark.jsonl) ·
[Import samples](/tmp/sdk-refine-evidence/history-registry-final/cold-import.jsonl) ·
[Team and round timing](/tmp/sdk-refine-evidence/history-registry-final/team-round-benchmark.json)

All ten ancillary suites passed 235 process samples. A separate quiet repeat
of embedding and context estimation passed 30 matched samples. Across the
twelve backend and workload combinations, paired times ranged from 0.961×
to 1.035× the preceding seal. Both repeats checked output and dispatch.
[Ancillary suite ledger](/tmp/sdk-remaining-benchmarks/history-registry-final/ledger.md) ·
[Quiet matched results](/tmp/sdk-remaining-benchmarks/history-registry-final/quiet-matched-source/full/summary.json)

All six available Native rows passed 96 public Node and Bun checks and six
canaries. The six Sandbox rows matched all 282 preceding acceptance outcomes
and passed 120,000 algebra and 900 kernel cases. Restricted Bubblewrap reported
partial enforcement. On Linux arm64 with glibc 2.31 the GNU carrier reproduced
the starting Rust `GLIBC_2.33` requirement. The normal installed Core and
all four protocol contract fixtures passed through the WASM fallback.
[Native matrix](/tmp/sdk-refine-evidence/history-registry-final-host-carriers/verification/runtime-summary.tsv) ·
[Sandbox gates](/tmp/sdk-refine-evidence/history-registry-final-sandbox-verification/gates.tsv) ·
[glibc fallback](/tmp/sdk-refine-evidence/history-registry-final-old-glibc/old-glibc-2.31-parity.log)

The default, forced Native and forced WASM root suites each passed 5,527 tests
across 433 files. The optional QuickJS fixture passed 11 tests in each separate
forced run. All 32 stock packages passed. Both forced package suites passed
2,949 tests each and skipped three Windows-only hook cases. All 32 publication
and 32 declaration checks, 31 packed runtime checks, 188 package entry
targets and a strict install of all 33 archives passed. Packed Vite SSR
and the prior ABI 6 carrier each passed. All 33 archive digests matched after
the runs.
[Exact package gate summary](/tmp/sdk-packed-forced.W78IEN/history-registry-final/verification-summary.json)

## Native reasoning-prefix admission

Native can admit a reasoning delta directly after the host reads its first
classification property. The direct method and the existing fact reader share
the same Rust cap and mutable borrow. Other chunk shapes keep their original
ordered reads. The host uses an own prototype data method to detect the
optional binding, so older ABI 6 carriers retain the callback path even when
an inherited property uses the same name.

In the 128-delta fixture, the Native path made 11 reverse fact callbacks
instead of 139, with identical output and total admissions. Through the packed
public entry, the median fell from 88.48 to 82.85 µs. Original TypeScript
measured 55.80 µs. Matched Native wall time fell 6.2% for the long prefix,
5.6% for 32 mixed chunks and 6.2% for a held failure. Native controls ranged
from 0.978× to 1.019× the preceding seal's wall time.
[Exact packed samples](/tmp/sdk-remaining-benchmarks/retry-delta-final/packed-quiet-evidence.md)

WASM still uses the fact reader. The Core WASM payload and generated glue
matched the preceding archive byte for byte. A repeat loaded identical packed
baselines from independent module roots and timed both process and main-thread
CPU. The candidate's main-thread CPU ratios were 0.998× for immediate commit,
0.994× for the long prefix and 0.990× for held failure. The higher process CPU
from the first trial did not reproduce with rotated lane and workload order.
[Independent-root WASM controls](/tmp/sdk-remaining-benchmarks/retry-delta-final/packed-quiet-evidence.md) ·
[Raw binding and getter fixtures](/tmp/sdk-retry-held-native-only/bindings.log)

The exact archive manifest SHA-256 is
`6d5d0ec27b258732ffdb660acefa6b489a98070c43db05c82dc4b1b8263c06b6`.
Core is the only changed SDK archive. The eight logical WASM modules and
their Web and Edge glue match the preceding release byte for byte. All 42
workspace, Rust, raw binding and security gates passed, including 135 raw Core
contracts and a separate focused suite of 85 tests on each backend and default.
The compressed Core archive grew from 1,760,158 to 1,760,703 bytes. The
macOS arm64 addon grew from 2,197,984 to 2,198,912 bytes.
The new package used the callback for all four held deltas when installed with
the previous ABI 6 carrier. The current carrier used four direct calls in the
same output and cap cases.
[API parity](/tmp/sdk-refine-evidence/retry-delta-final/api-parity.log) ·
[Focused tests](/tmp/sdk-refine-evidence/retry-delta-final/retry-focused.log) ·
[Mixed-carrier oracle](/tmp/sdk-packed-forced.W78IEN/retry-delta-final/retry-delta-callback-smoke.log) ·
[Artifact byte comparison](/tmp/sdk-refine-evidence/edge-production-qa/retry-delta-final-byte-proof/verification.md)

Both installed backends passed all 15 standard live Codex tests, with 27
successful `gpt-6-luna` generations per backend. Installed streaming and
cancellation passed in both workerd registries. Both production Next.js
bundlers passed the full Node contract and the Edge block contract. The full
Edge turn reproduced original TypeScript's missing `AbortSignal.any`.
[Live audit](/tmp/sdk-refine-evidence/retry-delta-final/codex-request-audit/combined-summary.json) ·
[Actual Edge and Next.js runs](/tmp/sdk-refine-evidence/edge-production-qa/retry-delta-final-node22/verification.md)

Both Windows MSVC carriers were rebuilt from the sealed source. Both offline
bundles were extracted and verified. Windows x64 Node under Wine passed the
installed carrier and mixed cap/reentrancy canaries plus eight public fixtures.
Native and Sandbox verification on real Windows x64 and ARM64 hosts remains open.
[Native offline bundle](/tmp/sdk-refine-evidence/retry-delta-final-windows/windows-native-runbook.tar.gz) ·
[Sandbox offline bundle](/tmp/sdk-refine-evidence/retry-delta-final-windows/windows-sandbox-runbook.tar.gz)

All six freshly built macOS and Linux carriers passed 96 public Node and Bun
checks, six ABI canaries and six dedicated retry-delta canaries. All six
Sandbox rows matched 282 prior acceptance outcomes and passed 120,000
algebra cases and 900 actual kernel cases. Restricted Bubblewrap reported
partial enforcement. The refreshed GNU arm64 carrier reproduced the starting
Rust `GLIBC_2.33` requirement on glibc 2.31. Unforced Core and all four
protocol fixtures passed through the installed WASM fallback.
[Native carrier matrix](/tmp/sdk-refine-evidence/retry-delta-final-host-carriers/verification/runtime-summary.tsv) ·
[Sandbox verification](/tmp/sdk-refine-evidence/retry-delta-final-sandbox-verification/gates.tsv) ·
[glibc fallback](/tmp/sdk-refine-evidence/retry-delta-final-old-glibc/old-glibc-2.31-parity.log)

The 70,000-turn replay matched all 38 events per turn. The largest same-round
throughput change from the preceding Rust seal was 0.97%. The largest paired
CPU increase was 0.89% at concurrency 16 on WASM.

| Metric | Original TypeScript | Starting Native → preceding → candidate | Starting WASM → preceding → candidate |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,136 | 978 → 1,151 → 1,153 | 1,029 → 1,188 → 1,186 |
| 16-concurrent turns/s | 1,287 | 1,130 → 1,354 → 1,349 | 1,182 → 1,420 → 1,389 |
| Cold import, ms | 53.45 | 69.79 → 25.39 → 25.31 | 87.13 → 27.86 → 27.89 |

The ten ancillary suites passed all 235 samples with output and dispatch
parity. Their timings reflect overlapping verification load. The packed
retry repeat is measured separately.
[Turn replay](/tmp/sdk-refine-evidence/retry-delta-final/turn-benchmark.jsonl) ·
[Cold imports](/tmp/sdk-refine-evidence/retry-delta-final/cold-import.jsonl) ·
[Ancillary suite ledger](/tmp/sdk-remaining-benchmarks/retry-delta-final/ledger.md)

The default, forced Native and forced WASM root suites each passed 5,527 tests
across 433 files. Both separate forced QuickJS runs passed 11 tests.
The 32 stock packages and both forced package suites passed. Each forced
package suite reported 2,949 passing tests and three Windows-only hook skips.
All 32 publication and 32 declaration checks, 31 packed runtime checks and
188 package entry targets passed. Strict npm installation and the final
digest check covered all 33 archives.
[Exact package verification](/tmp/sdk-packed-forced.W78IEN/retry-delta-final/verification-summary.json) ·
[Source ownership inventory check](/tmp/sdk-refine-evidence/retry-delta-final/source-ownership-audit.json)

## Chat request group planning

The Chat Completions serializer captures presence of text, image and tool
call parts once per message group. It reuses the Rust flush decisions for
the 16 combinations of role and present parts, and refreshes the cache when
the binding or planner changes. The serializer still materializes tool
results in order and flushes potentially coercing content before the next
getter read.

The exact packed runs timed the standard wire request at 4.44 → 1.60 µs on
Native and 2.42 → 1.58 µs on WASM, compared with 1.47 µs in original
TypeScript. On the 96-message workload, Native went from 101.52 to
28.47 µs and WASM went from 50.64 to 28.55 µs. Original TypeScript measured
24.93 and 24.87 µs in the respective runs. The warmed three-request dispatch
probe went from six planning calls to zero. The fixture matched original
TypeScript and the preceding archive on 340 outputs, getter traces and
thrown-value checks per backend.
[Exact Native timings](/tmp/sdk-refine-evidence/chat-context-final/chat-packed-native-1.jsonl) ·
[Exact WASM timings](/tmp/sdk-refine-evidence/chat-context-final/chat-packed-wasm-1.jsonl) ·
[Recorded source oracle](/tmp/sdk-chat-group-plan.d1AGAV/bench.mjs)

## Native context headers and packed message facts

Large context programs can carry a wide system length or message count
alongside a narrow message body. The optional Native binding sends the
three header facts as scalars and the body as bounded UTF-16 units. It feeds
both into the existing Rust evaluator. Wide body values and older carriers
retain the numeric path.

With 52,000 identical message bodies and an 80,000-unit system prompt, the
transfer went from 468,008 Float64 words to 468,005 UTF-16 units and three
scalars. The installed public Native estimator went from 73.73 to 29.34 ms in
three quiet matched rotations. Original TypeScript measured 14.48 ms. At
65,536 messages the paired Native wall ratio was 0.408×. The narrow-header
and wide-body controls ranged from 1.007× to 1.030× in the same packed
comparison. The public estimator and 3,003 direct binding comparisons matched
totals, per-message estimates, getter order and errors.
[Exact packed context timing](/tmp/sdk-remaining-benchmarks/chat-context-final/context-quiet-evidence.md) ·
[Source and binding parity](/tmp/sdk-remaining-benchmarks/chat-context-final/context-source-verify-summary.json)

The exact mixed-carrier install also estimated 692,392 tokens for 52,000
stored messages and a 65,536-unit system prompt. The previous ABI 6 carrier
received one 364,003-element Float64 program. The matching carrier received
one 364,000-unit narrow body with the three scalar fields.
[Older-carrier fallback](/tmp/sdk-packed-forced.W78IEN/chat-context-final/context-f64-fallback-smoke.log) ·
[Matching-carrier call](/tmp/sdk-packed-forced.W78IEN/chat-context-final/context-scalar-header-smoke.log)

## Actual Deno and Firefox runtimes

The exact `retry-delta-final` installation passed Core's full contract and
six other packaged WASM fixtures in Deno 2.9.6. The Core package gate can
now run the standard fixture in Deno with WASM required, with and without
finalizers. CI enables that gate with its pinned Deno and denies network,
environment, FFI, subprocess and write permissions.

Firefox 157 passed the same installed Core browser fixture with both WASM
decoders. The exact relocated CommonJS and ESM fixtures passed eight local
Node and Lambda-style cases. Firefox and the relocated cases are recorded
as supplemental verification.
[Exact runtime audit](/tmp/sdk-refine-evidence/edge-production-qa/retry-delta-final-runtime-audit/verification.md)

## Long-string redaction trial

The long-string redaction preflight trial reduced the punctuation-only
Native case from 482.14 to 230.07 µs and the WASM case from 1,244.76 to
230.59 µs. A valid Bearer credential near the end of the input increased
from 497.94 to 716.47 µs on Native and 1,394.69 to 1,582.91 µs on WASM.
The trial was set aside after the true-positive measurements.
[Redaction timings and parity](/tmp/sdk-redaction-retry-audit.874oBl/summary.tsv)

## Chat and context archive verification

The exact archive manifest SHA-256 is
`6c7d736dca2d7e8675404628a0019c237229df3d8e3382caafb0830c8feb9da7`.
Core and Chat Completions are the two changed SDK archives, with compressed
size changes of +1,112 and −88 bytes respectively. The macOS arm64 addon
grew by 34,384 bytes. Every WASM
payload and its Web and Edge glue matches the preceding seal byte for byte.
All 42 workspace, Rust, raw binding and security gates passed, along with 46
focused tests on the default and both forced backends. The public API matched
original TypeScript across 32 packages.
[Focused tests](/tmp/sdk-refine-evidence/chat-context-final/chat-context-focused.log) ·
[Public API parity](/tmp/sdk-refine-evidence/chat-context-final/api-parity.log)

Both installed backends passed the 15 standard live Codex cases and recorded
27 successful `gpt-6-luna` generations each. The exact full Core pack gate
passed the two Deno paths with WASM required. The Chat serializer matched
340 Deno cases including getter and coercion order. Both workerd registries
and the four-runtime no-follow gate passed. Next.js Node passed the full
contract through both production bundlers. Its Edge block contract passed
and the full turn reproduced the original missing `AbortSignal.any` error.
[Live audit](/tmp/sdk-refine-evidence/chat-context-final/codex-request-audit/combined-summary.json) ·
[Exact runtime verification](/tmp/sdk-refine-evidence/edge-production-qa/chat-context-final-node22/verification.md) ·
[Deno Chat parity](/tmp/sdk-refine-evidence/edge-production-qa/chat-context-final-web-audit/chat-deno-parity.log)

Both MSVC carriers were rebuilt from the sealed source. Both offline bundles
passed extraction and digest checks. The Native bundle includes the retry
and scalar-header canaries. Windows x64 under Wine passed both canaries,
the installed carrier check and eight public fixtures. Native and Sandbox
execution on Windows x64 and ARM64 remains open.
[Windows Native bundle](/tmp/sdk-refine-evidence/chat-context-final-windows/windows-native-runbook.tar.gz) ·
[Windows Sandbox bundle](/tmp/sdk-refine-evidence/chat-context-final-windows/windows-sandbox-runbook.tar.gz)

All six freshly built macOS and Linux carriers passed 96 public Node and Bun
checks and six each of the ABI, retry and context-header canaries. All six
Sandbox rows matched 282 prior acceptance outcomes and passed 120,000 algebra
and 900 kernel cases. Restricted Bubblewrap reported partial enforcement.
On glibc 2.31, the fresh GNU arm64 carrier reproduced the preceding
`GLIBC_2.33` requirement. Core and all four protocol fixtures selected
the packaged WASM fallback and passed.
[Native carrier matrix](/tmp/sdk-refine-evidence/chat-context-final-host-carriers/verification/runtime-summary.tsv) ·
[Sandbox gates](/tmp/sdk-refine-evidence/chat-context-final-sandbox-verification/gates.tsv) ·
[glibc fallback](/tmp/sdk-refine-evidence/chat-context-final-old-glibc/old-glibc-2.31-parity.log)

The 70,000-turn replay matched all 38 events per turn. In paired rounds,
throughput varied by up to 0.88% from the preceding Rust seal. The largest
paired CPU increase was 0.47% on sequential Native.

| Metric | Original TypeScript | Starting Native → preceding → candidate | Starting WASM → preceding → candidate |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,159 | 1,000 → 1,179 → 1,189 | 1,048 → 1,208 → 1,205 |
| 16-concurrent turns/s | 1,314 | 1,157 → 1,401 → 1,399 | 1,215 → 1,445 → 1,458 |
| Cold import, ms | 52.14 | 66.42 → 24.59 → 24.49 | 84.77 → 27.73 → 27.19 |

All ten ancillary suites passed 235 samples with output and dispatch
parity. Their timings reflect overlapping verification load. The packed
Chat and Context repeats are measured separately.
[Turn replay](/tmp/sdk-refine-evidence/chat-context-final/turn-benchmark.jsonl) ·
[Cold imports](/tmp/sdk-refine-evidence/chat-context-final/cold-import.jsonl) ·
[Ancillary suite ledger](/tmp/sdk-remaining-benchmarks/chat-context-final/ledger.md)

The default, forced Native and forced WASM root suites each passed 5,528
tests across 433 files. Both separate forced QuickJS runs passed 11 tests.
All 32 stock packages passed. Each forced package suite passed 2,950 tests
and skipped the three Windows-only hook cases on macOS. All 32 publication
and 32 declaration checks, 31 packed runtime checks and 188 package entry
targets passed. Strict installation and post-verification digest checks
covered all 33 archives.
[Exact package verification](/tmp/sdk-packed-forced.W78IEN/chat-context-final/verification-summary.json)

## Stream binding calls and long redaction

The Chat Completions translator reuses the first numeric choice accepted by
the Rust stream policy and the policy's terminal result. It continues parsing
trailing frames and reading reflected choice properties in their original
order. The packed 64-frame multi-choice probe went from 130 to one
`followChoice` call and from two to one `finishKind` reads on both backends.
The installed translator passed 149 parity checks per backend, including
WASM with finalizers disabled.
[Installed Chat probes](/tmp/sdk-remaining-benchmarks/stream-redaction-final)

For long observation strings, a host preflight identifies the earliest
possible credential and preserves the preceding UTF-16 context. Rust still
matches credentials and emits edit ranges. The packed punctuation-only
fixture went from 36 transfers to zero. A late bearer credential went from
36 transfers to two of at most 37 units each. All 23 credential spellings
and 77 fixed cases passed on Native, WASM and WASM without finalizers.
A separate 320-case generated boundary corpus per backend matched both
original TypeScript and the preceding seal.
[Packed redaction probes](/tmp/sdk-remaining-benchmarks/stream-redaction-final) ·
[Generated boundary parity](/tmp/sdk-refine-evidence/stream-redaction-final/redaction-boundary-fuzz.jsonl)

The packed microbenchmarks used three fresh matched rotations on Node
24.9.0. Timings are median microseconds per call. The TypeScript baseline
was `65bdc1d` and the preceding Rust baseline was `chat-context-final`.

| Workload | Original TypeScript | Previous Native → current | Previous WASM → current |
| --- | ---: | ---: | ---: |
| Chat stream, 64 frames with multiple choices | 89.29 Native lane / 89.32 WASM lane | 118.00 → 93.60 | 93.38 → 92.09 |
| 142,450-unit punctuation-only redaction | 84.34 | 488.36 → 122.60 | 1,270.02 → 126.68 |
| Late named credential | 117.51 | 522.82 → 110.13 | 1,334.95 → 110.40 |
| Late bearer credential | 99.75 | 512.10 → 141.05 | 1,281.47 → 137.69 |
| Early bearer credential | 110.12 | 515.47 → 523.79 | 1,348.04 → 1,264.46 |

An early candidate still requires scanning most of the text, and a suffix
lookalike can still trigger both scans. The WASM suffix-lookalike control
took 4.9% longer by paired median. The short, standard and fragmented WASM
Chat stream controls stayed within 1% wall time of the preceding seal.
[Quiet packed timings](/tmp/sdk-remaining-benchmarks/stream-redaction-final/quiet-evidence.md)

A separate prototype used a comma or semicolon to stop early scanning when
the suffix had no possible credential. Early bearer in the WASM trial went
from 1,355.51 to 126.55 µs. A named credential followed by a distant
bearer took 23% longer on Native and 6% longer on WASM. The shortcut stays
out of the current seal.
[Suffix trial](/tmp/sdk-redaction-suffix-audit.jBYKrw/summary.tsv)

V8's legacy global `RegExp` match state also reflects the additional
preflight. With synthetic `Password:fixture-password`, the preceding seal
left `lastMatch` as `:`, the current seal leaves `rd:`, and original
TypeScript leaves `Password:fixture-password`. The three redacted results
match.
[Legacy V8 state probe](/tmp/sdk-redaction-suffix-audit.jBYKrw/legacy.jsonl)

`AgentMemory.fromSnapshot` again reports a duplicate ID or a capacity
violation before reading fields that the rejected row no longer needs.
The installed oracle matched TypeScript for duplicate, item-width, total
capacity, timestamp precedence and ordinary restoration on all four runtime
paths. A pre-existing difference remains for an accepted row with a content
getter that changes between reads. Original TypeScript rereads the getter
and stores the later value. The current SDK stores the captured value used
for capacity accounting.
[Installed Memory oracle](/tmp/sdk-refine-evidence/stream-redaction-final/packed-memory-oracle.mjs) ·
[Reflected success probe](/tmp/sdk-refine-evidence/stream-redaction-final/memory-reflected-native.jsonl)

The optional WASM scalar context estimator yielded 8 output bytes instead
of 131,080 at 16,384 messages in the trial. The paired end-to-end time improved
2.2% on that workload and 0.3% on common mixed contexts. The narrow and opaque
controls took 2.8% and 2.5% longer and the WASM payload grew by 1,427 bytes.
The release retains the existing estimator.
[Context trial](/tmp/sdk-context-wasm-total.vxRjll/evidence.md)

The exact `stream-redaction-final` manifest SHA-256 is
`80aef38dc1c18e480874d637faf8e8578eaed5814dd96b84520605e865b961e6`.
The Core and Chat Completions archives grew by 434 and 417 compressed bytes.
The macOS arm64 carrier archive grew by three compressed bytes. All eight
WASM payloads and their loader glue match the preceding seal byte for byte.
The 42 static, Rust, binding and security checks passed. The public API check
matched original TypeScript across all 32 packages.
[Artifact comparison](/tmp/sdk-refine-evidence/stream-redaction-final/artifact-delta.json) ·
[API parity](/tmp/sdk-refine-evidence/stream-redaction-final/api-parity.log)

The default, forced Native and forced WASM root suites each passed 5,533
tests across 434 files and recorded two expected skips. The separate QuickJS
tests passed 11 cases per forced backend. All 32 stock packages passed. Each
forced package run passed 2,952 tests with three Windows-only hook skips on
macOS. All 32 publication checks, 32 declaration checks, 31 packed runtime
checks, 188 package entry targets and the strict installation of all 33
archives passed. The final digest recheck covered every archive.
[Package verification](/tmp/sdk-packed-forced.W78IEN/stream-redaction-final/verification-summary.json)

The exact installed benchmark replay covered 70,000 turns with 38 events
per turn. Median paired throughput moved by at most 1.1% from the preceding
Rust seal. The largest paired increase in CPU time was 1.1% on concurrent
WASM. The team receipt and round projection benchmarks again showed the
gains against the starting Rust build.

| Workload | Original TypeScript | Starting Native → current | Starting WASM → current |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,162 | 1,005 → 1,191 | 1,049 → 1,229 |
| 16-concurrent turns/s | 1,320 | 1,163 → 1,406 | 1,224 → 1,454 |
| Cold import, ms | 51.69 | 65.40 → 24.27 | 83.71 → 27.20 |
| Team receipt fixture, ms | 10.72 | 34.56 → 9.03 | 14.48 → 4.30 |
| Round projection, µs | 0.215 | 2.712 → 0.220 | 0.893 → 0.173 |

All ten ancillary suites completed 235 process samples with matching
outputs and binding dispatch. Their timings include overlapping host
verification. The archived context estimator, assembler and UTF-16
chunks are byte-identical to the preceding Rust seal. A quiet rerun put
ordinary and large mixed WASM context estimates within 0.5% of the
preceding seal. Two-block WASM assembly was 2.0% faster by paired wall time.
[Turn replay](/tmp/sdk-refine-evidence/stream-redaction-final/turn-benchmark.jsonl) ·
[Cold import](/tmp/sdk-refine-evidence/stream-redaction-final/cold-import.jsonl) ·
[Team round](/tmp/sdk-refine-evidence/stream-redaction-final/team-round-benchmark.json) ·
[Ancillary ledger](/tmp/sdk-remaining-benchmarks/stream-redaction-final/ledger.md)

The exact installed Codex tests passed 15 cases per backend. Native and WASM
each recorded 27 successful `gpt-6-luna` generations. Both actual workerd
registries passed. Both Next.js production bundlers passed the Node suite
and the Edge block contract. The full Next.js Edge turn reproduced
TypeScript's missing `AbortSignal.any` error. The full Deno package gate, six
supplemental Deno package fixtures, Firefox and four-runtime no-follow
checks passed. Long redaction also
matched on actual Deno and both workerd registries.
[Live audit](/tmp/sdk-refine-evidence/stream-redaction-final/codex-request-audit/combined-summary.json) ·
[Runtime verification](/tmp/sdk-refine-evidence/edge-production-qa/stream-redaction-final-node22/verification.md)

The six macOS and Linux Native carriers passed 96 public checks, six ABI
canaries, six retry canaries and six scalar-header canaries. The six Sandbox
rows matched 282 preceding acceptance outcomes and passed 120,000 algebra
and 900 kernel cases. Restricted Bubblewrap reported partial enforcement.
On Linux arm64 with glibc 2.31, the GNU carrier again
required `GLIBC_2.33`. Core and the four protocol fixtures passed using
the packaged WASM fallback.
[Native matrix](/tmp/sdk-refine-evidence/stream-redaction-final-host-carriers/verification/runtime-summary.tsv) ·
[Sandbox matrix](/tmp/sdk-refine-evidence/stream-redaction-final-sandbox-verification/gates.tsv) ·
[glibc fallback](/tmp/sdk-refine-evidence/stream-redaction-final-old-glibc/old-glibc-2.31-parity.log)

The native build inputs matched the previous MSVC carriers. The rebuilt
offline bundles passed extraction and digest checks, and the Windows x64
Node 22 executable under Wine passed the carrier canary and eight public
fixtures. Native and Sandbox acceptance on actual Windows x64 and ARM64
remain open.
[Windows Native bundle](/tmp/sdk-refine-evidence/stream-redaction-final-windows/windows-native-runbook.tar.gz) ·
[Windows Sandbox bundle](/tmp/sdk-refine-evidence/stream-redaction-final-windows/windows-sandbox-runbook.tar.gz) ·
[Wine results](/tmp/sdk-refine-evidence/stream-redaction-final-windows/wine-x64-latest.log)

## Sparse redaction, compaction metadata and reentrant memory

Long observation strings can now skip the gap between two possible
credentials. A comma or semicolon ends edits in both Rust passes. The host
skips the following text only after checking for the next possible name and
keeping its preceding UTF-16 context. Rust continues to classify credentials
and emit edit ranges. The candidate matched original TypeScript in 220
cases per runtime, including WASM without finalizers, and preserved the
preceding seal's legacy `RegExp` state in 30 installed checks.
[Boundary and reflection evidence](/tmp/sdk-redaction-islands-audit.qfZM51) ·
[Installed RegExp state checks](/tmp/sdk-remaining-benchmarks/sparse-memory-final/packed-legacy.regexp.jsonl)

In an installed public exporter on Deno, the same 120,059-unit string
produced the same redacted output and three edit ranges. The preceding seal
passed 240,653 units across 30 scanner transfers. The new seal passed 123
units across four transfers. Both workerd registry modes reproduced the
new packed result.
[Actual Edge and Deno redaction](/tmp/sdk-refine-evidence/edge-production-qa/sparse-memory-final-web-audit)

Native compaction can send narrow tool metadata through the existing UTF-16
encoding. The 2,048-message fixture with 128 tool pairs moves 1,536 bytes
instead of 3,072 and saves 768 indexed Node-API reads. Estimates still use
the lazy suffix reader and the shared Rust prefix planner. Wide metadata and
older ABI 6 carriers keep the existing `Uint32Array` entry.
In the installed mixed-carrier fixture, the older carrier used the numeric
entry for both inputs. The matching carrier used the string entry for narrow
metadata and the numeric entry when a word reached 65,551. Both returned
the same frozen public prefixes.
[Compaction transfer and raw-binding evidence](/tmp/sdk-compaction-text.vTe5Qr/evidence.md) ·
[Old carrier fixture](/tmp/sdk-packed-forced.W78IEN/sparse-memory-final/compaction-old-carrier-smoke.log) ·
[Matching carrier fixture](/tmp/sdk-packed-forced.W78IEN/sparse-memory-final/compaction-matching-carrier-smoke.log)

The installed benchmarks used three fresh rotated Node 24.9.0 processes.
Times are median microseconds per call against original TypeScript `65bdc1d`
and the preceding `stream-redaction-final` Rust seal.

| Workload | Original TypeScript | Preceding Rust | Current Rust |
| --- | ---: | ---: | ---: |
| Native compaction, 2,048 messages and 128 tool pairs | 17.94 | 43.50 | 28.60 |
| Native redaction, named credential followed by a distant bearer | 115.14 | 524.42 | 132.59 |
| WASM redaction, named credential followed by a distant bearer | 115.14 | 1,373.34 | 130.13 |
| WASM redaction, early named credential followed by comma | 119.62 | 1,409.83 | 91.43 |

The paired dense redaction controls moved by at most 0.8% across both
backends. Early bearer without a safe separator still took 1,359.13 µs on
WASM against 95.61 µs on TypeScript.
[Quiet packed timings](/tmp/sdk-remaining-benchmarks/sparse-memory-final/quiet-evidence.md)

`AgentMemory.remember` rechecks Rust-owned capacity if a getter or clock hook
commits a nested write. It preserves the nested write if the outer write
would exceed the configured limit. It also preserves call order and avoids
running the hook a second time. The stable-data oracle matched the original
TypeScript output in 108 cases. Successful snapshot restoration with a
changing getter still has the previously documented captured-value behavior.
[Installed Memory oracle](/tmp/sdk-sparse-memory-installed.FdBMVe) ·
[Memory timing controls](/tmp/sdk-memory-stable-audit.ucgng4)

The `sparse-memory-final` manifest SHA-256 is
`99472d319ed8065ce2b8e2f8665497023bed761d02f6dff64c34f93c9e94b5f1`.
Core grew by 2,134 compressed bytes and the Darwin arm64 carrier archive by
2,317 compressed bytes. The other 31 SDK archives and all eight WASM payloads
and their loader glue match the preceding seal byte for byte.
[Exact artifact comparison](/tmp/sdk-refine-evidence/sparse-memory-final/artifact-delta.json)

The 42 workspace, Rust, binding and security gates passed. The packed Core
Deno gate, six supplemental Deno packages, Firefox, both workerd registries
and the four-platform no-follow checks passed. Both Next production bundlers
passed the full Node contract and the Edge block contract. The full Next
Edge turn reproduced the existing `AbortSignal.any` limitation.
[Workspace API comparison](/tmp/sdk-refine-evidence/sparse-memory-final/api-parity.log) ·
[Actual runtime matrix](/tmp/sdk-refine-evidence/edge-production-qa/sparse-memory-final-node22/verification.md)

Default, forced Native and forced WASM each passed 5,540 root tests across
435 files. The two expected QuickJS skips were covered in separate runs with
11 passing cases per backend. All 32 stock packages passed. Both forced
package runs passed 2,953 tests with three Windows-only hook skips on macOS.
All 32 publication checks, 32 declaration checks, 31 packed runtime checks,
188 entry targets and the strict installation of the 33 archives passed.
All 33 archive digests matched on recheck.
[Exact package verification](/tmp/sdk-packed-forced.W78IEN/sparse-memory-final/verification-summary.json)

The quiet installed replay covered 70,000 turns with 38 events per turn.
Paired median throughput moved between −0.2% and +1.9% from the preceding
seal. The largest paired CPU-time increase stayed below 0.3%. The existing receipt
and projection gains also reproduced on the current archives.

| Workload | Original TypeScript | Starting Native → current | Starting WASM → current |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,141 | 999 → 1,172 | 1,041 → 1,211 |
| 16-concurrent turns/s | 1,303 | 1,153 → 1,385 | 1,215 → 1,451 |
| Cold import, ms | 53.14 | 67.21 → 25.10 | 86.59 → 27.59 |
| Team receipt fixture, ms | 10.78 | 34.39 → 9.12 | 14.49 → 4.26 |
| Round projection, µs | 0.215 | 2.720 → 0.221 | 0.886 → 0.173 |

All ten ancillary suites completed 235 process samples with matching
outputs and dispatch. Their timings include overlapping verification load.
Two apparent slowdowns did not reproduce in quiet paired runs. Large WASM
embedding measured 65.50 → 64.96 ms, and Native truncation over 262,144
UTF-16 units measured 9.13 → 9.31 µs.
[Turn replay](/tmp/sdk-refine-evidence/sparse-memory-final/turn-benchmark.jsonl) ·
[Cold import](/tmp/sdk-refine-evidence/sparse-memory-final/cold-import.jsonl) ·
[Team round](/tmp/sdk-refine-evidence/sparse-memory-final/team-round-benchmark.json) ·
[Ancillary ledger](/tmp/sdk-remaining-benchmarks/sparse-memory-final/ledger.md)

Both installed backends passed all 15 standard Codex cases with 27
successful `gpt-6-luna` generations each. The packed MCP fixture used four
further successful generations per backend. It observed server cancellation,
recovered on the same stdio connection, and verified the signed receipt and
total of 404. The archive digests and the fixtures matched before and after.
The broader provider audit records credential-dependent suites and model
defaults outside the project's generation policy.
[Codex audit](/tmp/sdk-refine-evidence/sparse-memory-final/codex-request-audit/combined-summary.json) ·
[MCP audit](/tmp/sdk-refine-evidence/sparse-memory-final/extra-provider-audit/mcp-combined-summary.json) ·
[Wider integration audit](/tmp/sdk-refine-evidence/stream-redaction-final/extra-provider-audit/integration-policy-audit.md)

All six freshly built macOS and Linux carriers passed 96 public Node and
Bun checks and six checks each for ABI, retry, scalar context headers and
the new compaction binding. All six Sandbox rows matched 282 previous
acceptance outcomes and passed 120,000 algebra cases and 900 kernel cases.
Restricted Bubblewrap reported partial enforcement. The Linux arm64 GNU
carrier again required `GLIBC_2.33` on glibc 2.31. Core and all four
protocol fixtures selected packaged WASM and passed.
[Native carrier matrix](/tmp/sdk-refine-evidence/sparse-memory-final-host-carriers/verification/runtime-summary.tsv) ·
[Sandbox matrix](/tmp/sdk-refine-evidence/sparse-memory-final-sandbox-verification/gates.tsv) ·
[glibc fallback](/tmp/sdk-refine-evidence/sparse-memory-final-old-glibc/old-glibc-2.31-parity.log)

Both Windows MSVC carriers linked from the exact source and the Native and
Sandbox offline bundles passed extraction and digest checks. Windows x64
Node under Wine passed eight public fixtures and the retry, scalar-header
and compaction canaries. Native and Sandbox on actual Windows x64 and ARM64
remain open.
[Windows Native bundle](/tmp/sdk-refine-evidence/sparse-memory-final-windows/windows-native-runbook.tar.gz) ·
[Windows Sandbox bundle](/tmp/sdk-refine-evidence/sparse-memory-final-windows/windows-sandbox-runbook.tar.gz) ·
[Wine binding canaries](/tmp/sdk-refine-evidence/sparse-memory-final-windows/wine-x64-binding-canaries.log)

## Sparse context operands, whitespace redaction and live gates

Native context estimation can keep a large captured body in UTF-16 when at
most 32 words need more than 16 bits. The encoding stores the positions and
exact Float64 bits of those words separately. The existing Rust evaluator
reads the merged sequence and returns the same totals and per-message
estimates. Dense wide inputs and older same-ABI carriers retain the numeric
path. The raw comparisons covered offset validation, nonfinite values,
unpaired UTF-16 units, large indices and malformed programs.
The installed older-carrier check returned the same 708,775 tokens. That
carrier used a `Float64Array` of 364,003 words. The matching carrier used
364,007 UTF-16 units and three scalar header fields.
[Sparse Native context prototype and comparisons](/tmp/sdk-context-sparse-words.mwFtBD/evidence.md) ·
[Installed mixed-carrier checks](/tmp/sdk-packed-forced.W78IEN/wide-context-final/verification-summary.json)

Redaction can also use the trailing ASCII space after a word of one to five
ASCII letters when the following unit is a letter. The short word cannot
start a bearer match. An incoming value ends at its trailing space, and the
following letter cannot serve as a named credential delimiter. Rust still
performs both redaction passes. A real Deno exporter processing 160,057 units with
no comma or semicolon went from 40 scanner transfers totaling 320,841 units
to four totaling 123 units. The output and all three redaction ranges
matched. Both workerd registries and Deno without finalizers passed the new
case with explicit scanner disposal.
[Boundary parity and scratch timings](/tmp/sdk-redaction-word-audit.LNBQ8d/README.md) ·
[Exact Deno and workerd traces](/tmp/sdk-refine-evidence/edge-production-qa/wide-context-final-web-audit)

The exact archives ran three matched Node 24.9.0 rotations against original
TypeScript `65bdc1d` and the preceding `sparse-memory-final` seal. The context
rows report each sample of four complete estimates.

| Workload | Original TypeScript | Preceding Rust | Current Rust |
| --- | ---: | ---: | ---: |
| Native context, 52,000 messages and one wide body value, ms | 13.93 | 83.34 | 43.05 |
| Native context, same body with a wide system prompt, ms | 14.88 | 75.98 | 33.10 |
| WASM redaction, early named credential without punctuation, µs/call | 117.66 | 1,408.64 | 86.25 |
| WASM redaction, early bearer without punctuation, µs/call | 105.48 | 1,359.81 | 127.52 |

The 16K-message narrow text context was within 0.4% by paired median. The
52K-message narrow mixed context used the same narrow binding and was 5.4%
slower in the first three pairs, with individual ratios between 0.972 and
1.115. An independent seven-pair repeat did not reproduce the slowdown. The
paired wall and thread CPU ratios were both 0.944, with a wider spread
across processes. Both repeats matched the original TypeScript total.
The targeted redaction checks matched 244 cases per backend and all 30
legacy `RegExp` state checks against the preceding seal.
[Quiet installed benchmarks and controls](/tmp/sdk-remaining-benchmarks/wide-context-final/quiet-evidence.md) ·
[Independent narrow-control repeat](/tmp/sdk-remaining-benchmarks/wide-context-final/narrow-control-summary.json)

Codex and OpenAI integration fixtures now default to `gpt-6-luna` and check
configured generation targets against the same project policy as decision
examples. Cases that require a distinct Codex target default to
`gpt-6-sol`. Both models appeared in a live catalog HTTP 200 response. The
positive Copilot wire-switch case requires an explicit policy-compliant
target and checks that the router uses Chat Completions.
[Catalog-only check](/tmp/sdk-policy-catalog.fNrOjb/result.json) ·
[Integration fixture changes and account requirements](/tmp/sdk-live-model-policy.gTb0Tn/rationale.md)

The two MSVC CI rows now include the exact packed `hooks-node` archive and
require its three platform shell assertions. They cover batch-hook refusal,
PowerShell quote handling and forwarding JSON through PowerShell to Node.
Both MSVC carriers linked. Windows x64 under Wine passed the existing eight
public Native fixtures and the retry, packed header, compaction and new
sparse-context canaries. The real-Windows offline Native bundle includes the
new shell checks. The Native, Sandbox and shell checks on actual Windows x64
and ARM64 remain open.
[Native CI workflow](../.github/workflows/native-carriers.yml) ·
[Packed hook fixture](../packages/hooks-node/fixtures/packed/smoke.mjs) ·
[Windows Native bundle](/tmp/sdk-refine-evidence/wide-context-final-windows/windows-native-runbook.tar.gz) ·
[Windows Sandbox bundle](/tmp/sdk-refine-evidence/wide-context-final-windows/windows-sandbox-runbook.tar.gz) ·
[Wine canary results](/tmp/sdk-refine-evidence/wide-context-final-windows/wine-x64-binding-canaries.log)

The `wide-context-final` manifest SHA-256 is
`25aef928193dc47f8abd8d09ee083b5856d731ad207e492c8f83cca185fcae3b`.
Core grew by 1,414 compressed bytes and the Darwin arm64 carrier archive by
4,319 bytes. The other 31 SDK archives, all eight WASM payloads and their
loader glue match the preceding seal byte for byte.
[Exact artifact comparison](/tmp/sdk-refine-evidence/wide-context-final/artifact-delta.json)

The 42 workspace, Rust, binding and security checks passed. Both workerd
registries, Core and six other packed Deno fixtures, Firefox and the
four-runtime no-follow matrix passed. Both Next production bundlers passed
the full Node suite and the Edge block contract. The full Next Edge turn
still reached the original TypeScript host failure at `AbortSignal.any`.
[Workspace API check](/tmp/sdk-refine-evidence/wide-context-final/api-parity.log) ·
[Actual runtime matrix](/tmp/sdk-refine-evidence/edge-production-qa/wide-context-final-node22/verification.md)

The default, forced Native and forced WASM root suites each passed 5,541
tests across 435 files. Both expected QuickJS skips were covered by separate
11-case runs on each backend. All 32 stock packages passed. Both forced
package runs passed 2,954 tests, with three Windows-only hook skips on
macOS. Publication and declaration checks passed for all 32 packages. The
31 packed runtime checks, 188 public entry targets and strict installation
passed, and all 33 archive digests matched on recheck.
[Exact package verification](/tmp/sdk-packed-forced.W78IEN/wide-context-final/verification-summary.json)

All six freshly built macOS and Linux carriers passed 96 public Node and
Bun checks and six canaries each for ABI, retry, packed headers, compaction
and sparse context. The six Sandbox rows matched 282 acceptance outcomes
and passed 120,000 algebra and 900 kernel cases. Restricted Bubblewrap
retained partial enforcement. The Linux arm64 GNU carrier still required
`GLIBC_2.33` on glibc 2.31. Core and the four protocol packages selected
packaged WASM and passed.
[Native carrier matrix](/tmp/sdk-refine-evidence/wide-context-final-host-carriers/verification/runtime-summary.tsv) ·
[Sandbox matrix](/tmp/sdk-refine-evidence/wide-context-final-sandbox-verification/gates.tsv) ·
[glibc fallback](/tmp/sdk-refine-evidence/wide-context-final-old-glibc/old-glibc-2.31-parity.log)

The quiet installed replay covered 70,000 turns with 38 events per turn.
Paired throughput moved between −0.9% and +1.5% from the preceding seal,
with a maximum paired CPU-time increase below 0.7%.

| Workload | Original TypeScript | Starting Native → current | Starting WASM → current |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,155 | 1,009 → 1,178 | 1,044 → 1,200 |
| 16-concurrent turns/s | 1,305 | 1,158 → 1,378 | 1,219 → 1,446 |
| Cold import, ms | 52.56 | 68.54 → 24.77 | 86.72 → 27.43 |
| Team receipt fixture, ms | 10.78 | 34.52 → 9.00 | 14.34 → 4.28 |
| Round projection, µs | 0.217 | 2.698 → 0.221 | 0.889 → 0.173 |

All ten ancillary suites completed 235 process samples with matching
outputs and backend dispatch. Their timings include overlapping work. The
apparent custom embedding and history tool-pairing slowdowns disappeared
in separate quiet pairs. Native custom embedding measured 20.39 → 20.62 ms,
and WASM text-only history pairing measured 9.86 → 9.87 ms.
[Turn replay](/tmp/sdk-refine-evidence/wide-context-final/turn-benchmark.jsonl) ·
[Cold import](/tmp/sdk-refine-evidence/wide-context-final/cold-import.jsonl) ·
[Team round](/tmp/sdk-refine-evidence/wide-context-final/team-round-benchmark.json) ·
[Ancillary ledger](/tmp/sdk-remaining-benchmarks/wide-context-final/ledger.md)

The installed Native and WASM standard suites each passed all 15 Codex
cases with 27 successful `gpt-6-luna` generations. Three additional guarded
cases passed on each backend. Two verified switching from Luna to Sol,
dropping the bound effort on the switched turn, and replaying prior history.
The other used Luna at medium effort and completed the existing self-check
fixture. Each supplemental lane recorded nine generation HTTP 200 responses
within its ten-request cap. No configured Copilot Chat Completions target
was exercised in this run.
[Standard live audit](/tmp/sdk-refine-evidence/wide-context-final/codex-request-audit/combined-summary.json) ·
[Exact model-switch and self-check audit](/tmp/sdk-live-model-policy.gTb0Tn/policy-live-kit/wide-context-final-live/combined-summary.json)

An independent public Memory replay confirmed the remaining difference for
accepted snapshots whose getters change between reads. The original also
accepts some changing values that exceed its configured item bounds. Both
versions can store a timestamp supplied by a later getter read that their
restore validator would reject on the next load.
[Published baseline and four installed runtime paths](/tmp/sdk-memory-live-get-audit.NfNKBQ)

The exact installed Native and WASM archives also passed the original
medium-effort case that steers an active worker while a team follow-up is
pending. Each lane made two successful `gpt-6-luna` calls. The second request
kept the original steering before the team follow-up, and the worker answer
persisted in the same run without a second wake. This brings the live total
for this seal to 19 cases per lane and 36 Luna generations per lane. The two
previously audited model-switch cases also used two Sol generations per lane.
[Request and receipt audit](/tmp/sdk-refine-evidence/wide-context-final/team-steering-single-audit/combined-summary.json) ·
[Exact live coverage and provider prerequisites](/tmp/sdk-refine-evidence/wide-context-final/team-steering-single-audit/coverage-status.md)

Both Next.js 16.4.5 production bundlers reproduced the cancellation gap with
`Request(signal)`, request clones, and `NextRequest`. The dependent was still
active inside the first parent listener, and `stopImmediatePropagation()`
blocked delivery. A synthetic abort event could settle the dependent before
the source aborted. The incoming signal's foreign `AbortSignal.any` did not
observe Edge-local controllers. The Node control preserved first-reason
identity and eager dependent state.
[Production cancellation evidence](/tmp/sdk-refine-evidence/edge-production-qa/next-edge-request-follower/verification.md)

## Bounded JSON snapshots

The bounded JSON clone now returns the tree it already froze from the leaves
up. This removes a second traversal that allocated a `WeakSet` and frames and
froze each cloned container again. Key, shape and byte validation still run.
The nested capture regression checks that both containers and leaves remain
detached from the input and every cloned container is frozen.
[JSON snapshot helper](../packages/core/src/primitives/json-snapshot.ts) ·
[Immutability regression](../tests/unit/freeze.spec.ts)

The helper's source before this change was byte-identical to the original
TypeScript SDK at `65bdc1d`. Six fresh-process pairs with five samples each
on Node 24.9.0 produced these medians. Output, null prototypes and frozen
containers matched for all four fixtures. Seven invalid-input cases retained
the exact `TypeError` class and diagnostic.

| Snapshot workload | Original TypeScript and preceding SDK, µs | Current, µs | Paired wall change |
| --- | ---: | ---: | ---: |
| Small tool argument object | 2.02 | 1.73 | −14.3% |
| 32 nested records | 131.79 | 108.72 | −16.9% |
| 278 nested records | 1,108.56 | 943.95 | −15.7% |
| One 56 KB UTF-8 string | 84.94 | 86.58 | +2.3% |

The leaf-only control spanned −0.6% to +4.8% across the six pairs. That case
visits one container and spends most of its time serializing and encoding
the string. Thread CPU timing followed wall timing in the three nested cases.
[Matched wall and thread CPU data](/tmp/sdk-json-snapshot-freeze.U4ZCrR/matched-summary.json)

Five rotated packed-lane measurements also exercised `SkillCatalog.discover`
and `SkillCatalog.activate` together. They validated rendered locator JSON,
deep immutability and the selected backend outside each timed sample. With
80 records, the original SDK took 389.99 µs per discover-and-activate pair.
Native improved from 380.54 to 345.66 µs, and WASM from 377.70 to 343.75 µs.
The paired change for both backends was −8.9%. With 32 records Native improved
from 173.03 to 159.52 µs and WASM from 172.51 to 157.98 µs.
[Packed catalog samples](/tmp/sdk-json-snapshot-freeze.U4ZCrR/public-summary.json)

The `json-snapshot-final` archive manifest SHA-256 is
`15e4f4b27d64fcdac319ac683ca61b1edc9c7e1c74a06715afd454c4a208117d`.
Core added 1,265 compressed bytes. All eight WASM builds have the same size
as the preceding seal, and the packed WASM payloads and embedded glue matched
byte for byte. From the starting Rust baseline the eight WASM outputs moved
from 741,543 to 651,103 raw bytes and from 232,148 to 224,656 gzip bytes.
[Archive delta](/tmp/sdk-refine-evidence/json-snapshot-final/artifact-delta.json) ·
[WASM build comparison](/tmp/sdk-refine-evidence/json-snapshot-final/wasm-artifacts-v-start.json)

The installed replay covered 70,000 turns at 38 events per turn. Each median
throughput measure moved by less than 1% against the preceding seal. Warm
maximum RSS changed by less than one MiB in the four paired runtime and
concurrency lanes. Cold import measured 23.45 ms (Native) and 25.98 ms (WASM)
versus 23.36 and 26.19 ms on the preceding seal and 49.48 ms on the original
TypeScript SDK.

| Workload | Original TypeScript | Starting Native → current | Starting WASM → current |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,177 | 1,025 → 1,217 | 1,065 → 1,238 |
| 16-concurrent turns/s | 1,340 | 1,180 → 1,415 | 1,251 → 1,475 |
| Team receipt fixture, ms | 10.76 | 34.22 → 8.91 | 14.15 → 4.26 |
| Round projection, µs | 0.214 | 2.725 → 0.219 | 0.883 → 0.174 |

[Turn replay](/tmp/sdk-refine-evidence/json-snapshot-final/turn-benchmark.log) ·
[Cold import](/tmp/sdk-refine-evidence/json-snapshot-final/cold-import.jsonl) ·
[Team and round benchmarks](/tmp/sdk-refine-evidence/json-snapshot-final/team-round-benchmark.json)

## Native context transfer from an existing Float64 buffer

The Core Node loader supplies a private UTF-16 encoder for the existing packed
Native Float64 path at 65,536 bytes or larger. It encodes directly from the
owned `ArrayBuffer` and sends the same UTF-16 words to the same Rust binding.
The original packing function handles runtimes without this capability,
non-little-endian hosts, or changes to the referenced packing intrinsics.
Installed Node and Bun called the encoder once per eligible estimate and
produced matching words, including lone surrogates. The browser/WASM archive
matched the original totals. The original handler also ran when
`String.fromCharCode` had a custom getter, with the same getter reads.
[Packed dispatch and fallback proof](/tmp/sdk-context-buffer-audit.tcMiuU/evidence.md)

Three fresh Node 24.9.0 processes rotated the original TypeScript SDK, two
independent installs of the preceding Native seal, and the current Native
seal. Each sample made 24 complete estimates of 16,384 mixed messages and sent
415,104 UTF-16 words per estimate. Times are wall-clock milliseconds per sample.

| Workload | Original TypeScript | Preceding Native | Independent preceding copy | Current Native | Paired change |
| --- | ---: | ---: | ---: | ---: | ---: |
| Wide system prompt | 16.63 | 48.08 | 47.96 | 31.17 | −34.9% |
| One wide document-page value | 16.58 | 57.61 | 57.98 | 42.43 | −26.7% |

The paired ratios to original TypeScript are 1.85× and 2.54×. The Rust path
still builds the numeric program and transfers it across the binding, while
the original TypeScript path adds costs during its traversal. The narrow
and 64-message below-cutoff controls moved by less than 0.4% against the
preceding seal. All estimates matched the TypeScript baseline.
[Original and matched packed timings](/tmp/sdk-context-buffer-audit.tcMiuU/packed-medium-timing-ts-summary.json) ·
[Estimator](../packages/core/src/agent/memory/token-estimator.ts) ·
[Core-only loader](../scripts/rust-build/loaders/node-context-utf16.mjs)

The same seal passed all 42 workspace, Rust, raw binding, and security gates.
Archive-backed API parity with the original TypeScript SDK covered 32
packages, 52 JavaScript entries and 103 runtime variants, 52 type entries
and 232 recursive declaration pairs, and 32 JSON exports.
[API parity](/tmp/sdk-refine-evidence/json-snapshot-final/api-parity.log)

The default, forced Native, and forced WASM root suites each passed 5,542
tests across 435 files. Separate QuickJS runs passed 11 tests each and covered
both normally skipped cases. All 32 stock package suites, publication checks,
and declaration checks passed. Each forced package run passed 2,954 tests
and reported three Windows-only hook skips. All 31 packed runtime checks,
188 public entry targets, and the strict installation with 33 archive digests
passed.
[Consolidated package results](/tmp/sdk-packed-forced.W78IEN/json-snapshot-final/verification-summary.json) ·
[Archive recheck](/tmp/sdk-packed-forced.W78IEN/json-snapshot-final/archive-final-recheck.log)

Both actual workerd registries passed streaming and cancellation. Core Deno
passed with and without finalizers, six Deno companion fixtures passed, and
Firefox passed both Wasm decoding paths. Portable no-follow passed on Node,
Deno, Chromium, and workerd. Both production Next.js bundlers passed the
full Node contract and Edge block projection. The full Next.js Edge contract
reproduced the original SDK's cancellation failure at `AbortSignal.any`.
[Exact runtime matrix](/tmp/sdk-refine-evidence/edge-production-qa/json-snapshot-final-node22/verification.md)

Each installed backend passed all 15 standard Codex cases on the first run.
Native and forced WASM each sent 27 successful `gpt-6-luna` generation
requests and 14 successful catalog calls. Each received the expected HTTP
400 for the deliberate invalid model. Archive, fixture, and request-guard
hashes matched before and after.
[Exact live evidence](/tmp/sdk-refine-evidence/json-snapshot-final/codex-request-audit/combined-summary.json)

The two Windows MSVC carriers matched the previous build inputs. The offline
Native and Sandbox bundles both passed extraction and checksum verification
with the new archives. Windows x64 Node under Wine passed the installed
carrier, eight packed public fixtures, and four raw canaries. Actual Windows
x64 and ARM64 execution, including Windows shell hooks and Sandbox, is still
open. A supplemental `estimateContextTokens` check under Wine exercised both
new medium Native cases. Each sent one Buffer encoding of 830,208 bytes and
matched the TypeScript result and macOS program digest. Overriding the
UTF-16 helper restored the previous packing and preserved the result.
[Native bundle](/tmp/sdk-refine-evidence/json-snapshot-final-windows/windows-native-runbook.tar.gz) ·
[Sandbox bundle](/tmp/sdk-refine-evidence/json-snapshot-final-windows/windows-sandbox-runbook.tar.gz) ·
[Wine x64 run](/tmp/sdk-refine-evidence/json-snapshot-final-windows/wine-x64-with-binding-canaries.log) ·
[Wine medium Float64 proof](/tmp/sdk-refine-evidence/json-snapshot-final-windows/float64-context/wine-context-exact.log)

The six macOS and Linux carriers passed 96 public Node and Bun checks and
six each of the ABI, retry, scalar context header, text compaction, and
sparse context canaries. The five reused cross-built carriers matched all
195 prior Rust inputs. The newly sealed macOS ARM64 binary matched all 19
mapped sections of the preceding carrier. The Linux ARM64 GNU carrier
still required `GLIBC_2.33` on the glibc 2.31 host. Core and four protocol
packages selected WASM there and passed. The six Sandbox rows matched 282
acceptance assertions, 120,000 algebra cases, and 900 kernel cases.
[Native matrix](/tmp/sdk-refine-evidence/json-snapshot-final-host-carriers/verification/runtime-summary.tsv) ·
[Sandbox matrix](/tmp/sdk-refine-evidence/json-snapshot-final-sandbox-verification/gates.tsv) ·
[glibc fallback](/tmp/sdk-refine-evidence/json-snapshot-final-old-glibc/old-glibc-2.31-parity.log)

All ten ancillary suites completed 235 output and backend checks. The driver
ran alongside release verification, so its timings are a separate inventory.
Quiet runs rechecked the two largest slowdowns from that inventory. WASM
truncation at 128 units measured 0.442 → 0.439 µs, and the Native Code Mode
child bridge measured 0.093 → 0.096 ms per hop. The three latter paired
ratios ranged from 0.933× to 1.220×, with a median of 1.059×. The same
predecessor measured against itself ranged from 0.865× to 1.032×.
[Ancillary ledger](/tmp/sdk-remaining-benchmarks/json-snapshot-final/ledger.md) ·
[Quiet outlier checks](/tmp/sdk-remaining-benchmarks/json-snapshot-final/quiet-outliers/evidence.md)

## Context word scan and Memory snapshot validation

Attribution on the installed preceding Native seal used the same 16,384-message
histories and exact retained estimates. Each sample made 24 estimates. A
wide system prompt took 28.83 ms end to end and the late wide document operand
took 38.87 ms. Replaying each pre-encoded program through the binding took
2.44 and 2.41 ms. Replacing the binding result with its verified cached value
left 25.88 and 35.81 ms in the host path. The long forward width scan, which
stops immediately for a wide system prompt, explained the difference between
the two host measurements.
[Packed attribution](/tmp/sdk-context-attribution/evidence.md)

A same-process source trial against the exact Native library compared the
indexed scan with a second copy of the current SDK and with reusing the
sparse packet for medium buffers. The indexed scan was about 25% faster for
both a narrow input and the single wide document value. The medium sparse
packet slowed the single and mixed wide cases by 7.7–13.2%, despite sending
roughly one quarter of the UTF-16 words. All totals and all retained
per-message results matched TypeScript in the six workloads.
[Matched source comparisons](/tmp/sdk-context-medium-routes.deqal75y/summary.json)

Memory restore validates the concrete ID, kind, content, and timestamps it
publishes. It preserves getter order and reuses the original validation when
it saw the same primitive value. An explicit objective now requires the
stored objective record. An original TypeScript replay and the preceding Rust
SDK both accepted six getter-driven inputs and produced snapshots that failed
the next restore. The candidate rejects those inputs on the first restore.
An independent late-failure check confirmed that a later rejection returns
no partial Memory and leaves an existing Memory's independent operation
intact. The `remember` path has separate accessor behavior.
[Original and candidate getter replay](/tmp/sdk-memory-selected-shape.NqNjSV/first-read-oracle.jsonl) ·
[Late-failure isolation](/tmp/sdk-memory-selected-shape.NqNjSV/restore-isolation-oracle.jsonl)

The installed `context-width-final` Core uses an indexed width scan for
its internally captured dense words when the built-in array methods are
available. Compatibility tests exercised a custom `Array.prototype.every`
accessor and the original call path. All packed programs and resulting
Float64 arrays matched the preceding seal byte for byte.

| Native Context fixture | Original TypeScript, µs | Starting Rust, µs | Preceding Native, µs | Current Native, µs | Paired change |
| --- | ---: | ---: | ---: | ---: | ---: |
| 20 mixed messages | 0.974 | 6.060 | 2.663 | 2.158 | −18.9% |
| 64 mixed messages | 2.465 | 15.912 | 5.262 | 5.047 | −3.2% |
| 256 mixed messages | 10.037 | 60.324 | 24.621 | 18.736 | −23.3% |
| 1,024 mixed messages | 42.598 | 230.301 | 90.554 | 66.342 | −27.2% |
| 16,384 mixed, narrow | 820.601 | 3,976.788 | 1,728.757 | 1,309.208 | −24.2% |
| 16,384 mixed, wide system | 841.656 | 3,941.201 | 1,338.379 | 1,331.458 | −1.7% |
| 16,384 mixed, one wide document value | 819.684 | 3,937.983 | 1,774.760 | 1,378.559 | −22.3% |

The last fixture still takes 1.68× the original TypeScript time and 0.35×
the starting Rust time. The seven WASM paired ratios to the preceding seal
ranged from 0.986 to 1.008. The timings come from 15 paired samples per
fixture, comparing the original, starting Rust, preceding seal, an independent
preceding copy, and new sealed SDK. Costs in the table are per estimate.
[Installed timings](/tmp/sdk-context-attribution/installed/summary.json) ·
[Exact Native program parity](/tmp/sdk-context-attribution/installed/probe-native.jsonl)

Across TypeScript, Native, WASM, and WASM with finalization disabled,
all 108 stable Memory outcomes matched the original SDK. All six
changing-getter cases failed at the first restore. In the 1,000-row
packed run, Native wall time per row was 1.050 µs on original TypeScript,
1.244 µs on the preceding SDK, and 1.270 µs on the candidate. The
multirow wall medians increased by 2.1–2.7% and the 1,000-row CPU median
increased by 4.7% against the preceding Native path. WASM wall medians
varied from −4.7% to +1.4%. Both Rust backends make one capacity call
per row.
[Packed Memory timings](/tmp/sdk-memory-selected-shape.NqNjSV/timing-packed-final.jsonl)

The manifest SHA-256 is
`0cf09f9431625c878f1844c13be56015755b5ba45991e2ee855a06aae23576f6`.
The Core archive added 1,354 compressed bytes and all eight built WASM
payloads match the preceding seal byte for byte. All 42 workspace, Rust,
binding, and security checks passed on this seal.
[Exact archive delta and WASM hashes](/tmp/sdk-refine-evidence/context-width-final/artifact-delta.json) ·
[Public API comparison](/tmp/sdk-refine-evidence/context-width-final/api-parity.log)

The quiet installed replay covered 70,000 turns with 38 events per turn.
The four throughput medians moved by less than 1% against the preceding
seal. The installed import median was 24.05 ms on Native and 26.19 ms on
WASM, compared with 23.75 and 26.23 ms on the preceding seal and 49.79 ms
on original TypeScript.

| Workload | Original TypeScript | Starting Native → current | Starting WASM → current |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,163 | 1,021 → 1,192 | 1,063 → 1,240 |
| 16-concurrent turns/s | 1,327 | 1,171 → 1,420 | 1,230 → 1,482 |
| Team receipt fixture, ms | 10.74 | 34.53 → 9.01 | 14.20 → 4.22 |
| Round projection, µs | 0.214 | 2.691 → 0.220 | 0.889 → 0.173 |

[Turn replay](/tmp/sdk-refine-evidence/context-width-final/turn-benchmark.log) ·
[Cold import](/tmp/sdk-refine-evidence/context-width-final/cold-import.jsonl) ·
[Team and round benchmarks](/tmp/sdk-refine-evidence/context-width-final/team-round-benchmark.json)

Both workerd registries passed streaming and cancellation. Core Deno passed
with and without finalizers. Six Deno companion fixtures, both Firefox
decoding paths, and portable no-follow on Node, Deno, Chromium, and workerd
passed. Both Next.js production bundlers passed the full Node runtime
contract and Edge block projection. The full Next.js Edge contract reproduced
the TypeScript baseline's missing `AbortSignal.any`.
[Exact runtime matrix](/tmp/sdk-refine-evidence/edge-production-qa/context-width-final-node22/verification.md)

The two cross-linked Windows MSVC carriers matched all 151 Native build
inputs. The exact Native and Sandbox offline bundles verified after
extraction. Windows x64 Node under Wine passed the installed carrier,
eight packed public fixtures, and four raw binding canaries. Actual Windows
x64 and ARM64 runs, including Windows Hooks and Sandbox, are still open.
[Native bundle](/tmp/sdk-refine-evidence/context-width-final-windows/windows-native-runbook.tar.gz) ·
[Sandbox bundle](/tmp/sdk-refine-evidence/context-width-final-windows/windows-sandbox-runbook.tar.gz) ·
[Exact Wine log](/tmp/sdk-refine-evidence/context-width-final-windows/wine-x64-with-binding-canaries.log)

Across six macOS and Linux carrier targets, all 96 public Node and Bun checks
and six each of the ABI, retry, scalar header, compaction, and sparse context
canaries passed. Rust build inputs matched the previous macOS/Linux carrier
builds. The fresh macOS ARM64 binary matched all 19 mapped sections of its
predecessor. The six Sandbox rows matched 282 acceptance assertions,
120,000 algebra cases, and 900 kernel cases. Linux ARM64 on glibc 2.31 again
required the packaged WASM fallback, and Core and all four protocols passed.
[Native matrix](/tmp/sdk-refine-evidence/context-width-final-host-carriers/verification/runtime-summary.tsv) ·
[Sandbox matrix](/tmp/sdk-refine-evidence/context-width-final-sandbox-verification/gates.tsv) ·
[glibc fallback](/tmp/sdk-refine-evidence/context-width-final-old-glibc/old-glibc-2.31-parity.log)

The original standard Codex suite passed 15/15 cases on each installed
backend on the first run. Native and WASM each made 27 successful
`gpt-6-luna` generation requests and 14 successful catalog calls. Each
received the expected HTTP 400 for the deliberate unknown model. Fixture
and archive hashes matched the seal before and after.
[Exact live SDK audit](/tmp/sdk-refine-evidence/context-width-final/codex-request-audit/combined-summary.json)

One Native live runtime-close case took 49.419 seconds, versus 1.173 seconds
on the preceding seal. The fixture waits for the first content before closing
the runtime, and the recorded live events do not time those two phases
separately. A synthetic packed comparison across both seals and both backends
passed all 24 short runs. With a 400 ms first-content delay, median close
time was 1.040 → 1.139 ms on Native and 1.252 → 1.242 ms on WASM.
A current Native run with a 49-second synthetic first-content delay spent
49,009.444 ms waiting for content and 5.144 ms in close. It reported one
aborted run and zero unsettled runs. The phases of the slow live observation
remain unmeasured.
[Live case timing](/tmp/sdk-refine-evidence/context-width-final/codex-request-audit/runtime-close-duration.json) ·
[Offline phase timing](/tmp/sdk-runtime-close-local.oINFiD/summary.json)

The default, forced Native, and forced WASM root suites each passed 5,553
tests across 436 files. Both separate QuickJS runs passed 11 tests and
covered the two normally skipped cases. All 32 stock package suites,
publication checks, and declaration checks passed. Each forced package run
passed 2,954 tests and reported three Windows-only hook skips. All 31
runtime pack checks, 188 public entry targets, and the strict install of
33 archives passed. All archive hashes matched on the final independent
recheck.
[Consolidated package verification](/tmp/sdk-packed-forced.W78IEN/context-width-final/verification-summary.json) ·
[Final archive recheck](/tmp/sdk-packed-forced.W78IEN/context-width-final/archive-final-recheck.log)

All ten ancillary suites passed 235 process output and backend checks. The
driver overlapped package verification. Its largest apparent slowdowns were
replayed without the package CPU load. Exact Native text-only Context moved
from 711.28 to 525.82 µs per estimate of 16,384 messages, a paired 24.9%
improvement. Original TypeScript took 352.26 µs and starting Rust took
1,837.24 µs. The matched Gemini stream measured 16.54 → 16.56 µs on Native
and 15.20 → 15.10 µs on WASM with matching request and output digests.
[Ancillary ledger](/tmp/sdk-remaining-benchmarks/context-width-final/ledger.md) ·
[Quiet text-only timings](/tmp/sdk-context-attribution/installed/text-only/summary.json) ·
[Quiet Gemini timings](/tmp/sdk-context-attribution/installed/text-only/gemini-summary.json)

The exact WASM text-only fixture was 6.16% slower in the first quiet trial
and 7.39% slower in an independent repeat. The repeat medians were 468.25 µs
on the preceding WASM seal, 466.03 µs on its independent copy, and 502.28 µs
on the candidate. The same repeat measured 11.5% faster than starting Rust.
The packed WASM payload and glue are byte-identical across both seals. This
fixture enters the typed-array binding directly and bypasses the Native
width scan. A third exact comparison retained all 49,156 input words and
16,385 output values. Replaying the pre-captured input through WASM measured
56.28 → 56.99 µs, with a paired change of +0.97% and a predecessor A/A change
of +0.85%. Substituting the verified output to time the host path measured
402.39 → 436.68 µs, a paired +8.79%. The remaining delta is in the host
path. The contribution of capture, Float64 construction, and JavaScript
code generation within that path still needs to be separated.
[Independent exact WASM repeat](/tmp/sdk-context-attribution/installed/text-only-repeat/summary.json) ·
[Exact host and binding comparison](/tmp/sdk-context-attribution/installed/wasm-host/summary.json)

## Process-isolated Context benchmarks and Memory writes

The single-workload WASM check loaded one exact SDK per Node process. In
five balanced rotations, the preceding WASM seal took 453.011 µs per
text-only estimate, its independently installed A/A copy took 459.192 µs,
and `context-width-final` took 453.612 µs. The paired difference was +0.01%
wall and +0.03% main-thread CPU. The A/A wall difference was +0.67%. The
earlier slowdown reproduced under some orders with multiple SDK variants in
one process. Those results describe that process shape. Constructor, singleton
capture, and handler-split experiments offered no stable improvement.
[Single-package WASM evidence](/tmp/sdk-context-attribution/wasm-isolation/mono/summary.json) ·
[Collection variants](/tmp/sdk-context-host-collection/summary.json)

The same one-package, single-workload check on Native measured 492.675 µs
for the preceding seal and 493.411 µs for the current seal. The paired
difference was −0.28% wall and −0.24% CPU, within the +1.10% wall A/A control.
The previous 24.9% Native text-only improvement was specific to the
multi-package shape. The packed benchmark below still measured 23.6% lower
latency for large mixed Native input, with equivalent token outcomes.
[Single-package Native evidence](/tmp/sdk-context-attribution/wasm-isolation/native-mono/summary.json)

The checked-in Context benchmark now has a packed comparison mode. Supply
installed Core directories for the original TypeScript SDK, the preceding
archive, an independent install of that same archive, and the candidate.
Each child loads one SDK and asserts its backend before sampling. Four
rotations balance process order. Counts and token totals must match across
all lanes. Existing source-benchmark arguments still work.

```sh
node --expose-gc scripts/benchmark-context-token-cost.mjs --packed wasm \
  "$original_core" "$previous_core" "$aa_core" "$candidate_core"
```

[Benchmark command](../scripts/benchmark-context-token-cost.mjs) ·
[Packed WASM trial](/tmp/sdk-context-host-collection/packed-repro-wasm.json) ·
[Packed Native trial](/tmp/sdk-context-host-collection/packed-repro-native.json)

`AgentMemory.remember` now checks the selected ID, content, and kind before
committing capacity and publishing the record. The original TypeScript and
preceding Rust SDK accepted all three late invalid fields on getter-driven
inputs. The selected checks reuse validated primitive values, preserve the
getter order, and account for reentrant writes before committing the outer
write. The patch kept the number of ordinary Rust binding calls at two and
the stable update took within 0.2% of the preceding seal in source trials.
[Getter and commit assertions](../tests/unit/memory-store-metadata.spec.ts) ·
[Source-level update controls](/tmp/sdk-memory-remember-shape.X7NN0J/timing-scalar.jsonl)

The `memory-write-final` manifest SHA-256 is
`421c680e693a169982a92da90838fe263d16c7b2154bf4fe483a4b83d91141b1`.
Core added 318 compressed bytes. All eight built WASM payloads match the
preceding seal byte for byte. The 42 workspace, Rust, raw binding, and
security checks passed, including public API comparison with TypeScript.
[Archive and WASM hashes](/tmp/sdk-refine-evidence/memory-write-final/artifact-delta.json) ·
[Public API comparison](/tmp/sdk-refine-evidence/memory-write-final/api-parity.log)

The exact installed Memory oracle passed on TypeScript fallback, Native,
WASM, and WASM without finalizers. All 108 stable cases matched original
TypeScript. The invalid writes left capacity and ID allocation available,
and nested writes survived outer rejection. Timings ran one package per
Node process. These medians are wall-clock microseconds per operation.

| Workload | Original TypeScript | Preceding Rust | Preceding A/A copy | Current Rust | Paired change |
| --- | ---: | ---: | ---: | ---: | ---: |
| Native explicit update | 0.427 | 0.727 | 0.737 | 0.738 | +1.91% |
| Native generated write and forget | 0.485 | 0.895 | 0.904 | 0.893 | +0.21% |
| WASM explicit update | 0.425 | 0.450 | 0.453 | 0.453 | +0.36% |
| WASM generated write and forget | 0.480 | 0.490 | 0.492 | 0.496 | +1.09% |

[Packed Memory timings](/tmp/sdk-memory-remember-shape.X7NN0J/packed-remember-timing-summary-final.jsonl)

The sealed SDK also passed the new process-isolated Context command on
both backends. This comparison used `context-width-final` as the preceding
seal and the original TypeScript SDK. Times are microseconds per estimate.

| Workload | Original TypeScript | Preceding Rust | Preceding A/A copy | Current Rust | Current paired change |
| --- | ---: | ---: | ---: | ---: | ---: |
| Native mixed, 16,384 messages | 613.33 | 1,223.58 | 1,233.48 | 1,217.52 | +0.05% |
| Native text-only, 16,384 messages | 331.09 | 496.67 | 497.54 | 502.49 | +1.17% |
| WASM mixed, 16,384 messages | 612.82 | 1,125.96 | 1,103.39 | 1,113.25 | −1.13% |
| WASM text-only, 16,384 messages | 345.51 | 451.76 | 462.33 | 464.17 | +2.19% |

The matched WASM text-only A/A difference was +1.15%. Token totals matched
across all four lanes and all three fixture shapes. The old source-mode
command also completed on Native and WASM.
[Exact Native benchmark](/tmp/sdk-refine-evidence/memory-write-final/packed-context-native.json) ·
[Exact WASM benchmark](/tmp/sdk-refine-evidence/memory-write-final/packed-context-wasm.json) ·
[Legacy Native command](/tmp/sdk-context-host-collection/legacy-native.json) ·
[Legacy WASM command](/tmp/sdk-context-host-collection/legacy-wasm.json)

In the 70,000-turn quiet replay, all four throughput medians moved by
less than 1% against the preceding seal. The installed import median was
23.91 ms on Native and 26.44 ms on WASM, compared with 23.86 and 26.14 ms
on the preceding seal and 49.77 ms on original TypeScript.

| Workload | Original TypeScript | Starting Native → current | Starting WASM → current |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,178 | 1,027 → 1,202 | 1,071 → 1,242 |
| 16-concurrent turns/s | 1,330 | 1,179 → 1,412 | 1,240 → 1,477 |
| Team receipt fixture, ms | 10.69 | 34.92 → 9.06 | 14.31 → 4.29 |
| Round projection, µs | 0.213 | 2.733 → 0.220 | 0.892 → 0.172 |

[Turn replay](/tmp/sdk-refine-evidence/memory-write-final/turn-benchmark.log) ·
[Cold import](/tmp/sdk-refine-evidence/memory-write-final/cold-import.jsonl) ·
[Team and round timings](/tmp/sdk-refine-evidence/memory-write-final/team-round-benchmark.json)

Both workerd registries passed streaming and cancellation. The Core Deno
gate passed with and without finalizers, and the six companion fixtures
and Firefox decoding checks passed. Portable no-follow passed in Node,
Deno, Chromium, and workerd. Both Next.js production bundlers passed the
full Node contract and Edge block projection. The full Edge contract
reproduced the original TypeScript runtime's missing `AbortSignal.any`.
[Exact runtime matrix](/tmp/sdk-refine-evidence/edge-production-qa/memory-write-final-node22/verification.md)

Both exact installed backends passed the 15 original Codex cases. Each
made 27 successful `gpt-6-luna` generations and 14 successful catalog
calls, and received the deliberate unknown-model `HTTP 400`. The live
runtime-close case took 1.701 seconds on Native and 1.181 seconds on WASM.
The prior 49.419-second Native observation remains a single whole-case
sample. The prior offline phase probe remains separately archived.
[Exact live evidence](/tmp/sdk-refine-evidence/memory-write-final/codex-request-audit/combined-summary.json) ·
[Prior isolated phase probe](/tmp/sdk-runtime-close-local.oINFiD/summary.json)

Both previously cross-linked MSVC carriers matched all 151 Native build
inputs. The exact Windows Native and Sandbox bundles passed checksum and
extraction checks. Windows x64 Node under Wine passed the installed carrier,
eight packed public fixtures, and four raw binding canaries. The Windows
x64 and ARM64 native hosts, including shell hooks and Sandbox, remain open.
[Native bundle](/tmp/sdk-refine-evidence/memory-write-final-windows/windows-native-runbook.tar.gz) ·
[Sandbox bundle](/tmp/sdk-refine-evidence/memory-write-final-windows/windows-sandbox-runbook.tar.gz) ·
[Exact Wine check](/tmp/sdk-refine-evidence/memory-write-final-windows/wine-x64-with-binding-canaries.log)

Across six macOS/Linux targets, the exact Native suite passed 96 public
Node and Bun checks and six each of the ABI, retry, scalar header,
compaction, and sparse context controls. All 19 mapped sections of the
fresh macOS ARM64 build matched the preceding build. Linux ARM64 glibc
2.31 again selected packaged WASM for Core and all four protocols after
the Native carrier reported its `GLIBC_2.33` requirement. Six Sandbox
rows passed 282 acceptance assertions, 120,000 algebra cases, and 900
kernel cases.
[Native matrix](/tmp/sdk-refine-evidence/memory-write-final-host-carriers/verification/runtime-summary.tsv) ·
[Sandbox gates](/tmp/sdk-refine-evidence/memory-write-final-sandbox-verification/gates.tsv) ·
[glibc fallback](/tmp/sdk-refine-evidence/memory-write-final-old-glibc/old-glibc-2.31-parity.log)

The ten ancillary suites passed all 235 process samples and their backend,
output, and digest assertions. All 15 Memory results shared the original
TypeScript digest. The driver overlapped package verification, with
one-minute load rising from 5.26 to about 15 before ending at 11.52. Its
timings are an inventory alongside the quiet matched comparisons.
[Exact ancillary ledger](/tmp/sdk-remaining-benchmarks/memory-write-final/ledger.md)

The default, forced Native, and forced WASM root suites each passed 5,560
tests across 437 files. Separate QuickJS runs passed 11 tests each, covering
both normally skipped cases. All 32 stock package suites, publication
checks, and declaration checks passed. Each forced package run passed
2,954 tests and reported three Windows-only hook skips. All 31 packaged
runtime checks, 188 public entries, and the strict install of 33 archives
passed. All archive hashes matched on the final recheck.
[Consolidated package verification](/tmp/sdk-packed-forced.W78IEN/memory-write-final/verification-summary.json) ·
[Final archive recheck](/tmp/sdk-packed-forced.W78IEN/memory-write-final/archive-final-recheck.log)

## Shared UTF-16 width scan

Context estimation, compaction prefix selection, and history projection now
use the same guarded check before packing their owned numeric arrays for
Native. The check retains the original `every` call for customized array
methods and sparse inputs. The worktree replay matched the prior Native
programs byte for byte, matched the original TypeScript output, and observed
one width-check getter read per call in both implementations. Forced Native
and WASM passed 42 targeted cases each.

| Source pilot with the exact preceding Native binding | Preceding, µs/call | Candidate, µs/call | Paired change |
| --- | ---: | ---: | ---: |
| Compaction prefix, 16,384 messages with dense tool pairs | 698.86 | 566.17 | −19.1% |
| History projection, 50,000 messages and 1,000 replacements | 2,209.36 | 1,971.06 | −10.8% |

The sparse compaction and wide history controls moved by less than 1%.
[Source timings and A/A control](/tmp/sdk-packed-word-scan-reuse/summary.json)

The packed public comparison used one SDK per Node process. Native dense
compaction fell from 1,486.90 to 1,350.62 µs per call, a paired 9.97%
improvement. The independent preceding copy's paired ratio was 0.9913×,
and original TypeScript took 1,307.97 µs per call. The packed 50,000-message
history fell from 2,819.60 to 2,567.22 µs per call, with a 6.60% paired
improvement. The preceding history A/A copy split into two speed groups,
so the history magnitude is less certain. The Native sparse and raw-width
controls moved by less than 0.8% and the four WASM controls by less than 1%.
All four public outputs and packed Native programs remained byte-identical,
and the native packed calls still observed one custom width accessor read.
[Packed public timings](/tmp/sdk-word-scan-packed/timing-summary.json) ·
[Packed arguments and runtime dispatch](/tmp/sdk-word-scan-packed/probe-summary.json)

The separate WASM scalar Context prototype reduced output from 131,080
bytes to 8 in the 16,384-message case. The monomorphic package comparison
measured full large mixed and text-only calls 1.3% and 2.7% slower, and its
retained-array control was 31.9% slower. Core WASM also added 462 gzip bytes.
The sealed SDK retains the current array result.
[Scalar prototype measurements and parity](/tmp/sdk-context-scalar-monomorphic/evidence.md)

## Native same-width Memory updates

The Native adapter reuses a successful Rust capacity check for a same-width
update while the checked total is current. Rust still commits the update.
Restores, removals, insertions, and changes to the stored total discard the
proof. The adapter observes replaced binding methods and bypasses the memo
for custom JavaScript implementations. Getter reentry still replans from the
latest committed revision. The worktree passed 62 Memory cases on each
backend, and a separate native oracle matched invalid counts and failed or
reentrant mutations.

| Source pilot, wall time per operation | Original TypeScript, µs | Preceding Native, µs | Candidate Native, µs | Paired change |
| --- | ---: | ---: | ---: | ---: |
| Repeated update with the same content width | 0.421 | 0.730 | 0.591 | −19.94% |
| Alternate between two IDs with the same width | 0.429 | 0.737 | 0.603 | −17.91% |
| Alternate between content widths | 0.419 | 0.733 | 0.750 | +3.07% |
| Generated write and forget | 0.474 | 0.875 | 0.886 | +1.32% |

[Independent source samples](/tmp/sdk-memory-native-check.QGF9NJ/timing-final.jsonl) ·
[Raw mutation and invalid-input parity](/tmp/sdk-memory-native-check.QGF9NJ/raw-capacity-oracle-final.jsonl)

The `word-scan-final` manifest SHA-256 is
`cda00960f27f71077070a59a9dc1ecb6c61e1f9057f95ac1b4588d2fe9ec1a98`.
Core added 476 compressed bytes. All eight built WASM payloads match the
preceding seal byte for byte. All 42 workspace, Rust, raw binding, and
security checks passed, including public API comparison with TypeScript.
[Archive and WASM hashes](/tmp/sdk-refine-evidence/word-scan-final/artifact-delta.json) ·
[Public API comparison](/tmp/sdk-refine-evidence/word-scan-final/api-parity.log)

The exact packed Memory comparison used eight fresh processes per lane and
30,000 operations per sample. Times are wall microseconds per operation.

| Native workload | Original TypeScript | Preceding seal | Preceding A/A copy | Current seal | Paired change |
| --- | ---: | ---: | ---: | ---: | ---: |
| Repeated same ID and width | 0.437 | 0.757 | 0.756 | 0.611 | −19.77% |
| Alternate IDs with the same width | 0.447 | 0.769 | 0.762 | 0.617 | −20.02% |
| Alternate widths | 0.440 | 0.762 | 0.765 | 0.766 | +0.50% |
| Generated write and forget | 0.493 | 0.925 | 0.924 | 0.942 | +1.66% |

WASM controls ranged from −0.15% to +0.21%. All 108 stable original
outcomes matched on default TypeScript, Native, WASM and WASM without
finalizers. The installed Native check was observed once on the first
same-width update and zero times on repeating or alternating same-width
updates after that. A changed width, an invalidation, and a generated write
each used the binding again.
[Packed Memory timings](/tmp/sdk-memory-native-check.QGF9NJ/packed-timing-summary-final.jsonl) ·
[Installed binding call counts on Node](/tmp/sdk-memory-native-check.QGF9NJ/packed-memo-crossing-final.jsonl) ·
[Installed binding call counts on Bun](/tmp/sdk-memory-native-check.QGF9NJ/packed-memo-crossing-final-bun.jsonl)

The process-isolated Context command passed on exact Native and WASM archives
with original TypeScript and an independently installed preceding A/A copy.
All fixture totals matched. The three Native paired shifts were +1.9%, +2.3%,
and +1.7% for ordinary, large mixed, and text-only respectively. The three WASM
paired shifts were +0.9%, −2.7%, and +0.9%.
[Exact Native Context comparisons](/tmp/sdk-refine-evidence/word-scan-final/packed-context-native.json) ·
[Exact WASM Context comparisons](/tmp/sdk-refine-evidence/word-scan-final/packed-context-wasm.json)

The 70,000-turn replay measured throughput shifts between −0.26% and
+1.21% against the preceding seal. Cold import took 24.05 ms on Native and
26.40 ms on WASM, compared with 23.84 and 26.39 ms on the preceding seal
and 49.88 ms on original TypeScript.

| Workload | Original TypeScript | Starting Native → current | Starting WASM → current |
| --- | ---: | ---: | ---: |
| Sequential turns/s | 1,163 | 1,013 → 1,212 | 1,069 → 1,249 |
| 16-concurrent turns/s | 1,339 | 1,171 → 1,399 | 1,240 → 1,475 |
| Team receipt fixture, ms | 10.66 | 34.53 → 8.99 | 14.32 → 4.26 |
| Round projection, µs | 0.213 | 2.707 → 0.219 | 0.879 → 0.172 |

[Quiet turn replay](/tmp/sdk-refine-evidence/word-scan-final/turn-benchmark.log) ·
[Cold import data](/tmp/sdk-refine-evidence/word-scan-final/cold-import.jsonl) ·
[Team and round timings](/tmp/sdk-refine-evidence/word-scan-final/team-round-benchmark.json)

Both workerd registries passed streaming and cancellation. Core Deno passed
with and without finalizers, and the six Deno companion fixtures and both
Firefox decode checks passed. Portable no-follow passed on Node, Deno,
Chromium, and workerd. Both Next.js production bundlers passed the full
Node contract and Edge block projection. The full Edge contract reproduced
the TypeScript baseline's missing `AbortSignal.any`.
[Exact runtime results](/tmp/sdk-refine-evidence/edge-production-qa/word-scan-final-node22/verification.md)

Both exact packed backends passed all 15 standard real Codex cases on the
first run. Each made 27 successful `gpt-6-luna` generation requests and
14 catalog requests. Both received the expected HTTP 400 for the deliberate
invalid model. All fixture and archive digests still matched the seal.
[Exact Codex audit](/tmp/sdk-refine-evidence/word-scan-final/codex-request-audit/combined-summary.json)

All 151 Native build inputs matched the two previously linked MSVC carriers.
The exact Windows Native and Sandbox bundles passed extraction and checksum
checks. Windows x64 Node under Wine passed the installed binding, eight
public fixtures, and four raw canaries. Actual Windows x64 and ARM64 runs,
including the Windows shell hooks and Sandbox, remain open.
[Native bundle](/tmp/sdk-refine-evidence/word-scan-final-windows/windows-native-runbook.tar.gz) ·
[Sandbox bundle](/tmp/sdk-refine-evidence/word-scan-final-windows/windows-sandbox-runbook.tar.gz) ·
[Exact Wine run](/tmp/sdk-refine-evidence/word-scan-final-windows/wine-x64-with-binding-canaries.log)

All six macOS and Linux Native rows passed 96 Node and Bun package checks
and six each of the ABI, retry, scalar-header, compaction, and sparse-Context
canaries. The fresh macOS ARM64 addon matched all 19 mapped sections of the
preceding build. The six Sandbox rows matched 282 acceptance outcomes,
120,000 algebra cases, and 900 kernel cases. Core and the four protocols
used packaged WASM and passed on Linux ARM64 glibc 2.31 after the GNU Native
carrier required `GLIBC_2.33`.
[Native matrix](/tmp/sdk-refine-evidence/word-scan-final-host-carriers/verification/runtime-summary.tsv) ·
[Sandbox results](/tmp/sdk-refine-evidence/word-scan-final-sandbox-verification/gates.tsv) ·
[glibc fallback](/tmp/sdk-refine-evidence/word-scan-final-old-glibc/old-glibc-2.31-parity.log)

All ten ancillary suites passed 235 process samples and their backend,
output, and digest assertions. Code Mode passed 69 cases and five source
probes per lane. The fake multi-agent workload passed 12 cases per lane.
The run overlapped the release checks, with one-minute load 6.25 at the
start, 18.6 during the Core samples, and 14.71 at completion. The separate
quiet package comparisons above supply the matched timings.
[Exact ancillary ledger](/tmp/sdk-remaining-benchmarks/word-scan-final/ledger.md)

### Process-isolated Memory update and restore

The ancillary WASM increase of 24.1% disappeared when the same 20,000-cycle
public fixture ran from the installed archives in fresh, rotated Node 24
processes. The benchmark reused the repository fixture, checked the generated
IDs, and recorded wall and process CPU time across 80 samples. The exact
predecessor also ran from an independent installation.

| Backend | Original TypeScript wall, ms | Initial Rust wall, ms | Predecessor wall, ms | Current wall, ms | Paired wall / CPU change against predecessor |
| --- | ---: | ---: | ---: | ---: | ---: |
| Native | 116.413 | 185.187 | 188.970 | 189.239 | +0.04% / +1.01% |
| WASM | 115.663 | 129.219 | 134.960 | 134.110 | −1.08% / −1.34% |

The independent predecessor's paired wall change was +1.76% on Native and
−0.38% on WASM. A separate dispatch probe observed the same 16 WASM crossings
in the initial Rust build, predecessor, and current packages, including two
capacity constructions. All lanes returned the same generated IDs. The
current WASM lane used 10.94% more process CPU than initial Rust in paired
runs. The workload retains a wall-time gap against original TypeScript of
62.44% on Native and 16.36% on WASM.
[Rotated process timings](/tmp/sdk-memory-cycle-parity.qmWoq4/summary.json) ·
[All process samples](/tmp/sdk-memory-cycle-parity.qmWoq4/samples.jsonl) ·
[WASM dispatch and IDs](/tmp/sdk-memory-cycle-parity.qmWoq4/dispatch.jsonl)

The default, forced Native, and forced WASM root suites each passed 5,563
tests across 438 files. Separate QuickJS checks passed 11 tests on each
Rust backend, covering the two normally skipped cases. All 32 stock package
suites, publication checks, and declaration checks passed. Each forced
package suite passed 2,954 tests with three Windows-only hook skips.
All 31 packed runtime checks, 188 archive entry targets, and strict offline
installation of all 33 archives passed. The final independent checksum
recheck matched all 33 archives.
[Exact package verification](/tmp/sdk-packed-forced.W78IEN/word-scan-final/verification-summary.json) ·
[Final archive recheck](/tmp/sdk-packed-forced.W78IEN/word-scan-final/archive-final-recheck.log)

## Gemini Interactions request serialization

The request serializer emits a single captured record directly. A content
record becomes one input or output step, according to the message role.
A captured control is emitted when it has a step. The shared Rust planner
still controls how multi-record messages split into steps. The new regression
case covers an unsupported control alone and between two text blocks.

The installed benchmark used seven balanced rotations and one package per
fresh Node process. Times include request serialization and JSON conversion.
Paired changes use the preceding exact Rust package. The original lane uses
TypeScript `65bdc1d`. The candidate beat the preceding Rust packages and
still took longer than original TypeScript on each fixture.

| Fixture and backend | Original TypeScript, µs | Preceding Rust, µs | Current Rust, µs | Paired change |
| --- | ---: | ---: | ---: | ---: |
| Canonical request, Native | 1.425 | 4.310 | 2.182 | −48.03% |
| Canonical request, WASM | 1.425 | 2.274 | 1.616 | −26.99% |
| 96-message history, Native | 20.007 | 87.659 | 39.337 | −54.90% |
| 96-message history, WASM | 20.007 | 41.825 | 26.782 | −35.60% |

Planner calls fell from four to one for the canonical request and from
96 to 24 for the 96-message history. The latter transferred 48 input bytes
and 72 output bytes, down from 120 and 216. A separate 96-message control
required Rust grouping on every message. It retained all 96 calls and
moved by +0.40% on Native and +0.48% on WASM. Ordered JSON, the remaining
Rust plans, and the original TypeScript getter, exception, and reentry traces
matched across the runs.
[Exact package benchmarks and binding probes](/tmp/sdk-gemini-singleton-installed.GLJOix/evidence.md)

A follow-up prototype reused Rust plans for repeated two-record messages on
both backends. Paired Native request and JSON wall time improved by 33.8%
on the 96-message history and 50.3% on the all-mixed control. WASM regressed
by 6.5% on the canonical request and 1.7% on the 96-message history. The
cross-backend prototype was rejected.
[Seven rotated prototype comparisons](/tmp/sdk-gemini-planner-memo.cJUlYl/summary.json)

The `gemini-singleton-final` manifest SHA-256 is
`f324a2ac1525d45d1c214083b8877c0946ec1136536ddc9411dd39e20daaa5da`.
32 of the 33 archives match the preceding seal byte for byte. The Gemini
archive adds 113 compressed bytes for the serializer and two source maps.
Declaration text, Rust carriers, WASM binaries, and WASM glue match. An
offline installation matched all 33 archives. The public API comparison
passed against original TypeScript for all 32 packages. Default, forced
Native, and forced WASM root runs each passed 5,564 tests across 438 files,
with two optional QuickJS skips per run. The separate QuickJS run passed
11 cases on each backend. Each forced package run passed 2,955 tests with
three Windows-only skips. All 32 default package suites, publication checks,
and declaration checks passed. The 31 packed runtime checks and final checksum
check for all 33 archives passed. The packed Gemini test passed on Native Node and
Bun, Node WASM, the TypeScript fallback, Chromium, and actual workerd.
The carrier-version and mixed-peer checks passed in the same test. Deno 2.9.6
also passed the exact packed Gemini fixture and exercised both the Core and
Gemini WASM bindings with network, environment, FFI, subprocess and write
permissions denied.
[Archive delta](/tmp/sdk-refine-evidence/gemini-singleton-final/verification/archive-delta.json) ·
[Public API comparison](/tmp/sdk-refine-evidence/gemini-singleton-final/verification/api-parity.log) ·
[Packed Gemini runtimes](/tmp/sdk-refine-evidence/gemini-singleton-final/verification/gemini-packed-matrix.log) ·
[All packed runtime and publication checks](/tmp/sdk-refine-evidence/gemini-singleton-final/verification/packed/package-packages.log) ·
[Exact Deno run](/tmp/sdk-gemini-singleton-deno.W1sZjl/run.log)

The existing real `gpt-6-luna` Codex results cover the same Core, Codex,
Responses, Auth Node and Native or WASM files used by this seal. Live calls
in the full 15-case suite ran on `word-scan-final`. A separate streamed
text test on `gemini-singleton-final` passed on Native and WASM. Each
lane recorded one actual `gpt-6-luna` generation with HTTP 200 over
the SDK HTTP/2 transport, plus a successful model catalog request.
The manifest and fixtures matched before and after the streamed tests.
[Exact live Codex stream](/tmp/sdk-gemini-exact-codex-stream.jfsewS/summary.json)

Actual Windows x64 and ARM64 runs remain open.
Both refreshed offline bundles verified their inputs after extraction.
Windows x64 Node under Wine passed eight packed public fixtures and four
raw binding canaries with the exact new Gemini archive.
[Native runbook](/tmp/sdk-refine-evidence/gemini-singleton-windows.aSbJIX/windows-native-runbook.tar.gz) ·
[Sandbox runbook](/tmp/sdk-refine-evidence/gemini-singleton-windows.aSbJIX/windows-sandbox-runbook.tar.gz) ·
[x64 Wine transcript](/tmp/sdk-refine-evidence/gemini-singleton-wine.gFNO8j/wine-x64-with-binding-canaries.log)

## Native Gemini plans for two-record messages

The ABI-verified Node loader records the installed Node-API planner.
Gemini stores up to four Rust plans per request, one for each two-record
layout. It reads and materializes each message in order, and checks the
planner and typed-array methods before reusing a plan. WASM and TypeScript
use their existing routes. The packed regression fixture repeats all four
layouts with distinct payloads. A separate Node probe covers a role getter
that installs a throwing typed-array length getter. The final package
produces the same output, with zero reads of that getter.

| Gemini request and JSON | Original TypeScript, µs | Preceding Native, µs | Current Native, µs | Paired change |
| --- | ---: | ---: | ---: | ---: |
| 96-message history | 20.108 | 39.300 | 25.407 | −35.55% |
| 96 messages that each need grouping | 32.557 | 104.746 | 51.541 | −50.03% |

The benchmark ran five balanced rotations with one installed SDK per Node
process. The canonical Native request moved by +2.01% in paired wall time,
compared with +1.09% for the independently installed predecessor. The
single-record control moved by +0.03%. WASM and TypeScript fallback JSON
controls moved by −0.93% to +0.11% and −0.14% to +2.17%, respectively.
Ordered output, getter and error traces matched original TypeScript, and
instrumented packed Node and Bun each called Rust once for eight messages
that shared a layout. Preloaded JavaScript replacements still received all
eight calls.
[Exact paired timings and public parity](/tmp/sdk-gemini-native-pair-installed.Rxtkvk/evidence.md) ·
[Typed-array getter check](/tmp/sdk-gemini-memo-live-length.yJSs3H/indexed-final.jsonl)

The `gemini-native-pair-final` archive manifest SHA-256 is
`aca3227b5f4844909d0109dc0c5f654b3267876af7cc198f7eca38015826f343`.
The Gemini npm archive grew by 2,175 compressed bytes. The other 32 archives,
including the Native carrier, match the predecessor. The Gemini WASM
payloads and Web and Edge wrappers also match. Actual Deno 2.9.6 ran the
four-layout stock Gemini fixture with WASM and its restricted permissions.
Re-running the wrapper generator for all eight packages changed only
Gemini's Node loader. The stock Codex streaming test against the final
archive passed on Native and forced WASM. Both lanes used one real
`gpt-6-luna` request and received HTTP 200.
[Archive and member digests](/tmp/sdk-refine-evidence/gemini-native-pair-final/verification/archive-delta.json) ·
[Wrapper generation comparison](/tmp/sdk-refine-evidence/gemini-native-pair-final/verification/wrapper-build.log) ·
[Exact Deno run](/tmp/sdk-gemini-memo-deno.5Qpc90/run.log) ·
[Exact live Codex stream](/tmp/sdk-gemini-pair-codex-stream.epCAyh/combined-summary.json)

The default, forced Native, and forced WASM root suites each passed 5,564
tests, with the two QuickJS skips exercised in independent 11-case runs.
Both forced package suites passed 2,955 tests with three Windows-only
skips. Public API parity against original TypeScript, lint, type checks,
Rust boundary checks, supply-chain checks, and all 32 package publication
and declaration checks passed. All 31 packed runtime checks and the exact
offline installation and archive checksum checks passed.
[Final verification summary](/tmp/sdk-refine-evidence/gemini-native-pair-final/verification/verification-summary.json)

The exact updated Gemini fixture passed in all six macOS and Linux Native
rows with Node 22.18.0 and Bun 1.4.4. Each platform also passed the carrier
and four raw binding checks. macOS x64 used Rosetta 2, and Linux x64 used
Docker emulation. All 33 SDK archive hashes and six carrier hashes matched
before and after the run.
[Exact macOS and Linux matrix](/tmp/sdk-refine-evidence/gemini-pair-host-carriers.AH8460/verification/runtime-summary.tsv)

Both refreshed offline Windows bundles passed input verification. The x64
Wine run passed the Native carrier, eight public fixtures and four binding
canaries on a second attempt after the first startup timed out. The two
actual Windows host rows remain open.
[Native runbook](/tmp/sdk-refine-evidence/gemini-native-pair-windows.HOWoSW/windows-native-runbook.tar.gz) ·
[Sandbox runbook](/tmp/sdk-refine-evidence/gemini-native-pair-windows.HOWoSW/windows-sandbox-runbook.tar.gz) ·
[Exact Wine retry](/tmp/sdk-refine-evidence/gemini-native-pair-wine.uVkhDM/wine-x64-retry.log)

### Cold import and production Edge replay

The sealed Gemini packages ran in 200 fresh Node 24.9.0 processes. Opening
the Gemini entry loads its peer Core package. Each sample verified the active
backend and the canonical JSON output. Median wall times for the preceding
and final seal were 21.548 and 21.643 ms on Native, 24.736 and 24.703 ms on
WASM, and 18.451 and 18.467 ms on the TypeScript fallback. The paired
changes were −0.28%, +0.14%, and +0.16%, respectively. A second installation
of the preceding packages moved by −0.10%, −0.39%, and −0.36%. The original
TypeScript package took 43.497 ms. Measured process RSS changes stayed within
0.5% of the preceding package in the paired replay.
[Cold import samples and A/A control](/tmp/sdk-gemini-native-pair-cold.5INzEJ/summary.json)

The exact final archives passed the full workerd application on both module
registries, including a streamed HTTP tool result and cancellation after
client abort. All seven bundled WASM files matched their archive members.
Next.js 16.4.5 production passed the full Node contract and Edge block
projection under Turbopack and webpack. Both Edge runs reproduced the
original TypeScript SDK's missing `AbortSignal.any` limitation. The
portable no-follow fixture passed on Node, Deno, Chromium, and workerd, and
all 33 archive hashes matched before and after.
[Exact Edge gate status](/tmp/sdk-refine-evidence/edge-production-qa/gemini-native-pair-final-node22/status.tsv) ·
[workerd and bundled WASM](/tmp/sdk-refine-evidence/edge-production-qa/gemini-native-pair-final-node22/workerd-wasm-endpoints.tsv) ·
[Next.js production transcript](/tmp/sdk-refine-evidence/edge-production-qa/gemini-native-pair-final-node22/next-edge.log)

The strict packed Gemini test now runs the throwing typed-array getter
fixture on verified Native Node. The fixture failed on the superseded memo
archive and passed on the final archive. The full packed Gemini matrix
also passed with the fixture enabled. The test harness change leaves the
published archives byte-identical.
[Packed Gemini regression results](/tmp/sdk-gemini-native-packed-regression.BDLLfH/matrix.log) ·
[Superseded memo failure](/tmp/sdk-gemini-native-packed-regression.BDLLfH/superseded-focused.log)

### History metadata transfer attribution

The exact final Core package ran the 385-entry compaction fixture against
original TypeScript and a second installation of the same final package.
The values below are medians per nine histories, with paired changes
calculated within each process rotation.

| Workload | Original TypeScript, ms | Native, ms | Paired change |
| --- | ---: | ---: | ---: |
| Append | 13.093 | 14.185 | +7.10% |
| Restore | 11.663 | 12.401 | +6.78% |

Each history made 110 assistant and summary metadata calls that transferred
8,800 Float64 bytes. Calling the exact Native validator with those vectors
cost 0.377–0.395 microseconds more than returning a previously verified
scalar. Eliminating all 990 calls would save about 0.38 ms per nine
histories under the raw replay. The wrapped test estimated about 3.5% wall
time for bypassing those calls, compared with 2.9% variation in a control
with zero targeted calls. Replacing the arrays with a scalar binding would
still pay for the crossing. The measured bound does not justify an ABI
change for this fixture. The published runtime and carriers are unchanged.
[Exact History timings](/tmp/sdk-history-metadata-attribution.HsIBKd/summary.json) ·
[Raw binding bound](/tmp/sdk-history-metadata-attribution.HsIBKd/raw-bound-summary.json) ·
[Production dispatch counts](/tmp/sdk-history-metadata-attribution.HsIBKd/probe-summary.json)
