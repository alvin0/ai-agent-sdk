# M3b · Mixed history writes

## Integration check

The merged `initial-history.ts` matched accepted M3a byte for byte. TypeScript and boundaries passed. The first release build of ed2e6571 failed with E0603. M1a made the message module's import of `TEXT_SHAPE` private. Using its definition in `leaf::constants` fixed the build. All subsequent parent measurements use that one-line correction. The repaired integration passed 360 history and turn tests in 29 files on each backend.

Below are median changes from the archived M3a carriers to the repaired integration, in percent over three runs of 24 adjacent pairs.

| Sanity check | Native | WASM |
|---|---:|---:|
| First write | −1.61 | +1.34 |
| 10k text | −0.50 | −0.46 |
| history-4096 | −19.57 | −25.39 |

The projection control varied sharply with process. Native run medians were +24.58%, −26.92% and −24.86%. The two append cases were much steadier. Projection calls `projectHistorySurface` directly and skips this journal. These checks establish merge sanity only.

## What changed

The first ordinary mixed row moves any compact text prefix into the existing Rust history log once. After that every detached ordinary append uses the same journal, sequence, capacity and ID indexes. Rust validates message blocks, metadata and tool outcomes against the captured JSON, including explicit nulls, then commits typed events and original byte widths. Duplicate nested calls and message IDs are checked at commit. The public row remains a frozen detached clone. No new carrier interface is needed.

The host reuses the packet of resolved limits for the first write and reuses the serialized row to measure bytes on fallback. A plain JS property-copy loop would change alias identity and the handling of proxies, sparse arrays and structured-clone errors. Retaining the intrinsic clone preserves those contracts. The new alias test checks an image shared by the result message and the result content.

This path covers append-only detached histories with JSON-preserving data, including multi-block content, extensions on messages and blocks, reasoning and referenced images. Lossy values, unsupported envelope fields, replacement operations, compaction lifecycle events, explicit retention, custom clone behavior and invalid candidates still use general admission. Switching to that host or asking for a public snapshot can revalidate the frozen prefix once. Explicit batch, projection and compaction work is outside this slice.

## Workload

The mixed fixture has 2,000 turns of five entries. Each includes a prompt with a file image reference, an assistant reasoning block and tool request, the call event, a matching tool result with shared content, and the final assistant answer with an extension. There is no network or provider. Each loop checks all ordered entries after timing. The original 10,000 text loop and 128 fresh first-write samples per group remain unchanged.

Each comparison uses three runs of 24 adjacent pairs. Pair order alternates within a run and load order reverses on run two. TS 65bdc1d is measured separately for 24 samples. Speed is TS median divided by candidate median. Percent changes are medians of within-pair changes. Crossing counts use separate N-API uprobe and WASM import runs. WASM imports exclude the one exported method called by JS for each successful row.

## Results

| Case | TS | Repaired parent | Candidate | Paired change | Pair IQR (%) | TS / candidate | Q |
|---|---:|---:|---:|---:|---:|---:|---|
| First native µs | 14.777 | 12.297 | 12.703 | −1.01% | −6.80 to +8.82 | 1.163× | Miss |
| First WASM µs | 14.777 | 16.597 | 15.339 | −4.72% | −11.19 to +1.89 | 0.963× | Miss |
| Text 10k native ms | 115.354 | 80.938 | 81.243 | −0.49% | −12.39 to +11.35 | 1.420× | Miss |
| Text 10k WASM ms | 115.354 | 86.450 | 81.665 | −5.91% | −13.12 to +12.42 | 1.413× | Pass |
| Mixed 10k native ms | 151.459 | 1065.172 | 203.203 | −80.97% | −81.50 to −80.35 | 0.745× | Miss |
| Mixed 10k WASM ms | 151.459 | 822.359 | 489.436 | −41.34% | −46.76 to −36.72 | 0.309× | Miss |

| Region | N-API parent → candidate | WASM imports parent → candidate |
|---|---:|---:|
| First | 5 → 5 | 0 → 0 |
| Text 10k | 79,997 → 79,997 | 0 → 0 |
| Mixed 10k | 4,490,111 → 79,997 | 5,882,665 → 0 |

The first call constructs the journal. The remaining 9,999 cost eight N-API calls each. The mixed digest was `9d606bc4d92f3dd6028e07b4c51b66acd274c26b13c934c8540f6912420139bd` and the text digest matched [M3a](m3a-history.md).

Trial one delivered −81.34% native and −43.80% WASM mixed time at the same crossing totals, but native text regressed +4.11%. A probe of collecting graph references and scalar flags measured 0.44 → 0.38 µs per text row and 0.60 → 0.47 µs per mixed row using values directly. Trial two combined that change with the prior row construction. These small differences alone do not account for all the observed movement. No third trial.

The declared gain passed. The three M3a absolute defects remain, plus both mixed Q defects. A mixed row still takes 20.32 µs native and 48.94 µs WASM against a 15.15 µs TS median. Unlike the compact text path it parses an extensible JSON tree, validates nested blocks, converts to the typed representation and updates the full journal on each write. Costs inside that sequence have not been isolated. A performance follow-up should profile those allocations and validation before attempting another host change.

## Reproduction

Archive the corrected parent under `target/m3b/control` with the P1 layout. Run with locally built candidate artifacts. The first loop checks both fixtures, the second runs the P1 controls.

```sh
python3 scripts/perf/arch17/window.py bash -ec '
  for order in 0 1 0; do
    for lane in native wasm; do
      node scripts/perf/m3-append.mjs "$lane" "$order" target/m3b/control
      node scripts/perf/m3-append.mjs "$lane" "$order" target/m3b/control mixed
    done
  done
  node scripts/perf/m3-append.mjs typescript
  node scripts/perf/m3-append.mjs typescript 0 target/m3b/control mixed
'
python3 scripts/perf/arch17/window.py bash -ec '
  for order in before after before; do
    for lane in native wasm; do
      P1_AGENT_ROUNDS=24 node --expose-gc scripts/perf/p1-agent-ab.mts --host-pair "$lane" target/m3b/control "$order"
    done
  done
'
```

## P1 and compatibility

Every digest matched the Arch16 reference. Percent changes below are medians over 72 adjacent pairs. The largest positive change, native team-3-factory, had run medians of −2.7%, +7.4% and +3.6%. The pooled IQR was −6.28% to +15.58%. WASM history-128 increased in all three runs (+1.8%, +1.6%, +0.5%). The projection workload bypasses the changed journal. Keep both on the M3c watch list. WASM history-4096 also showed high process variation (+34.0%, −6.0%, −5.9%).

| Workload | Native % | WASM % |
|---|---:|---:|
| agent-3x4 | −0.32 | +0.94 |
| agent-stream-3x4 | −0.16 | −0.38 |
| agent-8x12 | −1.36 | +1.22 |
| history-128 | −0.38 | +1.12 |
| history-4096 | −3.12 | −2.08 |
| schema-16 | +0.22 | +0.24 |
| schema-768 | +0.17 | −0.07 |
| team-3 | +0.17 | −0.05 |
| team-3-factory | +2.32 | −0.32 |
| program-4 | −1.07 | +1.22 |
| team-12 | +0.09 | −0.42 |

An existing steering test caught visibility of a new entry inside a custom freeze callback during development. Custom freeze now uses the existing transaction. No test expectation was changed. The final WASM focused run initially timed out in the 150,000-row audit during a process pause (188 s test, 187 s transform). All 29 files passed on rerun without a timeout change.

The full native suite reported three declaration hashes in `copilot-architecture.spec.ts` for agent, memory and tools. For each, I computed the hash from the M3a archive, repaired int32e archive and candidate. The M3a hashes matched the expected values. The repaired parent hashes matched the candidate failures. Comparing the sorted import lines and remaining lines in original order gave exact equality across all three builds. All 200 core declaration files match the repaired parent byte for byte. No declaration ordering script or public-surface expectations were modified.

The separate API check against 65bdc1d still flags the team namespace in persistence-types and the managed board and memory exports in agent.d.ts. The same two differences were recorded in M3a.
