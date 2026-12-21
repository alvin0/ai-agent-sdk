# M3e compaction of an attached history

Parent `cedf9524` (int32k). Timing and crossing probes ran offline in granted
windows. All times below are elapsed milliseconds. The target workload uses
the Arch16 10,000 text entries, projects them before opening the session,
then measures only `await session.compact()`. Each result was completed
with two remaining surface rows.

## Where the crossings came from

On the sixth instrumented parent WASM run the selector returned a 1,566,555
character packet. Imports advanced from 355 at selection to 82,445 by the
first summary receipt. The gap included 46 ms after selection. Rust had
already projected the messages to bounded, provider-neutral text and tool
blocks. Generic adapter dispatch still inspected every row for input
modalities and replay metadata. The corresponding native gap was 46 ms.
There was a second cost before selection. Admission promoted the journal and
populated a second turn transcript even for a manual maintenance operation
(27 ms native, 16 ms WASM in the same diagnostic runs, including promotion).

Manual admission now borrows the Rust journal and defers transcript creation
until a regular operation needs it. Active turns still reconcile at each
affected receipt. Selection uses the actual prefix length produced by the
retention and tool-pairing plan. Rust builds the bounded replay, computes
its serialized width, admits the prepared request with the host envelope,
and commits the replacement and accounting. The host sends an empty array
in the envelope. Rust subtracts its two bytes and adds the measured array
width. No second JS encoding of the replay is needed.

The only replay identity retained in JS is weak. The host registers the
prepared request and the deep-frozen array returned by Rust in a WeakMap.
Rust looks up the prepared request before reading messages and checks the
array after middleware. Replacing either restores general projection. Explicit
modality policies still go through input policy validation. The API surface
keeps ordinary messages, one model stream and existing callback lifetimes.
There is no new persistence call or per-row store callback. This fixture
uses in-memory history and has no external memory-store callbacks.

## Measurements

| Lane | TS | Parent | Candidate | TS / candidate | Median paired change | Paired IQR | Run medians |
|---|---:|---:|---:|---:|---:|---:|---|
| Native | 153.08 | 143.41 | 73.11 | 2.094× | −48.89% | −54.75 to −38.86% | −48.0, −48.2, −49.7% |
| WASM | 153.08 | 131.80 | 97.83 | 1.565× | −27.20% | −34.91 to −22.55% | −27.7, −27.2, −25.6% |

Both meet Q. WASM missed the alternative 40% relative reduction. TS is
the median of 24 samples after two warmups. Each Rust column is a median
of 72 samples. Changes are medians of adjacent ratios.

| Scope | M0 | int32k | M3e | Change from M0 |
|---|---:|---:|---:|---:|
| N-API calls | 123,175 | 123,210 | 3,056 | −97.52% |
| WASM imports | 82,587 | 82,579 | 2,490 | −96.98% |

Counts cover the compact call only, using N-API uprobes enabled via perf
control FIFOs and equivalent import wrappers switched on around the await.
A 100-entry control also used exactly 3,056 calls and 2,490 imports. The
counters measure binding primitives. At the API level one summarizer stream
ran per successful admission. There are still fixed port calls for policy
admission, availability, routing, selection, the prepared envelope, stream
receipts and the terminal report. The selector publishes the replay in one
packet. A user hook or estimator can require a further receipt. Stream
batches depend on the response size.

## Compatibility and accounting

The recorded fixture comes from TS 65bdc1d. It compares the ordered JSON
of the request, result, snapshot, entries and surface after compaction.
Only fresh IDs and timestamps are normalized. Repeated checkpoint IDs
must have the same replacement. The test found two ordering differences
while developing this slice. The request now puts messages before system
and the checkpoint message starts with source and content. The independent
10,000-row mixed snapshot digest remains
`1d66215c687e14930cc340ace9dbc57d5159d67232c319f4f5bc775dff8944db`.

The port dispatches one custom provider stream, omits the file-backed
image from the request, retains the source journal, and can continue a
turn on the replacement. Other controls cover pruning, an abort between
summary chunks, redaction in the abort report and a UTF-8 request at and
one byte over its limit. The old getter assertion in
`run-admission-plans.spec.ts` referenced a removed summary routing helper.
`compaction-owned.spec.ts` checks the selected provider and callback count.

The debt counter changes from 10,893 to 10,608. Handwritten core lines
increase from 11,611 to 11,627. The compaction module moved from 285 debt
lines to 298 host lines after Rust took ownership of routing, request
shape, byte-limit enforcement, report selection and failure classification.
The host retains the closures, signal, timeout, lifecycle, observer and
model iterator. The additional weak identity association adds three host
code lines. Core ABI 920 distinguishes the new receipts and request fields
from 919.

The one full forced-native run on the first build had 7,824 passes,
four skips, two failures and a worker startup timeout. Its first proof
looked up every messages array, adding a getter read on ordinary dispatch.
The final request-keyed proof preserves the original getter test. A privacy
test also flagged a short fixture substring, now replaced by an unambiguous
marker. The two failures and timed-out user input file passed on native and
WASM in the expanded 321-test run. The full suite was not repeated.
The earlier array-only proof measured 2.127× and 1.660× and passed all 22 P1
rows. All tables here use the rebuilt request-keyed proof.

## P1 controls

Median candidate / parent deltas across three sets of 24 adjacent pairs.
Every digest matched `scripts/perf/arch16/outputs.json`.

| Workload | Native | WASM |
|---|---:|---:|
| agent-3x4 | −1.54% | +1.78% |
| agent-stream-3x4 | +2.17% | +0.23% |
| agent-8x12 | +0.29% | +0.14% |
| history-128 | +1.23% | +0.29% |
| history-4096 | +5.65% | +2.37% |
| schema-16 | +0.14% | +0.15% |
| schema-768 | −0.09% | −0.31% |
| team-3 | +0.39% | +0.83% |
| team-3-factory | +0.15% | +0.88% |
| program-4 | +0.83% | −0.43% |
| team-12 | +0.49% | +0.33% |

The first final-build gate passed 21/22 comparisons. Native history-4096
exceeded the +3% ceiling. Its run medians were +18.1%, +1.2% and +1.4%.
The candidate was slower in 21, 12 and 12 pairs respectively. This benchmark
projects standalone entries without opening a session or invoking model
dispatch. The first run remains unexplained. A reversed repeat with
the same 3 × 24 design passed all eight controls.

| Workload | Repeat native | Repeat WASM | Pooled native | Pooled WASM |
|---|---:|---:|---:|---:|
| history-4096 | +0.45% | +1.69% | +2.68% | +2.02% |
| history-128 | +0.13% | −1.25% | +0.53% | −0.21% |
| agent-3x4 | +1.45% | +0.59% | −0.40% | +1.25% |
| agent-stream-3x4 | +1.02% | +2.25% | +1.79% | +1.16% |

For the repeat use the P1 command below with order `after before after`
and append `history-4096 history-128 agent-3x4 agent-stream-3x4` to its
arguments. Pooled figures give all 144 pairs equal weight.

## Reproduction

Archive the parent core dist at `target/m3e/control/packages/core/dist`
with matching `sdk.node` and `sdk-wasm/` at the control root. Build the
candidate native and core WASM carriers plus workspace JS. Run the following
from the worktree. Use a separate window for each group if needed.

```sh
python3 scripts/perf/arch17/window.py node scripts/perf/m3-compaction.mjs typescript
for order in 0 1 0; do
  for lane in native wasm; do
    python3 scripts/perf/arch17/window.py node scripts/perf/m3-compaction.mjs "$lane" target/m3e/control "$order"
  done
done
for order in before after before; do
  for lane in native wasm; do
    P1_AGENT_ROUNDS=24 python3 scripts/perf/arch17/window.py node --expose-gc scripts/perf/p1-agent-ab.mts --host-pair "$lane" target/m3e/control "$order"
  done
done
```
