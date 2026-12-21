# M5B arch 3 — history, tools and JSON capture

Starting at `5ec6d1f0`, core ABI 944. Handwritten core falls from 11,390
to 10,971 (−419). Charged lines fall from 6,017 to 5,597 (−420).
No exemptions were added. A one-line change in the existing host shell
accounts for the difference.

Rust drives initial journal admission and transfer, image projection and
placeholder reuse. The first attempt removed the text window and
sent each row through the Rust candidate queue. The 150,000-entry
native test exceeded its 20-second limit twice. The second attempt
restores the parent's batched reads and keeps history-batch charged.
Image traversal also exceeded the 500-step test limit on native.
It now uses a host for-of loop with a cached Rust visitor, which keeps
iterator advancement in JS and the traversal decisions in Rust. Compaction keeps the live stream and
awaits in JS. Rust now selects when to collect a report, forward an error,
finish the provider scope and publish the model batch. The remaining
compaction orchestration, plain-clone fast path, history identity cache
and packed replay adapter remain charged.

The JSON descriptor walk tests a current path for cycles and revisits
sibling aliases. Schema capture uses the bounded Rust snapshot traversal.
Rust owns tool selection, argument preparation, error classification and
the MCP bridge capabilities. The tool argument adapter was deleted.
Callbacks exposed to interceptors keep JS function shapes. The around
hook reads its call member before obtaining the context, and a failed
invocation uses the previously read method to produce the engine error.
Denial and around iterators retain their next methods across steps.

## Counts per operation

The comparison runs scripts/perf/tool-live-count.mjs with archived parent
packages and carriers, then with the rebuilt candidate. Named totals
include cached entries in parentheses. Native low-level counts use the
difference between six and two operations divided by four. WASM counts
come from imports during each operation. These are counts only.

| Operation | Native named (cached) | N-API | WASM named (cached) | WASM imports |
|---|---:|---:|---:|---:|
| tool-dispatch | 8 (0) → 9 (1) | 738 → 800 | 9 (0) → 10 (1) | 501 → 556 |
| tool-around | 9 (1) → 10 (2) | 825 → 904 | 10 (1) → 11 (2) | 572 → 639 |
| program-4 | 75 (45) → 86 (46) | 2706 → 3542 | 76 (45) → 87 (46) | 1768 → 2565 |
| agent-3x4 | 66 (15) → 91 (27) | 1344 → 2331 | 68 (15) → 93 (27) | 883 → 1778 |
| agent-wrapped | 364 (208) → 389 (220) | 7527 → 8635 | 372 (208) → 397 (220) | 4441 → 5384 |
| history-128 | 1 (0) → 1 (0) | 4 → 4 | 1 (0) → 1 (0) | 0 → 0 |
| history-4096 | 1 (0) → 1 (0) | 4 → 4 | 1 (0) → 1 (0) | 0 → 0 |

Dense replay keeps the same one packed projection per operation at both
sizes. This measures replay of prepared entries and excludes construction.
The tool and program paths now cross for live selection, validation and
freezing. The agent rows see the greatest absolute increases in native
calls. Reusing the frozen descriptor walk and avoiding repeated visits to
detached graphs are candidates for follow-up measurement.

## Verification on the revised carriers

The 198 focused files passed on each backend (1,884 tests each), including
getter traces, callback identity, iterator access, and both large-history
cases at their original limits. The around test sees one call-member read
before context construction, a TypeError and no second invocation.
Tool-audit pins the unminified source message. The packaged test allows the
local variable name to change with minification.

The full forced-native and default suites each passed 8,036 tests with
four skips. All 13 output digests and pinned shared fixtures matched on
each backend. Type checking, generated files, Rust boundaries, the Edge
worker, and public API parity across 32 packages passed. The API check
reported private declaration differences in 24 files. The selected Rust
core tests passed 27/27, with 4/4 host parity tests passing.
Formatting and strict Clippy passed for the workspace and wasm32 carrier.
