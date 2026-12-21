# M3a · Individual history writes

[Plan and slice report](progress.md#m3a--individual-history-admission) · [Arch17 measurements](arch17-stream-history.md)

## Scope and limits

The measured case is a detached history of ordinary user text messages, one block each. Arch17 found a fixed per-row cost. The previous first-write shortcut handed the second write back to the general history transaction. Input capture, validation and index maintenance then involved roughly 200 native calls per row.

Each successful write now takes one detached snapshot. The host retains the frozen public entry for return and identity. It passes one packet and facts about the cloned graph to the Rust journal. Rust checks the closed shape, sequence, ID claims and limits against the actual UTF-8 packet width before mutation. It retains ID, text, field order and byte count. The first entry travels with the handle constructor. Each additional entry uses one binding call. WASM imports count calls out of WASM and exclude these JS-to-WASM exports.

Session attachment expands that prefix once in Rust. Mixed entries, extensions, limits that fail admission and richer public operations still use the general history transaction. That path can validate the full frozen prefix once and transfer its bytes and identities. The individual-write timing excludes this deferred work. M3b through M3d remain open. This slice touches shared session code only in `run_engine/session/shared_history.rs`. Core ABI 919 adds the new journal operation.

The first trial built and committed a full model message on each write. Paired changes for one write were −40.08% native and −37.78% WASM. For 10,000 they were −73.76% and −18.49%. Native calls fell to 69,998 and WASM imports to zero for the loop. Both Q targets remained open. The second trial defers the model maps and projection updates. It retains structured cloning, JSON encoding and a graph walk for the frozen public object.

## Measurement

Parent d52dc5e7, TS 65bdc1d. Each of three runs alternates 24 adjacent pairs after two warmups. Load order reverses on run two. First writes use groups of 128 fresh histories and messages constructed outside timing. The loop uses the Arch16 10,000-row fixture. TS uses 24 samples. Timings are medians, speed is TS median divided by candidate median and change is the median of pairwise changes. Counts use a separate run with N-API uprobes and wrapped WASM imports around the append region.

| Case | TS | Parent | Candidate | Change | Pair IQR (%) | TS / candidate | Q |
|---|---:|---:|---:|---:|---:|---:|---|
| Native one µs | 14.833 | 30.771 | 13.476 | −56.46% | −59.38 to −52.74 | 1.101× | Miss |
| WASM one µs | 14.833 | 35.978 | 15.319 | −56.59% | −60.41 to −53.73 | 0.968× | Miss |
| Native 10k ms | 115.142 | 495.192 | 80.312 | −84.04% | −84.70 to −82.55 | 1.434× | Miss |
| WASM 10k ms | 115.142 | 338.403 | 83.785 | −75.36% | −76.53 to −73.68 | 1.374× | Pass |

Both attempts cleared the declared relative gain. Three absolute Q defects remain. At these TS medians native needs another 3.59 µs on first write and 3.55 ms on the loop. WASM needs another 0.49 µs on first write. The first write pays for a new journal and limit capture. A separate capture probe estimated about 7.5 µs for cloning, encoding and collecting freeze references alone, close to the 7.68 µs native loop budget per row.

| Region | Parent N-API | Candidate N-API | Parent WASM imports | Candidate WASM imports |
|---|---:|---:|---:|---:|
| First | 10 | 5 | 0 | 0 |
| 10k | 2,030,105 | 79,997 | 1,800,139 | 0 |

M0 recorded 2,040,105 and 1,800,141 respectively. The gate above uses the actual parent. The extra integer argument for graph shape costs one N-API call per additional row over trial one. The candidate totals are 5 + 9,999 × 8. Each run checked ordered entries against SHA-256 `874da0d895b637c23775e772b9fb2322b68249a57214fdf66db06cafec5bf1b8`. First writes checked sequence, operation, event JSON including the generated ID, and frozen content.

## P1 paired gate

All 11 digests matched the Arch16 references on both backends. Median within-pair elapsed changes over 72 pairs, in percent. Positive means slower.

| Workload | Native | WASM |
|---|---:|---:|
| agent-3x4 | −1.31 | −0.35 |
| agent-stream-3x4 | −0.81 | +0.47 |
| agent-8x12 | −1.01 | +2.07 |
| history-128 | −1.42 | −1.39 |
| history-4096 | +2.11 | −5.82 |
| schema-16 | +0.02 | −0.12 |
| schema-768 | +0.15 | −0.02 |
| team-3 | −0.69 | +0.58 |
| team-3-factory | −0.04 | −1.22 |
| program-4 | −2.02 | −2.64 |
| team-12 | −1.42 | +0.76 |

The two largest positive changes both reversed direction in run three. Native history-4096 (+4.9, +2.1, −0.5) projects supplied entries directly without a History instance. WASM agent-8x12 (+3.9, +2.3, −0.3) has a pair IQR from −3.33 to +11.61%. Neither crosses the pooled +3% ceiling. Keep both on the watch list for the next slice.

With the parent core artifacts archived in `target/m3/control` using the P1 layout and the candidate built locally, run each loop in its own granted window.

```sh
python3 scripts/perf/arch17/window.py bash -ec '
  for order in 0 1 0; do
    for lane in native wasm; do
      node scripts/perf/m3-append.mjs "$lane" "$order"
    done
  done
  node scripts/perf/m3-append.mjs typescript
'
python3 scripts/perf/arch17/window.py bash -ec '
  for order in before after before; do
    for lane in native wasm; do
      P1_AGENT_ROUNDS=24 node --expose-gc scripts/perf/p1-agent-ab.mts --host-pair "$lane" target/m3/control "$order"
    done
  done
'
```

## Compatibility

Limits and tool metadata tests now pin captured values. This updates `tests/unit/history.spec.ts` and `tests/unit/history-event-metadata.spec.ts` under D1. New admission tests cover identity across fallback, failed duplicate and size admissions, undefined extensions, isolation from mutation, lone surrogates and cumulative limits. The host shell grows by 19 lines for detached graph capture. The allowlist and measured debt stay unchanged at 11,465 debt lines.

Formatting, both Clippy checks, boundaries, TypeScript and generated public types passed. Rust tests passed (563), as did the focused native and WASM tests (289 each) and full forced-native suite (7,790 passed, four skipped). The public API check against 65bdc1d still reports the team namespace in persistence-types and managed board and memory exports in agent.d.ts. All 200 core .d.ts files match the archived parent byte for byte.
