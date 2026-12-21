# M3e-0 · Observable history key order

## First divergence

At the first user message in the attached snapshot, TS writes `id,role,source,content`. Rust wrote `role,content,id,source`. The durable entry envelope was correct. The typed message serializer put both declared fields before the flattened extensions. This also moves caller-supplied keys inside blocks, even when every value compares equal. Sorting keys in the old comparison hid the difference.

The first bad build **in the requested series** is already int32c. I replayed the same offline 2,000-turn mixed fixture on archived carriers with their own host bundles, attaching a public History and reading it synchronously after run() before the scheduled drive. The two backends agreed at every stage. SHA-256 prefixes below are over the untouched JSON.stringify bytes. The last column hashes the entries property of the snapshot.

| Build | Archive | Snapshot | entries() | surface() | Snapshot entries |
|---|---|---|---|---|---|
| TS 65bdc1d | baseline | 1d66215c687e | 9d606bc4d92f | 14483a921519 | 9d606bc4d92f |
| int32c d52dc5e7 | m3/control | d9216174e00e | 9d606bc4d92f | 14483a921519 | 3b5f61c53a20 |
| M3a 8aa856a3 | m3b/m3a | d9216174e00e | 9d606bc4d92f | 14483a921519 | 3b5f61c53a20 |
| int32e ed2e6571 | m3b/control | d9216174e00e | 9d606bc4d92f | 14483a921519 | 3b5f61c53a20 |
| M3b d0b85676 | m3c/control | d9216174e00e | 9d606bc4d92f | 14483a921519 | 3b5f61c53a20 |
| M3c 13f7bdb9 | m3d/control | d9216174e00e | 9d606bc4d92f | 14483a921519 | 3b5f61c53a20 |
| M3d c65042ca | m3e0/control | d9216174e00e | 9d606bc4d92f | 14483a921519 | 3b5f61c53a20 |
| M3e-0 | local | 1d66215c687e | 9d606bc4d92f | 14483a921519 | 9d606bc4d92f |

Source history traces the change to **aaababfb**, the first snapshot introducing run-history-handle.ts and the shared journal. Its parent d606727b uses structuredClone on the existing log in js_glue/history_host.rs. The new run-engine-session.ts calls sharedRunHistory, which replaces the host with linkedHistory. Its snapshot() reads port.snapshot(), which serializes the typed Rust HistoryLog. A public entries() or surface() kept the original published row identities. That explains why only one of the three APIs diverged. The attribution before int32c is from git history, without rebuilding those two older snapshots.

## Mechanism

* The detached journal retains each validated JSON packet. Text admission borrows unescaped strings and records the body range within the packet. Escaped strings use the general typed decoder on promotion. It avoids a second string body while compact. Snapshot joins complete packets in a pre-sized buffer and applies the normal UTF-16 decoding.
* Typed promotion transfers the original packet to the committed row. Restored entries and attached writes also preserve the public spelling during Rust admission. Row serialization uses it regardless of event type or nested block shape. Typed data still drives limits, identity, visibility and model execution. Forks copy the spelling. Image pruning invalidates it for rewritten rows, so an old unpruned payload cannot escape. SDK-generated or rewritten rows with no caller packet still use the typed serializer. After promotion, retaining the caller packet in addition to the typed fields costs memory. Snapshot alone no longer forces promotion.
* On the initial host, entries() freezes and publishes the current array, then reuses it until a write. The first subsequent successful compact append copies the array of references. Previously returned prefixes remain frozen and share unchanged entries. This moves O(n) copying to a write after a read. It does not make alternating append/read loops constant time. The linked host still polls Rust because turns can append while another caller holds the history.

## Trial history

The first attempt cut fresh entries() by 53% native and 56% WASM and snapshot by 62% and 56%. But attachment rose from 0.199 to 0.770 ms native and 0.281 to 0.881 ms WASM. An instrumented mixed run spent 0.606 ms inside a single slice of a frozen 10k array. An isolated copy probe (40 warmups, 120 samples) took 0.518 ms with frozen slice, 0.019 ms with spread and 0.011 ms with mutable slice. The independent append check also flagged first writes (+9% and +8%) and 10k text (+9% and +25%). All 22 P1 pairs were within +3%.

Attempt two uses spread to copy the frozen references into the attached publisher. Attachment gets the current prefix from the holder once instead of installing a getter on each admitted history. The text validator borrows both ID and text without a second JSON parse.

## Paired replay on attempt two

Quiet windows, M3d archive versus local release, three runs of 24 adjacent alternating pairs per backend. The second run reverses host load order. Times are pooled medians in ms. Changes are median per-pair percentages, so they can differ from ratios of medians. TS is a separate 24-sample reference. The entries row measures the first read of a freshly appended 10k text log. The mixed path runs on a separate 10k log. Each measured candidate must match both the ordered entries digest and the whole snapshot digest. The old digest is recorded separately for the archived control.

| Operation | TS | Native M3d → new | Δ | WASM M3d → new | Δ |
|---|---:|---:|---:|---:|---:|
| First entries | 0.02173 | 0.041 → 0.020 | −49.57% | 0.065 → 0.023 | −59.26% |
| Project | 1.893 | 0.764 → 0.755 | −1.30% | 1.529 → 1.562 | +2.03% |
| Text append through projection | 131.070 | 57.795 → 57.036 | −0.68% | 77.899 → 80.102 | +0.94% |
| Mixed append | 156.224 | 109.709 → 108.028 | −0.26% | 123.058 → 116.592 | −2.67% |
| Attach | 0.261 | 0.209 → 0.198 | +0.49% | 0.274 → 0.284 | −1.07% |
| First surface | 2.602 | 1.054 → 1.038 | −1.74% | 1.682 → 1.624 | −2.26% |
| Second surface | 2.365 | 0.922 → 0.900 | −2.59% | 2.056 → 1.982 | −4.51% |
| Mixed snapshot | 100.143 | 84.664 → 31.535 | −62.38% | 84.570 → 36.980 | −56.12% |
| Attach through snapshot | 105.577 | 87.030 → 33.843 | −60.80% | 88.764 → 40.954 | −53.23% |

Entries change IQR was −56.85 to −41.81% native and −73.96 to −37.79% WASM. Across runs the medians were −48.4/−48.5/−52.8% and −59.5/−54.2/−66.7%. N-API counts for entries, project, first attached surface and snapshot stayed at 0, 4, 6 and 4. All four WASM import counts stayed zero.

Absolute ratios remain defects where below the S floor. Fresh entries reached 1.074× / 0.939× TS, project 2.509× / 1.212× and first surface 2.507× / 1.603×. The independent history-128 samples measured 14.827 / 5.975 / 6.026 µs (TS/native/WASM), or 2.48× / 2.46×. History-4096 measured 4.202 / 0.192 / 0.153 ms, or 21.91× / 27.52×.

## Reproduction

The archived directories above are relative to target. Each contains packages/core/dist, sdk.node and sdk-wasm from the named build. The byte check performs no timing. The fixture was recorded from one TS turn.

```sh
node scripts/perf/m3-history-bytes.mjs typescript
for b in native wasm; do
  for a in m3/control m3b/m3a m3b/control m3c/control m3d/control m3e0/control; do
    node scripts/perf/m3-history-bytes.mjs "$b" "target/$a"
  done
  node scripts/perf/m3-history-bytes.mjs "$b"
done
for b in typescript native wasm; do
  node scripts/perf/m3-history-bytes.mjs "$b" --fixture | cmp - tests/unit/fixtures/history-mixed-65bdc1d.json
done
```

For the paired runs use the [M3d protocol](m3d-history.md) with the control replaced by target/m3e0/control. Run each group in a separate scripts/perf/arch17/window.py window, on both carriers, repeating the commands with order 0, 1, 0 and corresponding host order before, after, before. Reverse those orders for the diagnostic repeat.

```sh
node scripts/perf/m3-replay.mjs "$lane" "$order" target/m3e0/control
node scripts/perf/m3-append.mjs "$lane" "$order" target/m3e0/control
node scripts/perf/m3-append.mjs "$lane" "$order" target/m3e0/control mixed
P1_AGENT_ROUNDS=24 node --expose-gc scripts/perf/p1-agent-ab.mts --host-pair "$lane" target/m3e0/control "$host_order"
P1_AGENT_ROUNDS=24 node --expose-gc scripts/perf/p1-agent-ab.mts --child "$lane" history-128 history-4096
```

## Read followed by write

A separate diagnostic starts with 10k user text rows, then repeats two entries() reads and one append, checking old prefix lengths, freeze and new sequence. It measures 3 × 24 adjacent pairs after eight warmups. Times in µs are independent medians.

| Operation | TS | Native M3d → new | WASM M3d → new |
|---|---:|---:|---:|
| Read | 11.62 | 12.34 → 0.89 | 13.69 → 0.98 |
| Read again | 10.62 | 11.01 → 0.26 | 12.25 → 0.26 |
| Append | 22.57 | 9.10 → 37.82 | 13.74 → 42.60 |
| Combined | 43.75 | 33.60 → 39.15 | 40.21 → 46.39 |

The combined cycle regresses 19.2% native and 15.5% WASM paired. This is a real tradeoff for callers alternating full reads with writes. The cache benefits repeated reads, and the public reader no longer pays for the copy on the common write-many/read-once path. A typed turn after a compact read can still pay deferred expansion.

## Independent append gate

Native and WASM paired changes against M3d, then reversed load order with identical artifacts. Each set is 3 × 24 pairs. All output hashes matched.

| Workload | Native | Native repeat | WASM | WASM repeat | TS speedup on repeat, native / WASM |
|---|---:|---:|---:|---:|---:|
| First write | +3.21% | +1.51% | +1.66% | +4.25% | 1.431× / 1.078× |
| 10k text | +1.65% | +1.44% | +21.62% | +21.74% | 1.947× / 1.647× |
| 10k mixed | +0.62% | −5.81% | −3.32% | −0.71% | 1.315× / 0.983× |

**The append regression gate fails.** WASM text consistently regressed despite passing the absolute Q target. The reversed run medians were +18.9%, +23.6% and +22.1%. This standalone case drops each log after hashing entries. Replay interleaves projection, mixed logs and session closure and saw only +1.82% for the text append phase. The standalone measurement cannot be discarded. The text path now holds 2,056,674 ASCII packet bytes instead of 428,890 text bytes over these 10k rows, in addition to the ID index. That increases allocation pressure while journals await reclamation. The byte counts follow from the fixture and do not isolate GC time. Mixed rows already retained packets in M3d. Both trials exceeded +3% on standalone WASM text, so this slice stops without a third variant. The TS-relative Q misses on repeat are native first write and mixed on both backends.

## P1 and verification

All Arch16 digests matched. The first comparison passed 21/22, the reversed repeat 22/22. WASM history-4096 had run medians of +3.2%, +7.9% and +110.3% initially, then +3.5%, +3.5% and −2.1% reversed. This workload constructs an array directly and bypasses the new entries cache. The size of the initial excursion did not reproduce.

| P1 | Native | Native reversed | WASM | WASM reversed |
|---|---:|---:|---:|---:|
| agent-3x4 | +0.16% | -1.46% | -0.79% | +0.68% |
| agent-stream-3x4 | +2.34% | +1.14% | +0.02% | -0.08% |
| agent-8x12 | +0.81% | +0.33% | -1.33% | +0.32% |
| history-128 | +2.04% | -0.30% | +0.96% | +2.03% |
| history-4096 | +2.96% | -5.91% | +14.26% | +0.75% |
| schema-16 | +0.43% | -0.09% | +0.16% | +0.03% |
| schema-768 | +0.20% | +0.00% | +0.08% | -0.21% |
| team-3 | +0.48% | +0.60% | +0.56% | +1.51% |
| team-3-factory | +0.91% | +1.23% | -0.60% | +1.62% |
| program-4 | +0.38% | +1.46% | +2.02% | -1.46% |
| team-12 | +0.81% | +2.61% | -1.67% | -0.30% |

Formatting, both Clippy checks, 570 Rust tests across the three touched crates, boundaries, TypeScript and generated checks passed. The 30 focused files passed 368/368 on each backend. The forced-native suite had 7,800 passes, four skips, two timeouts and three declaration hash failures. Terminal recovery and nested tool results passed all 19 tests on rerun. The three inherited copilot-architecture hashes (agent, memory, tools) and public API differences in persistence-types.d.ts and agent.d.ts remain. All 200 core declarations are byte-identical to M3d. History integration touches session/history_view.rs and session/shared_history.rs to forward the ordered rows and journal snapshot. No ABI or allowlist changes.
