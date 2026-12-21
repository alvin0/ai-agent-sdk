# C7 · Rust turn costs

Control e25a89b5 (int28c), ABI 916. Offline P1 workloads only. A program op includes one turn, two model rounds and four child calls. A stream op includes three turns, six rounds and twelve tool results.

## Finding

With a request byte limit, admission measured every message on every round, including an unchanged prefix already delivered to the adapter. Over a growing conversation that is quadratic byte measurement. It is separate from the retained JS projection introduced in C5. A second cost is duplication of generated message bodies. The assistant already used a shared journal/event body but the transcript still deep-cloned it. Each tool result had a separate event and journal copy and its projected message was duplicated again.

The 1 / 64 / 256 row program sweep added 150 ASCII characters per extra user row. The first catalog capture requested 13.8 / 88.3 / 284.9 kB, the second 13.6 / 24.5 / 24.5 kB. Start allocated 75 / 1,083 / 4,155 times. Final model resume allocated 128 / 128 / 128 times. The first model reply grew the backing vector (30 / 71 / 197 kB requested), without a proportional rise in allocation count. This does not show a full deep copy on each resume. The direct program fixture supplies no maxModelRequestBytes and run-model-input.ts omits its limit. Probing the start and resume arguments also found no requestLimit field in either standard agent fixture. The width walk applies only when configured. Catalog and SessionConfig parsing were not repeated on every reply. Journal admission already stages new rows and stores validated widths.

The deeper DWARF pass attributed 293 / 1,416 µs to publication and 145 / 609 µs to journal frames across the whole program / stream op. Approximate overlapping stack matches for allocation and growth took 71 / 595 µs, hash or map operations 89 / 435, explicit clone or make_mut 26 / 236, validation or schema 64 / 79 and all formatting 24 / 51. Inlining and truncated stacks hide some work. SipHash and IndexMap handle externally supplied keys, so switching those to a predictable hash would discard collision protection. ID formatting alone cannot explain the gap. Startup includes a linear context search. A request with pairing, edits or image projection may still need a wider scan.

## Allocator control

A separate profiling carrier wrapped the system allocator with a thread-local counter. Fifty warmed ops per pass, then separate per-method passes. Bytes include the new size of each reallocation and do not represent live memory. Deferred destruction and unrelated bindings mean the method rows do not sum to the whole op.

| Workload | Method or receipt | Calls | Allocations | Reallocations | Requested kB |
|---|---|---:|---:|---:|---:|
| Program | Whole | 1 | 916 | 87 | 186.9 |
| | startTurn | 1 | 75 | 4 | 11.7 |
| | catalog | 2 | 113 | 20 | 27.4 |
| | model | 2 | 279 | 21 | 69.9 |
| | toolPrepared | 1 | 28 | 3 | 4.6 |
| | toolsSettled | 1 | 111 | 3 | 23.8 |
| | startProgramChild | 4 | 69 | 12 | 10.2 |
| | resumeProgramChild | 4 | 97 | 7 | 15.3 |
| Stream | Whole | 1 | 4,030 | 509 | 885.6 |
| | startAttached | 3 | 522 | 115 | 121.8 |
| | model | 6 | 1,171 | 111 | 278.6 |
| | tool | 12 | 1,670 | 214 | 382.3 |
| | closedCheckpoint | 1 | 2 | 7 | 32.6 |

The stream checkpoint released 1,476 allocations. Destruction contributes to the checkpoint cost. This is one reason to measure whole operations in addition to timing resume calls.

## Named WASM control

A profiling copy of the core WASM already contained a name section. V8 sampled at 75 µs, 120 warmups and 2,016 measured ops. These are approximate inclusive elapsed µs per op over all 2,136 iterations, clipping sample gaps to 1 ms. They include JIT effects and are separate from the release thread CPU comparison.

| Function | Program | Stream |
|---|---:|---:|
| All WASM leaves | 1,673 | 4,473 |
| resumeTurn | 1,055 | 2,972 |
| JsonSession::observed_publish | 421 | 1,303 |
| JsonSession::resume_active | 345 | 971 |
| JsonSession::turn_input | 237 | 576 |
| StreamDelivery::send | 182 | 672 |
| EventQueue::enqueue | 125 | 373 |
| startTurn or startAttached | 172 | 694 |
| HistoryLog::entry_size | 45 | 160 |

The following tables include the top 25 by each measure, grouped by module, with binding shims ranked separately. Blank ranks are outside the top 25. The long iterator symbol is shortened to its visible adapters.

### WASM program-4

| Module | Symbol | Incl. rank | Self rank | Incl. µs | Self µs |
|---|---|---:|---:|---:|---:|
| __rustc | __rust_realloc |  | 9 | 38.01 | 16.89 |
| binding | agentsessionengine_resumeProgramChild | 21 |  | 104.97 | 0.91 |
| binding | agentsessionengine_resumeProgramChild multivalue shim | 20 |  | 105.61 | 0.57 |
| binding | agentsessionengine_resumeTurn | 2 |  | 1055.48 | 4.48 |
| binding | agentsessionengine_resumeTurn multivalue shim | 1 |  | 1060.65 | 4.00 |
| binding | agentsessionengine_startTurn | 14 |  | 172.25 | 9.00 |
| binding | agentsessionengine_startTurn multivalue shim | 13 |  | 174.89 | 0.88 |
| binding | runhistoryhandle_new | 25 |  | 99.68 | 4.79 |
| binding | runhistoryhandle_new multivalue shim | 23 |  | 102.15 | 0.66 |
| core | Iter::try_for_each (frames) |  | 7 | 99.03 | 18.33 |
| core | StrSearcher::new |  | 22 | 11.66 | 11.66 |
| core | StrSearcher::next_match |  | 4 | 27.01 | 27.01 |
| dlmalloc | free |  | 8 | 20.10 | 17.48 |
| dlmalloc | malloc |  | 1 | 51.51 | 50.82 |
| event_queue | EventQueue::enqueue | 16 |  | 124.56 | 4.04 |
| event_queue | RunEvents::publish | 18 |  | 112.48 | 2.94 |
| history_log | HistoryLog::append_rows | 24 |  | 99.75 | 8.00 |
| history_log | HistoryLog::commit_transaction |  | 23 | 35.81 | 10.86 |
| run_engine | AgentRun::assemble_model | 17 | 12 | 117.82 | 13.86 |
| run_engine | AgentRun::model | 15 |  | 162.79 | 4.50 |
| run_engine | AgentRun::resume | 9 | 15 | 323.42 | 13.40 |
| run_engine | AgentRun::resume_single | 11 |  | 215.71 | 7.13 |
| serde_json | RawValue::from_borrowed |  | 17 | 18.03 | 13.28 |
| serde_json | SeqAccess::next_element (Metadata) |  | 13 | 30.71 | 13.58 |
| serde_json | collect_seq (frames) | 19 |  | 111.10 | 3.51 |
| serde_json | deserialize_content |  | 21 | 20.64 | 11.67 |
| serde_json | deserialize_struct (SessionConfig) |  | 25 | 26.45 | 10.07 |
| serde_json | format_escaped_str (Vec) |  | 2 | 46.24 | 39.57 |
| serde_json | ignore_value |  | 24 | 14.33 | 10.29 |
| session | JsonSession::accept_resume | 4 |  | 780.01 | 7.90 |
| session | JsonSession::advance_turn | 3 |  | 1045.88 | 6.38 |
| session | JsonSession::observed_publish | 5 |  | 420.84 | 4.73 |
| session | JsonSession::publication |  | 19 | 13.14 | 12.89 |
| session | JsonSession::publish | 6 | 20 | 355.69 | 12.70 |
| session | JsonSession::resume_active | 8 | 14 | 344.97 | 13.42 |
| session | JsonSession::resume_program_child | 22 |  | 102.96 | 1.77 |
| session | JsonSession::resume_run_step | 7 |  | 351.29 | 5.16 |
| session | JsonSession::start_run_step |  | 16 | 39.95 | 13.30 |
| session | JsonSession::turn_input | 10 | 3 | 237.20 | 30.66 |
| session | publication::Publication::protected_json |  | 11 | 79.16 | 14.54 |
| session_stream | StreamDelivery::send | 12 | 6 | 182.03 | 18.49 |
| sha2 | sha256::compress256 |  | 5 | 25.82 | 25.82 |
| turn | chunk::decode_chunk |  | 18 | 49.34 | 12.99 |
| turn | round::Round::apply |  | 10 | 35.94 | 14.55 |

### WASM agent-stream-3x4

| Module | Symbol | Incl. rank | Self rank | Incl. µs | Self µs |
|---|---|---:|---:|---:|---:|
| __rustc | __rust_realloc |  | 21 | 55.39 | 35.29 |
| binding | agentsessionengine_resumeTurn | 2 |  | 2972.33 | 6.16 |
| binding | agentsessionengine_resumeTurn multivalue shim | 1 |  | 2982.48 | 7.66 |
| binding | agentsessionengine_startAttached | 11 |  | 693.90 | 1.78 |
| binding | agentsessionengine_startAttached multivalue shim | 10 |  | 696.56 | 1.93 |
| core | Iter::try_for_each (frames) |  | 7 | 300.26 | 51.50 |
| core | Map over Skip and Chain |  | 20 | 94.96 | 35.65 |
| core | Sip13::write |  | 6 | 54.52 | 54.52 |
| core | StrSearcher::new |  | 22 | 34.15 | 34.15 |
| core | StrSearcher::next_match |  | 3 | 93.66 | 93.66 |
| dlmalloc | free |  | 4 | 98.63 | 75.81 |
| dlmalloc | malloc |  | 2 | 112.99 | 109.66 |
| event_queue | EventQueue::enqueue | 20 |  | 373.03 | 9.73 |
| event_queue | RunEvents::publish | 18 |  | 386.82 | 8.55 |
| history_log | HistoryLog::commit_transaction |  | 16 | 129.39 | 36.82 |
| indexmap | IndexMap::clone |  | 13 | 51.73 | 38.36 |
| indexmap | IndexMap::get_index_of |  | 19 | 49.29 | 35.76 |
| run_engine | AgentRun::assemble_model | 22 | 18 | 345.99 | 36.11 |
| run_engine | AgentRun::issue_action | 19 | 11 | 385.29 | 43.10 |
| run_engine | AgentRun::model | 17 |  | 483.49 | 10.98 |
| run_engine | AgentRun::resume | 9 |  | 924.19 | 32.50 |
| run_engine | AgentRun::resume_single | 16 |  | 492.23 | 8.96 |
| run_engine | AgentRun::settle_tools |  | 17 | 261.48 | 36.37 |
| serde_json | SeqAccess::next_element (Metadata) |  | 25 | 77.94 | 32.62 |
| serde_json | collect_seq (frames) | 24 |  | 332.07 | 8.06 |
| serde_json | format_escaped_str (Vec) |  | 1 | 218.55 | 198.43 |
| session | JsonSession::accept_resume | 4 |  | 2316.19 | 20.72 |
| session | JsonSession::advance_turn | 3 |  | 2962.15 | 12.50 |
| session | JsonSession::observed_publish | 5 |  | 1303.40 | 8.00 |
| session | JsonSession::prepare_terminal_history | 21 |  | 347.22 | 5.82 |
| session | JsonSession::publication |  | 24 | 33.50 | 32.72 |
| session | JsonSession::publish | 6 | 12 | 1169.37 | 40.91 |
| session | JsonSession::resume_active | 8 |  | 971.35 | 24.77 |
| session | JsonSession::resume_run_step | 7 |  | 987.20 | 10.62 |
| session | JsonSession::start_admitted | 15 |  | 570.43 | 4.80 |
| session | JsonSession::start_attached | 12 |  | 690.70 | 6.67 |
| session | JsonSession::start_run_step | 25 | 23 | 324.20 | 33.40 |
| session | JsonSession::turn_input | 14 | 8 | 575.61 | 48.79 |
| session | history::commit_history | 23 |  | 336.04 | 24.59 |
| session | publication::Publication::protected_json |  | 15 | 219.20 | 37.53 |
| session_stream | StreamDelivery::send | 13 | 14 | 672.15 | 38.32 |
| sha2 | sha256::compress256 |  | 5 | 66.47 | 66.47 |
| turn | chunk::decode_chunk |  | 10 | 171.17 | 44.87 |
| turn | round::Round::apply |  | 9 | 105.41 | 45.87 |

## Native control symbol tables

Cargo profiling inherits release, with line tables and symbols kept. The counter was disabled for timing. Perf recorded user CPU on the main thread after 120 warmups, enabled by FIFO for 2,016 ops each. A first 16 KiB DWARF pass truncated many callbacks. The tables use the second pass with `perf record -g --call-graph dwarf,60000 -e cpu-clock:u -c 2000000` and non-inlined symbols from perf script. Each symbol gets the fraction of main-thread samples containing it times thread CPU per op (3,624 / 10,602 µs), once per stack. Self uses only the leaf. Only symbols in sdk.node are ranked. Non-addon leaves contribute to their Rust ancestors. The union of the top 25 by each measure is grouped by module. Blank ranks fall outside that top 25. Ties near the cutoff are noisy at about 1 µs per sample. Generic names are abbreviated.

Even 60 KB stacks can lose the callback while retaining its descendants. For example the program resume callback captured 493 µs while advance_turn captured 679. Use direct release timing for the resume target. Inclusive rows overlap and cannot be summed.

### program-4

| Module | Rust symbol | Incl. rank | Self rank | Incl. µs | Self µs |
|---|---|---:|---:|---:|---:|
| alloc | RawVec::reserve (Content) |  | 19 | 7.19 | 5.13 |
| alloc | fmt::format::format_inner |  | 10 | 17.46 | 6.16 |
| core | Sip13::write |  | 13 | 6.16 | 6.16 |
| core | str::is_contained_in |  | 5 | 7.19 | 7.19 |
| event_queue | EventQueue::enqueue | 18 |  | 87.28 | 2.05 |
| event_queue | RunEvents::publish | 23 |  | 80.09 | 1.03 |
| history_log | HistoryLog::append_rows | 25 | 14 | 79.07 | 6.16 |
| model_assembly | Blocks::finish |  | 22 | 8.21 | 5.13 |
| native | RunHistoryHandle::new | 22 |  | 80.09 | 1.03 |
| native | RunHistoryHandle::new_c_callback | 15 |  | 97.55 | 1.03 |
| native | resume_program_child | 19 |  | 84.20 | 0.00 |
| native | resume_program_child_c_callback | 16 |  | 91.39 | 0.00 |
| native | resume_turn | 4 |  | 452.84 | 3.08 |
| native | resume_turn_c_callback | 3 |  | 492.88 | 2.05 |
| native | start_turn | 14 |  | 103.71 | 0.00 |
| protocol | Event::serialize (flat map) |  | 21 | 11.30 | 5.13 |
| run_engine | AgentRun::assemble_model | 17 |  | 89.33 | 1.03 |
| run_engine | AgentRun::issue_action |  | 8 | 28.75 | 7.19 |
| run_engine | AgentRun::model | 13 |  | 117.06 | 0.00 |
| run_engine | AgentRun::resume | 8 | 2 | 240.28 | 12.32 |
| run_engine | AgentRun::resume_single | 10 |  | 159.16 | 5.13 |
| ryu_js | pretty::format64 |  | 20 | 6.16 | 5.13 |
| serde_json | MapAccess::has_next_key |  | 4 | 8.21 | 8.21 |
| serde_json | SliceRead::skip_to_escape |  | 9 | 6.16 | 6.16 |
| serde_json | collect_seq (frames) | 21 |  | 82.15 | 1.03 |
| serde_json | deserialize_content |  | 6 | 17.46 | 7.19 |
| serde_json | deserialize_struct (Metadata) |  | 24 | 21.56 | 5.13 |
| serde_json | escape (Vec) |  | 1 | 46.21 | 39.02 |
| serde_json | ignore_raw_value |  | 17 | 11.30 | 5.13 |
| serde_json | ignore_value |  | 25 | 7.19 | 5.13 |
| session | JsonSession::accept_resume | 2 |  | 531.90 | 4.11 |
| session | JsonSession::advance_turn | 1 | 15 | 678.74 | 6.16 |
| session | JsonSession::observed_publish | 7 |  | 259.79 | 2.05 |
| session | JsonSession::open_turn | 11 |  | 132.46 | 2.05 |
| session | JsonSession::publication |  | 7 | 14.38 | 7.19 |
| session | JsonSession::publish | 9 | 16 | 216.66 | 5.13 |
| session | JsonSession::resume_active | 6 | 3 | 259.79 | 8.21 |
| session | JsonSession::resume_program_child | 20 |  | 84.20 | 3.08 |
| session | JsonSession::resume_run_step | 5 |  | 262.87 | 3.08 |
| session | SessionConfig::visit_map |  | 11 | 19.51 | 6.16 |
| session | shared_history::JsonHistory::new | 24 |  | 79.07 | 1.03 |
| session_stream | StreamDelivery::send | 12 | 12 | 122.19 | 6.16 |
| trace | Trace::child |  | 18 | 8.21 | 5.13 |
| turn | round::Round::apply |  | 23 | 27.72 | 5.13 |

### agent-stream-3x4

| Module | Rust symbol | Incl. rank | Self rank | Incl. µs | Self µs |
|---|---|---:|---:|---:|---:|
| agent_definition | policy | 22 |  | 350.41 | 4.03 |
| agent_loop | preview::clip |  | 13 | 42.29 | 21.15 |
| alloc | RawVecInner::finish_grow | 18 | 5 | 383.64 | 28.19 |
| alloc | RawVecInner::reserve |  | 17 | 187.29 | 18.12 |
| core | Sip13::write |  | 3 | 46.32 | 46.32 |
| core | drop_glue (Value) |  | 12 | 45.31 | 22.15 |
| core | str::is_contained_in |  | 4 | 68.47 | 32.22 |
| event_queue | RunEvents::publish | 25 |  | 330.27 | 4.03 |
| indexmap | IndexMap::get_mut (str) |  | 2 | 106.73 | 54.37 |
| js_glue | core_dispatch::core_glue | 21 |  | 350.41 | 3.02 |
| model_assembly | Blocks::finish |  | 22 | 41.28 | 16.11 |
| napi | register_native_borrow_with_value |  | 19 | 19.13 | 17.12 |
| native | closed_checkpoint_c_callback | 24 |  | 340.34 | 0.00 |
| native | core_js_glue_c_callback | 19 |  | 370.55 | 1.01 |
| native | resume_turn | 4 |  | 1654.38 | 5.03 |
| native | resume_turn_c_callback | 3 |  | 1883.96 | 7.05 |
| native | start_attached | 12 |  | 696.79 | 0.00 |
| native | start_attached_c_callback | 10 |  | 726.00 | 1.01 |
| run_engine | AgentRun::assemble_model | 20 |  | 355.45 | 10.07 |
| run_engine | AgentRun::issue_action | 17 | 6 | 439.02 | 27.19 |
| run_engine | AgentRun::model | 16 |  | 446.07 | 7.05 |
| run_engine | AgentRun::resume | 9 | 14 | 937.45 | 20.14 |
| run_engine | AgentRun::resume_single | 15 |  | 458.15 | 12.08 |
| serde_json | SliceRead::skip_to_escape |  | 7 | 26.18 | 26.18 |
| serde_json | Value::serialize |  | 11 | 89.62 | 24.17 |
| serde_json | deserialize_map (UsageCounters) |  | 16 | 32.22 | 18.12 |
| serde_json | deserialize_struct (Metadata) |  | 18 | 77.53 | 18.12 |
| serde_json | deserialize_struct (ModelTiming) |  | 25 | 36.25 | 15.10 |
| serde_json | escape (Vec) |  | 1 | 287.98 | 212.46 |
| serde_json | escape (measure) |  | 9 | 59.41 | 24.17 |
| serde_json | serialize_entry (String, Value) |  | 15 | 113.78 | 18.12 |
| serde_json | serialize_entry (str, String) |  | 20 | 69.48 | 17.12 |
| session | JsonSession::accept_resume | 2 |  | 2168.92 | 9.06 |
| session | JsonSession::advance_turn | 1 |  | 2660.30 | 14.10 |
| session | JsonSession::observed_publish | 5 |  | 1135.82 | 7.05 |
| session | JsonSession::publish | 6 | 8 | 1064.32 | 25.17 |
| session | JsonSession::resume_active | 8 | 24 | 1005.92 | 15.10 |
| session | JsonSession::resume_run_step | 7 |  | 1014.98 | 8.06 |
| session | JsonSession::start_admitted | 14 |  | 620.27 | 2.01 |
| session | JsonSession::start_attached | 11 |  | 703.84 | 4.03 |
| session | JsonSession::start_run_step | 23 |  | 346.38 | 11.08 |
| session_stream | StreamDelivery::send | 13 | 10 | 637.39 | 24.17 |
| turn | round::Round::apply |  | 21 | 83.58 | 17.12 |
| zmij | write_to_zmij_buffer |  | 23 | 16.11 | 15.10 |

## Release experiments

The control and candidate each loaded their own core JS module and carrier in the same process. A scratch copy of P1 timed CLOCK_THREAD_CPUTIME_ID around the complete fixture and around the same resume wrapper on both sides. The percentage is the median of adjacent candidate/control ratios minus one, with inclusive quartiles. Marginal times are µs per op, including all six or eighteen resumes in the resume column. Six processes alternated module order and reversed block order each pair, after 130 warmups per side. The gate requires lower paired whole-op CPU on both carriers with no extra calls. It does not imply statistical significance. All timings include the wrapper overhead.

Frozen parity checks compared binding returns, model requests, public events and results byte for byte against the archived release control. The fixtures also checked normalized outputs against TS. N-API counts use the difference between napi-count at 14 and 2 checked iterations divided by 12. WASM counts intercept actual imports for 100 ops after 40 warmups.

### A · Shared transcript and incremental widths, rejected

I tested sharing generated assistant and tool-result messages between projections and the journal, sharing tool results with events, and caching measured widths across appends. The initial 192 pairs of 12-op blocks gave native whole-op medians of +0.19%, +0.48%, −3.19% and WASM −0.12%, −3.09%, −0.54% in workload order below. To check sensitivity to short blocks, I repeated all six cells using 96 pairs of 48 ops and combined them with the initial pairs grouped four at a time. The table includes all 144 pairs per cell at the same block size.

| Backend | Workload | Whole before → trial | Paired % [IQR] | Resume before → trial | Resume paired % | Calls both |
|---|---|---:|---:|---:|---:|---:|
| Native | program | 3453 → 3505 | +1.35 [−5.37, 9.77] | 685 → 690 | +0.93 | 319 |
| WASM | program | 4311 → 4338 | −0.85 [−5.84, 5.29] | 1030 → 1016 | −1.05 | 46 |
| Native | stream | 8724 → 8988 | −0.19 [−7.46, 5.67] | 2222 → 2153 | −3.41 | 966 |
| WASM | stream | 8848 → 8486 | −2.83 [−9.05, 3.86] | 2453 → 2344 | −4.48 | 640 |
| Native | agent | 6826 → 6484 | −3.02 [−12.36, 5.24] | 1545 → 1441 | −5.96 | 960 |
| WASM | agent | 6763 → 6808 | −0.43 [−6.98, 6.48] | 1754 → 1727 | −1.45 | 640 |

All byte checks passed. The native program cost rose, so the snapshot excludes this implementation. The agent reductions are experimental only. Configured limits still repeated the width walk on the control.

### B · Event batch allocation

Independently from A, I tested bounded initial frame and writer reservations, shared unacknowledged strings for attached readers with copy-on-write on merge, and capacity for the final closing brace when splicing events. This included a two-line reservation in the shared session publication module. Each of six processes measured 24 pairs of 32 ops per native workload.

| Backend | Workload | Whole before → trial | Paired % [IQR] | Resume before → trial | Resume paired % | Calls before → trial |
|---|---|---:|---:|---:|---:|---:|
| Native | program | 5447 → 5550 | +1.75 [-4.28, 7.25] | 1169 → 1187 | +2.02 | 319 → 319 |
| Native | stream | 12907 → 12896 | -1.96 [-9.81, 6.76] | 3550 → 3534 | -0.80 | 966 → 966 |
| Native | agent | 6563 → 6643 | -1.31 [-9.01, 9.4] | 1614 → 1602 | +0.40 | 960 → 960 |

Native byte parity passed. The program regression disqualified this variant, so no WASM build was spent on B. I removed the trial, including the change under session/.

### C · Request widths only

I isolated the incremental measurement from A without replacing the contiguous vector, changing the public event types or introducing a second message representation. The pinned transcript owns a completed byte count. Appends preserve the counted prefix. Arbitrary edits invalidate it. Each request independently measures its optional memory prompt and charges the array separators once. A rejected partial scan never publishes a cached width. This addresses growing configured requests. There is no direct reason to expect a large improvement on the unconfigured program fixture. Six processes measured 32 pairs of 12 ops each.

| Backend | Workload | Whole before → trial | Paired % [IQR] | Resume before → trial | Resume paired % | Calls before → trial |
|---|---|---:|---:|---:|---:|---:|
| Native | program | 4711 → 4818 | +0.36 [-6.44, 8.07] | 1003 → 1015 | +0.56 | 319 → 319 |
| Native | stream | 12473 → 12381 | -1.94 [-8.78, 7.9] | 3450 → 3398 | -0.34 | 966 → 966 |
| Native | agent | 10737 → 10649 | -0.30 [-5.64, 8.26] | 2775 → 2769 | -0.54 | 960 → 960 |

Native byte parity passed. Rejected before WASM because native program did not fall. The three standard fixtures passed no requestLimit in the recorded start or resume arguments. These small changes therefore cannot establish a benefit from avoiding repeated measurement.

To exercise the actual path, I repeated the program with a 61,440-byte ASCII user message and maxModelRequestBytes set to 32,000,000. The probe confirmed requestLimit on startTurn and both catalog resumes. Same 192 pairs on native, with byte parity. Whole-op CPU went from 6,611 to 6,519 µs, paired −1.60% [−9.23, 5.48]. Resume went from 1,379 to 1,318 µs, paired −5.79% [−10.82, 0.26]. This is a supplemental diagnostic only.

## Snapshot

All three production trials are excluded. The remaining tests exercise acknowledgement while multiple deliveries are still live and exact request limits when memory prompts change, old projections remain pinned and history is appended or truncated. No production Rust, session driver, ABI, TypeScript or generated file changes. No reduction in resume cost or boundary calls is claimed. The target of −40% native resume CPU was missed.

## Final release comparison

The archived native and core WASM controls were restored and compared byte for byte. P1 used two invocations with three rotated orders each. Every child had 90 warmups and nine rounds of twelve operations. The table reports medians [inclusive IQR] of six child medians in ms per op and paired speedups against TS 65bdc1d. Variation against C6 is machine load and sampling noise.

| Workload | TS | Native | WASM | Native × | WASM × |
|---|---:|---:|---:|---:|---:|
| program-4 | 8.278 [7.397, 9.040] | 6.230 [5.944, 6.504] | 7.363 [6.950, 7.780] | 1.368 [1.286, 1.449] | 1.078 [1.049, 1.113] |
| agent-stream-3x4 | 48.266 [39.819, 49.515] | 15.879 [15.036, 16.597] | 16.752 [15.223, 17.029] | 3.065 [2.453, 3.303] | 2.775 [2.442, 2.847] |
| agent-3x4 | 48.481 [41.782, 50.297] | 12.300 [11.792, 12.841] | 12.342 [11.290, 13.285] | 3.763 [3.451, 3.973] | 3.424 [3.015, 4.329] |

The program targets of 1.8× native and 1.2× WASM were both missed. Output digests matched for each workload across both invocations and all backends. The same controls have 319 / 966 / 960 N-API calls and 46 / 640 / 640 WASM imports per op in the listed order. Program still has six resume calls per turn and two crossings per nested call. Agent-stream has 18 resumes in three turns.

## Verification

- Passed formatting, Rust boundaries, workspace Clippy with all targets and features, wasm32 Clippy, TypeScript, generated types and public API parity (32 packages).
- Core, native and WASM Cargo tests passed, 543 passed and one ignored, including both new regressions.
- P1 getter traces matched TS on both backends. All 25 focused files passed on each backend, 137 passed and two skipped each.
- One full forced-native run reported 7,703 passed, four skipped, two failed and one worker error. Research soak seed 26 exceeded 180 seconds, seed 27 failed its lead assertion and the worker for code-mode.spec.ts timed out starting. Separate forced-native reruns passed all 60 research soak tests and all 46 code-mode tests. The original full run remains a failure. No full WASM, default or packed Edge matrix was run.
