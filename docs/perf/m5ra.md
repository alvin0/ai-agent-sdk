# M5rb · Corrected history and registry audit

The control is accepted M3e (`f190e55a`). The private snapshot includes M3e because HEAD is still int32k (`cedf9524`). All deltas below exclude M3e.

## What ships

Only `agent/history/journal-indexes.ts` and `internal/rust-host/session-bindings.ts` join the allowlist. The other six files remain fully charged. The policy helpers created for M5ra were folded back into their original modules. No decisions moved into a generator.

Core ABI 921 exposes two Rust host replies. A configured compaction deadline receives its duration and formatted timeout reason. The JS timer aborts the user adapter with that reason. The first diagnostic request returns nine fixed messages. The host preserves the exception cause. Supplying text alone does not transfer ownership of exception classification.

| Charged file | Outstanding decisions |
|---|---|
| history-batch.ts | Sequence assignment, shape and mask eligibility, replay validation, error class |
| initial-history.ts | Sequence assignment, failure precedence and broad constructor fallback |
| history-host.ts | Limit type collapsing and error class |
| run-engine-registry.ts | NaN sentinel, error class, defaults and dispatch |
| agent/history/config.ts | Undefined JSON check and TypeError |
| history-images.ts | Image count, traversal and application of the replacement window |

A future admission change needs Rust-owned sequence and error-kind receipts, raw input type tags and an explicit unsupported result for the first compact write. The existing first-write constructor converts a declined capture to InvalidHistorySnapshot. Its catch-all can hide other binding faults. This remains a risk and is not classified as host plumbing.

### Byte accounting and image traversal

The first-row byte fallback is correct for the existing protocol. The first accepted write creates the handle, without a byte receipt. Every subsequent success returns the positive cumulative total from `Journal::capture` in `history_log/captured.rs`. A zero return transfers the rejected candidate separately without publishing it. Thus when hydrating a nonempty prefix with no byte receipt only row one has been accepted. Added exact-limit and one-byte-short tests after materializing both one and two compact rows.

Tool results bypass the generic event writer. `image_host/retention.rs::event_window` calls `historyRetainEventImages` for a tool receipt. I ran `retainLatestImagesInEvent` from 65bdc1d with a shared image under the message tool-result block and result.content, plus a different image in result.additionalContext. TS counts two logical images. Pruning one changes two serialized copies, saving 98 bytes with one 81-byte callback. Pruning both saves 151 bytes with callbacks for 81 and 85 bytes in order. The test compares the exact event JSON, counts, callback inputs and byte metrics on both carriers.

## Why session changes were cut

The full trial bound profiles by owner and options identity. The reversed repeat still missed +3% on five native and four WASM rows. The WASM probe wrapped each binding after 65 warmups and alternated M3e and trial for 64 operations each. Times are total microseconds in that binding per operation, rounded. This diagnostic is separate from the timing gate.

| Workload | Binding | Calls M3e → trial | µs M3e → trial |
|---|---|---:|---:|
| agent-8x12 | admitSessionEntry | 3 → 9 | 69 → 198 |
| agent-8x12 | sessionHost open + release | 0 → 2 | 0 → 47 |
| team-3-factory | admitSessionEntry | 7 → 7 | 81 → 81 |
| team-3-factory | sessionHost open + profile + release | 0 → 3 | 0 → 66 |
| agent-3x4 | admitSessionEntry | 3 → 4 | 70 → 89 |
| agent-3x4 | sessionHost open + release | 0 → 2 | 0 → 46 |

The delivered slice restores M3e session entry, invocation, leases, execution and their generated counterparts. The next design belongs with S-c. Bind configuration in the typed initializer receipt and rebind when the options owner changes. No repeated equality lookup.

## Paired gate

Each column is the median of 72 adjacent candidate/control wall ratios minus one. Three quiet-window runs of 24 pairs alternate starting side. The reversed repeat starts on the opposite side. Positive is slower. Every pair checks the Arch16 output digest. Only the last two columns describe M5rb. The interrupted M5ra measurement was discarded.

| Workload | Full N | Full W | Reverse N | Reverse W | Reduced N | Reduced W |
|---|---:|---:|---:|---:|---:|---:|
| agent-3x4 | +2.42% | +3.62% | +5.06% | +3.41% | -1.97% | -1.57% |
| agent-stream-3x4 | +2.69% | +1.92% | +4.44% | +2.53% | -0.27% | -3.64% |
| agent-8x12 | +0.67% | +4.36% | +4.14% | +4.50% | -1.95% | -1.39% |
| history-128 | +1.54% | +1.64% | -1.10% | +2.80% | +0.78% | +2.09% |
| history-4096 | +2.02% | -3.55% | -0.94% | -0.10% | +6.28% | -3.00% |
| schema-16 | +0.01% | +0.06% | -0.31% | -0.09% | +0.10% | +0.41% |
| schema-768 | -0.05% | +0.10% | -0.07% | -0.14% | -0.07% | +0.08% |
| team-3 | +3.32% | +6.50% | +4.36% | +4.75% | +0.41% | -0.53% |
| team-3-factory | +3.11% | +6.05% | +4.91% | +5.15% | -0.06% | -1.04% |
| program-4 | +1.58% | +0.72% | +2.08% | +0.06% | +0.81% | -0.33% |
| team-12 | +1.88% | +2.28% | +2.59% | +1.06% | -0.41% | -1.35% |

Use `P1_AGENT_ROUNDS=24 node --expose-gc scripts/perf/p1-agent-ab.mts --host-pair <native|wasm> <control> <before|after>` under `scripts/perf/arch17/window.py`. Control contains the M3e core dist, native addon and core WASM stage. For history bytes, compare `node scripts/perf/m3-history-bytes.mjs <typescript|native|wasm> --fixture` to `tests/unit/fixtures/history-mixed-65bdc1d.json` and run again without the flag for 10,000 rows.

## Verification

M5rb passed 21 of 22 first-run timing rows. Native history-4096 was +6.28% with round medians of +0.7%, +1.6% and +26.8%. All digests matched. Native and WASM release code is identical to the rebuilt M5ra carriers. Against M3e the replay edit substitutes Rust-sourced text on errors, leaving the successful replay logic intact.

- Rust generation matched 1,095 modules. Workspace Clippy with all targets and features and wasm32 Clippy passed with warnings denied. Core, native and WASM tests with all features passed 574 with one ignored.
- Cargo formatting, Rust boundaries, TypeScript no-emit and API parity against 65bdc1d passed. API comparison covered 32 packages and 232 recursive declaration pairs.
- Forced native and WASM each passed 533 tests across 103 files, two skipped. This includes compaction timeout, receipt context, byte limits and history session controls. Full suites remain with the reviewer.
- The mixed fixture matched byte for byte. The four 10,000-row history hashes matched between TS, native and WASM (`1d66215c`, `9d606bc4`, `14483a92`, `9d606bc4` prefixes).
- Debt 10,608 → 10,584 (−24). Core handwritten lines 11,627 → 11,640 (+13). Host lines 1,019 → 1,056 (+37), including journal-indexes (26), session-bindings (10), and one added compaction line. The handwritten diff replaces 14 lines with 27, with no whole-module deletion. Rust owns ten diagnostics. The original 500-line reduction is withdrawn. The informational Rust share is 95.63%.

The third native history-4096 process was consistently slower across its four six-pair blocks (candidate 188, 203, 185, 186 µs versus 153, 153, 150, 149 µs). The first two processes did not show that pattern. The cause is unresolved. A separate reversed repeat could not obtain a quiet window behind perf-wire. The 3×24 result above remains a failed timing row.

### M5rb follow-up on the unchanged 5cbbe41f tree

Native history-4096 alone versus M3e, quiet window, 24 adjacent pairs per process, after/before/after. The median paired delta was **−0.39%** (quartiles −3.00%, +3.67%). Round medians were +0.50%, −0.22% and −0.98%. Pooled wall medians were 131.16 µs control and 131.45 µs candidate. All three digests matched Arch16. The +26.8% round did not reproduce. No M5rb2 change.
