# M3e-0b · History order and publication cost

The comparison is against **M3d c65042ca** on int32f. The rejected mechanism in [M3e-0](m3e0-history.md) held each encoded text packet and froze the only mutable prefix. Those choices penalized text admission and the first write following a read.

## Ownership

* Compact user text has 96 possible orders. Two event orders, 24 message permutations and two block orders fit in a u16. The ID and text token positions come from borrowed JSON slices even when escaped. The record owns the text, shares the ID with the index and stores the code instead of a packet. Snapshot writes the selected fields to a single buffer with serde escaping for the strings. The SDK creates the entry envelope in seq/event/surfaceOp order.
* Other detached rows still have M3d's **single** lazy encoded representation until typed promotion. The packet is the body itself here. There is no extra packet for order. Snapshot can still copy these validated rows directly. No raw packet fallback is retained alongside typed data.
* On promotion, restore and linked writes Rust compares the incoming row to its typed serialization. Identical objects need no metadata. Differences produce an interned tree of key sequences with sparse array indices. For optional fields that disappear on serialization, such as an explicit empty additionalContext or null, the tree retains the missing value. Interning lasts for one batch so arbitrary caller keys cannot grow a process-wide cache. Identical rows share an Arc, including across forks. Text promotion computes the tree once per permutation. Rewritten rows discard it and SDK rows retain their existing typed order.
* For mixed promotion the comparison constructs temporary JSON values. Typed reads with an order change also materialize a temporary value. The fast attached snapshot measures the unexpanded representation. It should not be used to estimate the cost of a later typed turn.
* The detached host retains a mutable array of immutable rows. A fresh entries() copies and freezes its references once per generation. Subsequent reads reuse that array. A successful append drops the cached reference without copying the prefix. Old public arrays remain frozen. This deliberately places the linear copy on the first reader, so a fresh read and a cache hit are measured separately.

## Protocol

Use the [M3e-0 commands](m3e0-history.md#reproduction) with the same M3d archive. All timing and crossing measurements ran under scripts/perf/arch17/window.py, one workload group at a time. Each paired set uses three runs of 24 alternating adjacent pairs, with host load orders before/after/before. The independent append repeat reverses all three orders on the same binaries. Absolute TS references are separate. Reported changes use medians of pairwise percentages, which can differ from ratios of the individual medians.

The cycle probe starts from 10k text rows, takes two consecutive entries() reads, appends one new unique user text row and checks both prefix lengths, freeze and new sequence outside the timing. After eight warmups take 24 pairs per run, three runs, alternating the measurement order. Each prefix grows by one per iteration. This is the same probe as M3e-0.
Run `node scripts/perf/m3-read-write.mjs "$lane" "$order" target/m3e0/control` in the same window as the independent append measurements.

## First attempt

The cached snapshot and compact text changes cut the combined read/read/append time by 32.1% native and 40.1% WASM against M3d. The first standalone append series passed. Reversing load order put native text 10k at +3.90% (individual runs −0.8%, +9.0%, +3.4%). WASM text was +2.06% then −1.69%, down from the reproducible +21.7% in M3e-0. Snapshot fell 62.51% / 54.78%. A fresh entries() rose 5.48% / 3.47%, although the cache hit was faster by 96.3% / 97.2%. P1 passed 21 of 22 comparisons, with WASM history-4096 at +7.54% (run medians +128.7%, +5.1%, +0.3%). That P1 fixture constructs its own input array.

For the second attempt I measured the plain graph capture loop alone, with a stub scalar mask in both arms. On the same ordinary inputs, checking for a getter before reading an own enumerable key instead of allocating its entire descriptor reduced text from 16.31 to 13.26 ms and mixed from 25.81 to 21.28 ms. The intrinsic clone handles getters, exotic objects, proxies and hosts without the optional Annex B lookup intrinsic. A separate copy probe after 10k writes measured frozen slice, spread, Array.from and concat at 27.0, 23.7, 27.6 and 25.2 µs respectively. Attempt two uses spread on the mutable prefix. Only the JS host changed between attempts.

## Final independent append checks

All twelve paired medians passed +3%. TS speedup for one native write missed Q on the first set (1.498×). Mixed native missed Q on the reversed set (1.471×). Both are still open. The first write is in µs, both loops in ms.

| Set | Workload | TS | Native M3d → new | Δ | TS/new | WASM M3d → new | Δ | TS/new |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| First | One | 13.859 | 10.251 → 9.250 | −4.44% | 1.498× | 12.014 → 11.365 | −3.22% | 1.219× |
| First | 10k text | 114.713 | 62.911 → 53.004 | −7.50% | 2.164× | 67.529 → 55.741 | −7.80% | 2.058× |
| First | 10k mixed | 150.753 | 114.116 → 100.391 | −10.28% | 1.502× | 149.570 → 147.231 | −5.56% | 1.024× |
| Reversed | One | 15.664 | 10.461 → 9.621 | −8.92% | 1.628× | 12.695 → 12.552 | −0.84% | 1.248× |
| Reversed | 10k text | 114.151 | 60.831 → 53.175 | −3.89% | 2.147× | 65.308 → 57.336 | −10.89% | 1.991× |
| Reversed | 10k mixed | 148.508 | 113.896 → 100.964 | −11.74% | 1.471× | 148.236 → 143.899 | −8.18% | 1.032× |

Text append had wide paired IQRs. Native first −23.37% to +11.66%, reversed −24.73% to +15.17%. WASM first −23.14% to +1.22%, reversed −23.42% to +2.50%. All twelve individual text run medians improved across the two carriers and orders.

## Read/read/write cycle

Times in µs. Repeated reads avoid a second copy and the next write is independent of prefix length. Both complete cycles beat M3d and TS. Fresh read time by itself still includes copying.

| Phase | TS | Native M3d → new | Δ | WASM M3d → new | Δ |
|---|---:|---:|---:|---:|---:|
| First read | 10.77 | 12.36 → 13.31 | +4.8% | 14.49 → 14.49 | +2.3% |
| Cached read | 9.71 | 11.19 → 0.39 | −96.6% | 13.34 → 0.33 | −97.7% |
| Write | 23.57 | 9.95 → 8.64 | +1.1% | 12.81 → 11.86 | −27.6% |
| Complete | 44.48 | 34.70 → 23.80 | −33.0% | 45.15 → 27.29 | −40.7% |

## Replay on attempt two

| Phase, ms | TS | Native M3d → new | Δ | WASM M3d → new | Δ |
|---|---:|---:|---:|---:|---:|
| Fresh entries | 0.0227 | 0.040 → 0.039 | -0.02% | 0.047 → 0.049 | -4.91% |
| Project | 1.8081 | 0.788 → 0.735 | -7.72% | 1.266 → 1.317 | -1.50% |
| Append through project | 132.5186 | 56.621 → 54.528 | -3.78% | 81.030 → 76.787 | -2.45% |
| Attach | 0.2619 | 0.198 → 0.202 | +1.60% | 0.266 → 0.279 | +1.41% |
| First surface | 2.5418 | 1.072 → 0.699 | -35.90% | 1.709 → 1.568 | -6.94% |
| Second surface | 2.3636 | 0.952 → 0.678 | -29.88% | 2.392 → 0.945 | -59.32% |
| Snapshot | 99.0264 | 83.629 → 31.765 | -62.12% | 90.463 → 35.294 | -60.34% |
| Attach through snapshot | 107.4856 | 86.541 → 33.932 | -60.91% | 95.217 → 37.779 | -59.20% |

The first-read gain in M3e-0 did **not** carry over. A fresh entries() is 0.575× / 0.461× TS, paired IQR −11.78 to +8.64% native and −21.29 to +25.26% WASM. The advantage is on cache hits. Project remains 2.461× / 1.372×. N-API stayed at 0, 4, 6 and 4 calls for entries, project, first attached surface and snapshot, respectively. All four WASM import counts stayed zero.

## Typed export diagnostic

A separate forced export of all 10k bodies regressed. Use `node scripts/perf/m3-history-typed.mjs "$lane" target/m3e0/control` under the same quiet wrapper. This captures the actual journal handle, then requests historyView with after 0 and surface false, and finally takes a snapshot. Two warmups and 24 alternating pairs per backend. The archived snapshot has the old key-order defect. The candidate hash after promotion was 1d66215c687e on both backends, identical to TS.

| Diagnostic, ms | Native M3d → new | WASM M3d → new |
|---|---:|---:|
| Append | 110.24 → 99.51 | 118.93 → 115.18 |
| Promote and export all bodies | 65.83 → 175.15 | 73.08 → 231.43 |
| Append through export | 175.87 → 275.93 | 193.28 → 348.24 |
| Snapshot after typed export | 10.51 → 42.49 | 15.17 → 49.59 |

The reusable diagnostic confirmed the full export regression at 65.55 → 172.07 ms native and 81.35 → 225.99 ms WASM. These costs are outside the unexpanded public replay case. Deriving the order by comparing two temporary value trees and then applying it through a third typed materialization adds work. The next design to investigate is capturing order directly during typed deserialization and emitting fields directly in the stored order. This slice stops after two attempts.

## P1

All 22 paired medians passed +3% with matching Arch16 digests. Native agent-stream was close at +2.98% (IQR −3.17 to +17.24%). The independent history-128 medians were 13.26 / 5.94 / 7.73 µs for TS/native/WASM, below the native S target. History-4096 was 4.252 / 0.171 / 0.134 ms.

| Workload | Native Δ | WASM Δ |
|---|---:|---:|
| agent-3x4 | +1.39% | -0.53% |
| agent-stream-3x4 | +2.98% | -1.05% |
| agent-8x12 | -1.85% | -1.61% |
| history-128 | +0.50% | +0.80% |
| history-4096 | -4.17% | -1.65% |
| schema-16 | -0.06% | +0.13% |
| schema-768 | -0.11% | +0.13% |
| team-3 | +1.88% | +1.93% |
| team-3-factory | +0.40% | +0.97% |
| program-4 | +2.61% | +2.58% |
| team-12 | +0.38% | +0.16% |

## Correctness and verification

Both carriers matched the TS one-turn fixture and the full 10k mixed SHA-256 prefixes for snapshot (1d66215c687e), entries and snapshot entries (9d606bc4d92f), and surface (14483a921519). The additional byte tests cover all 96 text permutations before and after promotion, empty result context, nested extensions, escaped strings, clone fallback and prefix stability. Rust verifies that the compact 10k text rows retain exactly 428,890 bytes of string capacity from 2,056,674 encoded input bytes, excluding the ID index and fixed metadata. It checks that all rows share a single order tree after promotion and the snapshot bytes do not change.

Formatting, workspace and wasm32 Clippy, 571 Rust tests, boundaries, TypeScript and generated checks passed. The 30 focused files passed 371 tests on each backend after rerunning timeout interruptions in history-audit and history. The forced native suite had 7,805 passes, four skips and the three inherited agent/memory/tools declaration hash failures. Public API still flags persistence-types.d.ts and agent.d.ts. All 200 core declarations match the M3d archive. Debt stayed at 11,388 lines, host shell 495 → 492. No ABI or allowlist changes.
