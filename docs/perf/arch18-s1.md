# Arch18 S1 · M4 terminal stream memory and admission

```
Target: 20 MiB SSE RSS ≤1.5× TS, linear ≤80 MiB and flat soak   Class: memory   Mechanism: immutable answer projections, one terminal literal and ordered event admission
Declared gain: ≥10% faster large stream, ten answer transfers reduced to one   Achieved: 48.7% native, 44.4% WASM vs Arch16 and one transfer   Attempt: 2   Stop-loss: no
Crossings/op before → after: native 1,284 → 1,284, WASM 1,284 → 1,284 (session methods through settlement)
Debt lines before → after: 11,748 → 11,794 provisional   Allowlist changes: none
Tests changed for D1 snapshot semantics: none
```

**Review finding.** Both release carriers beat TS peak RSS and completed all three previously sensitive buffer controls. The corrected build passed the paired +3% gate. Earlier agent-stream failures are retained below. No third implementation was tried.

## What changed

- The model assembler bounds growth of pending text with 256 KiB segments. An authoritative block supersedes those segments immediately. The common single-block answer is a projection into an immutable shared message. The round, public end events, result and history can retain the same message. Joined or rewritten text still requires owned storage. A later request can materialize deferred history. The closing checkpoint reserves the journal's known width.
- For a large attached terminal answer (≥64 KiB), Rust writes the escaped literal once, then emits references for identical complete string values. The formatter compares fragments as it serializes and excludes keys. The private ABI 918 envelope reserves an overflowing JSON number for references because engine numeric values are finite or null. The JS reviver restores the same primitive string before public delivery. A string containing the marker spelling is ordinary content. This optimization does not deduplicate arbitrary unrelated large fields.
- Admission charges each public event at its expanded, normalized JSON UTF-8 width, excluding array framing. Under pressure Rust computes the minimum cumulative reader progress for each event. The host forwards buffered counts, including unconsumed iterator entries. Rust returns writable ranges or the overflow record. Earlier events remain readable, and the result and iterator share the error. A constrained range needs additional streamWindow calls outside the session-method count above. Unconstrained packets need none.
- Shared changes include the additive executor path and session delivery plumbing, publication encoding, checkpoint capacity and overflow receipts. The TS source change is +50 raw lines (+46 code). The debt count uses measure-rust-share.mjs core code with an empty provisional allowlist because e433736b predates M0. No host modules were reclassified. The changelog records the requested D1 rule. S1 changes no public option capture.

## Large stream

Offline Arch16 fixture, 1,280 frames × 16 KiB and one authoritative end block. Three fresh processes per backend under a quiet grant. Median [min, max]. RSS is process high-water, not a sum of sampled heaps. The original Arch16 release timings are historical comparisons, separate from the adjacent-pair gate below.

| Metric | TS 65bdc1d | Native | WASM |
|---|---:|---:|---:|
| Time ms | 1,217 [1,209, 1,270] | 642 [632, 660] | 1,048 [1,003, 1,059] |
| Peak RSS MiB | 351.79 [351.30, 355.06] | 273.50 [273.21, 273.52] | 304.11 [301.54, 305.19] |
| Peak RSS / TS | 1.00 | 0.78 | 0.86 |
| Linear MiB | — | — | 1.81 → 62.19 in every trial |
| Arch16 time ms | 1,212.53 | 1,251.15 | 1,885.47 |
| Arch16 peak RSS MiB | 353 | 674 | 1,305 |

The Arch17 128 MiB trace now settles with 42,308,819 output bytes native and 42,308,817 WASM. The largest packets were 20,979,937 and 20,979,935 bytes, down from approximately 200 MiB when the answer occurred ten times. The WASM trace remained at 62.19 MiB through close. Each of 128, 140 and 141 MiB succeeded on all three backends. Arch17 previously observed Rust failures at 128 and 140 from a single eight-event admission costing 146,802,910 bytes.

A separate offline comparison matched all 32 TS traces on each carrier. Readers drained immediately, waited for settlement, or paused at text-end or text-delta. Caps were 1/4/6 events, or 100 events with 70k/280k/450k/900k/10M bytes. Checks included event sequence, authoritative text, result and iterator error codes and identity, and report status. The checked-in stream tests also cover escaped text, UTF-16 edge cases, the final history snapshot and a slow reader's accepted prefix.

## Paired P1

Release control e433736b and candidate in one process per backend. Three runs of 24 adjacent pairs, alternating first side, with the middle run reversing load order. Both outputs checked against TS. Times are medians in ms/op. Delta is the median of 72 individual percentage changes, with interquartile range. TS is a separate 24-round child.

| Workload | TS | Native control → S1 | Native Δ [IQR] | WASM control → S1 | WASM Δ [IQR] |
|---|---:|---:|---:|---:|---:|
| agent-3x4 | 16.312 | 3.437 → 3.644 | +1.65 [−8.92, 17.65] | 3.991 → 3.900 | +0.08 [−7.28, 10.52] |
| agent-stream-3x4 | 17.018 | 4.373 → 4.462 | +1.78 [−6.57, 9.47] | 4.670 → 4.690 | +1.57 [−8.60, 5.21] |
| team-3 | 12.767 | 3.170 → 3.226 | +0.65 [−4.45, 5.83] | 3.359 → 3.503 | +2.71 [−3.18, 10.63] |
| program-4 | 4.235 | 1.906 → 1.948 | +1.84 [−1.42, 4.85] | 2.280 → 2.310 | +1.62 [−5.61, 5.91] |

Attempt 1 calculated every event width eagerly. RSS was 275/303 MiB and linear 62.125 MiB, but paired stream time rose 7.22%/4.88%. Attempt 2 restores the conservative packet upper bound and keeps up to 64 KiB pending to recover individual charges at pressure. Before the overflow correction below, agent-stream still missed at +3.70% native and +3.60% WASM. We repeated the complete gate on the corrected release builds. The final stream ratios are 3.81× native and 3.63× WASM. The correctness fix affects overflow only and does not explain this timing variance. The earlier gate misses warrant monitoring. The three final stream runs had paired median changes of +2.6/+4.5/−0.7% native and +2.9/+2.1/−0.9% WASM.

## One-hour soak

The Arch16 smoke run completed in 3,600.003 seconds with 100,000 turns per persistent backend. Endpoints are MiB at turns 10,000 and 100,000. Slopes are least squares over the 91 post-GC samples in KiB per 1,000 turns.

| Backend | Heap | Heap slope | RSS | RSS slope | Linear | Linear slope |
|---|---:|---:|---:|---:|---:|---:|
| TS | 13.033 → 13.092 | +0.100 | 255.496 → 264.852 | +44.703 | — | — |
| Native | 13.127 → 13.132 | +1.210 | 243.340 → 246.590 | +30.513 | — | — |
| WASM | 15.193 → 15.888 | +1.164 | 274.098 → 275.301 | +5.858 | 1.875 → 1.875 | 0.000 |

Linear memory stayed flat. Both RSS slopes were below TS. The positive fitted heap slopes are small but nonzero. This is the steady small-turn smoke workload, separate from the single large SSE case.

## Verification and replay

| Check | Exit | Evidence |
|---|---:|---|
| Release native, core WASM, workspace, CLI | 0 | serial builds, two Cargo jobs maximum |
| Format, both strict Clippy checks, Rust boundaries | 0 | one compiler for Clippy |
| Touched crates | 0 | 562 passed, one ignored |
| TypeScript and generated types | 0 | 1,095 modules |
| Public API against 65bdc1d | 1 | existing team memory and board changes in persistence-types.d.ts and agent.d.ts. All 200 core declarations byte-identical to e433736b |
| Getter replay (informational) | 0 | both |
| Focused tests per backend | 0 | 262 passed, two skipped. Additional 43 passed in three files |
| One full native suite | 1 | 7,781 passed, four skipped, three failed. All three files passed on both backends after correction |

The full run exposed a duplicate observation cycle for a rejected oversized event in runtime-agent-handle. The error was CompletionOrder. A failed asynchronous admission now finishes at the same point as an immediate queue rejection, after observation and journal commit. The other two failures in observability-background-drain and runtime-session-lifecycle-hooks coincided with pauses of about 60 seconds. No second full suite was run.

Run the Arch16 coordinator with `node scripts/perf/arch16/run.mjs stress large` and `node scripts/perf/arch16/run.mjs smoke` separately. The measured large trials used the same exported large function in three fresh children per backend. With the accepted Arch17 scripts under a reviewer grant, run `node --expose-gc scripts/perf/arch17/stream.mjs wasm base 20 128` and repeat for the other caps and backends. For pairs, archive the control SDK under target/s1/control and run `P1_AGENT_ROUNDS=24 node --expose-gc scripts/perf/p1-agent-ab.mts --host-pair native target/s1/control before agent-3x4 agent-stream-3x4 team-3 program-4` under the same grant protocol. Repeat for WASM and reverse order on run two. The Arch17 window wrapper sets ARCH17_GRANTED for its child.
