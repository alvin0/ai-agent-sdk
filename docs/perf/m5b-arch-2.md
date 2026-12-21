# M5B arch 2 — tool callbacks, program children and deadlines

Base `69fa98c4`, ABI 944. Rust now drives before invocation and settlement,
one denial at a time, around-hook adoption and expiry, and review failures.
It checks the live Promise and Object members where the original callbacks
observed them. The host awaits denial promises and keeps the signal, timers,
listener identities and pending resolver pairs. Escaped next callbacks bind
an execution-local state object. The entry cache holds only static functions.

Rust owns the child generation and argument maps through live handles. It
checks plain-argument eligibility after JSON and the publication clock, keeps
load failures separate from releases, and chooses execution, notification,
review and approval paths. The host still binds tools, accesses the catalog,
preserves the original UTF-16 request during suffix insertion, and disposes
linked cancellation scopes. Rust selects timeout outcomes and teardown errors.
The host still schedules timers and races live promises.

## Accounting

Handwritten core 11,674 → 11,390 (−284). Debt 6,140 → 6,017 (−123).
This misses the 500-line aim. Much of the deleted code was already exempt.
No exemption added. Deleted program-authority and tool-expiry. Program-handles
and run-tool-after are still charged. History is a separate unit.

Counts use scripts/perf/tool-live-count.mjs and the archived parent JS and
carriers. Named totals include cached entry invocations. Native low-level
counts subtract the two-operation total from the six-operation total and
divide by four. WASM counts instrument imports directly.

| Workload | Native named (cached) | N-API | WASM named (cached) | Imports |
|---|---:|---:|---:|---:|
| tool-dispatch | 8 (0) → 8 (0) | 738 → 738 | 9 (0) → 9 (0) | 501 → 501 |
| tool-around | 8 (0) → 9 (1) | 788 → 825 | 9 (0) → 10 (1) | 542 → 572 |
| program-4 | 40 (10) → 75 (45) | 1691 → 2706 | 41 (10) → 76 (45) | 1029 → 1768 |
| agent-3x4 | 66 (15) → 66 (15) | 1344 → 1344 | 68 (15) → 68 (15) | 883 → 883 |
| agent-wrapped | 399 (243) → 364 (208) | 4719 → 7527 | 407 (243) → 372 (208) | 2527 → 4441 |

The extra program entries perform generation and source checks, child
admission, approval and body execution, and publication. The wrapped agent
no longer posts next and callback settlement through separate TS adapters.
Its low-level counts still rise because bound callbacks read the slot and
policy state and build receipts in Rust. The measurements show the cost of
ownership transfer. They do not establish a speedup. Both simple dispatch
and agent-3x4 stayed flat. The tests cover live Promise.resolve lookup before
hook entry, Object.assign and Object.hasOwn getter failures, and sequential
denial callbacks that preserve the original receiver.

## Runtime installation across module resets

The first forced-native run failed all 11 copilot login CLI cases. Adding
the diagnostic helper in arch 1b had moved the installed binding into a
shared chunk. The CLI tests reset modules and retain the runtime entry,
so reloading that chunk lost the binding. Giving the helper its own
internal JS build entry kept selection state in the retained entry.
The 11 cases passed on the rebuilt package without changing mocks,
package exports or minification. Counts were identical after rebuilding.

## Verification

The full forced-native and default suites each passed 8,033 tests with
four skipped. The focused set passed 1,516 tests in 171 files on each
carrier, including the getter traces. All 27 selected core Rust tests and
four runtime parity tests passed. Both carriers matched the pinned digests
and shared fixtures. TypeScript, generated output, boundaries, public API
parity across 32 packages, Edge smoke, cargo fmt and strict workspace and
wasm32 Clippy passed. ABI remains 944. No timing benchmarks ran.
