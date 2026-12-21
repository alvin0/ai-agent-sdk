# Compaction exchange profile

## Inputs and measurement

I profiled the incoming arch11 tree on b9046464 before changing its carrier. I built ai-agent-sdk-native in a separate target directory using an archfp profile inheriting release with line-tables-only, no stripping and `RUSTFLAGS="-C force-frame-pointers=yes"`. I checked the debug sections before collecting samples. Node ran the same scripted compaction workload and assertions as the previous comparison. This build is for attribution only.

Each run used `perf record --call-graph=fp -F 1499 -e cycles:u` and Node's `--perf-basic-prof`. I inspected `perf report --children --dsos sdk.node` and aggregated the same stacks using perf script with period weights. The trees below show selected paths as percentages of **all sampled cycles in that process**. I retained descendants in Node and libc for attribution. Ancestors include children. The two workloads ran 12,000 empty and 2,200 manual operations and produced about 46k and 55k samples respectively, zero lost. The release comparisons use separate processes without profilers.

## Native inclusive tree

| Entry and selected descendants | Empty | Manual |
|---|---:|---:|
| N-API exchange callback | 7.501% | 6.940% |
| ↳ napi_unwrap | 0.355% | 0.529% |
| ↳ convert mutable word slice | 0.334% | 0.331% |
| ↳ validate type tag | 0.264% | 0.266% |
| ↳ register native borrow | 0.180% | 0.267% |
| ↳ release borrow | 0.171% | 0.156% |
| ↳ SessionEffectMachine.exchange | 5.576% | 4.753% |
| ↳ ↳ Machine.exchange | 5.524% | 4.661% |
| ↳ ↳ ↳ Packet.write | 2.109% | 1.602% |
| ↳ ↳ ↳ ↳ wire.text | 1.403% | 1.042% |
| ↳ ↳ ↳ ↳ ↳ memcmp | 0.413% | 0.280% |
| ↳ ↳ ↳ Machine.resume | 1.872% | 1.856% |
| ↳ ↳ ↳ ↳ Machine.poll | 1.716% | 1.669% |
| ↳ ↳ ↳ Machine.start | 0.633% | 0.357% |
| ↳ ↳ ↳ Machine.callback | 0.529% | 0.469% |
| ↳ ↳ ↳ wire.decode | 0.126% | 0.132% |

Across all paths into poll, including initial polls and callbacks, inclusive cost was 2.400% empty and 2.237% manual. This includes the state machine work. The waker is Waker::noop and does not enqueue work. There was already only one pinned root job per task. A callback also had a second boxed future for the flush. The binary protocol uses no serde in exchange. Static key lookup hashes selected bytes, checks the key and probes on collision. Recorded requests had zero inline misses among 106 empty and 488 manual tokens. The measurable cost comes from encoding even dictionary hits. No individual task drop path approached the cost of packet writing.

## Construction

The incoming empty workload made zero new machines after warmup and its constructor did not register a sample. Manual still created three per operation, with the constructor callback accounting for 0.189% of process cycles. A separate construction-only run made 300,000 machines while retaining the most recent 128 with no forced GC. It took 1,424 ms including normal allocation pressure and produced about 2k samples, zero lost. This is a separate denominator.

| Entry and selected descendants | Constructor process |
|---|---:|
| N-API new callback | 40.764% |
| ↳ napi_wrap | 12.569% |
| ↳ persisted instance hash map | 11.451% |
| ↳ napi_type_tag_object | 8.194% |
| ↳ malloc | 2.293% |
| N-API raw finalization | 16.324% |
| Rust machine drop glue, all callers | 2.820% |

## Why the isolated exchange looks cheaper

For each actual carrier request I submitted the identical word buffer to three independent machines in succession. I rotated which machine went first every exchange. Only one output drove host effects. For 21 operations I compared every reply word, then disabled that validation during timing and continued checking public results. The three calls used the same JS site and included the same work and polling state. No command or host callback executed between the copies.

| Workload | First µs [Q1–Q3] | Second µs | Third µs |
|---|---:|---:|---:|
| Native empty | 3.48 [2.67–5.27] | 1.27 | 1.22 |
| Native manual | 3.52 [2.37–6.71] | 1.30 | 1.25 |
| WASM empty | 4.38 [3.11–6.55] | 1.28 | 1.21 |
| WASM manual | 4.13 [2.74–7.27] | 1.26 | 1.19 |

The native first-call penalty of 2.21–2.26 µs on empty accounts for most of the prior 2.4 µs discrepancy. It follows the position after host work, not the machine, number of commands, allocation plan or input. The same positional effect appears in WASM. This control measures the cost of returning to a different working set. It does not by itself identify a particular hardware stall.

## Setup turns

The first 12 rotating blocks had wide intervals, so I increased the diagnostic to 24 rotating blocks of 24 manual operations per treatment. I recorded one operation and replayed its packet sequence, checking tickets, slots, trace exhaustion and the public result against the live run. The three scripted setup turns still executed all JS host work. The residual includes the replay machinery and any base differences. It is an estimate of the JS contribution, not an exact measurement of the interpreter alone.

| Three setup turns | Live µs | Tape µs | Arch9 µs | Live − tape paired µs [Q1–Q3] | Tape − arch9 paired µs [Q1–Q3] |
|---|---:|---:|---:|---:|---:|
| Native | 5,409 | 4,804 | 4,360 | 725 [222–1,499] | 353 [139–569] |
| WASM | 6,397 | 5,676 | 5,279 | 611 [134–1,174] | 303 [34–491] |

The two paired medians suggest about two thirds of the setup difference is attributable to the carrier and one third remains with command execution. Separate medians are not additive. The public performance gate keeps all setup turns.

## Close

Both implementations register closure, check for a live state, select the release plan, unregister tracking, end any lifecycle, seal, take one closed checkpoint, store the unanswered marker and free the state. No extra checkpoint, timer, model invocation or asynchronous lifecycle was added. Arch9 ran those steps directly in JS. The incoming VM used eight exchanges for native empty and nine for WASM. These included separate returns for state lookup, release flags, tracking, lifecycle, image retention, checkpoint marker and availability of free. WASM also executes the explicit free. The previous native wrapper measurement of 27.1 µs for those eight exchanges accounts for part of the observed 48 µs increase. These timings came from separate runs and cannot be subtracted precisely.

Rust now gathers the internal tracking and lifecycle fields with the release flags. When both are absent and the release plan selects immediate sealing, Rust proceeds without two redundant round trips. A join, interruption or tracker callback continues through the full state check. This preserves the ordering of public getters, checkpoint and release.

## Hardware counters for the positional penalty

I reused the incoming frame-pointer addon with the updated host and checked the same 36-exchange empty trace. I recorded cycles, instructions, branch misses and L1 instruction-cache load misses at 901 Hz using frame-pointer stacks. The isolated run replayed the trace about 120,000 times. The mixed run created 7,200 fresh sessions. I summed sampled periods under the exchange callback and divided by calls. These are estimates with 2,971–3,409 attributed samples per isolated event and 702–893 per mixed event.

| Per native exchange | Isolated | After real host work |
|---|---:|---:|
| Instructions | 6,007 | 6,104 |
| Cycles | 3,357 | 11,067 |
| Branch misses | 4.1 | 36.1 |
| L1 instruction-cache load misses | 72.8 | 86.2 |

With about the same instruction count, cycles per instruction rose from 0.56 to 1.81. Branch misses rose almost ninefold. This supports a working-set and prediction penalty on re-entry. Sampling cannot assign all 7,710 extra cycles to one stall source. The counters belong to the profiling addon, not the release timings below.

## After reuse

The release build constructed zero new machines after warmup on both workloads and backends. The updated implementation writes command words from borrowed operands and reuses word, fact and register buffers. With no active tracker or lifecycle, close now needs six native or seven WASM exchanges.

I timed the binding call within the workload, including the wrapper's clock overhead. The figures below are medians of three block means with ranges, after 100 warmups and then 400 empty or 80 manual operations per block. Replay uses the same requests with rebased tickets, validates 50 iterations word for word and reports the median of 12 timing blocks. All exchange columns are µs per exchange. Close is the total time inside exchanges for one close.

| Backend | Operation | Exchanges | Replay | In workload [range] | Close µs |
|---|---|---:|---:|---:|---:|
| Native | Empty | 34 | 0.784 | 2.915 [2.876–3.085] | 16.1 |
| Native | Manual | 173 | 0.844 | 2.949 [2.910–3.129] | 20.7 |
| WASM | Empty | 35 | 0.606 | 3.317 [3.231–3.351] | 19.8 |
| WASM | Manual | 174 | 0.602 | 3.485 [3.426–3.814] | 24.1 |

The separate view and render callback probe measured 0.889 and 1.123 µs per exchange on native and 0.614 and 0.837 µs on WASM. Isolated benchmarks meet 1.5 µs. All four in-workload measurements exceed it.

For the revised manual workload I rotated live, recorded command replay, arch9 and int25 in 12 blocks of ten operations. The three setup turns still account for 109 exchanges. Values below are µs for those turns alone. Paired differences are medians [Q1–Q3].

| Backend | Live | Replay | Arch9 | Live − replay | Replay − arch9 |
|---|---:|---:|---:|---:|---:|
| Native | 2,601 | 2,353 | 2,036 | 324 [116–640] | 320 [84–548] |
| WASM | 3,125 | 2,947 | 3,007 | 231 [58–704] | 73 [−408–400] |

Native setup has a measurable residual even when replay supplies the commands. The revised WASM residual spans zero. Session creation alone shifted by about 204 µs between WASM empty replay and arch9 in this phase probe. The instrumented controls isolate phases, and the uninstrumented release pairs determine acceptance.
