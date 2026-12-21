# W4g live engine experiment

The initial experiment used wire 3 (`0951ed13`), core ABI 941. Direction B
was approved. The promoted version uses int32y (`85f6a890`), core ABI 945.
Move the three engine flows into Rust using the live Js interface. Compare
handwritten lines, debt and boundary traffic. No elapsed time measurements.

## Scope

The engine callback binds the private run state as a JavaScript argument.
The JS collector can trace the reference from the bound method back to its
owner. Rust dispatches effects and owns the continuation logic. It selects
adapter, transport or registry at dispatch time, observes each cursor batch,
settles accounting, and manages tool preparation, policies and around waves.
The host keeps live iterator and abort plumbing, JS callbacks, the existing
batch promise join and teardown helpers. The run-profile tables for these
operations were removed. A test-only profile query uses the same Rust
functions that admit the real operation.

## Initial experiment on wire 3

Using `node scripts/measure-core-debt.mjs --json` with the wire 3 allowlist
unchanged. All three target modules stay charged, including type contracts.

| Module | Handwritten before | After | Debt before | After |
|---|---:|---:|---:|---:|
| run-engine-effects | 326 | 70 | 326 | 70 |
| run-engine-model | 207 | 67 | 207 | 67 |
| run-effect-ports | 149 | 29 | 149 | 29 |
| run-effect-policy | 14 | 0 | 14 | 0 |
| run-effect-lifetime | 88 | 81 | 0 | 0 |
| run-profiles | 44 | 15 | 0 | 0 |
| run-turn-port | 103 | 103 | 103 | 103 |
| Whole core | 12,106 | 11,540 | 5,866 | 5,336 |

The three main modules lose 516 lines. Removing the policy helper, moving
model capability selection out of lifetime plumbing and removing precomputed
profiles bring the total to 566 handwritten lines and 530 debt lines removed.
The turn port retains a plain condition for terminal-only delivery and stays
charged. The experiment uses the original allowlist for both counts, so the
previously exempt 44-line profile file contributes no debt savings.

### Initial boundary counts

The original native estimate came from one differential pair of processes.
The added calls on agent-3x4 included 1,386 property reads and 1,371
element reads. The latter include the native carrier loading cached keys.
The estimates below apply 50 ns per added Node-API call and 0.6 ns per
added WASM import. They exclude allocation, GC and Rust work.

| Operation | Node-API before → after | WASM imports before → after | Estimated native / WASM increase (µs) |
|---|---:|---:|---:|
| agent-3x4 | 911.5 → 6,449.75 | 484 → 4,423 | 276.91 / 2.36 |
| agent-stream-3x4 | 940 → 6,479.25 | 490 → 4,432 | 276.96 / 2.37 |
| embedMany | 4,006.5 → 4,005.25 | 3,294 → 3,294 | no added calls |
| program-4 | 1,458 → 3,841.5 | 828 → 2,578 | 119.18 / 1.05 |
| team-3 | 910 → 4,586 | 418 → 3,156 | 183.80 / 1.64 |

## Probe design

Use the same scripts on both archived distributions. Set `PRIOR` to the
archive root containing `packages/core/dist`, `sdk.node` and `sdk-wasm`.
Each process loads one backend, primes one operation and checks each output.
The agent cases run three turns with four tools each. The uncached embedMany
case uses three inputs and two sequential batches, reversing the response
order inside each batch to exercise projection.

* `node --experimental-transform-types scripts/perf/w4g-count.mjs wasm agent-3x4 6`
  counts entry calls and function imports around each operation. Substitute
  the workload name and backend for the other rows. Entries include exported
  functions, constructors and configurable prototype methods. Callbacks
  installed by Rust on a live JS object are outside that named export count.
* On native, use `perf stat -x, -e 'napi:*'` with probes on all 146 exported
  Node-API functions in this Node build. Subtract the two-operation process
  total from the six-operation process total and divide by four. This removes
  fixed startup work. Finalizers and process cleanup can still affect the
  estimate, so fractional native calls are possible.
* `node --experimental-transform-types scripts/perf/w4g-pacing.mjs native`
  compares the microtask index of stream, iterator next/return, parse and
  execute calls, plus completion, against the archived parent. Repeat with
  `wasm`. The counter uses queued microtasks without reading a clock.

## Named entries per operation

Set `W4G_DETAIL=1` to print counts by export and runEffects operation.
In both backends every added entry was a `coreJsGlue("runEffects", …)`
call. The last two columns break down the increase on each backend.

| Operation | Native before → after | WASM before → after | bindEffects | sessionSources |
|---|---:|---:|---:|---:|
| agent-3x4 | 51 → 57 | 53 → 59 | +3 | +3 |
| agent-stream-3x4 | 54 → 60 | 56 → 62 | +3 | +3 |
| embedMany | 32 → 32 | 33 → 33 | 0 | 0 |
| program-4 | 30 → 31 | 31 → 32 | +1 | 0 |
| team-3 | 64 → 72 | 67 → 75 | +4 | +4 |

The counts exceed the earlier no-added-crossings goal. Each bind exposes
a run's live capabilities. The session source query checks tool and context
requirements before a run starts. The Rust functions installed on each
object also cross the runtime boundary when called. The low-level counts
below capture work inside those callbacks. The new engine modules total
2,242 physical Rust lines including comments and blank lines.

## Initial compatibility evidence

* Both workspace and wasm32 Clippy passed with warnings denied. Formatting,
  Rust boundaries, TypeScript and public API parity passed. Parity covered
  458 value names and 183 recursive declaration pairs across three packages.
* Focused native passed 1,350 with two skips in 169 files. Focused WASM passed
  1,349 with two skips and one timeout in the embedding observation property
  test. The single isolated rerun passed all four tests in that file.
* The new lifetime tests cover the registry receiver, synchronous throw
  identity, accounting callback arguments, getter order and report selection.
  The public, role and team getter log matched wire 3 on both carriers
  (SHA-256 `e8c9fe5401e19fc9f163289b0bee321e2694d8650f450037ce83880bbe845902`).
  Embedding cache miss, mixed and hit callback logs matched as well.
* Both distributions and both backends produced identical callback traces
  at every observed microtask position. Completion was at index 163 for
  agent-3x4 and 211 for agent-stream-3x4. Trace SHA-256
  `cb587530094a25d870eca28e60f82ced9a93b01555f9475734566eaba8ed8096`.
  These scripted traces cover the exercised paths only.
* Agent, stream, program and team output digests matched the checked-in
  references in `scripts/perf/arch16/outputs.json`. The three embedding
  projections and callback digests matched the parent. Packed shared fixtures
  pinned native and WASM separately with the native addon disabled for WASM.
  Both produced SHA-256
  `877d554f93acaad55dd0d8e89d081c1eefb04f757c0741da573c1ae932b75c10`.


## M5B wire 1 on int32y

The original full-suite run was interrupted for promotion. The release
checks below apply to the promoted revision. All three target files remain
charged. The only allowlist edit updates the explanation for run-profiles.

| Module | Handwritten before → after | Debt before → after |
|---|---:|---:|
| run-engine-effects | 326 → 77 | 326 → 77 |
| run-engine-model | 207 → 75 | 207 → 75 |
| run-effect-ports | 149 → 29 | 149 → 29 |
| run-effect-policy | 14 → 0 | 14 → 0 |
| run-effect-lifetime | 88 → 81 | 0 → 0 |
| run-profiles | 44 → 15 | 0 → 0 |
| run-turn-port | 103 → 103 | 103 → 103 |
| Whole core | 11,976 → 11,425 | 6,384 → 5,869 |

The port keeps the admission plan and the opening handles in Rust. A plain
tool launch can use the current stack. Timers and work clocks keep their
resumable state. Two host helpers attach the live JS getters to the model
and effect objects. Rust owns the values those getters expose.

Ordered slot reads borrow the receiver once per group and stop on the
first exception. Native uses named properties for private slots, avoiding
the extra array read to materialize a cached key. WASM uses its existing
static keys. A group still incurs one low-level property read per field.
The correlation group intentionally reads conversationId twice.

### Counts per operation on the promoted revision

Native low-level figures are the median of three differential samples on
each side. The named entries and WASM imports were identical across samples.
The named entry increases on both carriers are still entirely bindEffects
and sessionSources as detailed above.

| Operation | Named native | Named WASM | Node-API | WASM imports |
|---|---:|---:|---:|---:|
| agent-3x4 | 51 → 57 | 53 → 59 | 911.75 → 5,019.25 | 484 → 3,745 |
| agent-stream-3x4 | 54 → 60 | 56 → 62 | 939.5 → 5,052.5 | 490 → 3,754 |
| embedMany | 32 → 32 | 33 → 33 | 4,007.75 → 4,002.25 | 3,294 → 3,294 |
| program-4 | 30 → 31 | 31 → 32 | 1,460 → 3,390.5 | 828 → 2,385 |
| team-3 | 64 → 72 | 67 → 75 | 918.5 → 3,473.5 | 418 → 2,460 |

On agent-3x4 the additional native calls fell from 5,538.25 in the original
experiment to 4,107.5 in the promotion, a 25.8% reduction. Additional WASM
imports fell from 3,939 to 3,261. The native agent sample range was
911.5–912.5 on int32y and 5,016.75–5,021 after the port. The native stream
range was wider at 5,046.75–5,159.25 after the port. The small embedMany
difference is within the variation of process totals. These are call counts
only. No latency or throughput benchmark ran.

### Verification on ABI 945

Both exact Clippy gates, formatting, boundaries, TypeScript and API parity
passed. Focused suites each passed 1,361 tests in 171 files with two skips.
The added grouped-read tests verify that the first thrown getter stops
admission with the same error object and that distinct conversation and
session reads keep their respective values. The four workload digests,
embedding traces, getter logs, microtask positions and pinned shared digest
matched the control and the recorded hashes above.

The full forced-native suite and the full default suite each passed 8,028
tests with four skips. Both ran against the promoted code without a retry.
