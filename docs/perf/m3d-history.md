# M3d · Projection and replay

## Where time goes

The parent is M3c (13f7bdb9), with both release carriers and its bundled host archived together. I profiled the unchanged parent in a quiet window using Node CPU sampling at 75 µs. Each child used the same prepared 10k Arch16 text entries for 1,200 projections and the P1 inputs for 75,000 small and 1,700 large projections. The figures below describe those **hot** loops. The paired table below uses a fresh journal and first projection for every 10k sample.

| Workload | TS µs | Native µs | WASM µs | Native replay frame self | WASM replay frame self |
|---|---:|---:|---:|---:|---:|
| project 10k | 1,565 | 767 | 736 | 6,956/7,047 | 6,490/6,736 |
| history-128 | 15.44 | 9.11 | 8.82 | 4,725/5,135 | 3,903/4,942 |
| history-4096 | 4,298 | 270 | 225 | 3,129/3,465 | 2,444/2,885 |

Self samples are relative to samples under the workload callback. V8 charges native execution to the calling JS frame. The WASM breakdown gives a better separation here. For history-128 the WASM binding wrapper took 339 samples, the largest Rust replay symbol 222, the WASM export 96 and passing the f64 buffer 37. For 10k the wrapper took 91 samples. Even with counted runs compressing 10k appends to 40 records, the host still walks every entry and creates and freezes every visible wrapper. History-128 publishes 68 wrappers. Both P1 workloads use mutable arrays with replacements and neither enters the M3c journal code. The M3c WASM uptick therefore cannot come from first-use expansion. These profiles cannot establish a particular cause for that small cross-build difference.

The attached view has a separate bottleneck. A probe called the journal's historyView with after=10000 and surface=true on four newly populated mixed histories per carrier. Each returned zero rows and 8,000 sequence numbers. Native first reads took 57–61 ms and later calls averaged 0.17–0.20 ms per loop. WASM first reads took 50–71 ms and later loops averaged 0.22–0.58 ms. In 2,000 WASM samples under this probe, the largest allocator frame alone took 317, a serde decoder 99 and an IndexMap frame 93. These counts include subsequent reads. The synchronous lock path promoted every captured row, parsing all retained mixed packets just to recover the visible indexes.

## Changes and limits

* Rust keeps a u32 sequence per visible admitted row (32,000 bytes of elements for this mixed fixture). Compact admission permits only append operations. It cannot advance generation. A publisher that already has the complete prefix gets empty rows and the requested indexes directly. A partial view still asks for real rows and promotes. Snapshot, the first typed turn and other consumers requiring full bodies still incur expansion if it has yet to happen. No session lifecycle changes. The shared session files are history_view.rs and shared_history.rs.
* The host prepares frozen public wrappers alongside already accepted message-bearing rows. A WeakMap associates an entries array with a weak reference to wrappers. This avoids keeping later messages alive through an old prefix. For arbitrary input arrays, one-off outputs are never pinned by a WeakRef. Repeated reads can reuse wrappers while reachable. Every call still captures current inputs and asks Rust for selection and order. Reuse requires both identical message and Object.is-equal sequence, including signed zero. The result array is fresh. Individual frozen wrapper identities can now coincide between calls. The cache is optional and a collected reference is a miss. A mutation test checks replaced messages, sequence sign, a later replacement and unchanged earlier output.
* The work to prepare wrappers has a cost even for histories never projected. The text measurements include the append loop separately and in the combined elapsed time. The mixed measurements include the first subsequent snapshot to show where expansion went.

## Two attempts

Attempt one kept a frozen node alongside each admitted message and served attached surface ordinals from Rust without expanding the prefix. Text projection fell 36.21% native / 43.72% WASM and first attached projection fell 90.80% / 80.66%. Native text append increased 4.65% and append through projection increased 3.41%. The next full snapshot cost 31.57% / 27.69% more. Across attachment through snapshot, the changes were −0.41% / +0.92%. This version met the gain but had an append regression.

Attempt two uses the parallel original and clone worklists to resolve aliases in a bounded prefix of 16 objects, allocating a Map only for overflow. It keeps the same proxy and descriptor checks. Linked history now uses plain JSON.parse then freezes only the rows escaping a view. The surface index never escapes. Snapshot uses the existing iterative fresh-tree freezer instead of JSON.parse's callback for every field. This offsets the promotion cost for this particular snapshot. A first turn still needs the typed journal.

## Fresh journals

Times are medians in ms. Each backend has three sets of 24 adjacent control/candidate pairs, alternating order within each set and reversing load order for set two. The TS reference uses 24 samples. Percentages are medians of individual paired changes. Ratios divide TS by M3d medians. Each pair uses fresh histories. Text uses the Arch16 fixture. Mixed uses 2,000 five-row turns. After calling session.run and before its scheduled drive, the harness checks the Rust engine opened synchronously, projects twice, snapshots and then cancels outside measurement. Attach measures the synchronous run call only. Through snapshot includes both reads.

| Step | TS | Native M3c → M3d | Δ | × | WASM M3c → M3d | Δ | × |
|---|---:|---:|---:|---:|---:|---:|---:|
| Text append | 130.105 | 63.899 → 57.985 | −7.14% | 2.24 | 83.475 → 71.158 | −9.54% | 1.83 |
| entries() | 0.021 | 0.023 → 0.039 | +75.36% | 0.54 | 0.028 → 0.050 | +72.40% | 0.43 |
| **Project 10k** | 1.860 | 1.170 → 0.761 | −35.99% | **2.44 fail** | 2.300 → 1.339 | −36.73% | 1.39 |
| Text append through project | 131.730 | 65.141 → 58.897 | −8.50% | 2.24 | 85.680 → 73.050 | −10.75% | 1.80 |
| Mixed append | 148.439 | 105.089 → 106.613 | +2.32% | 1.39 | 118.452 → 113.418 | −3.13% | 1.31 |
| Attach | 0.267 | 0.203 → 0.189 | −2.00% | 1.41 | 0.281 → 0.301 | −0.02% | 0.89 |
| **First mixed projection after attach** | 3.250 | 49.942 → 1.037 | −97.92% | 3.14 | 49.923 → 1.511 | −96.98% | 2.15 |
| Second mixed projection | 2.907 | 4.694 → 0.907 | −80.21% | 3.21 | 6.687 → 2.220 | −67.22% | 1.31 |
| Subsequent full snapshot | 104.951 | 141.278 → 84.363 | −37.79% | 1.24 | 141.728 → 87.365 | −38.10% | 1.20 |
| Attach through snapshot | 110.570 | 196.111 → 87.511 | −54.21% | 1.26 | 199.451 → 91.787 | −53.89% | 1.20 |

Project paired IQR was −46.71 to −25.92% native and −56.42 to −5.61% WASM. First attached IQR was −98.03 to −97.43% and −97.23 to −96.61%. The new snapshot association adds work to entries(), a measured regression of 16 / 22 µs. Even including it, the text path improved. The absolute native project target requires 0.620 ms. The remaining excess is 0.141 ms. The first attached view passes both S thresholds.

Projection used 4 → 4 N-API calls and 0 → 0 WASM imports. First attached surface used 6 → 6 and 0 → 0. These are separate region-only uprobe and WebAssembly import counts. Public surface JSON digests matched on every sample. Ordered mixed snapshot entry hashes matched M3c on both backends (3b5f61c5…). The TS reference has different JSON property order (9d606bc4…). Canonical entry comparison against the same input passed on all three lanes. This pre-existing byte difference remains open.

## P1

Three sets of 24 adjacent pairs per backend against M3c. Values are the median paired percentage changes. All 22 pass +3%, also by the median of the three run medians. All digests match the fixed Arch16 references.

| Workload | Native | WASM |
|---|---:|---:|
| agent-3x4 | +1.25 | +1.43 |
| agent-stream-3x4 | −0.38 | −1.88 |
| agent-8x12 | +1.04 | +1.23 |
| history-128 | −30.75 | −29.36 |
| history-4096 | −37.68 | −36.92 |
| schema-16 | +0.32 | +0.02 |
| schema-768 | +0.05 | +0.12 |
| team-3 | +1.69 | −0.42 |
| team-3-factory | +0.50 | +0.64 |
| program-4 | +0.67 | −0.43 |
| team-12 | −0.42 | +0.04 |

History-128 native run medians were −31.3, −31.2, −27.1%. WASM was −27.1, −30.0, −30.2%. History-4096 native was −32.1, −36.9, −48.5% and WASM −37.2, −37.8, −34.3%. The WASM replay improvements on unchanged Rust replay code support host wrapper allocation as the main lever. Native agent-stream runs were −3.1, −1.5, +3.8% with a pooled pair IQR of −13.65 to +6.29%. No repeated aggregate regression.

Separate 24-round P1 child medians, µs/op, supply absolute ratios using the same runner for all lanes. The paired comparison and the child processes have different JIT and heap conditions.

| Workload | TS | Native | × | WASM | × |
|---|---:|---:|---:|---:|---:|
| history-128 | 14.719 | 6.905 | **2.13 fail** | 7.578 | 1.94 |
| history-4096 | 4,217.76 | 176.71 | 23.87 | 154.97 | 27.22 |

## Reproduction

Archive M3c in target/m3d/control with packages/core/dist, sdk.node and sdk-wasm as for --host-pair. Build the two core carriers and JS host from M3d. Keep the TS baseline at /tmp/sdk-baseline-65bdc1d. From the worktree root, use a separate quiet window for each loop.

```sh
python3 scripts/perf/arch17/window.py bash -ec '
  for order in 0 1 0; do
    for b in native wasm; do node scripts/perf/m3-replay.mjs "$b" "$order" target/m3d/control; done
  done
  node scripts/perf/m3-replay.mjs typescript
  export P1_AGENT_ROUNDS=24
  for b in typescript native wasm; do
    node --expose-gc scripts/perf/p1-agent-ab.mts --child "$b" history-128 history-4096
  done'
python3 scripts/perf/arch17/window.py bash -ec '
  export P1_AGENT_ROUNDS=24
  for order in before after before; do
    for b in native wasm; do
      node --expose-gc scripts/perf/p1-agent-ab.mts --host-pair "$b" target/m3d/control "$order"
    done
  done'
```

## Independent append gate

I reran the M3c append harness, separately from the combined checks. The control and candidate used the same 3 × 24 pair schedule. All expected row digests matched. Text append no longer regressed. Mixed native varies between −5.17% here and +2.32% in the replay process, both with paired IQR spanning zero. First native write and mixed native still miss Q. Preparing the additional frozen pairs also consumes one object and an array slot per message while the initial host retains the journal. There is no extra message body copy.

| Workload | TS | Native M3c → M3d | Δ | × | WASM M3c → M3d | Δ | × |
|---|---:|---:|---:|---:|---:|---:|---:|
| First write µs | 14.746 | 10.294 → 9.999 | +0.79% | 1.475 | 12.915 → 12.095 | −4.76% | 1.219 |
| Text 10k ms | 112.921 | 63.663 → 58.459 | −7.71% | 1.932 | 65.749 → 59.927 | −7.39% | 1.884 |
| Mixed 10k ms | 148.896 | 116.791 → 111.739 | −5.17% | 1.333 | 143.149 → 138.215 | −5.87% | 1.077 |

```sh
python3 scripts/perf/arch17/window.py bash -ec '
  for order in 0 1 0; do
    for b in native wasm; do
      node scripts/perf/m3-append.mjs "$b" "$order" target/m3d/control
      node scripts/perf/m3-append.mjs "$b" "$order" target/m3d/control mixed
    done
  done
  node scripts/perf/m3-append.mjs typescript
  node scripts/perf/m3-append.mjs typescript 0 target/m3d/control mixed'
```
