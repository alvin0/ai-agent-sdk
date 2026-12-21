# Runtime C4

Control 76aa13f5 (int26a), offline TypeScript reference 65bdc1d, Linux x64, Node 24.13.0. Tests and A/B use normal release artifacts. The profiling carrier has a separate Cargo output directory, debug line tables and forced frame pointers. The scratch copy of the P1 runner changed the native library path and its relative import of the build script. No release library was overwritten by a profiling build.

## Inclusive profile

```sh
RUSTFLAGS="-C force-frame-pointers=yes" cargo build --locked --profile profiling -p ai-agent-sdk-native --target x86_64-unknown-linux-gnu
cp target/x86_64-unknown-linux-gnu/profiling/libai_agent_sdk_native.so target/c4/sdk.node
P1_AGENT_WARMUPS=20 P1_AGENT_ROUNDS=400 perf record -F 1499 -e cycles:u --call-graph=fp -o target/c4/pre.data -- node target/c4/fp.mts --child native program-4
perf report -i target/c4/pre.data --stdio --children --dsos sdk.node -g none
perf script --no-demangle -i target/c4/pre.data -F comm,period,event,ip,sym,dso
```

The 400 rounds cover 4,800 measured program operations. For each stack containing resume_turn_c_callback, the scratch analyzer reversed the frames below that callback and charged the sample period to each path prefix. It demangled Rust symbols with c++filt and grouped compiler instantiations by function. Percentages below are inclusive shares of the callback. The first six levels include the carrier and journal guard. Selected deeper branches show the actual engine work. Adjacent rows are only additive for disjoint sibling paths. Omitted small branches, inlining and parent self time account for gaps.

### Control

5,784 stacks out of 30,914 contained the callback. Its 18.94% of total user cycles agreed with the inclusive perf report. No lost samples were reported.

```text
100.0 resumeTurn callback
  94.0 AgentSessionEngine::resume_turn
    93.6 JsonSession::with_history
      92.5 JsonSession::advance_turn
        71.8 accept_resume
          37.7 observed_publish
            26.6 publish
              14.9 StreamDelivery::send
                 7.7 RunEvents::publish
                   7.3 EventQueue::enqueue
                 3.1 Spans::request_preview
                   2.9 RequestTrace::summary
               5.3 Publication::encode
                 4.5 Publication::protected_json
               2.7 drop glue
             9.8 commit_history
               8.8 HistoryLog::append_rows
                 4.0 wire::measure::message_bytes
                 2.7 HistoryLog::commit_transaction
          33.4 resume_run_step
            32.4 resume_active
              30.5 AgentRun::resume
                19.3 resume_single
                  14.5 model
                    10.2 assemble_model
                       6.8 publish_prepared_reply
                       3.0 Round::apply
                   2.4 apply_model_catalog
                 5.2 settle_tools
                 2.1 continue_tool_preparation
        11.9 serde_json::de::from_trait
           2.6 deserialize_raw_value
         4.7 decode::model_chunks
           4.3 decode_chunk
         2.0 Runtime::captured
   2.2 return String to Node
```

The 37.7% publication branch includes the journal. Encoding the outer publication alone explains 5.3%. Model assembly, accounting, spans, effect construction and history writes are distributed across different branches. Removing even the entire 20.7% outside accept_resume under advance_turn could only yield about 1.26× at constant downstream cost.

### Scaling check

An independent control probe varied the initial history from 1 to 64 user messages of 150 ASCII characters each. The sweep used 70 measured operations per point after warmup. Each cell gives the median thread CPU in µs and output bytes, in execution order. The last row repeats the original shape to show drift.

| Prior rows | Children | Catalog 1 | Model 1 | Prepare | Settle | Catalog 2 | Model 2 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 4 | 141 / 1,237 | 252 / 1,629 | 102 / 241 | 178 / 3,034 | 117 / 1,561 | 296 / 2,765 |
| 8 | 4 | 170 / 4,506 | 251 / 1,629 | 97 / 241 | 185 / 3,034 | 150 / 2,559 | 288 / 2,765 |
| 32 | 4 | 226 / 11,089 | 291 / 1,630 | 102 / 242 | 212 / 3,035 | 164 / 2,563 | 325 / 2,766 |
| 64 | 4 | 253 / 19,825 | 252 / 1,630 | 81 / 242 | 189 / 3,035 | 159 / 2,563 | 267 / 2,766 |
| 1 | 1 | 85 / 1,237 | 178 / 1,629 | 54 / 241 | 122 / 1,348 | 67 / 1,561 | 206 / 2,765 |
| 1 | 8 | 115 / 1,237 | 207 / 1,629 | 77 / 241 | 162 / 5,282 | 108 / 1,561 | 268 / 2,765 |
| 1 | 16 | 118 / 1,237 | 210 / 1,629 | 80 / 241 | 184 / 9,788 | 131 / 1,563 | 260 / 2,766 |
| 1 | 4 | 117 / 1,237 | 220 / 1,629 | 81 / 241 | 161 / 3,034 | 105 / 1,561 | 259 / 2,765 |

Only the initial request grew in proportion to history. The second request sends an append suffix and a preview of at most eight messages. The unchanged cursor bypasses journal reconciliation. commit_history returns immediately for empty writes and append_rows measures new rows. No full transcript clone or revalidation appeared as a large repeated branch. With 1, 8 and 16 children the settlement publication grew by roughly 562 bytes per child from their buffered public spans. The children have their own two binding calls each, outside resumeTurn. The output schema is absent on this fixture. For declared schemas Catalog::program captures the granted schema when the parent opens and Work shares it with children. Public catalog reads recur per request to preserve changes and getter order. Repeated captures can reuse an identical snapshot, while SessionConfig is consumed at start.

## Release timing method

A scratch runner bracketed each synchronous resumeTurn call with performance.now and a minimal native CLOCK_THREAD_CPUTIME_ID reader. Node's process.threadCpuUsage on this host quantized many individual calls to zero or about 1,000 µs, so those initial readings were discarded. The clock probe measures the binding including conversions, excluding JS argument preparation and publication parsing. Samples retain the clock cost. Input measurements exclude numeric header arguments. Output bytes include the complete UTF-8 publication. Packet length can vary slightly with timing digits.

The initial 240-operation control run after 160 warmups measured 1,081 µs median thread CPU [895, 1,270] and 1,062 µs wall [881, 1,254] across six calls. The per-position CPU medians were 132, 241, 97, 180, 123 and 296 µs. The input packet sizes were 485, 603, 140, 217, 485 and 629 bytes. The outputs were 967, 1,629, 241, 3,034, 1,426 and 2,765 bytes.

## Receipt transport and trace projections

The structured-array experiment increased N-API calls from 328 to 1,864 per program operation. Removing redundant conversions brought that to 1,794, still 5.47× control. Reading the array and its nested fields required repeated host calls. I removed the experiment, including its field reader and ABI change. The retained protocol uses ABI 915 with two numeric arguments and one JSON string. The Rust decoder borrows the first reply as RawValue, decodes typed metadata and dispatches the reply according to the pending effect. Cancellation uses the same numeric header and a typed payload. No intermediate Value tree is built for the receipt envelope. Arbitrary extension fields, opaque tool data, usage details and some span diagnostics still use Value.

The discarded reader also changed 0.000001 into 1e-6. Retaining the original JSON spelling through the byte check fixes that without a second scalar conversion. Regression tests exercise decimal spelling, extension data, escaping, Unicode including a lone surrogate, byte accounting and explicit null usage fields.

The first release candidate on the restored binding replaces temporary JSON maps in bounded request previews, model output summaries and root span outputs with typed Rust records. The preview and the older bridge share clipping logic. A checkpoint retains the projected preview across suspension. Event admission, journal transactions and publication parsing stay unchanged.

## Measurement gate

For each native comparison I loaded both release carriers into one process. Each side warmed up for 200 operations. Each of six processes alternated 48 pairs of 12-operation blocks, reversing load order between processes. The clock enclosed the complete program workload, with separate probes around all six resume calls. The runner checked the result against TypeScript outside the timed interval. The table uses medians of block medians, with quartiles. Paired change uses each pair's ratio. A separate napi-count run subtracted the two-operation count from the 14-operation count and divided by 12 to remove startup calls.

| Change relative to previous build | N-API calls/op | Whole CPU µs before → after | Paired CPU change | Six resumes µs before → after | Paired resume change |
| --- | ---: | --- | --- | --- | --- |
| Typed trace projections vs int26a | 328 → 328 | 3,180 [3,018, 3,562] → 3,217 [3,029, 3,452] | −0.15% [−4.64, +4.21] | 664 [630, 739] → 654 [616, 706] | −2.77% [−7.89, +3.32] |
| Smaller receipts and outcomes vs typed projections, discarded | 328 → 328 | 2,872 [2,692, 3,112] → 2,865 [2,712, 3,058] | +0.54% [−5.38, +4.43] | 580 [555, 628] → 569 [545, 606] | −1.49% [−7.03, +2.20] |

I used the paired median change for both decisions. The aggregate whole-operation medians move in the opposite direction from the paired ratios in both trials. Neither trial establishes a reliable whole-program win. The retained projection change has a small negative paired CPU delta and unchanged calls. Its six positions changed by −1.67%, −3.41%, −0.92%, +1.00%, −4.10% and −3.82%. Both builds measured 2,558.5 median input bytes and 10,062 output bytes per operation across six calls. This optimization removes temporary Rust objects without changing the wire representation.

The second trial moved optional model reports and terminal evidence out of line and shared terminal usage with the root span. In the x64 release disassembly the stack reservation for advance_turn fell from 9,992 to 2,712 bytes, resume_active from 7,336 to 3,352 and resume_run_step from 4,568 to 2,520. That did not translate into a paired whole-operation reduction. The same trial against int26a directly measured +0.53% program CPU and −2.87% resume CPU. I removed the entire change including the associated team command representation.

## Inclusive profile after typed trace projections

The second 400-round recording captured 49,276 stacks, including 9,443 under the callback. Perf reported zero lost samples. The callback accounted for 19.33% of total user cycles. The two recordings had very different total sample counts for the same workload on the shared machine. These are distributions within each recording. Use the paired release timings for elapsed and CPU comparisons.

```text
100.0 resumeTurn callback
  92.7 AgentSessionEngine::resume_turn
    92.1 JsonSession::with_history
      90.4 JsonSession::advance_turn
        67.9 accept_resume
          35.2 observed_publish
            26.0 publish
              13.8 StreamDelivery::send
                 8.9 RunEvents::publish
                   8.3 EventQueue::enqueue
                     7.7 collect_seq
                       6.0 Frame::serialize
                 1.8 Spans::request_preview
                   1.6 RequestTrace::summary
               4.8 Publication::encode
                 4.1 Publication::protected_json
                   2.8 Effects::serialize
               3.1 drop glue
               1.3 memmove
             7.7 commit_history
               6.8 HistoryLog::append_rows
                 3.0 wire::measure::message_bytes
                 2.0 HistoryLog::commit_transaction
          31.5 resume_run_step
            29.9 resume_active
              27.6 AgentRun::resume
                17.7 resume_single
                  12.9 model
                     9.1 assemble_model
                       6.1 publish_prepared_reply
                       2.5 Round::apply
                   2.4 apply_model_catalog
                 4.1 settle_tools
                 2.0 continue_tool_preparation
        13.6 serde_json::de::from_trait
           3.1 deserialize_raw_value
         4.6 decode::model_chunks
           4.2 decode_chunk
         2.2 Runtime::captured
   1.1 String::from_napi_value
```

RequestTrace::summary fell from 2.9% to 1.6% of resume cycles. Frame serialization inside event admission alone accounts for 6.0% after the change, separate from the publication envelope. The two largest remaining branches together account for 66.7%. Even eliminating those branches entirely would only approach the 3× resume target. The profile does not support a claim that a single decoder or repeated full-history operation dominates the cost.

## Release replication

Six independent pairs alternated process order, each with 160 warmups and 240 timed operations. Entries are medians of process medians [Q1, Q3]. The CPU ratio across process pairs was 0.99× [0.97, 1.01]. This replication does not establish a resume speedup. Load and absolute CPU varied substantially from the earlier runs, so comparing a single old reading with a new one would misstate the effect. Input and output bytes below are medians of totals. Individual position medians need not sum to them.

| Release | Six resumes CPU µs | CPU µs per resume | Six resumes wall µs | Bytes in | Bytes out |
| --- | ---: | ---: | ---: | ---: | ---: |
| control | 1324.2 [1301.5, 1331.2] | 220.7 [216.9, 221.9] | 1306.8 [1272.6, 1326.9] | 2558 | 10062 |
| current | 1324.9 [1288.8, 1358.0] | 220.8 [214.8, 226.3] | 1306.3 [1264.3, 1338.0] | 2558 | 10062 |


| Receipt | Control µs | C4 µs | Control bytes in / out | C4 bytes in / out |
| --- | ---: | ---: | ---: | ---: |
| Catalog 1 | 165.9 | 166.3 | 485 / 967 | 485 / 967 |
| Model 1 | 295.8 | 294.3 | 603 / 1629 | 603 / 1629 |
| Prepare | 123.6 | 125.4 | 140 / 241 | 140 / 241 |
| Settle | 213.1 | 220.5 | 217 / 3034 | 217 / 3034 |
| Catalog 2 | 161.9 | 161.9 | 485 / 1426 | 485 / 1426 |
| Model 2 | 346.5 | 340.0 | 629 / 2765 | 629 / 2765 |

## Offline A/B

Six rotations of P1, each with 90 warmups and nine samples of 12 operations per lane. Runtime used six rotating groups of 200 warm turns. Values are ms per operation [Q1, Q3] across run medians. Ratios are medians of matched TS/carrier ratios. The int26a comparison uses 42 alternating host pairs per workload and backend with reversed load order between processes. Negative percentages mean faster. All P1 output digests matched TS. Shared-host pauses were substantial, including a WASM agent-3x4 sample of 33,868 ms per operation. I retained all samples.

| Workload | TS | Native | WASM | Native ratio | WASM ratio |
| --- | ---: | ---: | ---: | ---: | ---: |
| program-4 | 10.728 [10.286, 11.126] | 7.609 [7.355, 7.743] | 9.987 [9.951, 11.288] | 1.42× [1.34, 1.51] | 1.06× [0.94, 1.11] |
| agent-stream-3x4 | 59.059 [57.967, 59.516] | 19.823 [19.612, 20.396] | 22.746 [22.213, 23.236] | 2.92× [2.83, 3.02] | 2.60× [2.47, 2.65] |
| agent-3x4 | 59.095 [58.934, 59.584] | 15.399 [14.811, 16.431] | 17.139 [16.729, 17.569] | 3.76× [3.60, 3.99] | 3.47× [3.29, 3.52] |
| runtime p50 | 7.351 [6.844, 11.407] | 2.793 [2.681, 3.476] | 3.793 [3.389, 4.492] | 2.75× [2.58, 3.23] | 2.23× [1.91, 2.60] |

| Change against int26a | Native | WASM |
| --- | ---: | ---: |
| program-4 | -0.21% [-10.73, 4.25] | -2.10% [-13.79, 21.10] |
| agent-stream-3x4 | 1.02% [-4.02, 7.30] | -3.92% [-7.85, 7.67] |
| agent-3x4 | -2.32% [-10.06, 6.14] | -0.92% [-6.84, 5.79] |

Only agent-3x4 reached its C4 goal on both backends. Program-4 missed 2× native and 1.5× WASM. Streaming missed 3× on both. The native streaming median against int26a was 1.02% slower with an interval spanning zero. These runs do not rule out regressions. The 3× native resume goal was missed by a wide margin.

Diagnostics recorded 33 native and 35 WASM wrapper entries on program-4, including six resumes and four child start/completion pairs. Agent-stream-3x4 had 61 and 63 entries with 18 resumes. WASM counts include two explicit cleanup entries. These wrapper counts differ from the underlying 328 N-API function calls in the native program. The number of child crossings remains two per nested call.

## Verification

- Format, Rust boundaries, strict workspace and wasm32 Clippy passed. Cargo core, native and WASM tests had 534 passes, one ignored.
- TypeScript, generated types and runtime facades (1,095 modules) and public API parity (32 packages) passed. Getter replay passed on native and WASM.
- Each focused backend run had 23 files passing, 129 tests passing and two skipped. The single full forced-native run had 740 files passing, one skipped, 7,742 tests passing and four skipped.
- No handwritten TS changes. No ABI change. The shared session turn receipt file has test-only changes. The shared preview helper is in agent_loop. No team driver edits remain.
