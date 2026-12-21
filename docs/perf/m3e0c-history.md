# M3e-0c · Ordered typed history

## Where the time went

[M3e-0b](m3e0b-history.md) made detached reads fast but an attached turn could promote every retained row. Promotion decoded the event, parsed the same row into a JSON tree and converted the typed row into another tree for comparison. Subsequent exports rebuilt a tree to replay key order. On 10,000 mixed rows this took 175.15 ms native and 231.43 ms WASM to promote and export, then 42.49 and 49.59 ms per typed snapshot.

## Ownership

* Rust reads each caller object with a serde map visitor. The event discriminator can come last. The visitor stages the typed fields, checks membership against the selected variant and records field order in the same pass. Only invalid input goes back through the previous wire decoder for its diagnostics.
* Each batch interns layouts by their field sequences. Closed records store field identifiers. Open messages record the two positions of role and content, and blocks record the position of type only when it is nonzero. Usage counters interleave declared fields with extension slots. Arbitrary extension objects already live in insertion-ordered maps and stay there. The shape records explicit nulls and empty lists through field presence. A normalized tool failure alias retains the caller's original spelling and argument.
* The ordered writer streams fields from those structs and maps to the serializer. The full export reserves space using the admitted byte count. Restore validates typed message and block references directly. There is no second row tree or serialized packet retained alongside the typed row. SDK rows and rewritten rows still use the derived fixed order.
* Compact text still keeps its 16-bit permutation until promotion. Detached mixed entries still use the single lazy representation. The frozen public array cache and write invalidation are unchanged. The only change in the session driver is in `session/history_view.rs`, where both write paths call the journal decoder and full exports use the reserved writer.

## Reproduction

Use the same archived **M3d c65042ca** control and commands as [M3e-0b](m3e0b-history.md#protocol). The typed diagnostic times the first full history view and the next snapshot separately. Each candidate packet must hash to the caller-order reference. The historical control has its own stable hash because it predates the D1 fix. Run in a granted window from the worktree root.

```sh
python3 scripts/perf/arch17/window.py bash -ec '
for i in 1 2 3; do
  for b in native wasm; do
    node scripts/perf/m3-history-typed.mjs "$b" target/m3e0/control "$((i==2))" >"target/$b.$i.typed"
  done
done'
```

Each set uses 24 adjacent alternating pairs in each of three processes per backend. Tables give separate medians and the median of 72 within-pair percentage changes. The +3% ceiling applies to the paired change. The independent append repeat reverses all three load orders.

## Typed path

The first build used the new typed visitor and ordered serde maps throughout. Promotion with export passed at −8.47% native and −4.89% WASM, but the subsequent snapshot failed at +6.67% and +11.58%. The final build shares the typed event walk between serde and a full-log writer. For ordinary appends with the SDK envelope the writer emits static field names and punctuation directly. Dynamic keys and values always use serde escaping. Restored caller envelopes, replacement operations and incremental views use the generic ordered serializer. The measured full path starts with individually appended rows, so these numbers do not estimate a separately restored checkpoint.

| 10k mixed, ms | M3d → native | Paired Δ (IQR) | M3d → WASM | Paired Δ (IQR) |
|---|---:|---:|---:|---:|
| Append in typed probe | 113.25 → 100.06 | −11.50% (−18.10, +2.75) | 122.81 → 126.57 | +2.28% (−1.53, +7.17) |
| Promote and export | 65.51 → 58.78 | −10.04% (−12.73, −7.32) | 76.52 → 73.25 | −0.55% (−13.23, +17.16) |
| Append through export | 180.08 → 161.62 | −10.71% (−15.72, −2.43) | 197.76 → 200.78 | +0.50% (−4.18, +9.72) |
| Next typed snapshot | 10.50 → 10.17 | −3.21% (−5.55, −0.36) | 16.55 → 15.72 | −9.40% (−18.32, +10.37) |

Promotion run medians were −10.27%, −10.09%, −9.75% native and +1.94%, −2.33%, −7.10% WASM. Snapshot run medians were −2.77%, −3.30%, −3.49% native and −11.66%, −13.44%, +1.93% WASM. The WASM promotion data support passing the paired threshold but give little evidence of a speedup against M3d. Against the earlier M3e-0b medians, promotion fell 66.4% / 68.3% and snapshot fell 76.1% / 68.3% respectively. Those are historical comparisons.

The 65bdc1d fixture matches byte for byte on both carriers. The 10k local snapshot SHA-256 is `1d66215c687e14930cc340ace9dbc57d5159d67232c319f4f5bc775dff8944db` on all three, and each post-promotion candidate packet matches it too. Entries and snapshot entries match `9d606bc4d92f…`, surface matches `14483a921519…`. The M3d typed control still emits `d9216174e00e…`. The 96 text permutations and mixed, replacement and restored cases passed on each backend.

## Append checks

Independent paired changes versus M3d and absolute speed relative to 65bdc1d. The first write is in µs. Both 10k workloads are in ms.

| Set | Workload | TS | Native M3d → current | Δ | TS/current | WASM M3d → current | Δ | TS/current |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| First | One | 14.092 | 10.670 → 9.344 | −5.57% | 1.508× | 11.817 → 10.982 | −5.14% | 1.283× |
| First | Text | 116.389 | 61.648 → 51.451 | −8.55% | 2.262× | 64.875 → 56.149 | −7.74% | 2.073× |
| First | Mixed | 148.618 | 115.164 → 104.154 | −12.45% | 1.427× | 146.016 → 147.898 | −1.80% | 1.005× |
| Reversed | One | 14.293 | 10.530 → 9.136 | −8.90% | 1.565× | 11.958 → 11.579 | −1.49% | 1.234× |
| Reversed | Text | 112.614 | 61.629 → 51.997 | −11.83% | 2.166× | 67.094 → 55.975 | −10.05% | 2.012× |
| Reversed | Mixed | 150.157 | 113.916 → 103.639 | −12.71% | 1.449× | 149.298 → 141.034 | −4.87% | 1.065× |

All 12 comparisons pass. Native mixed append misses Q in both sets. The compact text record and its retained body are unchanged from M3e-0b.

## Public reads

| 10k replay, ms | Native M3d → current | Δ | TS/current | WASM M3d → current | Δ | TS/current |
|---|---:|---:|---:|---:|---:|---:|
| Text entries | 0.040 → 0.039 | +0.25% | 0.523× | 0.049 → 0.047 | −5.66% | 0.439× |
| Text project | 0.765 → 0.714 | −3.46% | 2.542× | 1.550 → 1.536 | +3.02% | 1.182× |
| Mixed attach | 0.197 → 0.204 | +2.22% | 1.349× | 0.269 → 0.262 | −1.40% | 1.050× |
| First surface | 1.075 → 0.714 | −35.80% | 3.464× | 1.670 → 1.571 | −7.53% | 1.573× |
| Second surface | 0.932 → 0.666 | −31.60% | 3.316× | 2.036 → 0.899 | −54.46% | 2.455× |
| Attached snapshot | 84.548 → 31.465 | −62.55% | 3.083× | 84.874 → 34.661 | −59.32% | 2.798× |
| Attach through snapshot | 87.460 → 33.285 | −61.46% | 3.145× | 88.524 → 37.207 | −57.90% | 2.814× |

The first text read on a fresh history still misses S on both carriers. Native projection still misses 3×. The attached reads reuse the retained prefix before the turn drives the engine. The typed diagnostic above forces promotion separately.

| Read/read/write, µs | TS | Native M3d → current | Δ | WASM M3d → current | Δ |
|---|---:|---:|---:|---:|---:|
| First read after write | 10.875 | 12.210 → 12.385 | +5.2% | 13.835 → 14.140 | +3.7% |
| Second read | 10.005 | 11.055 → 0.340 | −96.9% | 12.005 → 0.280 | −97.7% |
| Append | 22.215 | 8.440 → 8.700 | +1.5% | 11.655 → 9.340 | −22.9% |
| Complete cycle | 44.175 | 32.025 → 22.120 | −31.6% | 38.940 → 24.490 | −41.1% |

The reversed cycle kept the complete paired improvements (−25.9% native, −42.1% WASM). Native went from 33.775 to 26.280 µs. WASM went from 91.715 to 54.065 µs, slower than the separate TS reference of 43.501 µs in this repeat. The first post-write read remained higher by 5.2% / 4.3%. The append subinterval measured +23.3% / +2.7% in the repeat. Both the initial and reversed cycle results include the fresh copy once, then the cached read. This is the cost of retaining independent frozen arrays across appends. M3e-0c makes no change to the M3e-0b host cache or compact append implementation. Counted N-API calls for entries, projection, first attached surface and snapshot stayed at 0, 4, 6 and 4 respectively. WASM imports stayed at zero for each.

WASM text projection measured +3.02% in the first set (IQR −25.65% to +28.84%). Reversing all three load orders gave 1.649 → 1.549 ms, −4.04% (IQR −23.22% to +29.94%). Both sets call the existing public projection function on a frozen entries array.

## P1

Paired changes versus M3d. All three runs on each backend matched the 11 fixed digests.

| Workload | Native | WASM |
|---|---:|---:|
| agent-3x4 | +1.61% | +0.73% |
| agent-stream-3x4 | +1.17% | −0.28% |
| agent-8x12 | +2.59% | −0.84% |
| history-128 | +2.18% | +1.08% |
| history-4096 | −3.20% | +7.20% |
| schema-16 | +0.46% | +0.09% |
| schema-768 | −0.13% | +0.03% |
| team-3 | +1.42% | +0.77% |
| team-3-factory | +0.90% | +0.81% |
| program-4 | +0.88% | +2.27% |
| team-12 | −0.03% | −0.61% |

The separate history-128 medians were 13.518 / 6.655 / 7.644 µs (TS / native / WASM). Native misses S at 2.03×. History-4096 medians were 4.171 / 0.153 / 0.132 ms. Both workloads measure `projectHistorySurface(entries)` on a constructed array with replacement entries. They bypass the changed journal codec. The WASM history-4096 paired median exceeded the ceiling, with run medians of +1.5%, −3.6% and +20.4%.

The affected row alone was repeated with reversed load order (after/before/after), 3 × 24 pairs under a new quiet grant. WASM history-4096 measured 0.113 → 0.106 ms, −3.77% (IQR −11.84% to +2.88%, run medians −3.02%, +0.77%, −10.51%). All three digests matched. The initial suite therefore passed 21/22. Its one miss did not reproduce. No binary or code change intervened.

## Verification

* Passed formatting, workspace and wasm32 Clippy with warnings denied, Rust boundaries, TypeScript, generated types and 573 tests in the three touched Rust crates (one ignored). The first new Rust test exposed the old internally tagged decoder's inability to buffer decimal f64 fields with arbitrary precision enabled. The test compares typed fields against that decoder with integral token estimates, then checks the original fractional estimates byte-for-byte with both ordered writers.
* The focused suite passed 371 tests per backend. One full forced-native run gave 7,805 passes, four skips and three failures in `copilot-architecture.spec.ts` (agent, memory and tools declaration hashes). The public API comparison still flags team declarations in `agent/memory/persistence-types.d.ts` and `agent.d.ts`. All 200 core declarations are byte-identical to the M3d archive. No declaration baseline was changed.
* Core debt remained 11,388 with 492 host-shell code lines. No production TypeScript, ABI, allowlist or getter-order test changes since M3e-0b. The diagnostic adds a reversed load-order argument to `m3-history-typed.mjs`. No compaction implementation changes.
