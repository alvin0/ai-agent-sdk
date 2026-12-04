# Rust policy benchmarks

These local microbenchmarks measured elapsed time on macOS arm64. W7 is the prior packaged Rust
checkpoint. The tables used the staged W8 policy build before the final Native typed-array
snapshot fix. The sandbox benchmark uses the original SDK as its reference. The final archive
measurements include that fix. [Release benchmarks](rust-baseline.md) · [Final codec measurements](rust-wire-request-plans.md)

## Embedding, reminders, and history

Values are medians in milliseconds per timed sample, shown as W7 → W8.

| Timed work per sample | Native | WASM | TypeScript fallback |
| --- | ---: | ---: | ---: |
| Validate 140 batches of 32 vectors with 1,536 values each | 9.076 → 9.276 | 9.048 → 9.364 | 9.196 → 9.834 |
| Validate 1,000 batches of 64 vectors with 8 values each | 2.425 → 2.762 | 2.374 → 2.601 | 2.430 → 2.774 |
| Check 10,000 step reminders before the threshold | 3.762 → 5.173 | 3.724 → 4.438 | 3.704 → 3.760 |
| Append nine 300-entry assistant history batches | 17.330 → 20.051 | 18.141 → 19.202 | 16.419 → 16.388 |
| Append nine 385-entry mixed history batches | 19.044 → 22.170 | 18.194 → 18.988 | 14.808 → 14.900 |
| Restore nine 385-entry mixed history snapshots | 15.496 → 17.555 | 15.075 → 15.858 | 12.365 → 12.333 |

Embedding and reminders used Node 24.9.0 with six warmups and 15 timed samples per process. The
table reports the median of three process medians in alternating version order. The narrow
embedding fixture added 0.23–0.34 µs per batch. The step reminder added 141 ns per check on Native
and 71 ns on WASM. The wide embedding timings varied more across processes.

History used Node 25.6.1 with `--expose-gc`, two warmups, and seven timed samples in alternating
version order. Each sample ran with garbage collection completed before starting the clock. Mixed
history included tool, assistant, and compaction entries. Snapshots and projected histories matched
between versions. Native added about 1 µs per appended entry in these two fixtures.

## Sandbox, team, rounds, and registry

Each cell shows the reference median followed by the W8 median. A dash means the backend was
unmeasured in that fixture.

| Timed workload and unit | Reference | Native | WASM | TypeScript fallback |
| --- | --- | ---: | ---: | ---: |
| Sandbox grant plan with 2 groups, µs/plan | Original SDK | 37.952 → 33.359 | 39.479 → 18.839 | 34.067 → 40.105 |
| Sandbox grant plan with 96 groups, µs/plan | Original SDK | 29,699.832 → 1,781.019 | 29,904.104 → 1,292.789 | 39,151.569 → 38,716.915 |
| 2,000 team receipt batches of eight claims and eight duplicate lookups, ms/sample | W7 | 7.360 → 29.100 | 7.130 → 10.320 | — |
| Five-block round projection and duplicate tool-ID scan, µs/call | W7 | 0.333 → 4.389 | 0.296 → 1.197 | 0.205 → 0.454 |
| Two four-route replacements and a topology read, µs/operation | W7 | 13.207 → 16.122 | 8.395 → 10.194 | 4.100 → 3.900 |
| Offline two-round turn with scripted tool results, µs/turn | W7 | 842.558 → 1,365.758 | 1,079.389 → 1,029.777 | 833.251 → 795.300 |

Sandbox ran on Node 24.9.0. Each grant group contained a standing write, a parent restriction, and
an approved reopening. The compiled original and W8 source adapter alternated over seven samples
per lane. The two-group fixture warmed 100 calls and timed 2,000 per sample. The 96-group fixture
warmed and timed 30 calls per sample. Background VM and test load varied across lanes, so the
matched comparison is within each lane.

Team receipts ran on Node 25.6.1, using three processes per version and backend in alternating
version order. Each process warmed 1,000 iterations and measured five rounds. The fixture used
prebuilt worker outcomes and included rendering and bridge time. It added 10.87 µs per receipt
batch on Native and 1.60 µs on WASM.

Rounds and registry ran on Node 25.6.1 with five timed trials per version and backend and garbage
collection before each trial. The projection, registry, and two-round fixtures warmed 12,000,
2,400, and 120 operations, then timed 60,000, 12,000, and 600 per trial, respectively. Linux
container builds were active during this rotation. The two-round measurements cover the combined
W8 changes under that load.

## Final Native typed-array snapshots and public compaction

This comparison used Node 25.6.1 on macOS arm64 and the W7 and final W8 SDK 0.1.18
archives. The Core archive SHA-256 prefixes are `a7cdec6d6019` and `b9d409e036f3`,
respectively. The final Native addon matched the binary in the W8 Darwin arm64 carrier.
The Native bridge snapshots typed-array elements through the JavaScript engine because
older runtimes can report shared backing storage as a local `ArrayBuffer`. This keeps
shared inputs safe and increases costs when a Rust operation reads only a short suffix.

| Raw Native workload | W7 → final W8, ms per sample |
| --- | ---: |
| 4,000 usage aggregation calls, each with 32 rows of six counters | 6.839 → 28.198 |
| 100 prefix planner calls, each with 40,000 estimates, no tool blocks, and a 400-message retained suffix | 0.105 → 107.786 |

The raw samples alternated version order for seven timed pairs after one warmup and
checked equal results. Usage aggregation added about 5.34 µs per call. The raw short-suffix
planner added about 1.08 ms per call on this 40,000-estimate input.

| Public compaction fixture | `selectCompactablePrefix`, ms/call | `ContextCompactor.compactNow`, ms/call | Native prefix planner within `compactNow`, ms/call |
| --- | ---: | ---: | ---: |
| 128 text messages | 0.025 → 0.023 | 2.634 → 2.145 | 0.003 → 0.006 |
| 2,048 messages including 128 tool-call/result pairs | 0.177 → 0.228 | 20.867 → 18.998 | 0.015 → 0.083 |
| 40,000 text messages | 3.457 → 3.700 | 398.911 → 363.172 | 0.008 → 1.027 |

Public measurements used seven, five, and three alternating timed pairs after two, two,
and one warmup pairs, respectively. Each compaction used a fresh history and an immediate
scripted model response. The selected sequence IDs, estimated token totals, summary, and
projected history size matched. Total compaction timings varied between runs, so the
instrumented planner time isolates the snapshot cost more closely. The full W8 planner
accounted for about 0.3% of the 40,000-message compaction. Tool pairing can move a cut back
into earlier history, so the final build keeps the full input and its original indices.

## Core ABI 3 public operations

The paired measurements below used Node 24.9 on macOS arm64. Each test used the same
public inputs, offline adapters and backend in both versions. The reference was the
installed ABI 2 package. The candidate used the Core ABI 3 sources with the compiled
Native or WASM binding. Separate comparisons checked the observable results and counted
calls through the candidate binding.

| Workload | Native, ABI 2 → 3 | WASM, ABI 2 → 3 |
| --- | ---: | ---: |
| Retry stream, usage/text/finish, µs each | 1.658 → 1.732 | 1.716 → 1.783 |
| Retry stream, 13 chunks with a buffered reasoning prefix, µs each | 5.569 → 9.778 | 5.429 → 6.616 |
| Public embedding of 8 inputs, ms each | 0.216 → 0.215 | 0.205 → 0.201 |
| Public embedding of 64 inputs, ms each | 0.809 → 0.833 | 0.763 → 0.842 |
| Public embedding of 1,024 inputs, ms each | 11.316 → 11.506 | 11.238 → 11.810 |
| Six managed workers with two slots, one failure and one empty result, ms per run | 10.101 → 11.039 | 7.109 → 7.061 |
| Release two dependent workers with overlapping write scope, ms per run | 3.082 → 3.194 | 3.436 → 3.581 |

Retry timings are medians of nine alternating pairs. Each process warmed up 600 operations,
then measured 5,000 ordinary streams or 2,500 streams with reasoning. The buffered Native
case spent an additional 4.21 µs per stream. The 45 behavioral cases also checked iterator
cleanup, error identity, and a WASM host without finalizers.
[Retry policy](../rust/core/src/retry_stream.rs) · [Public replay cases](../tests/unit/retry-stream-policy.spec.ts)

Embedding timings are medians of three process samples per backend. In five separate samples
of the one-batch usage calculation, Native rose from 0.471 to 1.748 µs and WASM from 0.500
to 1.247 µs. One binding call handles up to 128 batch rows and 1,024 input indexes. Larger
operations use a scoped accumulator. The 130-batch comparison verified the original getter
trace, warnings and totals over two windows. The end-to-end times also include planning,
JavaScript callbacks, and vector processing. [Usage implementation](../rust/core/src/embedding/usage.rs)
· [Public regression suite](../tests/unit/embedding/usage-policy.spec.ts)

Managed team timings are medians of nine alternating rounds of eight public operations,
including construction and disposal. All modes agreed on worker ordering and outcomes.
The six-worker Native median increased by 0.94 ms. In a separate 64-slot fixture,
recording and projecting coverage rose from 5.69 to 29.02 µs on Native and from 6.25
to 9.72 µs on WASM. [Managed batch policy](../rust/core/src/interop/managed_team.rs)
· [Queue and dependency cases](../tests/unit/team-managed-scheduling.spec.ts)

## WASM build profile and browser decoding

To isolate compiler effects, both builds used the Rust sources at `2cc2176`, Rust 1.99.1,
and wasm-bindgen 0.2.130. The new `wasm-release` profile links each package feature with full
LTO and one code-generation unit at the existing optimization level. The eight staged modules
remain independently loadable so Wrangler can emit a distinct module for each installed package.
[Build script](../scripts/build-rust-artifacts.mts) · [Wrangler reproduction](rust-baseline.md#migration-verification)

| Module | Previous raw bytes | `wasm-release` raw bytes |
| --- | ---: | ---: |
| Core | 451,440 | 359,007 |
| A2A | 20,857 | 19,920 |
| MCP | 38,254 | 33,998 |
| Sandbox | 92,432 | 78,482 |
| Responses | 26,672 | 25,488 |
| Chat Completions | 41,214 | 38,031 |
| Anthropic Messages | 28,109 | 26,773 |
| Gemini Interactions | 42,565 | 37,667 |
| Total | 741,543 | 619,366 |

Core raw WASM fell 20.5%. The sum for all eight fell 16.5% raw and 7.9% when each binary was gzipped.
The aggregate executable code section shrank from 527,522 to 477,798 bytes. Function names remain
in the artifact for diagnostics. Repacking the same compiled Core JavaScript and manifest with
the optimized WASM and loader changed the npm archive from 1,839,954 to 1,808,974 bytes.
Two 21-pair rotations with Node 24.9.0 on macOS arm64 measured aggregate `WebAssembly.Module`
construction at 1.085 → 0.962 ms and 2.084 → 1.761 ms. Aggregate stage startup, including file
reads, glue imports and instantiation, measured 5.614 → 5.404 ms and 11.913 → 12.054 ms. The
initial linear memories totaled 8,912,896 bytes in both builds. The benchmark loads every
stage in a fresh process per sample and reports each raw measurement.

```sh
node scripts/benchmark-wasm-artifacts.mjs BASELINE_TARGET CANDIDATE_TARGET 21
```

The Web loader uses `Uint8Array.fromBase64` when available. On hosts that provide `atob`, it
decodes directly into one typed array. With `fromBase64` disabled, 21 rotating process pairs
decoded the same 451,440-byte Core artifact in 17.036 → 1.352 ms. Transient V8 heap growth
between decoding and module construction dropped from 20,052,104 to 577,256 bytes. The
benchmark validates every input byte against the raw packaged artifact before starting WASM.
To isolate decoding from the profile, use staged package directories that carry the same
WASM bytes and differ only in the Web loader. The packed Chromium fixture also loads the SDK
and checks runtime contracts with `fromBase64` unavailable. Chromium 151.0.7922.34 exercised
the modern and legacy paths and selected WASM both times.
[Loader](../scripts/rust-build/loaders/web.mjs) · [Chromium fixture](../packages/core/scripts/test-packed.mts)

```sh
node scripts/benchmark-wasm-artifacts.mjs --legacy-decoder BASELINE_CORE CANDIDATE_CORE 21
```

The Rust-backed Core at `2cc2176` crashed when a packed consumer constructed a runtime with
`FinalizationRegistry` unavailable. The session tracker now periodically discards dead weak
references in that environment and still closes live sessions through their owner. The packed
standards fixture and the lifecycle close regression case exercise that path.

## History processing

These samples used Node 24.9.0 on macOS arm64, the compiled TypeScript SDK at `65bdc1d`, and
the starting Rust SDK at `2cc2176`. The two mixed rows use the sealed package artifacts. The other
rows isolate the history changes under the starting SDK's Rust release profile.
Each sample rotated the three implementations,
ran garbage collection before timing, and checked the projected histories or entries for equality.
The table reports the median of seven timed samples after two warmup samples. Each triple is
original TypeScript → starting Rust → candidate, in milliseconds per sample.

| Work per sample | Native comparison | WASM comparison |
| --- | ---: | ---: |
| Pair tools in 2,000 histories of 188 messages | 77.63 → 133.66 → 81.31 | 76.08 → 98.67 → 78.83 |
| Read messages 500 times from a 4,000-entry append-only history | 98.18 → 96.81 → 14.29 | 190.87 → 159.95 → 22.18 |
| Read the surface 200 times from the same history | 33.41 → 33.19 → 21.51 | 31.26 → 31.81 → 20.27 |
| Append nine 300-entry assistant batches without usage | 17.97 → 21.71 → 17.61 | 15.48 → 16.97 → 16.09 |
| Append nine 300-entry assistant batches with usage | 17.07 → 20.52 → 19.95 | 17.77 → 19.87 → 19.85 |
| Append nine 385-entry mixed batches | 15.67 → 21.83 → 21.01 | 15.77 → 18.16 → 17.95 |
| Restore nine 385-entry mixed snapshots | 12.60 → 17.83 → 17.14 | 12.71 → 14.59 → 14.37 |

Append-only reads avoid building intermediate surface nodes. In mixed pairing, Native transfers narrow
metadata in one immutable UTF-16 string and retains the existing 32-bit path for wider values.
Both backends use a dense Rust table for ordinary call handles and a sparse map for wider handles.
Admission batches sequence updates, reuses adjacent compaction key encodings, and transfers small
metadata records as scalar arguments. Each 385-entry fixture deliberately includes 55 compactions.
One pass now transfers 110 typed metadata views for assistant and summary usage, down from 330.
The other 220 records carry scalar facts for tool calls, result correlation, pruning, and end metrics.
The candidate is still 34% slower on Native append and 36% slower on Native restore than the original
in this fixture. The remaining path checks compaction state across several bindings per lifecycle,
transfers summary and usage facts, and updates the persistent assistant tool-ID index. The
timings measure the combined cost of the public call.
[Pairing fixture](../scripts/benchmark-history-tool-pairing.mjs) · [History admission](../packages/core/src/agent/history/validation-index.ts)

A separate Native prototype transferred compaction IDs as immutable UTF-16 strings.
Across seven paired samples against the sealed Native package, median time fell from 20.515 to
19.320 ms for mixed append and from 16.985 to 15.615 ms for mixed restore. Original TypeScript
took 15.292 and 12.602 ms in that rotation. The release matrix applies to the sealed artifacts.

## Typed-array transfers

These integrated samples used macOS arm64 and Node 24.9.0. The starting Rust SDK was
`2cc2176`, and the original TypeScript SDK was `65bdc1d`. Each value is the median of three
rotating process medians. Each process ran five warmups and nine measured samples and checked
that backend outputs agreed. Timings are in microseconds per operation. Compaction used the
compiled public implementation and forced garbage collection before each timed sample. Each
sample timed 100 raw calls or 500, 200, and 60 public calls for 128, 2,048, and 40,000 messages.
Usage also used the compiled public implementation. Each sample timed 2,500 calls for 32 rows,
600 calls for 128 rows, and 80 calls for 1,024 rows.

| Compaction workload | Original TS | Starting Native | Candidate Native | Starting WASM | Candidate WASM |
| --- | ---: | ---: | ---: | ---: | ---: |
| Raw, 40,000 estimates, retain 400 | — | 994.73 | 9.88 | 4.74 | 4.71 |
| Raw, 40,000 estimates, retain all | — | 1,020.03 | 979.89 | 26.73 | 27.00 |
| Public, 128 messages | 0.82 | 4.17 | 1.36 | 0.90 | 0.91 |
| Public, 2,048 messages with 128 tool pairs | 18.12 | 98.32 | 45.56 | 31.76 | 30.56 |
| Public, 40,000 messages | 264.95 | 1,327.72 | 341.75 | 346.21 | 349.33 |

The Native binding now reads the required suffix through the JS engine. Retaining 400 of
40,000 messages skips 39,600 indexed reads and a 320,000-byte estimate allocation. Tool
pairing retains the full sequence indices and can move the split earlier than the retained
suffix. The retain-all control still reads every estimate. The WASM glue still bulk-copies
the full view. The public fixtures include assembling the estimate and tool metadata, and the
2,048-message paired fixture remains slower than TypeScript in both Rust backends.
[Compaction policy](../rust/core/src/memory/compaction.rs) · [Native typed-array handling](../rust/native/src/typed_array.rs)

| Usage aggregation workload | Original TS | Starting Native | Candidate Native | Starting WASM | Candidate WASM |
| --- | ---: | ---: | ---: | ---: | ---: |
| Raw, 32 rows of six counters | — | 5.88 | 2.67 | 1.06 | 1.05 |
| Public, 32 validated rows | 8.43 | 14.16 | 6.69 | 9.31 | 5.11 |
| Public, 128 validated rows | 33.12 | 52.23 | 22.89 | 34.09 | 17.55 |
| Public, 1,024 validated rows | 260.27 | 410.08 | 176.84 | 267.69 | 138.49 |
| Public, 32 untrusted rows | 8.47 | 33.68 | 27.00 | 16.07 | 12.35 |

The raw Native usage sample includes JS encoding and the binding call. Native copies immutable
UTF-16 code units in bulk for batches of 8 through 43,690 rows. The previous typed-array entry
serves other batch sizes, WASM, and older Native carriers. Public row preparation fills the
numeric array directly, avoiding typed-array spread on both backends. Untrusted rows still
validate in input order before reading subsequent getters, which explains the remaining per-row
crossing cost. All 125 direct Core contracts passed in Node 24.9.0 and Bun 1.4.4, including
offset and shared views, detached storage, hidden `globalThis.process`, and Float64 values
including NaN, infinities and signed zero. The public 200-row fixture exercised the Native
packed path across the encoding chunk boundary on both hosts.
[Usage dispatch](../packages/core/src/observation/usage.ts) · [Raw contracts](../rust/tests/bindings.test.mjs)

The local harnesses were `/tmp/sdk-refine-typed-bench.mjs` and
`/tmp/sdk-refine-usage-bench.mjs`. They use the staged TypeScript checkout
`/tmp/sdk-refine-original-ts-65bdc1d` and staged Rust checkout
`/tmp/sdk-refine-original-rust-2cc2176`. Their candidate artifact paths can be set with
`TYPED_CANDIDATE_ADDON`, `TYPED_CANDIDATE_WASM`, `TYPED_CANDIDATE_DIST` for compaction, and
`TYPED_CANDIDATE_ROOT` for usage. The integrated usage run set `TYPED_COMPILED=1` and
`TYPED_COMPARE_WASM=1`. The integrated medians are in
`/tmp/sdk-refine-evidence/typed-compaction-integrated.jsonl` and
`/tmp/sdk-refine-evidence/typed-usage-integrated.jsonl`.
