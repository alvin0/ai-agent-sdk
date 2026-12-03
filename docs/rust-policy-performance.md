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
