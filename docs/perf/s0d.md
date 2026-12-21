# Live tool callbacks on int32y

M5B arch 1 uses int32y (85f6a890, ABI 943) as its control. Both carriers use
the same Rust implementation under `js_glue/tool_flow`. The candidate uses
core ABI 944. The handwritten meter goes from 11,976 to 11,660 (−316), and
debt from 6,384 to 6,126 (−258). The allowlist is unchanged. The reduction
is smaller than the 500-line aim. Execution and review adapters, the broker
receipt bridge and batch teardown still count as debt.

## What crosses

Each loaded carrier supplies a set of stateless functions once via
`coreJsGlue("toolFlow", [])`. A WeakMap keeps them per runtime. Each call
supplies its own live values. No callback, input, pending promise or error
is cached on the Rust entry. Rust selects the before-hook rewrite scope,
dispatches policy waves, matches continuation owners, chooses cancellation
and settlement actions, and drives execution, rendering and review.

The host destructures prepared inputs in order and constructs the context
in the same call as the tool invocation. Render and metadata run together
so a thrown render skips metadata. Rust checks for a thenable with a property
presence test. The existing host promise adapter adopts the value, preserving
the observable getter read and microtask sequence. The non-rewriting path
uses a plain port without binding Rust closures. Only a rewriting policy needs
to keep private replacement state after the call.

## Counting procedure

Use `node scripts/perf/tool-live-count.mjs native` or substitute `wasm`.
Set PRIOR to a control archive containing packages/core/dist, its package
manifest, sdk.node and sdk-wasm. Omit PRIOR for the working build. The probe
checks each result after warmup. The first number counts named binding
exports and prototype calls, the second counts direct calls to the new
cached functions. Bound continuations internal to Rust are excluded from
these two counters. The wrapped workload asserts twelve before and twelve
around invocations on every operation.

For low-level counts, pass the workload name and repetition count after
the backend to run without export instrumentation. On native, count all
Node-API calls with the lane's napi-count probes and difference six and
two repetitions, dividing by four. On WASM, count callable imports per
operation. These are counts only. One-time installation is outside steady
state.

The first implementation used an additional map method invocation from
Rust for every capability lookup. It also built each layer of an empty
review through separate Js calls. The wrapped agent measured 4,923 native
calls, up 3,228 from int32y. The follow-up passes the result of the live
map read to Rust for validation. When there are neither after hooks nor a
notification wave, Rust selects the host constructor that materializes the
entire accepted result at once.

## Counts per operation

Named totals include the direct cached entry calls shown in parentheses.
The top-level export and prototype counts alone were unchanged. Each row
uses six repetitions after warmup.

| Workload | Native named | N-API | WASM named | WASM imports |
|---|---:|---:|---:|---:|
| tool-dispatch | 8 → 8 (0) | 738 → 738 | 9 → 9 (0) | 501 → 501 |
| tool-around | 8 → 8 (0) | 788 → 788 | 9 → 9 (0) | 542 → 542 |
| program-4 | 30 → 40 (10) | 1,459 → 1,691 | 31 → 41 (10) | 828 → 1,029 |
| agent-3x4 | 51 → 66 (15) | 912 → 1,344 | 53 → 68 (15) | 484 → 883 |
| agent-wrapped | 156 → 399 (243) | 1,695 → 4,719 | 164 → 407 (243) | 484 → 2,527 |

For the wrapped agent, S0c added 12,232 − 1,624 = 10,608 N-API calls.
The new flow adds 4,719 − 1,695 = 3,024, a **71.5% reduction in added calls**.
The native counter totals for two and six repetitions were 6,977 and
13,757 on int32y and 16,170 and 35,046 on the final revision. The incremental
cost remains material, particularly the 2,043 extra WASM imports per wrapped
agent. Direct dispatch exercises a separate path and cannot demonstrate
the callback cost. No latency measurements were taken.

## Verification

Both focused runs passed all 1,510 tests in 170 files, including the
callback getter and promise-turn traces. Each backend passed all 13 pinned
output digests and the shared fixtures. Forced-native and default each
passed 8,027 tests with four skipped. Public API parity covered 32 packages.
Both strict Clippy commands, formatting, TypeScript, boundaries, generated
checks and the Edge smoke test passed.
