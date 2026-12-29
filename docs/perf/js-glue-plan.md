# Shrinking `js_glue`

Decided by the maintainer on 2026-12-28. The same day the goal changed: see [rust-core-first.md](../plans/rust-core-first.md). The aim is not fewer lines here, but a core that a Rust application uses without JavaScript. This file keeps the stages, the measurements and what happens to each part. The classes A to D and the rules that exist only in `js_glue` are in [architecture-audit.md](architecture-audit.md).

`rust/core/src/js_glue` is Rust code that drives live JavaScript objects field by field. It has about 166,000 of the 334,000 lines of Rust in the core that are not type declarations. Two costs come from it:

- **Time.** One event of a model stream needs about 190 calls between Rust and JavaScript.
- **Reuse.** A package for another language cannot use rules and flows that exist only there.

The user's own functions (tools, hooks, event listeners, a custom `fetch`, an own model adapter) stay in JavaScript. Each needs one call. Everything around them moves to the host-neutral part of the core.

## Target shape

1. Rust owns the state of a run: the parser of the stream, the open call, the accounting, the history, the queue of events.
2. JavaScript passes one packet per step: bytes of the network, the result of a tool, the answer of a hook. Rust returns one packet: the next effects and the finished events.
3. A thin adapter turns a packet into the objects that the public API promises, and only when somebody reads them.
4. Every moved flow has a test in plain Rust that runs it without JavaScript.

## Order

| Stage | Part | Why | State |
|---|---|---|---|
| G1 | Network and events: the way of a chunk from the socket to the listener | the largest cost per token | done on 2026-12-28 |
| G1b | A delta with a listener or a stream reader | about 40 µs per delta, 0.1.19 needs about 5 | done on 2026-12-28 |
| G2 | Hooks: interceptors, `around`, lifecycle hooks, turn hooks, the events of a tool call, and the start of parallel tools | about 400 calls for one interceptor. A stop at one narrow moment could still start the second of two parallel tools | done on 2026-12-28 |
| G3 | Observation and `AgentRuntime` | 1.7 to 2.5 times the CPU of 0.1.19 | done on 2026-12-28, two goals missed |
| G4 | Model calls, direct runs, and a request with tools that is read as a stream | fixed cost of every small request | done on 2026-12-29. Creating a session was tried and taken back, it moves to phase 2 |
| G5 | Other paths that are slower than 0.1.19: `embedMany`, starting a runtime, provider plugins, MCP calls, `defineAgent` | 2 to 5 times the time of 0.1.19, and up to 72,000 calls for one `embedMany` | paused. Becomes slices of phase 3 |
| The rest | See [The rest](#the-rest) | rules that a Rust application needs | slices of phases 1 to 4 |

A single tool call is already faster than in 0.1.19 and is not a stage of its own.

What stays at the end is a binding layer that calls the user's functions and holds live objects. It contains no rule and no flow of the SDK. The core is optimized at the same time, not after it.

## Measurements

`c70-areas.mjs` measures the cost of one unit by difference, for example a run with 600 deltas against a run without. Times are CPU in microseconds, on a quiet machine. Calls are counted on WebAssembly. "Before" is the build of 2026-12-28 04:52, "Now" the build after stage G4, one run with 15 rounds for each backend on 2026-12-29 at 02:05. "0.1.19" is from the same runs. "≈0" means that the cost is smaller than the noise of the method, which is about 50 µs for hooks. Single runs of a tool call or a hook on WASM differ by up to 200 µs.

Other projects use the same machine, but it was quiet for these runs (load about 1). A second native run gave the same picture: no tool 0.80 times the CPU of 0.1.19 (first run 0.77), one tool 0.91 (0.83), stream 1.13 (1.23), observation 1.24 (1.16), 3 x 4 tools 0.61 (0.59), 8 x 12 tools 0.32 (0.32), runtime 1.46 (1.34), direct 1.05 (1.00).

| Part | Unit | 0.1.19 | Before, native | Now, native | 0.1.19, second run | Before, WASM | Now, WASM | Calls to JS | Calls to Rust |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Tool | one tool call | 422 | 120 | 109 | 513 | 129 | 176 | 166 → 23 | 13 → 2 |
| Tool | one tool call, stream read | 359 | 269 | 203 | 471 | 258 | 327 | 463 → 218 | 27 → 12 |
| Hook | interceptor before or after | 56 | 217 | 82 | 16 | 268 | 114 | 398 → 11 | 13 → 2 |
| Hook | lifecycle Pre/PostToolUse | 177 | 340 | 143 | 211 | 421 | 241 | 427 → 14 | 15 → 3 |
| Hook | around interceptor | 132 | 224 | 100 | 24 | 236 | 101 | 569 → 25 | 17 → 3 |
| Hook | beforeStep or afterToolBatch | 110 | 352 | 268 | 204 | 344 | 325 | 181 → 0 | 10 → 2 |
| Event | text delta to onEvent | 3 | 45 | 12 | 3 | 37 | 12 | 17 → 1 | 2 → 1 |
| Event | text delta to a stream reader | 1 | 40 | 12 | ≈0 | 36 | 12 | 17 → 1 | 2 → 1 |
| Network | chunk of an own adapter | 18 | 17 | 5 | 16 | 12 | 5 | 30 → 0 | 4 → 0 |
| Network | SSE event of OpenAI, run | 38 | 193 | 20 | 38 | 209 | 24 | 176 → 1 | 16 → 2 |
| Network | SSE event of OpenAI, stream | 35 | 161 | 40 | 36 | 162 | 39 | 166 → 3 | 156 → 3 |
| Request | no tool | 2,688 | 2,592 | 2,082 | 2,516 | 2,944 | 2,286 | 3,255 → 2,011 | 144 → 107 |
| Request | one tool | 4,283 | 4,865 | 3,557 | 3,659 | 4,954 | 4,152 | 5,549 → 2,996 | 268 → 194 |
| Request | one tool, stream | 4,024 | 6,132 | 4,958 | 3,996 | 6,303 | 5,923 | 6,879 → 3,883 | 362 → 263 |
| Request | one tool, observation | 5,983 | 14,065 | 6,944 | 5,705 | 16,507 | 9,019 | 22,605 → 3,748 | 804 → 316 |
| Request | 3 steps x 4 tools | 11,399 | 9,015 | 6,685 | 10,421 | 9,955 | 7,321 | 11,092 → 4,585 | 599 → 342 |
| Request | 8 steps x 12 tools | 58,132 | 28,477 | 18,490 | 56,713 | 29,604 | 22,190 | 36,818 → 9,857 | 2,488 → 825 |
| Request | runtime, OpenAI, no tool | 6,898 | 14,093 | 9,264 | 7,348 | 18,761 | 11,165 | 18,061 → 6,477 | 816 → 417 |
| Request | direct turn, one tool | 2,300 | 2,988 | 2,312 | 2,252 | 3,740 | 2,594 | 2,776 → 1,343 | 137 → 103 |

Calls of an SSE event with a stream reader include clean-up after the run in the first count.

## Stage G1

- The providers of the SDK (Responses, Chat Completions, Anthropic Messages, Gemini Interactions) have one path from the bytes to the run, in `rust/core/src/provider_http/stream.rs`. A test in plain Rust runs it from the bytes to the history of a run.
- An adapter of an application and a wrapped iterator keep the general path, with one packet per read.
- `js_glue` has 162,510 lines (before: 165,898, tests included). Most of the lines that went away belonged to an older model round that the engine did not use any more. The new path itself replaced about 500 lines.
- Core WASM: 29,570,662 bytes (before: 29,885,118).
- 9,225 tests pass on native and on WASM, 769 upgrade tests pass on 0.1.19, and the comparison probes have the same results as before.

## Stage G1b

- The step that translates the bytes hands a delta to the engine in Rust. A visible delta comes back as its text and two numbers. JavaScript completes the event from the open block. Each delta is still a transition of its own, so a listener can stop, steer or inject at any of them.
- This also works with observation, which `AgentRuntime` has on by default.
- `js_glue` has 162,425 lines. Core WASM: 29,335,320 bytes.
- 9,233 tests pass on native and on WASM, 775 upgrade tests pass on 0.1.19, and the comparison probes have the same results as before.

## Stage G2

- The engine issues one effect for a hook, a tool call or a lifecycle wave, and takes one receipt. JavaScript calls the user's functions, holds their live values, signals and timers, and copies the fields that the engine asks for. Which hook runs, what an answer means, deadlines, retries and permissions stay in Rust (`run_engine/hook_port.rs`, `run_engine/schedule/group.rs`). A test in plain Rust drives a turn through every kind of hook.
- The engine now asks a group of parallel tools for its mode before it announces the first call, as 0.1.19 does. A stop in this moment no longer starts the second tool, and an interceptor no longer misses its first call.
- `js_glue` has 158,128 lines (before: 162,425). TypeScript grew by 1,225 lines net. Core WASM: 28,991,092 bytes (before: 29,335,320). Debt: 563.
- 9,244 tests pass on native and on WASM, 786 upgrade tests pass on 0.1.19, and the comparison probes have the same results as before or fewer differences.
- Goals that were missed: the CPU goals of 60 to 100 µs hold for `around` only. What is left is the ordinary work of the engine for one transition of a turn, not calls to JavaScript.
- Known difference: the moment at which `isConcurrencySafe` is called. With lifecycle hooks 0.1.19 does not call it at all, and the answer has no effect there. The tools run in the same order and with the same parallelism.

## Stage G3

- The engine owns the record of an event until the queue takes it. JavaScript passes a ticket on and sees a record only when an exporter, a processor or a diagnostic read asks for it. Admission, privacy, limits, batches, pauses, retries and the report are in Rust without JavaScript (`observability/pipeline.rs`, `composition/queue/work.rs`). A test in plain Rust goes from a turn to a settled batch.
- An exporter adds 633 calls to JavaScript to a request with one tool (before: 14,701). A request of `AgentRuntime` makes 7,905 calls (before: 15,401).
- A hook that can replace the arguments of a tool makes the call exclusive without a call of `isConcurrencySafe`, as in 0.1.19. This closes the difference that was known after stage G2.
- `js_glue` has 154,556 lines (before: 158,128). TypeScript grew by 1,026 lines net. Core WASM: 28,876,648 bytes (before: 28,991,092). Debt: 563.
- 9,254 tests pass on native and on WASM, 796 upgrade tests pass on 0.1.19, and the comparison probes have the same results as before or fewer differences.
- Goals that were missed: 6,000 calls for a request of `AgentRuntime` (7,905), and 1.2 times the CPU of 0.1.19 for both rows. About 47 % of the CPU that an exporter adds is the privacy filter in Rust, which builds JSON values and drops them again. This is work for the optimization after `js_glue` is gone.

## Stage G4

- The plan, the attempts, the usage and the report of a model call are in Rust without JavaScript objects (`runtime/model_port`). `js_glue/model_call` and `js_glue/model_stream` are gone. A test in plain Rust goes from the plan to the report.
- A run far below its limit skips the check for compaction without asking JavaScript. A direct run takes one decision per publication. The handle and the timers of a stream belong to its reader.
- 27 operations without a caller are gone.
- A request without a tool makes 2,011 calls to JavaScript (before this stage: 3,082), a direct run 1,343 (2,633).
- **Correction:** the comparison below was made with a TypeScript SDK that V8 had not optimized yet. [product-benchmark.md](product-benchmark.md) has the numbers for a young and a steady process, and they are worse for small requests.
- Against 0.1.19 on native: a simple request, a request with one tool and a direct run take at most 1.05 times the CPU. 3 steps with 4 tools are 1.6 to 1.7 times as fast, 8 steps with 12 tools 3.1 times. A stream with a tool (1.13 to 1.23), an exporter (1.16 to 1.24) and `AgentRuntime` (1.34 to 1.46) still cost more.
- `js_glue` has 150,819 lines (before: 154,556). Core WASM: 28,728,762 bytes (before: 28,876,648). Debt: 563.
- 9,268 tests pass on native and on WASM, 810 upgrade tests pass on 0.1.19, and the comparison probes have the same results as before or fewer differences.
- Taken back because the behaviour moved: one plan for creating a session (453 calls stay), and one packet for the first row of a history.

## The rest

Lines in `js_glue` after stage G3, tests included. Stage G4 took 3,737 lines from the model calls, runs and unused operations:

| Family | Lines |
|---|---:|
| Model providers, registry, network | 31,531 |
| Sessions, history, compaction, memory, context | 27,540 |
| Agents, teams, turns | 26,600 |
| Shared helpers and the binding layer | 17,747 |
| Run effects, tools, hooks | 17,505 |
| Composition and runtime | 17,375 |
| MCP, A2A, sandbox | 11,916 |
| Skills | 4,342 |
| Total | 154,556 |

Every part is sorted before it moves:

| Class | Share (estimate) | What happens |
|---|---:|---|
| A business logic | 25% | moves into the core, with a test in the Rust SDK |
| B operations of a runtime | 40% | stays in the binding. Shrinks when the core takes typed data instead of asking for properties |
| C compatibility of the TypeScript SDK | 20% | stays in the binding, apart from B |
| D dead or duplicate | 15% | is removed after a check, in small commits |

Order of work:

1. **Dead code** that has no caller: the old turn loop and the old managed team in `agent`, unused operations.
2. **Phase 1:** the rules that a Rust application needs for one agent: request of a stage, order of a model call, end of a run, waiting after an abort, precedence of options.
3. **Phase 2:** compaction limit, approval, nested calls, the live team, the runtime, durable operations and spill.
4. **Phase 3:** failover, retry options, plugins, login, MCP, A2A, embedding.
5. **Phase 4:** journals, skills, decision, what is left.

A slice must not add calls to a measured path without a reason, and it keeps the behaviour of 0.1.19.
