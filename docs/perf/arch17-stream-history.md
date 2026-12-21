# Arch17 · stream and history profiles

Offline at `4f6ac96f` against TS `65bdc1d`. This is an investigation of the [fixed Arch16 workloads](arch16-baseline.md), with no production changes.

**Findings.** A final publication repeats the 20 MiB answer ten times. A single eight-event admission explains the 128 MiB overflow. For history, the single-append gap is predominantly fixed host traffic. The first compaction then pays for restoring the complete log. See [live owners](#live-owners-at-the-allocation-peaks) for allocation sizes and [reproduction](#reproduction) for the offline commands.

## History

### Cost of a single append

Six fresh processes per backend in rotating order, 2,000 warmup writes into a throwaway log, explicit GC, then 10,000 synchronous public appends of the Arch16 user records. The points below are the median cost of the **last 500** writes at each length, in µs per write. Brackets show the range over processes. The plot uses about 2 µs per block.

```text
              1,000                          5,000                         10,000
TS      11.60 ██████                   20.06 ██████████              12.30 ██████
native  49.30 █████████████████████████ 48.55 ████████████████████████ 54.71 ███████████████████████████
WASM    41.64 █████████████████████    38.25 ███████████████████     39.55 ████████████████████
```

| Backend | 1k range | 5k range | 10k range | Cumulative mean at 1k / 5k / 10k |
|---|---:|---:|---:|---:|
| TS | 11.51–12.93 | 19.82–23.69 | 10.98–18.16 | 12.56 / 15.68 / 14.17 |
| native | 48.72–51.40 | 47.83–54.32 | 52.52–74.26 | 50.74 / 50.55 / 52.12 |
| WASM | 39.64–66.45 | 37.23–53.40 | 39.08–47.85 | 42.46 / 44.58 / 44.01 |

The Rust rows stay near a fixed cost over a decade of length. Both source inspection and the callback counts explain why. The first append can seed a detached history. After materialization, [append_batch](../../rust/core/src/js_glue/history_host/transaction.rs) reads count and limits, constructs a transaction, checks stored bytes and updates the index. The ordinary single-row path visits the new candidate, without replaying all prior messages. Exceptional validation rollback, images, retention and limit paths are outside this test.

* The native counter difference between 42 and two writes was (9,733 − 1,573) / 40 = **204 N-API calls per additional row**. WASM had **180 imports per write** in each of rows 3–1,000, 1,001–9,000 and 9,001–10,000. These count individual binding operations, including property reads.
* Each backend called readHistoryEvents, measureHistoryCandidate, cloneAndMeasureHistoryCandidate, usesNativeHistoryClone and historyTextReader once each per row in every such interval. [The candidate hooks](../../packages/core/src/internal/rust-host/history-batch.ts) measure both the source and structured clone. TS also detaches and validates the candidate. The additional transaction and per-field host traffic are specific to the hybrid implementation.
* Constructor medians were 95 / 164 / 189 µs per **log**, so lazy construction alone cannot recover hundreds of milliseconds.
* In seven WASM CPU-profile iterations, append self samples included structuredClone (12.2% in js_transferable and 2.2% in the wrapper), wasm-to-js (8.8%), the generated set import (7.0%), image retention function y (6.1%), call import (2.7%) and read_key (2.2%).

Native perf used user cycles with 8 KiB DWARF stacks, a monotonic clock and seven iterations. Within append, 59.3% of sampled cycles included history_host::transaction::append_batch and 52.5% included history::transactions::dispatch. Self samples were diffuse, including V8 property lookup (2.5%), _int_malloc (2.4%), malloc (2.2%), _int_free (2.0%), cached_key (1.8%) and Local::lookup (1.6%). Unknown leaf PCs were 3.1%. The first native capture used the default perf clock, which was offset from Node hrtime. Only the repeat with `-k mono` was used.

### Compaction and the ownership boundary

| Median ms, independent columns | TS | native | WASM |
|---|---:|---:|---:|
| 10k single appends | 141.74 | 521.16 | 440.08 |
| Same rows, one appendBatch | 129.65 | 125.11 | 124.51 |
| First manual compact | 203.75 | 260.43 | 312.55 |
| Before adapter entry | 182.05 | 245.96 | 293.77 |
| Scripted summary generator | 0.58 | 0.56 | 0.91 |
| After generator | 21.34 | 15.86 | 17.82 |

The cost shifts to **whole-log work at first attachment**. The adapter sees 10,001 messages and the resulting surface has two. The WASM profile attributes 46.6% inclusive to [sharedRunHistory](../../packages/core/src/internal/rust-host/run-history-handle.ts) (Ro), including 29.8% to RunHistoryHandle construction and 18.9% to HistoryLog::restore_entries inside that. The JSON safety check accounts for 12.7% inclusive. Another 17.5% runs under selectCompaction. Native perf similarly shows 26.3% in the RunHistoryHandle constructor, 19.3% in restore_entries and 17.3% in JsonSession::select_compaction. The top known native leaf is memmove at 4.9%. Inclusive parents and descendants overlap. On this fixture, the live public history is checked, serialized as a restored snapshot and read into a second representation before selecting the summary.

### Design and gain estimate

Maintain one Rust journal with the running byte count, retention metadata and validation index from creation through attachment. Give the JS facade an opaque handle and stable frozen public rows. Preserve synchronous observation and error order for user records, including source and detached measurements where observable. Feed a coarse typed candidate to one transaction, reuse the bulk admission implementation for ordinary records, and keep the existing observable path for custom objects. SDK-produced rows can be admitted directly by Rust. Publish the new row and index atomically before returning. Never delay a single append until the next call.

The actual bulk result estimates the opportunity. Synchronous singles have stronger visibility constraints. Recovering half of the measured single-to-bulk gap would save about **198 ms native and 158 ms WASM** per 10k. For compaction, attach the same journal by generation and project only the selected messages for the adapter. Removing even half of the WASM attachment fraction suggests about **73 ms** saved (312.55 × 0.466 / 2). The summary callback still requires public messages. Check detached snapshots, getter traces, failure rollback, mutation between appends, image policies and shared-history identity before timing.

## The terminal stream burst

Use the same 1,280 × 16 KiB ASCII deltas as Arch16, a matching authoritative block-end, and a fast for-await reader. Only the public event cap varies. Each process checks the emitted delta contents and final length on success. Public widths are from a separate replay so the extra stringify pass does not inflate release RSS.

| Release stage, MiB | TS RSS | native RSS | WASM RSS | WASM linear |
|---|---:|---:|---:|---:|
| Before session.stream | 96.89 | 105.18 | 124.69 | 1.81 |
| Deltas sent, before block-end | 164.77 | 172.68 | 217.52 | 66.31 |
| Block-end accepted | 205.79 | 233.07 | 275.09 | 86.38 |
| Result settled | 269.73 | 655.52 | 1,107.06 | 1,026.88 |
| Process high-water | 349.66 | 674.02 | 1,307.02 | 1,026.88 |

WASM linear samples after 320, 640 and 960 public deltas were 18.19, 34.25 and 34.25 MiB. The jump from 86.38 to 1,026.88 occurs inside the last resume, before delivery of text-end. It persists through close. The delta-only control still reached 1,026.88 MiB and the final-block-only control reached 1,022.56 MiB with **zero SSE parsing**. Native peak RSS in these controls was 614.95 and 631.52 MiB respectively. This localizes the dominant multiplier to completion.

### Why 128 MiB fails

Both carriers delivered all 1,280 deltas, then failed before text-end at 128 MiB. TS completed. At 512 MiB all completed. In the successful run, both carriers made 1,284 engine calls through settlement. Aggregate string traffic was about 40.27 MiB in and 220.35 MiB out. The **last call alone** returned 209,720,815 ASCII bytes native and 209,720,814 WASM. The small metadata fields vary per replay.

| Owner in the last parsed packet | 20 MiB fields | Body MiB |
|---|---:|---:|
| text-end.text | 1 | 20 |
| Two span-end.output.text | 2 | 40 |
| assistant-message.message.content[0].text and assistant-text.text | 2 | 40 |
| turn-end.outcome.text and agent-end.outcome.text | 2 | 40 |
| response.text, response.outcome.text and response.message.content[0].text | 3 | 60 |

The first seven fields and one small step-end form the event burst. **Only these events count against the event limit.** The other three fields survive even in the failed packet (60 MiB). TS pushes the same seven large events one at a time. At each push its previous queued balance was zero. Individual charges ranged from 20,971,699 to 20,971,966 bytes. [EventQueue](../../rust/core/src/run_engine/event_queue.rs) uses normalized JSON widths excluding the enclosing array and separators. For this ASCII text one 'z' costs one byte everywhere. The different unit of admission and opportunity to drain explain the discrepancy.

The 140 and 141 MiB controls bracket the charge. Both Rust backends failed at 140 and completed at 141. TS completed at both. The native allocator build logged **prior 0, incoming 146,802,919, charged 146,802,910, events 8, attached true** in both runs. The nine bytes removed are two brackets and seven commas. A single push exceeds 134,217,728 even with no backlog. Queue admission fails before a fast reader can acknowledge any part of that batch.

### Live owners at the allocation peaks

These are complementary snapshots of two successive peaks. Capacities are requested allocation sizes, including unused space. Physical RSS also depends on pages touched, allocator reuse, garbage awaiting collection, runtime code and process overhead. Adding the Rust and JS columns across stages would double-count memory.

| Owner, MiB | TS | native | WASM |
|---|---:|---:|---:|
| Before block-end, pending text | 20 in five 4 MiB rope leaves | 32 capacity for 20 | 32 capacity for 20 |
| Additional complete block on receipt | adapter supplies 20 logical | 20 | 20 |
| **At Rust serialization peak** | | | |
| Decoded final content block (decode_chunk) | — | 20 | 20 |
| Round::message_text projection | — | 20 | 20 |
| text_ends event body | — | 20 | 20 |
| record_assistant history copy | — | 20 | 20 |
| emit_assistant rendered text | — | 20 | 20 |
| StreamDelivery::send, encoded queue, 140 MiB used | — | 160 | 160 |
| Publication::protected_json, 200 MiB used | — | 400 | 400 |
| SSE decoder packets transferred to typed arrays | — | 20.31 | 0 |
| Other requested capacity in carrier | — | 0.26 | 0.03 |
| **Carrier high-water** | — | **680.59** | **660.04** |
| **At JS terminal encoding or parse** | | | |
| Input to JSON.parse on JS side | — | 200 | 200 |
| Parsed event fields | — | 140 | 140 |
| Parsed response fields | — | 60 | 60 |
| TS agent-end stringify input bodies, shared across objects | 40 | — | — |
| TS single agent-end stringify output | 20 | — | — |
| Rust large text bodies remaining after return | — | 40 | 40 |

Native has one additional owner. All 1,280 allocations of 16,634–16,637 bytes have the same [SseDecoder::read_packet](../../rust/core/src/http/decoder.rs) reserve_exact stack. [push_sse_chunk](../../rust/native/src/js_glue/bytes.rs) transfers the Vec to Node as a Uint8Array. The 20.31 MiB remains allocated at the close marker and is freed before the trace ends. This measures a delay in returning external storage. It does not prove 1,280 JS views are still reachable. WASM has no such outstanding blocks at the peak. TS has no large retained parser buffer in the beforeBlock heap snapshot.

The pending accumulator is gone by serialization. [record_assistant](../../rust/core/src/run_engine/turn.rs) clones into run history but shares the immutable journal message with the event and response. No 1,280-row journal of deltas is needed to explain the joint peak. The five large allocations and the two buffer stacks match across the native backtraces and WASM names. At closedCheckpoint both remaining 20 MiB bodies are released.

The doubling is visible in [protected_json](../../rust/core/src/run_engine/session/publication.rs). The code serializes the response, removes the closing brace, inserts the event key, appends the whole separately encoded array, then pushes a single closing brace. WASM traces show event capacity growing 20 → 40 → 80 → 160 MiB. The publication grows to 200.00536 MiB for the append and **400.01072 MiB for the brace**. The latter two allocations take linear memory from 426.75 to 626.81 to 1,026.88 MiB. The old region is needed during relocation. Freed pages remain reusable inside the module. The last large free in closedCheckpoint leaves just 18,557 requested bytes on the WASM counter. This explains the gap between retained linear capacity and live history.

Separate V8 snapshots immediately after parsing show one large input string and ten independent 20,971,536-byte strings with text edges into the response and event objects. At agent-end the input is gone but the ten strings still exist. WASM backing storage appears in the snapshot as external storage and is already included in linear memory. Before block-end no large SSE parse string survives on either Rust backend. Only seven strings of any kind in the 16,384–16,499 byte band remain on each JS heap, including runtime source. TS keeps its five rope leaves before block-end. Its agent-end snapshot shows two 20 MiB strings, for outcome and message content. Snapshots during assistant-message and agent-end stringify each add one 20 MiB encoded event. A snapshot forces GC, so these live objects are a lower bound on process memory during a transient spike.

### Design and gain estimate

Assemble deltas in one Rust-owned body, adopt authoritative block-end content when supplied and release superseded storage immediately. Share the final immutable body across history, trace, projection and public event descriptors. Retain one generation-scoped handle through consumption, cancellation or checkpoint. Emit a typed terminal batch with one string per distinct body and ordered references. Materialize the JS string once, preserving separate public object identities, key order, freezing and error behavior. Release acknowledged descriptors promptly. Preserve different text after sanitization or filtering, and avoid interning arbitrary user strings globally.

For native SSE, release consumed packet storage explicitly at the owned decode boundary or use bounded scratch storage when no view can escape. Never reuse a buffer still visible to a caller. This targets an additional 20.31 MiB in this fixture.

Account for logical public bytes **per event**, regardless of deduplication. Pace delivery so an attached reader can take events between admissions as in TS. Keep enforcing the backlog cap for a slow reader and reject a single oversize event. Changing only physical storage would leave the 128 MiB discrepancy intact. Test stalled and eager readers, no reader, early return, cancellation, lone surrogates, differing final content and exact limit edges.

For this one-body case the terminal packet should fall from 200 to roughly **20 MiB**. Parsing a single 20 MiB field would remove about **360 MiB** from the joint JS input and parsed text peak. With one 20 MiB body, a right-sized 20 MiB output and metadata-only event queue, the terminal Rust payload budget would be roughly **40 MiB** against 660 MiB today. Earlier receipt and checkpoint stages can then dominate. RSS reductions require a separate replay. Reserving the closing byte alone would prevent the last 400 MiB allocation but leave the duplicate event and response payloads.

## Reproduction

Linux x86-64, same prebuilt TS tree at `/tmp/sdk-baseline-65bdc1d`, Node and binding tools as Arch16, with perf, addr2line and the lane's napi-count on PATH. Start in the worktree root. Use an empty target/a17. All measurements ran serially under reviewer grants. The commands consolidate the probes by carrier. The original second slot included the corrected monotonic perf capture, and a third short slot added threshold checks and native delta stacks. No companion build or live provider is needed.

```bash
export PATH=/tmp/claude-0/s/208457560084/scratchpad/bin:$HOME/.cargo/bin:$PATH CARGO_BUILD_JOBS=3
export CARGO_TARGET_DIR="$PWD/target" CARGO_INCREMENTAL=0
s=scripts/perf/arch17
df -h / && node scripts/build-rust-artifacts.mts --native-only
df -h / && node scripts/build-rust-artifacts.mts --wasm-only core
df -h / && pnpm workspace:build --concurrency=2
df -h / && pnpm build:cli
python3 "$s/window.py" bash "$s/capture.sh" release
bash "$s/build.sh"
python3 "$s/window.py" bash "$s/capture.sh" allocations
python3 "$s/owners.py" native wasm >target/a17/owners.txt
perf script --no-inline -i target/a17/h.data -F time,period,ip,sym,dso
```

The quiet coordinator creates the request exclusively, waits for a grant and kills the process group on grant loss or after 830 seconds. Set ARCH16_QUIET_DIR to the reviewer coordination directory when relocating. The build script generates disposable Rust source copies in target/a17/profile and uses separate cargo profiles. The allocator delegates to System, counts requested sizes across alloc, zeroed alloc, realloc and free, and records changes involving blocks of at least 8 KiB. Peaks are sampled at those records. Native writes binary records to fd 3. The module logs sizes and captures stacks through a profiling-only import. Keep the matching addon and maps together for symbolization. Instrumented builds supply attribution only. Release runs supply RSS and timings.

* Stream JSONL memory fields in bytes are RSS, heap used, external, array buffers, linear memory and maximum RSS. Use .base for stage samples and .512 for packet paths. In V8 heap snapshots group strings by shallow size and follow inbound text and content edges. Look for 20,971,536-byte one-byte strings and the approximately 200 MiB input at parse1.
* The .timing points are length, cumulative µs/append and trailing 500 µs/append. The .times intervals are monotonic microseconds. For perf, select timestamps × 1e6 in each interval and weight by period. For history.cpuprofile, accumulate timeDeltas from startTime and weight matching samples by their deltas. Count the first frame for self and distinct frames on the path for inclusive. CPU-profile percentages include runtime and GC in the denominator. Hooks and counter runs are separate from timing.
