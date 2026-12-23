# Step 3: classification of the remaining debt

Written on 2026-12-22 against int33h (debt 1,873 in 65 files), before any step 3 code. `rh/` is `internal/rust-host/`. "Left" is the estimated number of lines that stay in TypeScript.

| Class | Lines now | Lines left |
|---|---:|---:|
| Holds SDK decisions, convert to Rust | 1513 | 472 |
| Only connects JS, proposed for the allowlist | 360 | 0 (moved to the allowlist) |
| **Debt after step 3** | | **about 472** (target ≤571) |

- Step 2 may change files in groups b and c. Check this list again when step 2 ends.
- Allowlist proposals are not approved here. The reviewer approves each file separately, never in a conversion batch.
- No logic may be hidden in lookup tables, templates or generated code.

## a. History and compaction

Now 405 lines, about 115 left.

| File | Now | Left | What moves and what stays |
|---|---:|---:|---|
| rh/history-batch.ts | 126 | 15 | Replay packet encoding, run-length rows, row validation order and the reply width are SDK decisions. JS keeps one ordered read of the live rows and the freeze. |
| rh/run-engine-compaction.ts | 91 | 30 | Selection, commit packets, error fields and timer choice go to Rust. JS keeps the host effects (timer, abort, iterator). |
| rh/run-engine-history.ts | 70 | 25 | Contiguous window, row acceptance and detached/open routing go to Rust. JS keeps the published rows and the public method object. |
| rh/history-host.ts | 46 | 25 | The retained-limits map and lifecycle choice go to Rust. JS keeps the capability list. |
| rh/run-history-handle.ts | 39 | 8 | Whether a caller history can be shared is an SDK decision. |
| rh/initial-history.ts | 33 | 12 | First-packet encoding and the admitted map go to Rust. |

## b. Run engine and tools

Now 256 lines, about 95 left.

| File | Now | Left | What moves and what stays |
|---|---:|---:|---|
| rh/run-engine.ts | 74 | 20 | Capture layout, session view, capability facts and lease comparison go to Rust. JS keeps the ordered user reads. |
| rh/run-turn-port.ts | 66 | 35 | Mostly capability wiring for openTurn. The direct-port error timing goes to Rust. |
| rh/run-engine-tools.ts | 61 | 25 | Body state, result assembly and context fields go to Rust. JS keeps the user execute call. |
| agent/tool/single-dispatch.ts | 55 | 15 | Fallback choice, deadline and teardown order go to Rust. |

## c. Managed team

Now 284 lines, about 85 left.

| File | Now | Left | What moves and what stays |
|---|---:|---:|---|
| rh/run-managed-team.ts | 138 | 45 | Member slots, holds, deliveries and method signatures go to Rust state. JS keeps the capability list. |
| rh/run-worker-setup.ts | 78 | 20 | Hook ordering, overlay facts and layer merging go to Rust. |
| rh/run-team-catalog.ts | 68 | 20 | Descriptor hydration, handler choice and projection go to Rust. JS keeps the public tool closures. |

## d. Small files

Now 568 lines, about 177 left.

| File | Now | Left | What moves and what stays |
|---|---:|---:|---|
| rh/run-entropy.ts | 56 | 5 | ID formatting, retry and zero checks go to Rust. Share one raw draw effect with platform-effects. |
| rh/platform-effects.ts | 49 | 25 | Keep the clock read and the raw entropy draw. The retry loop goes to Rust. |
| rh/run-catalog-capabilities.ts | 43 | 8 | Table selection and execution-mode choice are SDK decisions. |
| rh/run-session-call-config.ts | 31 | 8 | Field selection from flags goes to Rust. |
| rh/run-hook-timing.ts | 30 | 10 | The deadline race outcome goes to Rust. JS keeps the race itself. |
| rh/run-engine-history-packet.ts | 29 | 8 | Packet prefixes and splitting go to Rust. |
| rh/history-freeze.ts | 27 | 12 | The published-nodes policy goes to Rust. JS keeps the freeze and descriptor hooks. |
| rh/run-skill-discovery.ts | 26 | 6 | Pending versus catalog routing and the timeout scope go to Rust. |
| rh/run-turn-input.ts | 23 | 8 | The route map and its replacement rule go to Rust. |
| rh/tool-admission.ts | 20 | 8 | The error replacement rule goes to Rust. |
| agent/tool/argument-input.ts | 19 | 5 | The host-integrity check goes to Rust, using the primordials captured at init. |
| rh/run-engine-observer.ts | 19 | 8 | Detach on timeout and swallowing observer errors are SDK decisions. |
| rh/run-memory-handle.ts | 19 | 6 | Whether a caller memory can be shared is an SDK decision. |
| agent/mode/support/marker-text.ts | 18 | 8 | Keep one binding form and remove the duplicate word path. |
| agent/tool/output-schema.ts | 17 | 6 | Encoding and the verdict name go to Rust. |
| agent/tool/output-schema-facts.ts | 10 | 0 | Canonical JSON goes to Rust. Delete the file. |
| composition/agent/public-message.ts | 17 | 4 | Removing provider state is an SDK decision. |
| embedding/item-cursor.ts | 17 | 3 | Text joining goes to Rust. |
| rh/run-delivery-policy.ts | 16 | 8 | Stop conditions go to Rust. Step 2 may already replace this loop. |
| rh/run-descriptor.ts | 16 | 4 | Bounds and descriptor validation go to Rust. |
| agent/memory/token-estimator-host.ts | 14 | 4 | Detached-content validation goes to Rust. |
| agent/loop/turn/repetition.ts | 11 | 4 | Key construction goes to Rust. |
| rh/program-config.ts | 11 | 5 | Fold into the admission call. |
| rh/run-spill-reader.ts | 11 | 3 | The reserved-name rule goes to Rust. |
| rh/model-error.ts | 10 | 6 | Keep only the path without a runtime. |
| rh/inactive-observation.ts | 5 | 5 | Small set check. Convert only together with its callers. |
| rh/run-work-clock.ts | 2 | 0 | The "auto" rule goes to Rust. Delete the file. |
| agent/team/managed-config.ts | 2 | 0 | Defaults go to Rust. Delete the file if they are not public. |

## Proposed for the allowlist

| File | Lines | Reason |
|---|---:|---|
| stream/abort-race.ts | 40 | Races a user promise against an AbortSignal: listeners, promise settlement and cleanup only. |
| rh/history-images.ts | 29 | Binds the Rust image functions to JS clone and freeze callbacks. |
| rh/run-program-question.ts | 29 | Public tool closure around a Rust handle, with try/finally release. |
| rh/run-tool-after.ts | 28 | Wraps user interceptor callbacks and their promises. Rust decides the review. |
| agent/team/rust-model-tools-host.ts | 24 | Forwards to the Rust managed-controls functions with JS callbacks. |
| rh/integration.ts | 22 | Installs the companion host symbol. Every action is a Rust call. |
| rh/mcp.ts | 22 | Installs the MCP bridge getter. Lazy loading of Rust functions only. |
| agent/accounting/error.ts | 21 | Public error class and its code constants. |
| primitives/json-check.ts | 16 | Passes captured reflection functions to Rust. |
| agent/team/composed.ts | 15 | Public class and option types. |
| agent/tool/execution.ts | 15 | Public backend types and the local backend object that calls a user function. |
| agent/tool/schema-snapshot.ts | 14 | Passes captured reflection functions to Rust. |
| agent/tool/preparation-effects.ts | 13 | Callback list for one Rust call. |
| agent/team/managed-task-host.ts | 10 | Connects a Rust task to JS callbacks and a promise. |
| composition/delivery/ack.ts | 9 | Public error class and one Rust call. |
| rh/session-receiver.ts | 9 | Creates the public session object with its property descriptors. |
| agent/tool/tool-runtime.ts | 8 | Runtime presence guard. |
| platform/unsupported-error.ts | 8 | Public error class. |
| rh/program-handles.ts | 6 | WeakMap identity for user tools. Rust assigns the number. |
| agent/accounting/delivery/data-error.ts | 5 | Error class. |
| rh/tool-interceptor-decisions.ts | 5 | Single Rust call. |
| rh/agent-hook-stop.ts | 4 | Error class. |
| internal/rust-runtime/member-error.ts | 4 | Produces the engine TypeError for a missing member. |
| primitives/freeze.ts | 4 | Single Rust call. |

## Corrections (2026-12-23)

- **managed-config.ts:** its two constants are public. They stay.
- **argument-input.ts, item-cursor.ts, token-estimator-host.ts, history-freeze.ts, history-batch.ts, tool-admission.ts, model-error.ts:** after conversion they only read caller objects once, freeze results or call a caller function. They are candidates for the separate allowlist review.
- **run-turn-port.ts:** a candidate only after its direct-port error timing moves to Rust.
- **run-engine.ts and run-engine-tools.ts:** step 2 owns them. `validRunGuards` is used only by tests; delete it together with its "guards" operation.
- **Generated files with logic:** run-receipts.ts, embedding/item-scan.ts and primitives/graph-flags.ts are generated, so the debt count does not include them. Step 4 must report them.
- With every candidate approved, the estimate is about 490 lines (target ≤571).

## Allowlist review (2026-12-23)

The reviewer read each file after the conversion and approved it separately from the conversion commits. The reasons are in `scripts/measure-core-debt.mjs`.

- **Approved:** the 32 files listed at the end of the allowlist. They define public classes, forward to one Rust call, supply JS callbacks, or read caller objects once.
- **Not approved, still debt:** run-managed-team.ts, run-team-catalog.ts, run-worker-setup.ts, run-engine.ts, run-engine-tools.ts, history-host.ts, run-history-handle.ts, run-engine-history.ts, run-turn-input.ts, run-engine-observer.ts, run-delivery-policy.ts, run-descriptor.ts and the smaller files. They still build SDK records or choose a path.
- **Loops that stay in JS:** history-freeze.ts, history-batch.ts and run-engine-history.ts visit every row or property. In Rust each visit would cost a crossing.
